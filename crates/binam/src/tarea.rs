//! Actualización desatendida: autorización duradera por proyecto, registro y comando. Un proyecto nunca puede crear ni
//! ampliar su autorización: se guarda desde la ventana, fuera del proyecto, y deja de valer si cambian sus consultas o su ruta.
//! No contiene secretos.

use crate::actualizar::{self, fallo, Fallo, Filas, Opciones, AUTORIZACION, OK};
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_REGISTRO: u64 = 1 << 20;

/// Carpeta de datos: `%LOCALAPPDATA%\Binam Data` (o `BINAM_DATA_DIR`).
pub fn carpeta_datos() -> Option<PathBuf> {
    std::env::var_os("BINAM_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Binam Data")))
        .and_then(|d| std::path::absolute(d).ok())
}

pub(crate) fn ahora() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Identificador estable de un proyecto por su ruta (también nombra su tarea de Windows).
pub fn id_de(ruta: &Path) -> String {
    let r = std::path::absolute(ruta).unwrap_or_else(|_| ruta.to_path_buf());
    actualizar::huella(r.to_string_lossy().to_lowercase().as_bytes())[..16].to_string()
}

pub(crate) fn id_valido(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Consultas que se ejecutan al actualizar (las DirectQuery no guardan datos).
fn consultas(documento: &Json) -> Vec<(String, String)> {
    documento["queries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| Some((q["name"].as_str()?.to_string(), q["m"].as_str()?.to_string())))
        .filter(|(n, _)| !crate::dq::is_table(&documento["meta"], n))
        .collect()
}

fn huella_consultas(documento: &Json) -> String {
    let partes: Vec<Json> = documento["queries"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| json!([q["name"], q["m"], q["noload"], q["storage"]]))
        .collect();
    actualizar::huella(json!([partes, documento["meta"]["storage"]]).to_string().as_bytes())
}

/// Una fuente del proyecto. `tipo`: `sql`, `web`, `odbc` o `archivo`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fuente {
    pub tipo: &'static str,
    pub valor: String,
}

/// Funciones que no se pueden programar: no traen datos (para esas bases se usa ODBC).
const NO_COMPATIBLES: [(&str, &str); 6] = [
    ("OleDb.", "OLE DB"),
    ("Oracle.Database", "Oracle"),
    ("SapHana.Database", "SAP HANA"),
    ("PostgreSQL.Database", "PostgreSQL"),
    ("MySQL.Database", "MySQL"),
    ("SharePoint.", "SharePoint"),
];

fn origen_web(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| u.origin().ascii_serialization())
}

