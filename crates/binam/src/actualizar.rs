//! Actualización desatendida de un `.binam` (docs/PLAN-ACTUALIZACION.md). Regla principal: todo o nada.
//! Si algo falla, el archivo queda idéntico; solo se publica un resultado completo, con copia del anterior.

use crate::{dq, App};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Códigos de salida del comando.
pub const OK: i32 = 0;
pub const FUENTE: i32 = 1;
pub const AUTORIZACION: i32 = 2;
pub const ARCHIVO: i32 = 3;
pub const GUARDAR: i32 = 4;

const COPIAS: usize = 3;
const TOTAL: Duration = Duration::from_secs(3600);
const MAX_PROYECTO: u64 = 512 << 20;

/// Fallo con su código de salida y un texto que se puede mostrar y registrar: nunca lleva el error de la fuente
/// (puede contener consultas, cadenas de conexión o valores).
#[derive(Debug, Clone)]
pub struct Fallo {
    pub codigo: i32,
    pub mensaje: String,
    /// solo fallos de conexión: merece la pena reintentar
    pub reintentable: bool,
}

pub(crate) fn fallo(codigo: i32, mensaje: impl Into<String>) -> Fallo {
    Fallo { codigo, mensaje: mensaje.into(), reintentable: false }
}

pub struct Opciones<'a> {
    /// carpeta de datos de Binam Data (autorizaciones, registros, bloqueos)
    pub datos: &'a Path,
    pub id: &'a str,
    /// carpeta de copias; por defecto `<datos>/copias`
    pub copias: Option<&'a Path>,
    pub permitir_vacias: &'a [String],
    /// «Probar ahora»: hace todo menos escribir
    pub solo_probar: bool,
    /// envuelve cada consulta (política de red y credenciales)
    pub alcance: &'a dyn Fn(&mut dyn FnMut()),
    /// comprueba la autorización sobre el documento exacto que se va a ejecutar
    pub validar: &'a dyn Fn(&Json) -> Result<(), Fallo>,
}

/// Filas por tabla del resultado.
pub type Filas = Vec<(String, usize)>;

pub fn huella(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn leer(ruta: &Path) -> Result<Vec<u8>, Fallo> {
    match std::fs::metadata(ruta) {
        Ok(m) if m.is_file() && m.len() <= MAX_PROYECTO => {}
        _ => return Err(fallo(ARCHIVO, "No se encuentra el archivo del informe o supera 512 MB.")),
    }
    std::fs::read(ruta).map_err(|_| fallo(ARCHIVO, "No se pudo leer el archivo del informe. Puede que esté en uso."))
}

/// Solo un proyecto `.binam`: reescribir sin vigilancia otros formatos puede perder partes.
pub(crate) fn es_binam(ruta: &Path) -> bool {
    let n = ruta.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    n.ends_with(".binam") || n.ends_with(".binam.json") || n.ends_with(".openbi") || n.ends_with(".openbi.json")
}

/// Exclusivo mientras vive; el sistema lo libera aunque el proceso muera.
fn bloquear(datos: &Path, ruta: &Path) -> Result<std::fs::File, Fallo> {
    let dir = datos.join("bloqueos");
    std::fs::create_dir_all(&dir).map_err(|_| fallo(GUARDAR, "No se pudo crear la carpeta de datos de Binam Data."))?;
    let mut abrir = std::fs::OpenOptions::new();
    abrir.write(true).create(true).truncate(false);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut abrir, 0);
    abrir
        .open(dir.join(format!("{}.lock", huella(ruta.to_string_lossy().to_lowercase().as_bytes()))))
        .map_err(|_| fallo(ARCHIVO, "Ya hay otra actualización de este informe en marcha."))
}

