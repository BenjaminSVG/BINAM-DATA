// User hierarchies (create / rename / edit levels / delete), the `hier` query with pos/n/expand, INFO.HIERARCHIES / INFO.LEVELS rows,
// and «Fecha y hora automáticas» (all / remove / culture).
use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}
fn csv(app: &mut App, name: &str, text: &str) {
    assert_eq!(app.handle("POST", &format!("/api/import/csv?name={name}"), text.as_bytes()).status, 200);
}
fn col(v: &Value, c: usize) -> Vec<String> {
    v["rows"].as_array().unwrap().iter().map(|r| r[c].as_f64().map_or_else(|| r[c].as_str().unwrap_or("").to_string(), |n| n.to_string())).collect()
}
const SALES: &str = "fecha;monto;pais;ciudad\n2023-12-30;5;ES;Madrid\n2024-01-15;10;ES;Madrid\n2024-02-20;20;ES;Sevilla\n2024-04-02;40;FR;Paris\n2024-04-30;80;FR;Lyon\n";
fn sum() -> Value {
    json!([{ "agg": "SUM", "table": "V", "column": "monto" }])
}
fn dax(a: &mut App, q: &str) -> Value {
    call(a, "POST", "/api/dax", json!({ "query": q })).1["results"][0].clone()
}