/// Fuentes de las consultas, por análisis estático. `Err` = no se puede programar (mensaje para el usuario).
pub fn fuentes(documento: &Json) -> Result<Vec<Fuente>, String> {
    let consultas = consultas(documento);
    for (nombre, m) in &consultas {
        if let Some((_, texto)) = NO_COMPATIBLES.iter().find(|(f, _)| m.contains(f)) {
            return Err(format!("«{nombre}» usa {texto} directo, que Binam Data no sabe leer: conéctalo por ODBC."));
        }
    }
    // una raíz imposible hace que se listen todos los archivos
    let mut out = Vec::new();
    for e in crate::trust::external_paths(&consultas, Path::new(r"Z:\__binam_ninguna__")) {
        let (nombre, f, ruta) = (e["query"].as_str().unwrap_or(""), e["function"].as_str().unwrap_or(""), e["path"].as_str().unwrap_or(""));
        if f.starts_with("Python.") || f.starts_with("R.") {
            return Err(format!("«{nombre}» ejecuta código de Python o R: no se programa."));
        }
        // ODBC se analiza aparte, con su cadena de conexión
        if f.starts_with("Odbc.") {
            continue;
        }
        if e["relative"] == true {
            return Err(format!("«{nombre}» usa una ruta relativa («{ruta}»): pon la ruta completa para poder programarlo."));
        }
        if e["dynamic"] == true {
            return Err(format!("«{nombre}» calcula su origen al ejecutarse: no se puede programar."));
        }
        if let Some(origen) = origen_web(ruta) {
            out.push(Fuente { tipo: "web", valor: origen });
        } else if ruta.starts_with("tds://") {
            out.push(Fuente { tipo: "sql", valor: ruta.to_string() });
        } else {
            out.push(Fuente { tipo: "archivo", valor: ruta.to_string() });
        }
    }
    for (nombre, cadena) in crate::trust::odbc_strings(&consultas) {
        let Some(cadena) = cadena else {
            return Err(format!("«{nombre}» calcula su conexión ODBC al ejecutarse: no se puede programar."));
        };
        if !pq_m::odbc_strip_secrets(&cadena).1.is_empty() {
            return Err(format!("«{nombre}» lleva usuario o contraseña en la cadena ODBC: quítalos y usa «Poner contraseña»."));
        }
        let valor = pq_m::odbc_path(&cadena).map_err(|_| format!("«{nombre}» tiene una cadena de conexión ODBC no válida."))?;
        // con servidor (Oracle), DBQ no es un archivo
        let local = pq_m::odbc_origins(&valor).is_ok_and(|o| o.is_empty());
        if local && pq_m::odbc_split(&valor).iter().any(|(k, v)| k == "dbq" && !Path::new(v.trim_matches(['{', '}'])).is_absolute()) {
            return Err(format!("«{nombre}» usa una ruta relativa en la cadena ODBC: pon la ruta completa para poder programarlo."));
        }
        out.push(Fuente { tipo: "odbc", valor });
    }
    // OData remoto no sale en el análisis de rutas
    for (_, m) in &consultas {
        out.extend(m.split('"').skip(1).step_by(2).filter_map(origen_web).map(|valor| Fuente { tipo: "web", valor }));
    }
    out.sort();
    out.dedup();
    Ok(out)
}

fn fichero_autorizacion(datos: &Path, id: &str) -> PathBuf {
    datos.join("actualizaciones").join(format!("{id}.json"))
}

pub fn autorizacion(datos: &Path, id: &str) -> Option<Json> {
    if !id_valido(id) {
        return None;
    }
    serde_json::from_slice(&std::fs::read(fichero_autorizacion(datos, id)).ok()?).ok()
}

pub(crate) fn escribir_autorizacion(datos: &Path, id: &str, a: &Json) -> std::io::Result<()> {
    let f = fichero_autorizacion(datos, id);
    std::fs::create_dir_all(f.parent().expect("carpeta"))?;
    // entera o nada: una interrupción no deja la autorización a medias
    let temporal = f.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temporal, serde_json::to_vec_pretty(a)?)?;
    std::fs::rename(&temporal, f)
}