/// Cerrojo corto que comparten todos los que escriben un informe (la ventana y la tarea), esté donde esté la carpeta de datos.
fn bloquear_escritura(ruta: &Path) -> std::io::Result<std::fs::File> {
    let dir = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("Binam Data").join("bloqueos");
    std::fs::create_dir_all(&dir)?;
    let absoluta = std::path::absolute(ruta)?.to_string_lossy().to_lowercase();
    let fichero = dir.join(format!("w-{}.lock", huella(absoluta.trim_start_matches(r"\\?\").as_bytes())));
    let mut abrir = std::fs::OpenOptions::new();
    abrir.write(true).create(true).truncate(false);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut abrir, 0);
    let limite = Instant::now() + Duration::from_secs(10);
    loop {
        match abrir.open(&fichero) {
            Err(_) if Instant::now() < limite => std::thread::sleep(Duration::from_millis(50)),
            r => return r,
        }
    }
}

#[derive(Debug)]
pub enum Publicacion {
    /// el archivo ya no es el esperado; lleva la huella actual (`None` si no existe)
    Cambiado(Option<String>),
    Error(String),
}

/// Sustituye el archivo solo si sigue siendo `esperada` (`None`: no debe existir). Comparar y reemplazar van bajo el
/// mismo cerrojo, así que dos escritores de Binam Data nunca se pisan.
pub fn publicar_si_igual(ruta: &Path, esperada: Option<&str>, bytes: &[u8]) -> Result<(), Publicacion> {
    let error = |e: std::io::Error| Publicacion::Error(e.to_string());
    let _cerrojo = bloquear_escritura(ruta).map_err(error)?;
    let actual = match std::fs::read(ruta) {
        Ok(b) => Some(huella(&b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(error(e)),
    };
    if actual.as_deref() != esperada {
        return Err(Publicacion::Cambiado(actual));
    }
    crate::pbix::publish_with(&ruta.to_string_lossy(), true, |f| std::io::Write::write_all(f, bytes).map_err(|e| (500, e.to_string())))
        .map_err(|e| Publicacion::Error(format!("{e:?}")))
}

fn forma(app: &App) -> BTreeMap<String, (usize, BTreeSet<String>)> {
    app.model
        .tables
        .iter()
        .filter(|t| !dq::is_table(&app.meta, &t.name))
        .map(|t| (t.name.clone(), (t.rows(), t.cols.iter().map(|c| c.0.clone()).collect())))
        .collect()
}

/// La copia se escribe entera en un temporal antes de tener su nombre definitivo.
fn copiar_anterior(dir: &Path, id: &str, anterior: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let marca = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let temporal = dir.join(format!("binam-{id}-{marca:024}.tmp"));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporal)?;
    let r = std::io::Write::write_all(&mut f, anterior).and_then(|()| f.sync_all());
    drop(f);
    let r = r.and_then(|()| std::fs::rename(&temporal, temporal.with_extension("binam")));
    if r.is_err() {
        let _ = std::fs::remove_file(&temporal);
    }
    r
}

/// Solo toca las copias con el nombre exacto de este informe: la carpeta la elige el usuario.
fn podar_copias(dir: &Path, id: &str) -> std::io::Result<()> {
    let prefijo = format!("binam-{id}-");
    let mut todas: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str()?.strip_prefix(&prefijo)?.strip_suffix(".binam"))
                .is_some_and(|s| s.len() == 24 && s.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    todas.sort();
    for vieja in todas.iter().rev().skip(COPIAS) {
        std::fs::remove_file(vieja)?;
    }
    Ok(())
}

/// Abre, actualiza en memoria, comprueba, copia el anterior y publica. `antes_de_publicar` es para las pruebas.
pub fn actualizar(ruta: &Path, o: &Opciones, antes_de_publicar: &dyn Fn()) -> Result<Filas, Fallo> {
    if !es_binam(ruta) {
        return Err(fallo(ARCHIVO, "Solo se programan proyectos .binam: guarda antes el informe con ese formato."));
    }
    let _bloqueo = bloquear(o.datos, ruta)?;
    let original = leer(ruta)?;
    let documento: Json = serde_json::from_slice(&original).map_err(|_| fallo(ARCHIVO, "El archivo no es un proyecto .binam válido."))?;
    if crate::proteccion::es_protegido(&documento) {
        return Err(fallo(ARCHIVO, crate::proteccion::PROTEGIDO));
    }
    (o.validar)(&documento)?;
    let mut app = App::new();
    app.local = true;
    app.open_project(&documento).map_err(|_| fallo(ARCHIVO, "El archivo no es un proyecto .binam válido."))?;
    let rotos_antes: BTreeSet<String> = app.recalc_all().iter().map(|e| calculo(&e.1)).collect();
    let antes = forma(&app);
    let inicio = Instant::now();
    let tarde = std::cell::Cell::new(false);
    let resultados = app.refresh_report(&|consulta| {
        if inicio.elapsed() >= TOTAL {
            tarde.set(true);
        } else {
            (o.alcance)(consulta)
        }
    });
    if tarde.get() {
        return Err(fallo(FUENTE, "La actualización superó el límite total de 1 hora. No se guardó nada."));
    }
    let despues = forma(&app);
    let mut problemas = Vec::new();
    let mut reintentable = true;
    for r in &resultados {
        let Some(error) = &r.error else { continue };
        // los cálculos se comparan aparte, uno a uno
        if !es_calculo(error) {
            reintentable &= error.contains("Could not connect") || error.contains("[08");
            problemas.push(format!("{}: {}", r.name, explicar(error)));
        }
    }
    let fallo_de_fuente = !problemas.is_empty();
    for (tabla, error) in app.recalc_all() {
        if !rotos_antes.contains(&calculo(&error)) {
            reintentable = false;
            problemas.push(format!("{tabla}: un cálculo que funcionaba ha dejado de funcionar."));
        }
    }
    for (tabla, (filas, columnas)) in &antes {
        let Some((ahora, nuevas)) = despues.get(tabla) else {
            problemas.push(format!("{tabla}: la tabla ha desaparecido."));
            continue;
        };
        // sin nombres de columna: pueden salir de los datos (p. ej. al dinamizar) y esto va al registro
        let faltan = columnas.difference(nuevas).count();
        if faltan > 0 {
            problemas.push(format!("{tabla}: han desaparecido {faltan} columnas. Ábrela en Binam Data para ver cuáles."));
        }
        if *filas > 0 && *ahora == 0 && !o.permitir_vacias.iter().any(|p| p.eq_ignore_ascii_case(tabla)) {
            problemas.push(format!("{tabla}: antes tenía filas y ha llegado vacía."));
        }
    }
    if !problemas.is_empty() {
        return Err(Fallo { codigo: FUENTE, mensaje: format!("No se guardó nada. {}", problemas.join(" ")), reintentable: fallo_de_fuente && reintentable });
    }
    let filas: Filas = despues.iter().map(|(t, f)| (t.clone(), f.0)).collect();
    if o.solo_probar {
        return Ok(filas);
    }
    // solo cambian los datos: el resto del documento (incluido lo que este motor no conoce) queda como estaba
    let nuevo = app.project_json();
    let mut salida = documento;
    for clave in ["tables", "meta", "load"] {
        if clave == "tables" || salida.get(clave).is_some() {
            salida[clave] = nuevo[clave].clone();
        }
    }
    let copias = o.copias.map_or_else(|| o.datos.join("copias"), Path::to_path_buf).join(o.id);
    copiar_anterior(&copias, o.id, &original).map_err(|_| fallo(GUARDAR, "No se pudo guardar la copia del archivo anterior. No se ha cambiado nada."))?;
    let bytes = serde_json::to_vec(&salida).map_err(|_| fallo(GUARDAR, "No se pudo preparar el archivo nuevo."))?;
    antes_de_publicar();
    publicar_si_igual(ruta, Some(&huella(&original)), &bytes).map_err(|e| match e {
        Publicacion::Cambiado(_) => fallo(ARCHIVO, "El archivo cambió mientras se actualizaba. No se ha sobrescrito."),
        Publicacion::Error(_) => fallo(GUARDAR, "No se pudo guardar el archivo. Puede que esté abierto en otro programa o sea de solo lectura."),
    })?;
    // ya publicado: una poda que falle solo deja copias de más
    let _ = podar_copias(&copias, o.id);
    Ok(filas)
}

fn es_calculo(error: &str) -> bool {
    error.starts_with("columna calculada ") || error.starts_with("tabla calculada ")
}

/// Identidad de un cálculo dentro de su mensaje de error («columna calculada T[c]»).
fn calculo(error: &str) -> String {
    error.split_once("]: ").map(|(a, _)| a).or_else(|| error.split_once(": ").map(|(a, _)| a)).unwrap_or(error).to_lowercase()
}

/// Frase sin jerga y sin nada del error original.
fn explicar(error: &str) -> &'static str {
    let e = error.to_lowercase();
    if e.contains("login failed") || e.contains("[28") || e.contains("credential") || e.contains("401") {
        "no se pudo entrar en la fuente. Revisa la contraseña."
    } else if e.contains("could not connect") || e.contains("[08") || e.contains("tls") {
        "no se pudo conectar con el servidor."
    } else if e.contains("timeout") || e.contains("límite de tiempo") {
        "la consulta tardó demasiado."
    } else if e.contains("limit") || e.contains("límite") {
        "el resultado supera el tamaño máximo; filtra o resume los datos en el origen."
    } else if e.contains("permission") || e.contains("network") || e.contains("red") && e.contains("desactiv") {
        "no hay permiso para conectar con la fuente. Vuelve a programar la actualización."
    } else {
        "la consulta devolvió un error. Ábrela en Binam Data para ver el detalle."
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn carpeta(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("binam_act_{nombre}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn proyecto(m: &str) -> Vec<u8> {
        json!({
            "openbi": 1, "propio_de_la_ventana": 7,
            "tables": {"V": {"columns": [{"name": "a", "values": [1]}, {"name": "b", "values": [2]}]}},
            "relationships": [], "measures": {},
            "queries": [{"name": "V", "m": m}]
        }).to_string().into_bytes()
    }

    fn opciones<'a>(datos: &'a Path) -> Opciones<'a> {
        Opciones { datos, id: "prueba", copias: None, permitir_vacias: &[], solo_probar: false, alcance: &|f| f(), validar: &|_| Ok(()) }
    }

    #[test]
    fn los_codigos_odbc_se_explican() {
        assert!(explicar("[08001] sin ruta").contains("conectar"));
        assert!(explicar("[28000] ORA-01017").contains("contraseña"));
    }

    #[test]
    fn todo_o_nada_deja_el_original_identico() {
        let d = carpeta("nada");
        let ruta = d.join("informe.binam");
        let casos = [
            ("error \"x\"", FUENTE),
            ("#table({\"a\", \"b\"}, {})", FUENTE),
            ("#table({\"a\"}, {{5}})", FUENTE),
        ];
        for (m, codigo) in casos {
            std::fs::write(&ruta, proyecto(m)).unwrap();
            let f = actualizar(&ruta, &opciones(&d), &|| {}).unwrap_err();
            assert_eq!(f.codigo, codigo, "{m}: {}", f.mensaje);
            assert_eq!(std::fs::read(&ruta).unwrap(), proyecto(m), "{m}");
        }
        let bueno = proyecto("#table({\"a\", \"b\"}, {{5, 6}, {7, 8}})");
        // la carpeta de copias no se puede escribir
        std::fs::write(&ruta, &bueno).unwrap();
        let fichero = d.join("no_es_carpeta");
        std::fs::write(&fichero, "x").unwrap();
        let o = Opciones { copias: Some(&fichero), ..opciones(&d) };
        assert_eq!(actualizar(&ruta, &o, &|| {}).unwrap_err().codigo, GUARDAR);
        assert_eq!(std::fs::read(&ruta).unwrap(), bueno);
        // otro programa cambia el archivo mientras se actualiza
        let ajeno = proyecto("#table({\"a\", \"b\"}, {{9, 9}})");
        let r = actualizar(&ruta, &opciones(&d), &|| std::fs::write(&ruta, &ajeno).unwrap());
        assert_eq!(r.unwrap_err().codigo, ARCHIVO);
        assert_eq!(std::fs::read(&ruta).unwrap(), ajeno);
        // probar no escribe
        std::fs::write(&ruta, &bueno).unwrap();
        let o = Opciones { solo_probar: true, ..opciones(&d) };
        assert_eq!(actualizar(&ruta, &o, &|| {}).unwrap(), [("V".to_string(), 2)]);
        assert_eq!(std::fs::read(&ruta).unwrap(), bueno);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn un_calculo_nuevo_roto_no_lo_tapa_otro_anterior_y_el_registro_no_lleva_columnas() {
        let d = carpeta("calculo");
        let ruta = d.join("informe.binam");
        let mut p: Json = serde_json::from_slice(&proyecto("#table({\"a\", \"b\"}, {{\"texto\", 1}})")).unwrap();
        p["calcs"] = json!([{"kind": "column", "table": "V", "name": "rota", "expr": "NOEXISTE()"}, {"kind": "column", "table": "V", "name": "doble", "expr": "V[a] * 2"}]);
        std::fs::write(&ruta, p.to_string()).unwrap();
        let f = actualizar(&ruta, &opciones(&d), &|| {}).unwrap_err();
        assert!(f.mensaje.contains("dejado de funcionar"), "{}", f.mensaje);
        std::fs::write(&ruta, proyecto("#table({\"a\", \"DNI-123\"}, {{1, 2}})")).unwrap();
        let mut p: Json = serde_json::from_slice(&std::fs::read(&ruta).unwrap()).unwrap();
        p["tables"]["V"]["columns"][1]["name"] = json!("cliente-4477");
        std::fs::write(&ruta, p.to_string()).unwrap();
        let f = actualizar(&ruta, &opciones(&d), &|| {}).unwrap_err();
        assert!(!f.mensaje.contains("cliente-4477") && f.mensaje.contains("columnas"), "{}", f.mensaje);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn publicar_exige_la_version_esperada() {
        let d = carpeta("publicar");
        let ruta = d.join("i.binam");
        publicar_si_igual(&ruta, None, b"uno").unwrap();
        assert!(matches!(publicar_si_igual(&ruta, None, b"dos"), Err(Publicacion::Cambiado(Some(_)))));
        publicar_si_igual(&ruta, Some(&huella(b"uno")), b"dos").unwrap();
        std::fs::remove_file(&ruta).unwrap();
        assert!(matches!(publicar_si_igual(&ruta, Some(&huella(b"dos")), b"tres"), Err(Publicacion::Cambiado(None))));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn publica_conserva_lo_demas_y_guarda_tres_copias() {
        let d = carpeta("copias");
        let ruta = d.join("informe.binam");
        std::fs::write(&ruta, proyecto("#table({\"a\", \"b\"}, {{5, 6}, {7, 8}})")).unwrap();
        for _ in 0..4 {
            assert_eq!(actualizar(&ruta, &opciones(&d), &|| {}).unwrap(), [("V".to_string(), 2)]);
        }
        let j: Json = serde_json::from_slice(&std::fs::read(&ruta).unwrap()).unwrap();
        assert_eq!(j["propio_de_la_ventana"], 7);
        assert!(j.to_string().contains("7"));
        assert_eq!(std::fs::read_dir(d.join("copias").join("prueba")).unwrap().count(), 3);
        // una copia ajena en la carpeta no se toca
        let ajeno = d.join("copias").join("prueba").join("000000000000000000000001.binam");
        std::fs::write(&ajeno, "de otro").unwrap();
        actualizar(&ruta, &opciones(&d), &|| {}).unwrap();
        assert!(ajeno.exists());
        #[cfg(windows)]
        {
            let _ocupado = bloquear(&d, &ruta).unwrap();
            assert_eq!(actualizar(&ruta, &opciones(&d), &|| {}).unwrap_err().codigo, ARCHIVO);
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
