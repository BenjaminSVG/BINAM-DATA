//! Rutas `/api/compartir*`: el informe abierto frente a su carpeta compartida (docs/PLAN-COLABORAR.md, apartado 2).
//!
//! El documento solo lleva `meta.compartido = {id, visto}`: un número al azar y las versiones que ya contiene, que viajan
//! con él al guardarlo. La carpeta se anota aparte, en este equipo (`compartidos.json`): un archivo recibido de otra
//! persona no puede hacer que Binam Data lea ni escriba en una carpeta que el usuario no eligió aquí.

use crate::compartir::{self, Clave, Lado};
use crate::compartir_carpeta::{Carpeta, Fallo, CONTRASENA};
use zeroize::Zeroizing;
use crate::{fail, ok, App, Resp};
use serde_json::{json, Map, Value as Json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(crate) const RUTA: &str = "/api/compartir";
/// Las elecciones de una fusión grande van enteras: hasta `compartir::MAX_ARCHIVOS` claves.
pub(crate) const MAX_BODY: usize = 8 << 20;
pub(crate) const CAMBIADO: &str = "El informe abierto o su carpeta cambiaron en otra ventana. Cierra este aviso y vuelve a intentarlo.";
const REGISTRO: &str = "compartidos.json";
const MAX_REGISTRO: u64 = 1 << 20;
const MAX_INFORMES: usize = 200;
const MAX_VISTA: usize = 400;

/// Vínculo que viaja con el documento.
struct Vinculo {
    id: String,
    visto: Vec<String>,
}

fn hex(s: &str, largo: usize) -> bool {
    s.len() == largo && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn nuevo_id() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).map_err(|_| "No se pudo generar un identificador.")?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn leer_registro(dir: &Path) -> Json {
    let ruta = dir.join(REGISTRO);
    std::fs::metadata(&ruta)
        .ok()
        .filter(|m| m.len() <= MAX_REGISTRO)
        .and_then(|_| std::fs::read(&ruta).ok())
        .and_then(|b| serde_json::from_slice::<Json>(&b).ok())
        .filter(Json::is_object)
        .unwrap_or_else(|| json!({}))
}

fn anotar(dir: &Path, autor: Option<&str>, informe: Option<(&str, &Path)>) -> Result<(), String> {
    let mut r = leer_registro(dir);
    if let Some(autor) = autor {
        r["autor"] = json!(autor);
    }
    if let Some((id, carpeta)) = informe {
        let mut informes: Map<String, Json> = r["informes"].as_object().cloned().unwrap_or_default();
        if informes.len() >= MAX_INFORMES && !informes.contains_key(id) {
            if let Some(viejo) = informes.keys().next().cloned() {
                informes.remove(&viejo);
            }
        }
        informes.insert(id.to_string(), json!(carpeta.to_string_lossy()));
        r["informes"] = Json::Object(informes);
    }
    let error = |e: std::io::Error| format!("No se pudo guardar la carpeta elegida: {e}");
    std::fs::create_dir_all(dir).map_err(error)?;
    let temporal = dir.join(format!("{REGISTRO}.tmp"));
    std::fs::write(&temporal, r.to_string()).map_err(error)?;
    std::fs::rename(&temporal, dir.join(REGISTRO)).map_err(error)
}

fn carpeta_anotada(dir: &Path, id: &str) -> Option<PathBuf> {
    leer_registro(dir)["informes"][id].as_str().map(PathBuf::from)
}

fn carpeta_de(cuerpo: &Json) -> Result<PathBuf, String> {
    let ruta = PathBuf::from(cuerpo["carpeta"].as_str().unwrap_or("").trim().trim_matches('"'));
    if !ruta.is_absolute() {
        return Err("Escribe la ruta completa de la carpeta compartida.".into());
    }
    Ok(ruta)
}

/// `\\equipo\recurso` o la unidad de red de la ruta; se decide sin tocarla (abrirla ya presenta el usuario al otro equipo).
fn destino_remoto(ruta: &Path) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(p)) = ruta.components().next() else { return Ok(None) };
        return match p.kind() {
            Prefix::UNC(equipo, recurso) | Prefix::VerbatimUNC(equipo, recurso) => {
                Ok(Some(format!("\\\\{}\\{}", equipo.to_string_lossy(), recurso.to_string_lossy())))
            }
            Prefix::Disk(letra) | Prefix::VerbatimDisk(letra) => {
                let raiz: Vec<u16> = format!("{}:\\", letra as char).encode_utf16().chain([0]).collect();
                // consulta la asignación local de la letra; no contacta con el servidor
                let tipo = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(raiz.as_ptr()) };
                Ok((tipo == 4).then(|| format!("{}: (unidad de red)", letra as char)))
            }
            _ => Err("Esa ruta no es una carpeta que se pueda compartir.".into()),
        };
    }
    #[cfg(not(windows))]
    {
        let _ = ruta;
        Ok(None)
    }
}

