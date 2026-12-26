//! ODBC helpers of the Get data window: installed drivers and DSNs, and the in-memory credentials of a data source.
//! The user and password never reach the M text, the project file or the response: they are kept in `pq_m` memory, keyed by the
//! normalised connection string, and only used when a connection is opened (notes/29-conectores-locales.md).

use serde_json::{json, Value as Json};

/// `{available, drivers, dsns:[{name, driver, scope}]}`; when the driver manager is missing, `available` is false and `message` says why.
pub fn sources() -> Json {
    match pq_m::odbc_sources() {
        Ok((drivers, dsns)) => json!({ "available": true, "drivers": drivers, "dsns": dsns.into_iter().map(|(n, d, s)| json!({ "name": n, "driver": d, "scope": s })).collect::<Vec<_>>() }),
        Err(e) => json!({ "available": false, "drivers": [], "dsns": [], "message": e.message }),
    }
}

/// Lo que falta en este equipo para usar la cadena, en lenguaje claro; `None` si está todo.
pub(crate) fn missing(connection: &str) -> Option<String> {
    let props = pq_m::odbc_split(connection);
    let driver = pick(&props, &["driver"]);
    let dsn = pick(&props, &["dsn"]);
    let (drivers, dsns) = match pq_m::odbc_sources() {
        Ok(found) => found,
        Err(_) => return Some("Este equipo no tiene el administrador de controladores ODBC de Windows.".into()),
    };
    if !driver.is_empty() && !drivers.iter().any(|d| d.eq_ignore_ascii_case(&driver)) {
        return Some(format!("Falta el controlador ODBC «{driver}» (de 64 bits). Instálalo desde la web de su fabricante."));
    }
    if !dsn.is_empty() && !dsns.iter().any(|d| d.0.eq_ignore_ascii_case(&dsn)) {
        return Some(format!("En este equipo no existe el origen de datos (DSN) «{dsn}». Créalo en «Orígenes de datos ODBC (64 bits)»."));
    }
    None
}

fn pick(props: &[(String, String)], names: &[&str]) -> String {
    props.iter().find(|(k, _)| names.contains(&k.trim().to_lowercase().as_str())).map(|(_, v)| v.trim_matches(|c| c == '{' || c == '}').to_string()).unwrap_or_default()
}

/// Registers the credentials of `cs` (a connection string, optionally with UID/PWD pasted in it) for this session.
/// Returns the connection string without credentials (the only text that may be stored), its normalised path and what was removed.
pub fn credentials(j: &Json) -> Result<Json, String> {
    let cs = j["cs"].as_str().ok_or("falta la cadena de conexión")?;
    let props = pq_m::odbc_split(cs);
    let uid = j["uid"].as_str().map(str::to_string).filter(|s| !s.is_empty()).unwrap_or_else(|| pick(&props, &["uid", "user id", "user", "username"]));
    let pwd = j["pwd"].as_str().map(str::to_string).filter(|s| !s.is_empty()).unwrap_or_else(|| pick(&props, &["pwd", "password", "passwd"]));
    let (clean, removed) = pq_m::odbc_strip_secrets(cs);
    let path = pq_m::odbc_path(&clean).map_err(|e| e.message)?;
    // con los campos vacíos manda la credencial guardada: ni se anula ni se sobrescribe
    #[cfg(windows)]
    let stored = uid.is_empty() && pwd.is_empty() && crate::network_credentials::read_odbc(&path).is_some_and(|c| !c.0.is_empty() || !c.1.is_empty());
    #[cfg(not(windows))]
    let stored = false;
    if stored {
        pq_m::odbc_forget(Some(&path));
    } else {
        pq_m::odbc_set_credentials(&path, &uid, &pwd);
    }
    let save = j["recordar"] == true && !stored;
    #[cfg(windows)]
    if save {
        crate::network_credentials::write_odbc(&path, &uid, &pwd).map_err(|_| "No se pudo guardar en el Administrador de credenciales de Windows.".to_string())?;
    }
    Ok(json!({ "origins": pq_m::odbc_origins(&clean).unwrap_or_default(), "cs": clean, "path": path, "removed": removed, "user": !uid.is_empty(), "password": !pwd.is_empty(), "saved": save && cfg!(windows) }))
}

/// Forgets the credentials of one source (`path`, also the stored ones) or of all the ones typed in this session.
pub fn forget(path: Option<String>) -> Json {
    pq_m::odbc_forget(path.as_deref());
    #[cfg(windows)]
    if let Some(path) = &path {
        let _ = crate::network_credentials::delete_odbc(path);
    }
    json!({ "ok": true })
}
