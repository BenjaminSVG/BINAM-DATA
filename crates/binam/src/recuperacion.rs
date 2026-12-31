use crate::{pbix::OriginalPackage, proteccion::es_protegido, App};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct Estado {
    esquema: u32,
    interfaz: Value,
    original: bool,
    lecturas: Option<Lecturas>,
    archivo: Option<Archivo>,
    /// Informe protegido: la interfaz (que lleva consultas) viaja cifrada y `interfaz` queda vacía.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cifrada: Option<Value>,
}

#[derive(Serialize, Deserialize)]
pub struct Archivo {
    pub ruta: PathBuf,
    pub huella: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Lecturas {
    pendientes: Option<(String, PathBuf)>,
}

#[derive(Serialize, Deserialize)]
struct Original {
    report: Value,
    layout_parts: Vec<(String, Vec<u8>)>,
    connections: Option<Vec<u8>>,
    zip: pbi_formats::pbix_write::OriginalZip,
    modelo_coincidia: bool,
}

pub fn id_valido(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn base() -> io::Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("Falta LOCALAPPDATA."))?,
    )
    .join("Binam Data")
    .join("recuperacion"))
}

fn carpeta(id: &str) -> io::Result<PathBuf> {
    if !id_valido(id) {
        return Err(io::Error::other("Identificador de recuperación inválido."));
    }
    let ruta = base()?.join(id);
    if !fs::symlink_metadata(&ruta)?.file_type().is_dir() {
        return Err(io::Error::other("Carpeta de recuperación inválida."));
    }
    Ok(ruta)
}

fn guardar_json(path: &Path, valor: &impl Serialize) -> io::Result<()> {
    let temporal = path.with_extension("tmp");
    let archivo = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporal)?;
    let mut archivo = io::BufWriter::new(archivo);
    serde_json::to_writer(&mut archivo, valor)?;
    archivo.flush()?;
    archivo.get_ref().sync_all()?;
    drop(archivo);
    fs::rename(temporal, path)
}

fn leer_json<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<T> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(io::Error::other("Archivo de recuperación inválido."));
    }
    Ok(serde_json::from_reader(io::BufReader::new(
        fs::File::open(path)?,
    ))?)
}

fn leer(ruta: &Path) -> io::Result<(Estado, Value, Option<Value>)> {
    let estado: Estado = leer_json(&ruta.join("estado.json"))?;
    if estado.esquema != 1 || !estado.interfaz.is_object() {
        return Err(io::Error::other("Formato de recuperación inválido."));
    }
    let proyecto: Value = leer_json(&ruta.join("proyecto.binam"))?;
    if !es_protegido(&proyecto) && (!proyecto["tables"].is_object() || !proyecto["report"].is_object()) {
        return Err(io::Error::other("Proyecto de recuperación inválido."));
    }
    let original = estado
        .original
        .then(|| leer_json(&ruta.join("original.json")))
        .transpose()?;
    Ok((estado, proyecto, original))
}

pub fn guardar(app: &mut App, interfaz: Value, archivo: Option<Archivo>) -> io::Result<String> {
    guardar_en(&base()?, app, interfaz, archivo)
}

fn guardar_en(base: &Path, app: &mut App, mut interfaz: Value, archivo: Option<Archivo>) -> io::Result<String> {
    if let Some(interfaz) = interfaz.as_object_mut() {
        interfaz.remove("file");
        interfaz.remove("seen");
    }
    fs::create_dir_all(base)?;
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce)
        .map_err(|_| io::Error::other("No se pudo crear la recuperación."))?;
    let id = format!("{:032x}", u128::from_be_bytes(nonce));
    let temporal = base.join(format!("{id}.tmp"));
    fs::create_dir(&temporal)?;
    let proteccion = app.proteccion.clone();
    // informe protegido: cada parte se sella antes de tocar el disco
    let sellar = |valor: Value| -> io::Result<Value> {
        match &proteccion {
            Some(p) => Ok(serde_json::from_str(&p.sellar(&valor).map_err(io::Error::other)?)?),
            None => Ok(valor),
        }
    };
    let resultado = (|| {
        // sin montar el documento entero en memoria: con muchas filas pesa gigabytes
        {
            let esqueleto = app.project_skeleton();
            let documento = app.model.case_document(&esqueleto);
            let destino = temporal.join("proyecto.binam");
            match &proteccion {
                Some(p) => guardar_json(&destino, &serde_json::from_str::<Value>(&p.sellar(&documento).map_err(io::Error::other)?)?)?,
                None => guardar_json(&destino, &documento)?,
            }
        }
        let huella = app.model_fingerprint();
        let original = app.original_pbix.as_ref();
        if let Some(original) = original {
            guardar_json(
                &temporal.join("original.json"),
                &sellar(serde_json::json!({
                    "report": original.report, "layout_parts": original.layout_parts,
                    "connections": original.connections, "zip": original.zip,
                    "modelo_coincidia": original.model_fp == huella,
                }))?,
            )?;
        }
        let cifrada = proteccion.is_some().then(|| sellar(std::mem::replace(&mut interfaz, serde_json::json!({})))).transpose()?;
        guardar_json(
            &temporal.join("estado.json"),
            &Estado {
                esquema: 1,
                interfaz,
                original: original.is_some(),
                archivo,
                cifrada,
                lecturas: Some(Lecturas { pendientes: app.pending_reads.clone() }),
            },
        )?;
        leer(&temporal)?;
        fs::rename(&temporal, base.join(&id))
    })();
    if resultado.is_err() {
        let _ = fs::remove_dir_all(temporal);
    }
    resultado.map(|()| id)
}