/// Pide confirmar un destino remoto antes del primer acceso.
fn avisar_red(ruta: &Path, cuerpo: &Json) -> Result<Option<Resp>, String> {
    Ok(destino_remoto(ruta)?
        .filter(|d| cuerpo["red_confirmada"].as_str() != Some(d))
        .map(|d| ok(json!({ "estado": "remota", "destino": d }))))
}

fn elecciones(cuerpo: &Json) -> BTreeMap<Clave, Lado> {
    cuerpo["elecciones"].as_array().into_iter().flatten().filter_map(|e| {
        let clave: Clave = serde_json::from_value(e["clave"].clone()).ok()?;
        let lado = match e["lado"].as_str()? {
            "mio" => Lado::Mio,
            "suyo" => Lado::Suyo,
            _ => return None,
        };
        Some((clave, lado))
    }).collect()
}

/// Principio de un objeto en disputa; `None` = borrado.
fn vista(v: &Option<Json>) -> Option<String> {
    v.as_ref().map(|v| {
        let texto = v.to_string();
        match texto.char_indices().nth(MAX_VISTA) {
            Some((i, _)) => format!("{}…", &texto[..i]),
            None => texto,
        }
    })
}

fn fallo(f: Fallo) -> Resp {
    match f {
        Fallo::HayCambios => ok(json!({ "estado": "hay_cambios" })),
        Fallo::Conflictos(c) => ok(json!({
            "estado": "conflictos",
            "conflictos": c.iter().map(|c| json!({ "clave": c.clave, "mio": vista(&c.mio), "suyo": vista(&c.suyo) })).collect::<Vec<_>>(),
        })),
        Fallo::Error(e) if e == CONTRASENA => ok(json!({ "estado": "contrasena" })),
        Fallo::Error(e) => fail(400, e),
    }
}

impl App {
    fn abrir_carpeta(&mut self, ruta: &Path, password: Option<&str>, crear: bool) -> Result<Carpeta, String> {
        let carpeta = if crear {
            Carpeta::crear_protegida(ruta, password.ok_or(crate::compartir_cifrado::CORTA)?)?
        } else {
            let sesion = self.compartido_protegido.as_ref().filter(|(p, _)| p == ruta).map(|(_, sesion)| sesion);
            Carpeta::abrir_protegida(ruta, password, sesion)?
        };
        if self.proteccion.is_some() && carpeta.proteccion().is_none() {
            return Err("Este informe está protegido con contraseña: compártelo solo en una carpeta protegida con contraseña.".into());
        }
        if let Some(proteccion) = carpeta.proteccion() {
            self.compartido_protegido = Some((ruta.to_path_buf(), proteccion));
        }
        Ok(carpeta)
    }