pub fn quitar_autorizacion(datos: &Path, id: &str) -> std::io::Result<()> {
    match std::fs::remove_file(fichero_autorizacion(datos, id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub(crate) fn autorizaciones(datos: &Path) -> Vec<String> {
    std::fs::read_dir(datos.join("actualizaciones"))
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
        .filter(|id| autorizacion(datos, id).is_some_and(|a| a["id"].as_str() == Some(id.as_str())))
        .collect()
}

/// Crea la autorización. `pedido`: `{aprobados: [valores mostrados], internos: [..], permitirVacias: [..], copias, horario,
/// credencialesWeb: [[origen, prefijo]]}`. Lo aprobado debe coincidir exactamente con lo que el proyecto usa ahora.
pub fn autorizar(datos: &Path, ruta: &Path, pedido: &Json) -> Result<String, String> {
    let ruta = std::path::absolute(ruta).map_err(|_| "Ruta no válida.".to_string())?;
    if !actualizar::es_binam(&ruta) {
        return Err("Guarda antes el informe como .binam: es el único formato que se programa.".into());
    }
    let bytes = actualizar::leer(&ruta).map_err(|f| f.mensaje)?;
    let documento: Json = serde_json::from_slice(&bytes).map_err(|_| "El archivo no es un proyecto .binam válido.")?;
    if crate::proteccion::es_protegido(&documento) {
        return Err(crate::proteccion::PROTEGIDO.into());
    }
    let mut necesarias: Vec<String> = fuentes(&documento)?.into_iter().map(|f| f.valor).collect();
    let mut aprobadas: Vec<String> = pedido["aprobados"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
    necesarias.sort();
    aprobadas.sort();
    if necesarias != aprobadas {
        return Err("Las fuentes del informe cambiaron. Vuelve a revisarlas.".into());
    }
    if pedido["copias"].as_str().is_some_and(|c| !c.is_empty() && !Path::new(c).is_absolute()) {
        return Err("La carpeta de copias debe ser una ruta completa.".into());
    }
    let id = id_de(&ruta);
    let mut a = pedido.clone();
    a["id"] = json!(id);
    a["ruta"] = json!(ruta.to_string_lossy());
    a["consultas"] = json!(huella_consultas(&documento));
    a["fuentes"] = json!(fuentes(&documento)?.iter().map(|f| json!([f.tipo, f.valor])).collect::<Vec<_>>());
    a["creada"] = json!(ahora());
    a["pausada"] = json!(false);
    // fuentes que entran con contraseña: si luego falta, la tarea falla en vez de entrar con otra identidad
    let con_clave: Vec<String> = fuentes(&documento)?.into_iter().filter(|f| f.tipo == "odbc" && tiene_clave(&f.valor)).map(|f| f.valor).collect();
    a["odbcConClave"] = json!(con_clave);
    escribir_autorizacion(datos, &id, &a).map_err(|_| "No se pudo guardar la autorización.".to_string())?;
    Ok(id)
}

fn tiene_clave(valor: &str) -> bool {
    #[cfg(windows)]
    return crate::network_credentials::read_odbc(valor).is_some_and(|c| !c.0.is_empty() || !c.1.is_empty());
    #[cfg(not(windows))]
    {
        let _ = valor;
        false
    }
}

fn textos(v: &Json) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

fn registrar(datos: &Path, id: &str, linea: &Json) {
    let dir = datos.join("registros");
    let f = dir.join(format!("{id}.jsonl"));
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if std::fs::metadata(&f).is_ok_and(|m| m.len() > MAX_REGISTRO) {
        let _ = std::fs::rename(&f, dir.join(format!("{id}.anterior.jsonl")));
    }
    if let Ok(mut h) = std::fs::OpenOptions::new().append(true).create(true).open(f) {
        let _ = std::io::Write::write_all(&mut h, format!("{linea}\n").as_bytes());
    }
}

pub fn ultimo_registro(datos: &Path, id: &str) -> Option<Json> {
    let texto = std::fs::read_to_string(datos.join("registros").join(format!("{id}.jsonl"))).ok()?;
    texto.lines().rev().find_map(|l| serde_json::from_str(l).ok())
}

pub struct Entorno<'a> {
    pub datos: &'a Path,
    /// interruptor general de red
    pub red: bool,
    /// esperas entre reintentos (solo ante fallos de conexión, nunca de credenciales)
    pub reintentos: &'a [std::time::Duration],
}

fn preparar(e: &Entorno, id: &str) -> Result<(PathBuf, Json), Fallo> {
    // solo lee la autorización: el documento se comprueba con `validar`, sobre los mismos bytes que se ejecutan
    let a = autorizacion(e.datos, id).ok_or_else(|| fallo(AUTORIZACION, "Este informe no tiene la actualización autorizada. Prográmala desde Binam Data."))?;
    let ruta = PathBuf::from(a["ruta"].as_str().unwrap_or(""));
    if id_de(&ruta) != id {
        return Err(fallo(AUTORIZACION, "La autorización no corresponde a esta ruta."));
    }
    Ok((ruta, a))
}

fn politica(e: &Entorno, a: &Json) -> Result<pq_m::NetworkPolicy, Fallo> {
    let mut p = pq_m::NetworkPolicy::default();
    let internos = textos(&a["internos"]);
    for f in a["fuentes"].as_array().into_iter().flatten() {
        let (tipo, valor) = (f[0].as_str().unwrap_or(""), f[1].as_str().unwrap_or(""));
        if tipo == "archivo" {
            continue;
        }
        let odbc = if tipo == "odbc" {
            if let Some(falta) = crate::odbc_api::missing(valor) {
                return Err(fallo(AUTORIZACION, falta));
            }
            if textos(&a["odbcConClave"]).iter().any(|c| c == valor) && !tiene_clave(valor) {
                return Err(fallo(AUTORIZACION, "Falta la contraseña guardada de una conexión ODBC. Vuelve a ponerla en «Programar actualización»."));
            }
            let origenes = pq_m::odbc_origins(valor).map_err(|_| fallo(AUTORIZACION, "La cadena ODBC autorizada ya no es válida."))?;
            // un archivo local (Access, texto) no usa la red
            if origenes.is_empty() {
                continue;
            }
            origenes
        } else {
            Vec::new()
        };
        if !e.red {
            return Err(fallo(AUTORIZACION, "La red está apagada (al actualizar Binam Data se apaga). Actívala en Opciones > Seguridad."));
        }
        p.allow = true;
        let interno = internos.iter().any(|i| i == valor);
        let aprobado = match tipo {
            "odbc" => odbc.iter().all(|o| p.approve_odbc_origin(o, interno).is_ok()),
            "sql" => p.approve_sql_origin(valor, internos.iter().any(|i| i == valor)).is_ok(),
            _ if !valor.starts_with("https://") => true,
            _ if interno => p.approve_internal_origin(valor).is_ok(),
            _ => p.approve_origin(valor).is_ok(),
        };
        if !aprobado {
            return Err(fallo(AUTORIZACION, "Un origen autorizado ya no es válido. Vuelve a programar la actualización."));
        }
    }
    for g in a["credencialesWeb"].as_array().into_iter().flatten() {
        if let (Some(o), Some(prefijo)) = (g[0].as_str(), g[1].as_str()) {
            p.grant_web_credential(o, prefijo);
        }
    }
    Ok(p)
}

/// `odbc`: cadenas autorizadas; sin credencial guardada entran con la sesión de Windows.
fn con_fuentes(politica: &pq_m::NetworkPolicy, odbc: &[String], consulta: &mut dyn FnMut()) {
    let _odbc = odbc.to_vec();
    // solo la contraseña guardada, no la tecleada en la sesión: es la que tendrá la tarea programada
    pq_m::odbc_forget(None);
    pq_m::with_network_policy(politica, || {
        #[cfg(windows)]
        return pq_m::with_web_credentials(crate::network_credentials::read_sql, || {
            pq_m::with_sql_credentials(crate::network_credentials::read_sql, || {
                pq_m::with_web_api_keys(crate::network_credentials::read_api_key, || {
                    pq_m::with_odbc_credentials(
                        move |ruta| _odbc.iter().any(|a| a == ruta).then(|| crate::network_credentials::read_odbc(ruta).unwrap_or_default()),
                        consulta,
                    )
                })
            })
        });
        #[cfg(not(windows))]
        consulta()
    })
}

fn una_vez(e: &Entorno, id: &str, solo_probar: bool) -> Result<Filas, Fallo> {
    let (ruta, a) = preparar(e, id)?;
    let politica = politica(e, &a)?;
    pq_m::allow_files(true);
    // sin vigilancia se admite esperar más por cada consulta (10 min); el total está limitado a 1 h
    let limite = pq_m::timeout_secs();
    pq_m::set_timeout_secs(600);
    struct Restaurar(u64);
    impl Drop for Restaurar {
        fn drop(&mut self) {
            pq_m::set_timeout_secs(self.0);
        }
    }
    let _restaurar = Restaurar(limite);
    let vacias = textos(&a["permitirVacias"]);
    let odbc: Vec<String> = a["fuentes"].as_array().into_iter().flatten().filter(|f| f[0] == "odbc").filter_map(|f| f[1].as_str().map(String::from)).collect();
    let copias = a["copias"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from);
    let o = Opciones {
        datos: e.datos,
        id,
        copias: copias.as_deref(),
        permitir_vacias: &vacias,
        solo_probar,
        alcance: &|c| con_fuentes(&politica, &odbc, c),
        validar: &|documento| {
            if a["consultas"].as_str() != Some(&huella_consultas(documento)) {
                return Err(fallo(AUTORIZACION, "Cambiaron las consultas del informe. Vuelve a autorizar la actualización en Binam Data."));
            }
            Ok(())
        },
    };
    actualizar::actualizar(&ruta, &o, &|| {})
}

/// Ejecuta una actualización autorizada en un hilo con pila amplia y deja constancia en el registro.
pub fn ejecutar(e: &Entorno, id: &str, solo_probar: bool) -> (i32, String) {
    if !id_valido(id) {
        return (AUTORIZACION, "Identificador no válido.".into());
    }
    let inicio = ahora();
    let resultado = std::thread::scope(|s| {
        std::thread::Builder::new()
            .name("binam-actualizar".into())
            .stack_size(256 << 20)
            .spawn_scoped(s, || {
                let mut r = una_vez(e, id, solo_probar);
                for espera in e.reintentos {
                    if solo_probar || !r.as_ref().is_err_and(|f| f.reintentable) {
                        break;
                    }
                    std::thread::sleep(*espera);
                    r = una_vez(e, id, false);
                }
                r
            })
            .ok()
            .and_then(|h| h.join().ok())
    })
    .unwrap_or_else(|| Err(fallo(actualizar::FUENTE, "Error interno al actualizar. No se guardó nada.")));
    let (codigo, mensaje, filas) = match resultado {
        Ok(filas) => {
            let n: usize = filas.iter().map(|f| f.1).sum();
            (OK, format!("Correcto: {} tablas, {n} filas.", filas.len()), filas)
        }
        Err(f) => (f.codigo, f.mensaje, Vec::new()),
    };
    if !solo_probar && autorizacion(e.datos, id).is_some() {
        let filas: serde_json::Map<String, Json> = filas.into_iter().map(|(t, n)| (t, json!(n))).collect();
        registrar(e.datos, id, &json!({ "inicio": inicio, "fin": ahora(), "codigo": codigo, "mensaje": mensaje, "filas": filas }));
    }
    (codigo, mensaje)
}

/// Quita todas las tareas y autorizaciones de Binam Data (desinstalación).
pub fn quitar_todo(datos: &Path) -> bool {
    autorizaciones(datos)
        .into_iter()
        .fold(true, |bien, id| crate::tareas::quitar(&crate::tareas::carpeta(), &id).is_ok() && quitar_autorizacion(datos, &id).is_ok() && bien)
}

/// `--actualizar <informe.binam>` y `--actualizar-tarea <id>` (con `--datos <carpeta>` opcional). `None` = no era este comando.
pub fn cli(args: &[String]) -> Option<i32> {
    let valor = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1));
    if args.iter().any(|a| a == "--quitar-tareas") {
        return Some(if carpeta_datos().is_some_and(|d| quitar_todo(&d)) { OK } else { actualizar::GUARDAR });
    }
    let id = match (valor("--actualizar-tarea"), valor("--actualizar")) {
        (Some(id), _) => id.clone(),
        (None, Some(ruta)) => id_de(Path::new(ruta)),
        _ => return None,
    };
    let Some(datos) = valor("--datos").map(PathBuf::from).or_else(carpeta_datos) else {
        eprintln!("No se encuentra la carpeta de datos de Binam Data.");
        return Some(AUTORIZACION);
    };
    let reintentos = [std::time::Duration::from_secs(60), std::time::Duration::from_secs(300)];
    let e = Entorno { datos: &datos, red: crate::network::NetworkSettings::load().allowed(), reintentos: &reintentos };
    let (codigo, mensaje) = ejecutar(&e, &id, false);
    println!("{mensaje}");
    if codigo != OK && valor("--actualizar-tarea").is_some() {
        let nombre = autorizacion(&datos, &id)
            .and_then(|a| Path::new(a["ruta"].as_str()?).file_stem().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        crate::tareas::avisar(&format!("Binam Data no pudo actualizar {nombre}"), &mensaje);
    }
    Some(codigo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carpeta(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("binam_tarea_{nombre}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn proyecto(m: &str) -> String {
        json!({ "openbi": 1, "tables": {"V": {"columns": [{"name": "a", "values": [1]}]}}, "relationships": [], "measures": {},
            "queries": [{"name": "V", "m": m}] }).to_string()
    }

    #[test]
    fn sin_autorizacion_o_con_m_cambiada_no_hay_conexion_ni_secretos_en_el_registro() {
        let d = carpeta("auth");
        let ruta = d.join("i.binam");
        let servidor = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        servidor.set_nonblocking(true).unwrap();
        let puerto = servidor.local_addr().unwrap().port();
        let secreto = "Clave-Secreta-123";
        let m = format!("Sql.Database(\"127.0.0.1,{puerto}\", \"b\", [Query=\"select '{secreto}'\"])");
        std::fs::write(&ruta, proyecto(&m)).unwrap();
        let e = Entorno { datos: &d, red: true, reintentos: &[] };
        let id = id_de(&ruta);
        assert_eq!(ejecutar(&e, &id, false).0, AUTORIZACION);
        assert_eq!(ejecutar(&e, "..\\..\\x", false).0, AUTORIZACION);
        let origen = format!("tds://127.0.0.1:{puerto}");
        assert!(autorizar(&d, &ruta, &json!({"aprobados": []})).is_err(), "aprobar de menos no vale");
        assert_eq!(autorizar(&d, &ruta, &json!({"aprobados": [origen], "internos": [origen]})).unwrap(), id);
        assert_eq!(ejecutar(&Entorno { datos: &d, red: false, reintentos: &[] }, &id, false).0, AUTORIZACION);
        std::fs::write(&ruta, proyecto(&format!("{m} "))).unwrap();
        assert_eq!(ejecutar(&e, &id, false).0, AUTORIZACION);
        assert!(servidor.accept().is_err(), "no se abrió ningún socket");
        // una copia suelta con otro nombre no cuenta como autorización al desinstalar
        std::fs::write(d.join("actualizaciones").join("0123456789abcdef.bak"), "{}").unwrap();
        assert_eq!(autorizaciones(&d), [id.clone()]);
        // un fallo de fuente queda registrado sin la consulta
        std::fs::write(&ruta, proyecto(&format!("error \"{secreto}\""))).unwrap();
        autorizar(&d, &ruta, &json!({"aprobados": []})).unwrap();
        assert_eq!(ejecutar(&e, &id, false).0, actualizar::FUENTE);
        let registro = std::fs::read_to_string(d.join("registros").join(format!("{id}.jsonl"))).unwrap();
        assert!(!registro.contains(secreto), "{registro}");
        assert_eq!(ultimo_registro(&d, &id).unwrap()["codigo"], actualizar::FUENTE);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn fuentes_que_no_se_programan() {
        let m = "let O = Odbc.Query(\"Driver={Oracle in OraClient19};DBQ=db.empresa.local:1521/ventas\", \"select 1\") in O";
        let f = fuentes(&serde_json::json!({ "queries": [{ "name": "q", "m": m }] })).unwrap();
        assert!(f.iter().any(|f| f.tipo == "odbc"));
        let doc = |m: &str| serde_json::from_str::<Json>(&proyecto(m)).unwrap();
        let f = fuentes(&doc("Odbc.Query(\"Driver={SQL Server};Server=srv\", \"select 1\")")).unwrap();
        assert_eq!(f, [Fuente { tipo: "odbc", valor: "driver={SQL Server};server=srv".into() }]);
        for m in ["Odbc.Query(\"dsn=x;pwd=1\", \"select 1\")", "Odbc.DataSource(Texto)", "File.Contents(\"a\" & Texto)", "Python.Execute(\"1\")"] {
            assert!(fuentes(&doc(m)).is_err(), "{m}");
        }
        for m in ["Csv.Document(File.Contents(\"datos\\v.csv\"))", "File.Contents(\"C:v.csv\")", "Folder.Files(\"\\datos\")"] {
            assert!(fuentes(&doc(m)).unwrap_err().contains("relativa"), "{m}");
        }
        let f = fuentes(&doc("OData.Feed(\"https://api.example/odata/\")")).unwrap();
        assert_eq!(f, [Fuente { tipo: "web", valor: "https://api.example".into() }]);
        let f = fuentes(&doc("Csv.Document(File.Contents(\"C:\\datos\\v.csv\"))")).unwrap();
        assert_eq!(f[0].tipo, "archivo");
    }
}