#[test]
fn hierarchy_lifecycle_and_hier_query() {
    let mut a = App::new();
    csv(&mut a, "V", SALES);
    // one level is enough (Crear jerarquía), levels are added afterwards
    assert_eq!(call(&mut a, "POST", "/api/hierarchy", json!({ "table": "V", "name": "Geo", "levels": ["pais"] })).0, 200);
    assert_eq!(call(&mut a, "PUT", "/api/hierarchy", json!({ "table": "V", "name": "Geo", "levels": ["pais", "ciudad"] })).0, 200);
    assert_eq!(call(&mut a, "PUT", "/api/hierarchy", json!({ "table": "V", "name": "Geo", "levels": ["pais", "zz"] })).0, 400);
    assert_eq!(call(&mut a, "PUT", "/api/hierarchy", json!({ "table": "V", "name": "Nada", "to": "X" })).0, 400);
    // level 1 under ES, with a null path entry (next level without filtering) and with expand
    let h = |lv: u64, path: Value| json!({ "measures": sum(), "hier": { "table": "V", "name": "Geo", "level": lv, "path": path } });
    assert_eq!(col(&call(&mut a, "POST", "/api/query", h(1, json!(["ES"]))).1, 0), ["Madrid", "Sevilla"]);
    assert_eq!(col(&call(&mut a, "POST", "/api/query", h(1, json!([null]))).1, 0).len(), 4);
    let ex = call(&mut a, "POST", "/api/query", json!({ "measures": sum(), "hier": { "table": "V", "name": "Geo", "level": 1, "expand": true } })).1;
    assert_eq!(ex["columns"].as_array().unwrap().len(), 3, "pais, ciudad, suma");
    assert_eq!(ex["rows"].as_array().unwrap().len(), 4);
    // pos/n: the hierarchy replaces the client's own groups in place (series stay after it)
    let r = call(&mut a, "POST", "/api/query", json!({ "groups": [["V", "pais"], ["V", "fecha"]], "measures": sum(), "hier": { "table": "V", "name": "Geo", "level": 1, "path": ["FR"], "pos": 0, "n": 1 } })).1;
    assert_eq!(r["columns"][0].as_str().unwrap().contains("ciudad"), true, "{r}");
    assert!(r["columns"][1].as_str().unwrap().contains("fecha"));
    // rename: old name gone, queries use the new one
    assert_eq!(call(&mut a, "PUT", "/api/hierarchy", json!({ "table": "V", "name": "Geo", "to": "Lugar" })).0, 200);
    assert_eq!(call(&mut a, "POST", "/api/query", h(0, json!([]))).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/hierarchy", json!({ "table": "V", "name": "Otra", "levels": ["ciudad"] })).0, 200);
    assert_eq!(call(&mut a, "PUT", "/api/hierarchy", json!({ "table": "V", "name": "Otra", "to": "lugar" })).0, 400, "duplicate name");
    // INFO.HIERARCHIES / INFO.LEVELS have real rows
    let hs = dax(&mut a, "EVALUATE SELECTCOLUMNS(INFO.HIERARCHIES(), \"n\", [Name], \"h\", [IsHidden])");
    assert_eq!(hs["rows"].as_array().unwrap().len(), 2);
    let ls = dax(&mut a, "EVALUATE SELECTCOLUMNS(INFO.LEVELS(), \"o\", [Ordinal], \"n\", [Name])");
    assert_eq!(ls["rows"].as_array().unwrap().len(), 3);
    // delete
    assert_eq!(call(&mut a, "DELETE", "/api/hierarchy?table=V&name=Otra", Value::Null).0, 200);
    assert_eq!(call(&mut a, "DELETE", "/api/hierarchy?table=V&name=Otra", Value::Null).0, 404);
    let hs = dax(&mut a, "EVALUATE INFO.HIERARCHIES()");
    assert_eq!(hs["rows"].as_array().unwrap().len(), 1);
    call(&mut a, "DELETE", "/api/hierarchy?table=V&name=Lugar", Value::Null);
    assert_eq!(dax(&mut a, "EVALUATE INFO.LEVELS()")["rows"].as_array().unwrap().len(), 0);
}

#[test]
fn auto_date_all_culture_and_remove() {
    let mut a = App::new();
    a.open_project(&json!({"tables": {}, "relationships": [], "measures": {}})).unwrap();
    csv(&mut a, "V", SALES);
    let (s, m) = call(&mut a, "POST", "/api/autodate/all", json!({ "enabled": true, "culture": "es-ES" }));
    assert_eq!(s, 200);
    assert_eq!(m["meta"]["autodate"], true);
    let names: Vec<&str> = m["tables"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"LocalDateTable_V_fecha"));
    let months = call(&mut a, "POST", "/api/query", json!({ "measures": sum(), "groups": [["LocalDateTable_V_fecha", "Month"]] })).1;
    assert_eq!(col(&months, 0), ["enero", "febrero", "abril", "diciembre"], "month names follow the culture, in calendar order");
    let q = call(&mut a, "POST", "/api/query", json!({ "measures": sum(), "hier": { "table": "LocalDateTable_V_fecha", "name": "Date Hierarchy", "level": 1, "path": [2024] } })).1;
    assert_eq!(col(&q, 0), ["Trim. 1", "Trim. 2"]);
    // idempotent
    let (_, m) = call(&mut a, "POST", "/api/autodate/all", json!({ "enabled": true }));
    assert_eq!(m["tables"].as_array().unwrap().len(), 2);
    // off: table, relationship, hierarchy and calculation go away
    let (s, m) = call(&mut a, "POST", "/api/autodate/all", json!({ "enabled": false }));
    assert_eq!(s, 200);
    assert_eq!(m["meta"]["autodate"], false);
    assert_eq!(m["tables"].as_array().unwrap().len(), 1);
    assert_eq!(m["relationships"].as_array().unwrap().len(), 0);
    assert_eq!(m["meta"]["hierarchies"].as_array().map_or(0, |a| a.len()), 0);
    // English is the default without culture
    let (_, _) = call(&mut a, "POST", "/api/autodate", json!({ "table": "V", "column": "fecha" }));
    let months = call(&mut a, "POST", "/api/query", json!({ "measures": sum(), "groups": [["LocalDateTable_V_fecha", "Month"]] })).1;
    assert_eq!(col(&months, 0)[0], "January");
    assert_eq!(call(&mut a, "DELETE", "/api/autodate?name=LocalDateTable_V_fecha", Value::Null).0, 200);
    assert_eq!(call(&mut a, "DELETE", "/api/autodate?name=V", Value::Null).0, 404);
}