/// Con un informe protegido y sin contraseña devuelve `{status: "pending_password"}` y no cambia nada.
pub fn restaurar(app: &mut App, id: &str, password: Option<&str>) -> io::Result<Value> {
    restaurar_de(app, &carpeta(id)?, password)
}

fn restaurar_de(app: &mut App, ruta: &Path, password: Option<&str>) -> io::Result<Value> {
    let (mut estado, mut proyecto, mut original) = leer(ruta)?;
    let mut proteccion = None;
    if es_protegido(&proyecto) {
        let Some(password) = password else { return Ok(serde_json::json!({ "status": "pending_password" })) };
        let descifrar = |v: &Value| crate::proteccion::abrir(v, password).map_err(io::Error::other);
        let (claro, p) = descifrar(&proyecto)?;
        proyecto = claro;
        original = original.map(|v| descifrar(&v).map(|r| r.0)).transpose()?;
        estado.interfaz = descifrar(estado.cifrada.as_ref().unwrap_or(&Value::Null))?.0;
        proteccion = Some(std::sync::Arc::new(p));
    }
    let original: Option<Original> = original.map(serde_json::from_value).transpose()?;
    let mut restaurada = App::new();
    restaurada.local = app.local;
    restaurada.dq.set_ttl(crate::dq::load_ttl());
    restaurada.project_serial = app.project_serial;
    restaurada
        .open_project(&proyecto)
        .map_err(io::Error::other)?;
    restaurada.proteccion = proteccion;
    restaurada.pending_reads = match estado.lecturas {
        Some(lecturas) => lecturas.pendientes,
        None => {
            // Las copias antiguas no registraban el permiso ni una carpeta de origen fiable.
            let root = ruta.to_path_buf();
            crate::trust::pending_with_storage(&restaurada.queries, &restaurada.meta, "", &root, None)
                .map(|_| (String::new(), root))
        }
    };
    if let Some(original) = original {
        let huella = restaurada.model_fingerprint();
        restaurada.original_pbix = Some(OriginalPackage {
            report: original.report,
            layout_parts: original.layout_parts,
            connections: original.connections,
            zip: original.zip,
            model_fp: if original.modelo_coincidia {
                huella
            } else {
                !huella
            },
        });
    }
    *app = restaurada;
    let mut interfaz = estado.interfaz;
    interfaz["file"] = serde_json::json!(estado.archivo.as_ref().map(|a| &a.ruta));
    interfaz["seen"] = serde_json::json!(estado.archivo.and_then(|a| a.huella));
    Ok(interfaz)
}

pub fn limpiar_restos_actualizacion() {
    if let Ok(base) = base() {
        if let Some(datos) = base.parent() {
            limpiar_restos_en(datos);
        }
    }
}

fn directorio_real(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        meta.file_type().is_dir()
    })
}

fn limpiar_restos_en(datos: &Path) {
    if !directorio_real(datos) {
        return;
    }
    for (subcarpeta, sufijo) in [("actualizador", ""), ("recuperacion", ".tmp")] {
        let base = datos.join(subcarpeta);
        if !directorio_real(&base) {
            continue;
        }
        let Ok(entradas) = fs::read_dir(base) else { continue };
        for entrada in entradas.flatten() {
            let nombre = entrada.file_name();
            let id = nombre.to_str().and_then(|nombre| nombre.strip_suffix(sufijo));
            if id.is_some_and(id_valido) && directorio_real(&entrada.path()) {
                let _ = fs::remove_dir_all(entrada.path());
            }
        }
    }
}

pub fn existen() -> Vec<String> {
    let mut ids: Vec<_> = base()
        .and_then(fs::read_dir)
        .into_iter()
        .flatten()
        .filter_map(|entrada| {
            let entrada = entrada.ok()?;
            let id = entrada.file_name().into_string().ok()?;
            (id_valido(&id) && entrada.file_type().ok()?.is_dir()).then_some(id)
        })
        .collect();
    ids.sort();
    ids
}