    fn vinculo(&self) -> Option<Vinculo> {
        let c = &self.meta["compartido"];
        let id = c["id"].as_str().filter(|id| hex(id, 32))?.to_string();
        let visto = c["visto"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter(|v| hex(v, 64)).map(String::from).collect();
        Some(Vinculo { id, visto })
    }

    fn vincular(&mut self, v: &Vinculo) {
        if !self.meta.is_object() {
            self.meta = json!({});
        }
        self.meta["compartido"] = json!({ "id": v.id, "visto": v.visto });
    }

    /// El número al azar viaja con el documento y cualquiera puede copiarlo: la carpeta anotada solo se usa
    /// si el usuario la aceptó para este informe abierto.
    fn autorizado(&self, v: &Vinculo) -> bool {
        self.compartido_autorizado.as_ref().is_some_and(|(serial, id)| *serial == self.project_serial && *id == v.id)
    }

    fn autorizar(&mut self, v: &Vinculo) {
        self.compartido_autorizado = Some((self.project_serial, v.id.clone()));
    }

    /// El vínculo del informe abierto y su carpeta, ya aceptada. Con `destino`, que sea la que vio el usuario.
    fn compartido(&self, dir: &Path, destino: Option<&Json>) -> Result<(Vinculo, PathBuf), String> {
        let (v, ruta) = self
            .vinculo()
            .and_then(|v| carpeta_anotada(dir, &v.id).map(|c| (v, c)))
            .filter(|(v, _)| self.autorizado(v))
            .ok_or("Este informe no está compartido todavía: usa «Compartir».")?;
        if destino.is_some_and(|d| d.as_str() != Some(ruta.to_string_lossy().as_ref())) {
            return Err(CAMBIADO.into());
        }
        Ok((v, ruta))
    }

    /// Mi informe sin el vínculo, que es de cada copia y no se publica.
    fn documento_propio(&self) -> Json {
        let mut d = self.project_json();
        if let Some(meta) = d["meta"].as_object_mut() {
            meta.remove("compartido");
        }
        d
    }

    /// Cambia el informe abierto por uno con contenido de otras personas: las consultas que lean fuera piden confirmación.
    fn aplicar(&mut self, mut documento: Json, carpeta: &Path, v: &Vinculo, mismo: bool) -> Result<(), String> {
        if !documento["meta"].is_object() {
            documento["meta"] = json!({});
        }
        documento["meta"]["compartido"] = json!({ "id": v.id, "visto": v.visto });
        let pbix = self.original_pbix.take();
        // traer la versión de la carpeta sigue siendo el mismo informe: conserva su contraseña
        let proteccion = self.proteccion.clone();
        let hecho = self.open_project_file(&documento, &carpeta.join("informe.binam"));
        if mismo || hecho.is_err() {
            self.original_pbix = pbix;
            self.proteccion = proteccion;
        }
        if hecho.is_ok() {
            self.autorizar(v);
        }
        hecho
    }

    pub(crate) fn compartir_route(&mut self, dir: &Path, method: &str, path: &str, body: &[u8]) -> Resp {
        if body.len() > MAX_BODY {
            return fail(413, "Solicitud demasiado grande.");
        }
        let mut cuerpo: Json = if method == "POST" {
            match serde_json::from_slice(body) {
                Ok(j) => j,
                Err(_) => return fail(400, "JSON inválido."),
            }
        } else {
            Json::Null
        };
        let accion = path.strip_prefix(RUTA).unwrap_or("").trim_start_matches('/');
        let password = cuerpo.as_object_mut().and_then(|obj| obj.remove("contrasena"));
        let password = match password {
            Some(Json::String(password)) => Some(Zeroizing::new(password)),
            Some(_) => return fail(400, "Solicitud inválida."),
            None => None,
        };
        match self.accion(dir, method, accion, &cuerpo, password.as_ref().map(|p| p.as_str())) {
            Ok(r) => r,
            Err(f) => fallo(f),
        }
    }

    fn accion(&mut self, dir: &Path, method: &str, accion: &str, cuerpo: &Json, password: Option<&str>) -> Result<Resp, Fallo> {
        // cada orden nombra el informe que la ventana tiene delante
        if method == "POST" && cuerpo["serial"].as_u64() != Some(self.project_serial) {
            return Err(Fallo::Error(CAMBIADO.into()));
        }
        Ok(match (method, accion) {
            // no toca la carpeta: compartir sigue apagado hasta que el usuario lo pida
            ("GET", "") => {
                let carpeta = self.compartido(dir, None).ok().map(|x| x.1.to_string_lossy().into_owned());
                let por_confirmar = self.vinculo().filter(|v| !self.autorizado(v)).and_then(|v| carpeta_anotada(dir, &v.id));
                ok(json!({
                    "vinculado": carpeta.is_some(),
                    "carpeta": carpeta,
                    "por_confirmar": por_confirmar.map(|c| c.to_string_lossy().into_owned()),
                    "autor": leer_registro(dir)["autor"].as_str().unwrap_or(""),
                }))
            }
            // usar la carpeta anotada para este informe: el usuario la ve y la acepta
            ("POST", "confirmar") => {
                let v = self.vinculo().ok_or_else(|| CAMBIADO.to_string())?;
                let ruta = carpeta_anotada(dir, &v.id).ok_or_else(|| CAMBIADO.to_string())?;
                if cuerpo["destino"].as_str() != Some(ruta.to_string_lossy().as_ref()) {
                    return Err(Fallo::Error(CAMBIADO.into()));
                }
                self.autorizar(&v);
                ok(json!({ "estado": "ok" }))
            }
            ("POST", "vincular") => {
                if cuerpo["aceptado"] != true {
                    return Err(Fallo::Error("Confirma el aviso antes de compartir.".into()));
                }
                let ruta = carpeta_de(cuerpo)?;
                if let Some(aviso) = avisar_red(&ruta, cuerpo)? {
                    return Ok(aviso);
                }
                let (versiones, pendientes) = self.abrir_carpeta(&ruta, password, cuerpo["proteger"] == true)?.historial()?;
                let actual = self.vinculo();
                let conocida = actual.as_ref().is_some_and(|v| versiones.iter().any(|x| v.visto.contains(&x.id)));
                if !conocida && (!versiones.is_empty() || pendientes > 0) {
                    return Err(Fallo::Error("Esa carpeta ya contiene un informe compartido: ábrelo con «Abrir informe compartido» o elige una carpeta vacía.".into()));
                }
                let v = match actual {
                    Some(v) if conocida => v,
                    Some(v) => Vinculo { id: v.id, visto: vec![] },
                    None => Vinculo { id: nuevo_id()?, visto: vec![] },
                };
                anotar(dir, None, Some((&v.id, &ruta)))?;
                self.vincular(&v);
                self.autorizar(&v);
                ok(json!({ "carpeta": ruta.to_string_lossy(), "versiones": versiones.len() }))
            }
            ("POST", "publicar") => {
                let (mut v, ruta) = self.compartido(dir, Some(&cuerpo["destino"]))?;
                let autor = cuerpo["autor"].as_str().unwrap_or("");
                let publicado = self.abrir_carpeta(&ruta, password, false)?.publicar(&self.documento_propio(), &v.visto, autor, cuerpo["comentario"].as_str().unwrap_or(""))?;
                let nueva = publicado.visto != v.visto;
                v.visto = publicado.visto;
                self.vincular(&v);
                anotar(dir, Some(autor.trim()), None)?;
                ok(json!({ "estado": "ok", "nueva": nueva, "quitado": publicado.quitado }))
            }
            ("POST", "traer") => {
                let (mut v, ruta) = self.compartido(dir, Some(&cuerpo["destino"]))?;
                let mio = self.documento_propio();
                let traido = self.abrir_carpeta(&ruta, password, false)?.traer(Some(&mio), &v.visto, &elecciones(cuerpo))?;
                v.visto = traido.visto;
                let cambiado = traido.documento != mio;
                if cambiado {
                    self.aplicar(traido.documento, &ruta, &v, true)?;
                } else {
                    self.vincular(&v);
                }
                ok(json!({ "estado": "ok", "cambiado": cambiado, "pendientes": traido.pendientes }))
            }
            ("GET" | "POST", "historial") => {
                let destino = (method == "POST").then_some(&cuerpo["destino"]);
                let (v, ruta) = self.compartido(dir, destino)?;
                let (versiones, pendientes) = self.abrir_carpeta(&ruta, password, false)?.historial()?;
                let versiones: Vec<Json> = versiones.iter().map(|x| json!({
                    "id": x.id, "autor": x.autor, "cuando": x.cuando, "comentario": x.comentario,
                    "completa": x.completa, "actual": v.visto.contains(&x.id),
                })).collect();
                ok(json!({ "versiones": versiones, "pendientes": pendientes }))
            }
            // recupera el contenido sin cambiar `visto`: al publicarlo queda como una versión nueva encima
            ("POST", "recuperar") => {
                let (v, ruta) = self.compartido(dir, Some(&cuerpo["destino"]))?;
                let mio = self.documento_propio();
                let antiguo = self.abrir_carpeta(&ruta, password, false)?.recuperar(cuerpo["id"].as_str().unwrap_or(""))?;
                self.aplicar(compartir::restaurar_local(&antiguo, &mio), &ruta, &v, true)?;
                ok(json!({ "estado": "ok" }))
            }
            ("POST", "abrir") => {
                let ruta = carpeta_de(cuerpo)?;
                if let Some(aviso) = avisar_red(&ruta, cuerpo)? {
                    return Ok(aviso);
                }
                let traido = self.abrir_carpeta(&ruta, password, false)?.traer(None, &[], &elecciones(cuerpo))?;
                let v = Vinculo { id: nuevo_id()?, visto: traido.visto };
                anotar(dir, None, Some((&v.id, &ruta)))?;
                self.aplicar(traido.documento, &ruta, &v, false)?;
                ok(json!({ "estado": "ok", "pendientes": traido.pendientes }))
            }
            _ => fail(404, format!("no existe {method} {RUTA}/{accion}")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temporal(PathBuf);
    impl Temporal {
        fn new() -> Self {
            let d = std::env::temp_dir().join(format!("binam-compartir-ui-{}", nuevo_id().unwrap()));
            std::fs::create_dir(&d).unwrap();
            Temporal(d)
        }
    }
    impl Drop for Temporal {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn pedir(app: &mut App, datos: &Temporal, method: &str, accion: &str, cuerpo: Json) -> (u16, Json) {
        let mut cuerpo = cuerpo;
        if method == "POST" {
            // lo que la ventana manda siempre: el informe que tiene delante y la carpeta que mostró
            let destino = app.compartido(&datos.0, None).ok().map(|x| x.1.to_string_lossy().into_owned());
            let o = cuerpo.as_object_mut().unwrap();
            o.entry("serial").or_insert(json!(app.project_serial));
            o.entry("destino").or_insert(json!(destino));
        }
        let r = app.compartir_route(&datos.0, method, &format!("{RUTA}/{accion}"), cuerpo.to_string().as_bytes());
        (r.status, serde_json::from_slice(&r.body).unwrap())
    }

    fn app(medidas: &[(&str, &str)]) -> App {
        let mut app = App::new();
        let measures: Map<String, Json> = medidas.iter().map(|(n, e)| (n.to_string(), json!({ "home": "T", "expression": e }))).collect();
        app.open_project(&json!({
            "name": "Ventas", "tables": { "T": { "columns": [{ "name": "n", "dtype": "number", "values": [1] }] } },
            "relationships": [], "measures": measures, "calc_groups": {},
        })).unwrap();
        app
    }

    /// Tras reabrir el documento hay que aceptar otra vez la carpeta anotada.
    fn confirmar(app: &mut App, datos: &Temporal, ruta: &str) {
        let e = pedir(app, datos, "GET", "", Json::Null).1;
        assert_eq!((e["vinculado"].as_bool(), e["por_confirmar"].as_str()), (Some(false), Some(ruta)));
        assert_eq!(pedir(app, datos, "POST", "publicar", json!({ "autor": "x" })).0, 400);
        assert_eq!(pedir(app, datos, "POST", "confirmar", json!({ "destino": ruta })).0, 200);
    }

    fn medida(app: &App, nombre: &str) -> String {
        app.project_json()["measures"][nombre]["expression"].as_str().unwrap_or("").to_string()
    }

    #[test]
    fn carpeta_protegida_solicita_contrasena_por_sesion() {
        let datos = Temporal::new();
        let carpeta = Temporal::new();
        let ruta = carpeta.0.to_str().unwrap();
        let password = "sesión contraseña de pruebas";
        let mut autora = app(&[("Confidencial", "98765")]);
        assert_eq!(pedir(&mut autora, &datos, "POST", "vincular", json!({
            "carpeta": ruta, "aceptado": true, "proteger": true, "contrasena": password,
        })).0, 200);
        assert_eq!(pedir(&mut autora, &datos, "POST", "publicar", json!({
            "destino": ruta, "autor": "Ana",
        })).0, 200);

        let mut lector = app(&[]);
        let anterior = lector.project_json();
        let (_, respuesta) = pedir(&mut lector, &datos, "POST", "abrir", json!({ "carpeta": ruta }));
        assert_eq!(respuesta["estado"], "contrasena");
        let (status, respuesta) = pedir(&mut lector, &datos, "POST", "abrir", json!({
            "carpeta": ruta, "contrasena": "frase equivocada",
        }));
        assert_eq!(status, 400);
        assert!(!respuesta.to_string().contains("frase equivocada"));
        assert_eq!(lector.project_json(), anterior);
        assert_eq!(pedir(&mut lector, &datos, "POST", "abrir", json!({
            "carpeta": ruta, "contrasena": password,
        })).0, 200);
        assert_eq!(medida(&lector, "Confidencial"), "98765");
        let (_, historial) = pedir(&mut lector, &datos, "GET", "historial", Json::Null);
        assert_eq!(historial["versiones"][0]["autor"], "Ana");
        assert!(!lector.project_json().to_string().contains(password));
        assert!(!std::fs::read_to_string(datos.0.join(REGISTRO)).unwrap().contains(password));
    }

    /// Ni los ajustes del equipo ni la carpeta compartida (temporales incluidos) contienen las contraseñas.
    fn sin_contrasenas(dir: &Path, claves: &[&str]) {
        for e in std::fs::read_dir(dir).unwrap() {
            let ruta = e.unwrap().path();
            if ruta.is_dir() {
                sin_contrasenas(&ruta, claves);
                continue;
            }
            let texto = String::from_utf8_lossy(&std::fs::read(&ruta).unwrap()).into_owned();
            for clave in claves {
                assert!(!texto.contains(clave), "{}", ruta.display());
            }
        }
    }

    #[test]
    fn un_informe_protegido_solo_se_comparte_en_carpetas_protegidas() {
        let (datos, abierta, cerrada) = (Temporal::new(), Temporal::new(), Temporal::new());
        let mut a = app(&[("SECRETA", "1")]);
        a.local = true;
        assert_eq!(a.handle("POST", "/api/proteccion", json!({ "contrasena": "clave del archivo local" }).to_string().as_bytes()).status, 200);
        let (status, r) = pedir(&mut a, &datos, "POST", "vincular", json!({ "carpeta": abierta.0.to_str().unwrap(), "aceptado": true }));
        assert_eq!(status, 400, "{r}");
        assert_eq!(std::fs::read_dir(&abierta.0).unwrap().count(), 0, "no se escribe nada en claro");
        let ruta = cerrada.0.to_str().unwrap();
        let clave = "clave de la carpeta";
        assert_eq!(pedir(&mut a, &datos, "POST", "vincular", json!({ "carpeta": ruta, "aceptado": true, "proteger": true, "contrasena": clave })).0, 200);
        assert_eq!(pedir(&mut a, &datos, "POST", "publicar", json!({ "autor": "Ana" })).0, 200);
        assert!(a.proteccion.is_some(), "publicar no quita la contraseña del archivo");
        for dir in [&datos, &cerrada] {
            sin_contrasenas(&dir.0, &[clave, "clave del archivo local"]);
        }
    }

    #[test]
    fn compartir_abrir_publicar_y_elegir() {
        let (carpeta, ana_d, beto_d) = (Temporal::new(), Temporal::new(), Temporal::new());
        let ruta = carpeta.0.to_string_lossy().into_owned();
        let mut ana = app(&[("A", "1")]);
        assert_eq!(pedir(&mut ana, &ana_d, "GET", "", Json::Null).1["vinculado"], false);
        assert_eq!(pedir(&mut ana, &ana_d, "POST", "vincular", json!({ "carpeta": ruta })).0, 400);
        assert_eq!(pedir(&mut ana, &ana_d, "POST", "vincular", json!({ "carpeta": "relativa", "aceptado": true })).0, 400);
        assert_eq!(pedir(&mut ana, &ana_d, "POST", "vincular", json!({ "carpeta": ruta, "aceptado": true })).0, 200);
        let p = pedir(&mut ana, &ana_d, "POST", "publicar", json!({ "autor": "Ana", "comentario": "primera" })).1;
        assert_eq!((p["estado"].as_str(), p["nueva"].as_bool()), (Some("ok"), Some(true)));
        assert_eq!(pedir(&mut ana, &ana_d, "GET", "", Json::Null).1["autor"], "Ana");

        // otro informe no puede mezclarse con la carpeta ya usada
        let mut otro = app(&[("Z", "1")]);
        assert_eq!(pedir(&mut otro, &beto_d, "POST", "vincular", json!({ "carpeta": ruta, "aceptado": true })).0, 400);

        let mut beto = app(&[]);
        assert_eq!(pedir(&mut beto, &beto_d, "POST", "abrir", json!({ "carpeta": ruta })).0, 200);
        assert_eq!(medida(&beto, "A"), "1");
        beto.open_project(&{
            let mut d = beto.project_json();
            d["measures"]["A"]["expression"] = json!("2");
            d
        }).unwrap();
        confirmar(&mut beto, &beto_d, &ruta);
        assert_eq!(pedir(&mut beto, &beto_d, "POST", "publicar", json!({ "autor": "Beto" })).1["estado"], "ok");

        ana.open_project(&{
            let mut d = ana.project_json();
            d["measures"]["A"]["expression"] = json!("3");
            d
        }).unwrap();
        confirmar(&mut ana, &ana_d, &ruta);
        assert_eq!(pedir(&mut ana, &ana_d, "POST", "publicar", json!({ "autor": "Ana" })).1["estado"], "hay_cambios");
        let c = pedir(&mut ana, &ana_d, "POST", "traer", json!({})).1;
        assert_eq!(c["estado"], "conflictos");
        assert_eq!(c["conflictos"][0]["clave"], json!(["measures", "A"]));
        assert_eq!(medida(&ana, "A"), "3");
        let t = pedir(&mut ana, &ana_d, "POST", "traer", json!({ "elecciones": [{ "clave": ["measures", "A"], "lado": "suyo" }] })).1;
        assert_eq!((t["estado"].as_str(), t["cambiado"].as_bool()), (Some("ok"), Some(true)));
        assert_eq!(medida(&ana, "A"), "2");

        let h = pedir(&mut ana, &ana_d, "GET", "historial", Json::Null).1;
        let versiones = h["versiones"].as_array().unwrap();
        assert_eq!(versiones.len(), 2);
        let primera = versiones.iter().find(|v| v["autor"] == "Ana").unwrap()["id"].clone();
        assert_eq!(pedir(&mut ana, &ana_d, "POST", "recuperar", json!({ "id": primera })).0, 200);
        assert_eq!(medida(&ana, "A"), "1");
        assert_eq!(pedir(&mut ana, &ana_d, "POST", "publicar", json!({ "autor": "Ana" })).1["nueva"], true);
    }

    #[test]
    fn un_documento_recibido_no_elige_carpeta_ni_publica_el_vinculo() {
        let (carpeta, datos, otro_equipo) = (Temporal::new(), Temporal::new(), Temporal::new());
        let mut a = app(&[("A", "1")]);
        pedir(&mut a, &datos, "POST", "vincular", json!({ "carpeta": carpeta.0.to_string_lossy(), "aceptado": true }));
        pedir(&mut a, &datos, "POST", "publicar", json!({ "autor": "Ana" }));
        let mut b = app(&[]);
        b.open_project(&a.project_json()).unwrap();
        assert_eq!(pedir(&mut b, &otro_equipo, "GET", "", Json::Null).1["vinculado"], false);
        assert_eq!(pedir(&mut b, &otro_equipo, "POST", "publicar", json!({ "autor": "B" })).0, 400);
        for e in std::fs::read_dir(carpeta.0.join("objetos")).unwrap() {
            assert!(!std::fs::read_to_string(e.unwrap().path()).unwrap().contains("compartido"));
        }
    }

    #[test]
    fn lo_recibido_no_lee_archivos_sin_confirmar() {
        let (carpeta, ana_d, beto_d) = (Temporal::new(), Temporal::new(), Temporal::new());
        let ruta = carpeta.0.to_string_lossy().into_owned();
        let mut ana = app(&[]);
        ana.queries = vec![("q".into(), r#"Csv.Document(File.Contents("\\servidor\x\v.csv"))"#.into())];
        pedir(&mut ana, &ana_d, "POST", "vincular", json!({ "carpeta": ruta, "aceptado": true }));
        pedir(&mut ana, &ana_d, "POST", "publicar", json!({ "autor": "Ana" }));
        let mut beto = app(&[]);
        beto.local = true;
        assert_eq!(pedir(&mut beto, &beto_d, "POST", "abrir", json!({ "carpeta": ruta })).0, 200);
        assert_eq!(beto.handle("POST", "/api/refresh", b"{}").status, 409);
    }

    #[test]
    fn otra_ventana_cambia_el_informe_o_la_carpeta() {
        let (una, otra, datos) = (Temporal::new(), Temporal::new(), Temporal::new());
        let mut a = app(&[("A", "1")]);
        pedir(&mut a, &datos, "POST", "vincular", json!({ "carpeta": una.0.to_string_lossy(), "aceptado": true }));
        let (serial, destino) = (a.project_serial, una.0.to_string_lossy().into_owned());
        // otra ventana abre un informe distinto y lo comparte en otra carpeta
        let abierto = app(&[("B", "1")]).project_json();
        a.open_project(&abierto).unwrap();
        pedir(&mut a, &datos, "POST", "vincular", json!({ "carpeta": otra.0.to_string_lossy(), "aceptado": true }));
        let viejo = json!({ "autor": "Ana", "serial": serial, "destino": destino });
        assert_eq!(pedir(&mut a, &datos, "POST", "publicar", viejo).0, 400);
        assert_eq!(pedir(&mut a, &datos, "POST", "publicar", json!({ "autor": "Ana", "destino": destino })).0, 400);
        assert_eq!(a.handle("PUT", &format!("/api/report?serial={serial}"), br#"{"pages":[]}"#).status, 409);
        assert!(!una.0.join("versiones").exists() && !otra.0.join("versiones").exists());
    }

    #[test]
    fn un_identificador_copiado_no_basta() {
        let (carpeta, datos) = (Temporal::new(), Temporal::new());
        let mut a = app(&[("A", "1")]);
        pedir(&mut a, &datos, "POST", "vincular", json!({ "carpeta": carpeta.0.to_string_lossy(), "aceptado": true }));
        let mut ajeno = app(&[("Z", "1")]).project_json();
        ajeno["meta"]["compartido"] = a.project_json()["meta"]["compartido"].clone();
        a.open_project(&ajeno).unwrap();
        assert_eq!(pedir(&mut a, &datos, "GET", "", Json::Null).1["vinculado"], false);
        assert_eq!(pedir(&mut a, &datos, "POST", "publicar", json!({ "autor": "Ana" })).0, 400);
        assert_eq!(a.compartir_route(&datos.0, "GET", "/api/compartir/historial", b"").status, 400);
        assert!(!carpeta.0.join("versiones").exists());
    }

    #[cfg(windows)]
    #[test]
    fn una_carpeta_de_otro_equipo_pregunta_antes_de_tocarla() {
        let datos = Temporal::new();
        let mut a = app(&[]);
        for accion in ["vincular", "abrir"] {
            let r = pedir(&mut a, &datos, "POST", accion, json!({ "carpeta": "//equipo-inexistente/recurso/x", "aceptado": true })).1;
            assert_eq!((r["estado"].as_str(), r["destino"].as_str()), (Some("remota"), Some(r"\\equipo-inexistente\recurso")));
        }
        assert_eq!(destino_remoto(&std::env::temp_dir()).unwrap(), None);
    }

    #[test]
    fn una_fusion_grande_cabe_en_la_peticion() {
        let elegidas: Vec<Json> = (0..5000).map(|i| json!({ "clave": ["measures", format!("una medida con un nombre bastante largo {i}")], "lado": "suyo" })).collect();
        let cuerpo = json!({ "elecciones": elegidas });
        assert!(cuerpo.to_string().len() > 64 << 10 && cuerpo.to_string().len() < MAX_BODY);
        assert_eq!(elecciones(&cuerpo).len(), 5000);
    }

    #[test]
    fn abrir_un_proyecto_descarta_la_confianza_de_los_scripts() {
        let mut a = app(&[]);
        let mut d = a.project_json();
        d["report"]["pages"][0]["visuals"] = json!([{ "id": "v", "type": "pyvis", "script": "print(1)", "_sv": { "trusted": true }, "_svNew": true }]);
        a.open_project(&d).unwrap();
        assert_eq!(a.report["pages"][0]["visuals"][0], json!({ "id": "v", "type": "pyvis", "script": "print(1)" }));
    }

    #[test]
    fn solo_en_el_servidor_local_y_con_tope() {
        let datos = Temporal::new();
        let mut a = App::new();
        assert_eq!(a.handle("GET", RUTA, b"").status, 403);
        assert_eq!(a.compartir_route(&datos.0, "POST", "/api/compartir/abrir", &vec![b' '; MAX_BODY + 1]).status, 413);
    }
}
