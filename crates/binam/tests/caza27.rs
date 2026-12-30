//! Fallos de la caza del 27-12 en el servidor y el motor.
use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn add(app: &mut App, name: &str, m: &str) {
    let (code, j) = call(app, "POST", "/api/queries", json!({"name": name, "m": m, "load": false}));
    assert_eq!(code, 200, "{j}");
}

fn refresh(app: &mut App) -> Value {
    let (code, j) = call(app, "POST", "/api/queries/refresh", Value::Null);
    assert_eq!(code, 200, "{j}");
    j
}

fn columns(model: &Value, table: &str) -> Vec<String> {
    let t = model["tables"].as_array().unwrap().iter().find(|t| t["name"] == table).unwrap_or_else(|| panic!("falta {table}: {model}"));
    t["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn headers_that_differ_only_in_case_get_a_suffix() {
    let mut a = App::new();
    add(&mut a, "may", r#"#table({"Total", "total", ""}, {{10, 1, 0}, {20, 2, 0}})"#);
    let m = refresh(&mut a);
    assert_eq!(columns(&m, "may"), ["Total", "total_1", "Column3"]);
}

#[test]
fn a_cell_error_loads_as_blank_and_is_counted() {
    let mut a = App::new();
    add(&mut a, "t", r#"Table.TransformColumnTypes(#table({"v"}, {{"1"}, {"x"}, {"2"}}), {{"v", type number}})"#);
    let m = refresh(&mut a);
    assert_eq!(m["loadErrors"], json!([{"table": "t", "errors": 1}]));
    let (_, r) = call(&mut a, "POST", "/api/measures/validate", json!({"home": "t", "expression": "SUM(t[v])"}));
    assert_eq!(r["value"], json!(3.0), "{r}");
}

#[test]
fn a_query_without_columns_does_not_block_the_others() {
    let mut a = App::new();
    add(&mut a, "hueco", "#table({}, {})");
    add(&mut a, "bien", r#"#table({"x"}, {{1}})"#);
    let m = refresh(&mut a);
    assert_eq!(columns(&m, "bien"), ["x"]);
    assert_eq!(m["emptyQueries"], json!(["hueco"]));
}

#[test]
fn unexpanded_structured_columns_are_not_loaded() {
    let mut a = App::new();
    add(&mut a, "c", r#"#table({"mes", "dim", "lista", "registro"}, {{"ene", #table({"q"}, {{"T1"}}), {1}, [a = 1]}})"#);
    let m = refresh(&mut a);
    assert_eq!(columns(&m, "c"), ["mes"]);
}

#[test]
fn deleting_a_table_takes_its_query_and_measures() {
    let mut a = App::new();
    add(&mut a, "t", r#"#table({"x"}, {{1}})"#);
    refresh(&mut a);
    let (code, _) = call(&mut a, "POST", "/api/measures", json!({"name": "m", "home": "t", "expression": "1"}));
    assert_eq!(code, 200);
    let (code, m) = call(&mut a, "DELETE", "/api/table?name=t", Value::Null);
    assert_eq!(code, 200);
    assert!(m["queries"].as_array().unwrap().is_empty(), "{}", m["queries"]);
    assert!(m["measures"].as_array().unwrap().is_empty(), "{}", m["measures"]);
    let after = refresh(&mut a);
    assert!(after["tables"].as_array().unwrap().is_empty(), "{}", after["tables"]);
}

#[test]
fn unloading_a_table_keeps_its_query() {
    let mut a = App::new();
    add(&mut a, "t", r#"#table({"x"}, {{1}})"#);
    refresh(&mut a);
    let (code, m) = call(&mut a, "DELETE", "/api/table?name=t&keep_query=1", Value::Null);
    assert_eq!(code, 200);
    assert_eq!(m["queries"].as_array().unwrap().len(), 1);
}

#[cfg(windows)]
#[test]
fn folder_dates_are_local() {
    use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let dir = std::env::temp_dir().join(format!("binam-caza27-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "x").unwrap();
    let mut a = App::new();
    pq_m::allow_files(true);
    let m = format!(r#"Table.SelectColumns(Folder.Files("{}"), {{"Date modified"}})"#, dir.display());
    let (code, r) = call(&mut a, "POST", "/api/m/run", json!({"m": m}));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 200, "{r}");
    let shown = r["rows"][0][0].as_str().unwrap().to_string();
    // SAFETY: ambas llamadas solo escriben en la estructura que reciben.
    let (local, utc) = unsafe {
        let (mut l, mut u) = (std::mem::zeroed(), std::mem::zeroed());
        GetLocalTime(&mut l);
        GetSystemTime(&mut u);
        (l, u)
    };
    if local.wHour == utc.wHour {
        return; // equipo en UTC: no se puede distinguir
    }
    let hour: u16 = shown[11..13].parse().unwrap();
    assert!((i32::from(hour) - i32::from(local.wHour)).rem_euclid(24) % 23 <= 1, "{shown} frente a la hora local {}", local.wHour);
}