pub fn descartar(id: &str) -> io::Result<()> {
    fs::remove_dir_all(carpeta(id)?)
}

pub fn archivo(id: &str) -> io::Result<Option<Archivo>> {
    let estado: Estado = leer_json(&carpeta(id)?.join("estado.json"))?;
    if estado.esquema != 1 {
        return Err(io::Error::other("Esquema de recuperación inválido."));
    }
    Ok(estado.archivo)
}

#[test]
fn copia_ediciones_y_partes_sin_escribir_el_documento() {
    use serde_json::json;
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce).unwrap();
    let base = std::env::temp_dir().join(format!(
        "binam-recuperacion-{:032x}",
        u128::from_be_bytes(nonce)
    ));
    fs::create_dir(&base).unwrap();
    let documento = base.join("informe.pbix");
    let original = b"archivo del usuario";
    fs::write(&documento, original).unwrap();
    let mut app = App::new();
    app.load_sample();
    let home = app.model.tables[0].name.clone();
    app.model.set_measure("Pendiente", &home, "123");
    app.report["pages"][0]["visuals"] = json!([{"x": 96}]);
    app.original_pbix = Some(OriginalPackage {
        report: app.report.clone(),
        layout_parts: vec![("Report/Layout".into(), vec![1, 2])],
        connections: Some(vec![3, 4]),
        zip: Default::default(),
        model_fp: app.model_fingerprint(),
    });
    let interfaz = json!({
        "file": documento, "dirty": true, "page": 0, "view": "pq",
        "pq": {"dirty": true, "list": [{"name": "Pendiente", "m": "42"}], "cur": "Pendiente", "groups": []},
        "seen": crate::actualizar::huella(original),
    });
    let id = guardar_en(&base, &mut app, interfaz.clone(), Some(Archivo {
        ruta: documento.clone(), huella: Some(crate::actualizar::huella(original)),
    })).unwrap();
    let ruta = base.join(id);
    let mut nueva = App::new();
    assert_eq!(restaurar_de(&mut nueva, &ruta, None).unwrap(), interfaz);
    assert_eq!(
        nueva.project_json()["report"]["pages"][0]["visuals"][0]["x"],
        96
    );
    assert!(nueva.project_json()["measures"]["Pendiente"].is_object());
    let huella = nueva.model_fingerprint();
    let partes = nueva.original_pbix.as_ref().unwrap();
    assert_eq!(partes.layout_parts[0].1, vec![1, 2]);
    assert_eq!(partes.connections.as_deref(), Some(&[3, 4][..]));
    assert_eq!(partes.model_fp, huella);
    assert_eq!(fs::read(&documento).unwrap(), original);
    let id_sin_archivo = guardar_en(&base, &mut App::new(), json!({"file": documento, "seen": "huella de la página"}), None).unwrap();
    assert_eq!(
        restaurar_de(&mut nueva, &base.join(id_sin_archivo), None).unwrap()["file"],
        Value::Null
    );
    fs::write(ruta.join("estado.json"), "dañado").unwrap();
    let antes = nueva.project_json();
    assert!(restaurar_de(&mut nueva, &ruta, None).is_err());
    assert_eq!(nueva.project_json(), antes);
    assert!(ruta.exists());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn informe_protegido_no_deja_texto_en_claro_y_pide_la_contrasena() {
    use serde_json::json;
    let base = std::env::temp_dir().join(format!("binam-recuperacion-cifrada-{}", crate::pbip::temp_stamp()));
    let mut app = App::new();
    app.local = true;
    app.load_sample();
    let clave = "contraseña de recuperación";
    let home = app.model.tables[0].name.clone();
    app.model.set_measure("SECRETOMEDIDA", &home, "123");
    app.original_pbix = Some(OriginalPackage {
        report: json!({ "nota": "SECRETOORIGINAL" }),
        layout_parts: vec![("SECRETOPARTE".into(), vec![1])],
        connections: None,
        zip: Default::default(),
        model_fp: app.model_fingerprint(),
    });
    let cuerpo = json!({ "contrasena": clave }).to_string();
    assert_eq!(app.handle("POST", "/api/proteccion", cuerpo.as_bytes()).status, 200);
    let interfaz = json!({ "pq": { "list": [{ "m": "SECRETOCONSULTA" }] } });
    let ruta = base.join(guardar_en(&base, &mut app, interfaz.clone(), None).unwrap());
    let mut archivos = 0;
    for entrada in fs::read_dir(&ruta).unwrap() {
        let texto = fs::read_to_string(entrada.unwrap().path()).unwrap();
        assert!(!texto.contains("SECRETO") && !texto.contains(clave), "{texto:.200}");
        archivos += 1;
    }
    assert_eq!(archivos, 3, "sin temporales sueltos");

    let mut nueva = App::new();
    assert_eq!(restaurar_de(&mut nueva, &ruta, None).unwrap()["status"], "pending_password");
    assert!(restaurar_de(&mut nueva, &ruta, Some("otra contraseña larga")).is_err());
    assert!(nueva.proteccion.is_none() && !nueva.project_json()["measures"]["SECRETOMEDIDA"].is_object());
    assert_eq!(restaurar_de(&mut nueva, &ruta, Some(clave)).unwrap()["pq"], interfaz["pq"]);
    assert!(nueva.proteccion.is_some() && nueva.project_json()["measures"]["SECRETOMEDIDA"].is_object());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn restringe_identificadores_de_recuperacion() {
    assert!(id_valido("0123456789abcdef0123456789abcdef"));
    assert!(!id_valido("../proyecto"));
    assert!(!id_valido("0123456789abcdef0123456789abcdeF"));
}


#[test]
fn restaurar_conserva_el_permiso_pendiente_de_refresh() {
    let base = std::env::temp_dir().join(format!("binam-lecturas-{}", crate::pbip::temp_stamp()));
    let mut app = App::new();
    app.queries.push(("Externa".into(), r#"File.Contents("D:/externo.csv")"#.into()));
    let pendientes = ("D:/informes/ventas.pbix".into(), PathBuf::from("D:/informes"));
    app.pending_reads = Some(pendientes.clone());
    assert_eq!(app.handle("POST", "/api/refresh", b"{}").status, 409);
    let id = guardar_en(&base, &mut app, serde_json::json!({}), None).unwrap();
    let ruta = base.join(id);
    let mut restaurada = App::new();
    restaurar_de(&mut restaurada, &ruta, None).unwrap();
    assert_eq!(restaurada.pending_reads, Some(pendientes));
    assert_eq!(restaurada.handle("POST", "/api/refresh", b"{}").status, 409);

    let estado = ruta.join("estado.json");
    let mut antiguo: Value = leer_json(&estado).unwrap();
    antiguo.as_object_mut().unwrap().remove("lecturas");
    fs::write(estado, antiguo.to_string()).unwrap();
    restaurar_de(&mut restaurada, &ruta, None).unwrap();
    assert_eq!(restaurada.handle("POST", "/api/refresh", b"{}").status, 409);

    app.pending_reads = None;
    let id = guardar_en(&base, &mut app, serde_json::json!({}), None).unwrap();
    restaurar_de(&mut restaurada, &base.join(id), None).unwrap();
    assert!(restaurada.pending_reads.is_none());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn guarda_json_con_bufer_y_publica_el_contenido_completo() {
    use serde::ser::SerializeSeq;

    struct CompruebaBufer(PathBuf);

    impl Serialize for CompruebaBufer {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut lista = serializer.serialize_seq(Some(2))?;
            lista.serialize_element("primero")?;
            assert_eq!(fs::metadata(&self.0).unwrap().len(), 0);
            lista.serialize_element("último")?;
            lista.end()
        }
    }

    let base = std::env::temp_dir().join(format!("binam-bufer-{}", crate::pbip::temp_stamp()));
    fs::create_dir(&base).unwrap();
    let destino = base.join("estado.json");
    let temporal = destino.with_extension("tmp");
    guardar_json(&destino, &CompruebaBufer(temporal.clone())).unwrap();
    assert!(!temporal.exists());
    assert_eq!(leer_json::<Value>(&destino).unwrap(), serde_json::json!(["primero", "último"]));
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn limpia_descargas_y_copias_incompletas_al_arrancar() {
    let datos = std::env::temp_dir().join(format!("binam-limpieza-{}", crate::pbip::temp_stamp()));
    let nonce = "0123456789abcdef0123456789abcdef";
    let descarga = datos.join("actualizador").join(nonce);
    let temporal = datos.join("recuperacion").join(format!("{nonce}.tmp"));
    let copia = datos.join("recuperacion").join(nonce);
    let ajeno = datos.join("actualizador").join("otra-carpeta");
    for carpeta in [&descarga, &temporal, &copia, &ajeno] {
        fs::create_dir_all(carpeta).unwrap();
        fs::write(carpeta.join("contenido"), "datos").unwrap();
    }
    let archivo = datos.join("actualizador").join("abcdef0123456789abcdef0123456789");
    fs::write(&archivo, "archivo ajeno").unwrap();
    limpiar_restos_en(&datos);
    limpiar_restos_en(&datos);
    assert!(!descarga.exists());
    assert!(!temporal.exists());
    assert!(copia.join("contenido").is_file());
    assert!(ajeno.join("contenido").is_file());
    assert!(archivo.is_file());
    fs::remove_dir_all(datos).unwrap();
}
