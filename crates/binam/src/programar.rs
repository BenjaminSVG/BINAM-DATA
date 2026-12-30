//! `/api/actualizar`: la ventana «Programar actualización» (solo servidor local).

use crate::tarea::{self, Entorno};
use crate::{actualizar, tareas, Resp};
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};

/// Comprueba todo sin escribir el informe: la autorización va a una carpeta temporal.
fn probar(datos: &Path, red: bool, ruta: &Path, pedido: &Json) -> (i32, String) {
    let temporal = datos.join(format!("prueba-{}", std::process::id()));
    let r = match tarea::autorizar(&temporal, ruta, pedido) {
        Ok(id) => tarea::ejecutar(&Entorno { datos: &temporal, red, reintentos: &[] }, &id, true),
        Err(e) => (actualizar::AUTORIZACION, e),
    };
    let _ = std::fs::remove_dir_all(temporal);
    r
}

/// Horas sin ningún intento a partir de las cuales se avisa (una tarea que nunca arrancó no puede avisar por sí misma).
fn margen(horario: &Json) -> u64 {
    match horario["tipo"].as_str() {
        Some("horas") => horario["cada"].as_u64().unwrap_or(1) + 1,
        Some("laborables") => 74,
        _ => 26,
    }
}

fn estado(datos: &Path, ruta: &Path) -> Result<Json, String> {
    let bytes = actualizar::leer(ruta).map_err(|f| f.mensaje)?;
    let documento: Json = serde_json::from_slice(&bytes).map_err(|_| "El archivo no es un proyecto .binam válido.")?;
    if crate::proteccion::es_protegido(&documento) {
        return Err(crate::proteccion::PROTEGIDO.into());
    }
    let id = tarea::id_de(ruta);
    let a = tarea::autorizacion(datos, &id);
    let (fuentes, motivo) = match tarea::fuentes(&documento) {
        Ok(f) => (f, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let fuentes: Vec<Json> = fuentes
        .iter()
        .map(|f| {
            #[cfg(windows)]
            let con_clave = match f.tipo {
                "sql" => crate::network_credentials::read_sql(&f.valor).is_some(),
                "web" => crate::network_credentials::read_sql(&f.valor).is_some() || crate::network_credentials::read_api_key(&f.valor).is_some(),
                "odbc" => crate::network_credentials::read_odbc(&f.valor).is_some_and(|c| !c.0.is_empty() || !c.1.is_empty()),
                _ => false,
            };
            #[cfg(not(windows))]
            let con_clave = false;
            let falta = if f.tipo == "odbc" { crate::odbc_api::missing(&f.valor) } else { None };
            let red = f.tipo != "archivo" && (f.tipo != "odbc" || pq_m::odbc_origins(&f.valor).is_ok_and(|o| !o.is_empty()));
            json!({ "tipo": f.tipo, "valor": f.valor, "credencial": con_clave, "falta": falta, "red": red })
        })
        .collect();
    let tablas: Vec<&String> = documento["tables"].as_object().map(|t| t.keys().collect()).unwrap_or_default();
    let ultimo = tarea::ultimo_registro(datos, &id);
    let aviso = a.as_ref().filter(|a| a["pausada"] != true).and_then(|a| {
        if let Some(u) = ultimo.as_ref().filter(|u| u["codigo"] != actualizar::OK) {
            return Some(format!("La última actualización programada falló. {}", u["mensaje"].as_str().unwrap_or("")));
        }
        let desde = ultimo.as_ref().and_then(|u| u["fin"].as_u64()).or_else(|| a["creada"].as_u64())?;
        let horas = tarea::ahora().saturating_sub(desde) / 3600;
        (horas > margen(&a["horario"])).then(|| format!("No se actualiza desde hace {horas} horas."))
    });
    Ok(json!({
        "id": id, "fuentes": fuentes, "motivo": motivo, "tablas": tablas, "autorizacion": a, "ultimo": ultimo,
        "proxima": tareas::proxima(&tareas::carpeta(), &id), "aviso": aviso,
    }))
}

fn guardar(datos: &Path, red: bool, ruta: &Path, pedido: &Json) -> Result<Json, String> {
    let (codigo, mensaje) = probar(datos, red, ruta, pedido);
    if codigo != actualizar::OK {
        return Err(mensaje);
    }
    let exe = std::env::current_exe().map_err(|_| "No se encuentra el programa de Binam Data.".to_string())?;
    let id = tarea::id_de(ruta);
    let mut argumentos = format!("--actualizar-tarea {id}");
    if std::env::var_os("BINAM_DATA_DIR").is_some() {
        argumentos.push_str(&format!(" --datos {}", tareas::entrecomillar(&datos.to_string_lossy())));
    }
    let xml = tareas::xml(&pedido["horario"], &exe, &argumentos)?;
    // si Windows rechaza el cambio, la tarea que ya había conserva su autorización
    let anterior = tarea::autorizacion(datos, &id);
    tarea::autorizar(datos, ruta, pedido)?;
    if let Err(e) = tareas::crear(&tareas::carpeta(), &id, &xml, datos) {
        let _ = match anterior {
            Some(a) => tarea::escribir_autorizacion(datos, &id, &a),
            None => tarea::quitar_autorizacion(datos, &id),
        };
        return Err(e);
    }
    estado(datos, ruta)
}

fn pausar(datos: &Path, ruta: &Path, pausada: bool) -> Result<Json, String> {
    let id = tarea::id_de(ruta);
    let mut a = tarea::autorizacion(datos, &id).ok_or("Este informe no está programado.")?;
    tareas::pausar(&tareas::carpeta(), &id, pausada)?;
    a["pausada"] = json!(pausada);
    tarea::escribir_autorizacion(datos, &id, &a).map_err(|_| "No se pudo guardar el cambio.".to_string())?;
    estado(datos, ruta)
}

fn accion(red: bool, pedido: &Json) -> Result<Json, String> {
    let datos = tarea::carpeta_datos().ok_or("No se encuentra la carpeta de datos de Binam Data.")?;
    let ruta = PathBuf::from(pedido["ruta"].as_str().unwrap_or("").trim().trim_matches('"'));
    if !ruta.is_absolute() || ruta.to_string_lossy().starts_with(r"\\") || !actualizar::es_binam(&ruta) {
        return Err("Guarda el informe como .binam en este equipo y vuelve a intentarlo.".into());
    }
    match pedido["accion"].as_str() {
        Some("estado") => estado(&datos, &ruta),
        Some("probar") => {
            let (codigo, mensaje) = probar(&datos, red, &ruta, pedido);
            Ok(json!({ "codigo": codigo, "mensaje": mensaje }))
        }
        Some("guardar") => guardar(&datos, red, &ruta, pedido),
        Some("ahora") => {
            let (codigo, mensaje) = tarea::ejecutar(&Entorno { datos: &datos, red, reintentos: &[] }, &tarea::id_de(&ruta), false);
            Ok(json!({ "codigo": codigo, "mensaje": mensaje }))
        }
        Some("pausar") => pausar(&datos, &ruta, true),
        Some("reanudar") => pausar(&datos, &ruta, false),
        Some("quitar") => {
            let id = tarea::id_de(&ruta);
            tareas::quitar(&tareas::carpeta(), &id)?;
            tarea::quitar_autorizacion(&datos, &id).map_err(|_| "No se pudo quitar la autorización.".to_string())?;
            estado(&datos, &ruta)
        }
        Some("registro") => {
            let texto = std::fs::read_to_string(datos.join("registros").join(format!("{}.jsonl", tarea::id_de(&ruta)))).unwrap_or_default();
            let lineas: Vec<Json> = texto.lines().rev().take(20).filter_map(|l| serde_json::from_str(l).ok()).collect();
            Ok(json!({ "lineas": lineas }))
        }
        _ => Err("Acción no admitida.".into()),
    }
}

pub(crate) fn route(local: bool, red: bool, method: &str, body: &[u8]) -> Resp {
    if !local {
        return crate::fail(403, "La actualización programada solo está disponible en el servidor local.");
    }
    if method != "POST" {
        return crate::fail(405, "Método no admitido.");
    }
    match serde_json::from_slice(body).map_err(|_| "JSON inválido.".to_string()).and_then(|j| accion(red, &j)) {
        Ok(j) => crate::ok(j),
        Err(e) => crate::fail(400, e),
    }
}
