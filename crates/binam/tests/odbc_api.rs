use binam::App;
use serde_json::{json, Value};

/// Own test binary: the file switch and the ODBC credentials are process-wide.
fn call(a: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = a.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

#[test]
fn credentials_stay_in_memory_and_out_of_the_text() {
    pq_m::allow_files(true);
    let mut a = App::new();
    let (st, s) = call(&mut a, "GET", "/api/odbc/sources", json!(null));
    assert_eq!(st, 200);
    let drivers: Vec<String> = s["drivers"].as_array().map(|d| d.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    if !drivers.iter().any(|d| d == "Microsoft Access Text Driver (*.txt, *.csv)") {
        return; // needs Windows and the Access Database Engine driver
    }
    let dir = format!("{}\\..\\..\\oracle\\odbc_fixtures", env!("CARGO_MANIFEST_DIR"));
    let cs = format!("Driver={{Microsoft Access Text Driver (*.txt, *.csv)}};DBQ={dir};UID=ana;PWD=s3cret");
    // without credentials the source does not connect
    let clean0 = format!("Driver={{Microsoft Access Text Driver (*.txt, *.csv)}};DBQ={dir}");
    let (st, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Odbc.Query(\"{clean0}\", \"select * from people.csv\")") }));
    assert_eq!(st, 400);
    assert!(r["error"].as_str().unwrap_or("").contains("Credentials are required"), "{r}");
    // registering them returns the string WITHOUT user and password and never echoes the password
    let (st, c) = call(&mut a, "POST", "/api/odbc/credentials", json!({ "cs": cs }));
    assert_eq!(st, 200);
    assert_eq!(c["cs"], clean0);
    assert_eq!(c["removed"], json!(["UID", "PWD"]));
    assert_eq!(c["password"], true);
    assert!(!c.to_string().contains("s3cret"));
    let (st, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Odbc.Query(\"{clean0}\", \"select name from people.csv order by id\")") }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["rows"], json!([["ana"], ["bo"], ["cy"]]));
    // the navigation table of the same source
    let (_, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Table.RemoveColumns(Odbc.DataSource(\"{clean0}\"), {{\"Data\"}})") }));
    assert_eq!(r["columns"], json!(["Name", "Item", "Schema", "Catalog", "Description", "Kind"]));
    // writes are refused before they reach the driver
    let (st, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Odbc.Query(\"{clean0}\", \"drop table people.csv\")") }));
    assert_eq!(st, 400);
    assert!(r["error"].as_str().unwrap_or("").contains("read-only"), "{r}");
    // forgetting them closes the source again
    call(&mut a, "DELETE", "/api/odbc/credentials", json!(null));
    let (st, _) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Odbc.Query(\"{clean0}\", \"select 1\")") }));
    assert_eq!(st, 400);
}

#[cfg(windows)]
#[test]
fn blank_fields_do_not_replace_a_saved_password() {
    let mut a = App::new();
    let cs = format!("Driver={{x}};Server=localhost;Database=binam_prueba_{}", std::process::id());
    let (st, first) = call(&mut a, "POST", "/api/odbc/credentials", json!({ "cs": cs, "uid": "ana", "pwd": "clave", "recordar": true }));
    assert_eq!((st, &first["saved"]), (200, &json!(true)));
    let (_, again) = call(&mut a, "POST", "/api/odbc/credentials", json!({ "cs": cs, "uid": "", "pwd": "", "recordar": true }));
    let path: String = first["path"].as_str().unwrap().bytes().map(|b| format!("%{b:02X}")).collect();
    call(&mut a, "DELETE", &format!("/api/odbc/credentials?path={path}"), json!(null));
    assert_eq!(again["saved"], false, "{again}");
}
