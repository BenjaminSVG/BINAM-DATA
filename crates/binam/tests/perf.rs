use binam::App;
use serde_json::{json, Value};
use std::time::Instant;

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

/// 100k-row fact table related to a dimension: the paths a report page uses must stay interactive.
#[test]
fn big_project_import_query_save_open() {
    big(100_000, 1);
}

/// 1M rows (`cargo test --release -p binam --test perf -- --ignored --nocapture`): measured in notes/34-rendimiento.md.
#[test]
#[ignore]
fn big_1m_project() {
    big(1_000_000, 10);
}

fn big(rows: usize, scale: u64) {
    let mut a = App::new();
    let mut fact = String::from("id;prod;fecha;qty;precio\n");
    for i in 0..rows {
        fact.push_str(&format!("{i};p{};2024-{:02}-{:02};{};{}.5\n", i % 200, i % 12 + 1, i % 28 + 1, i % 9 + 1, i % 50));
    }
    let mut dim = String::from("prod;cat\n");
    for p in 0..200 {
        dim.push_str(&format!("p{p};c{}\n", p % 7));
    }
    let t = Instant::now();
    assert_eq!(a.handle("POST", "/api/import/csv?name=F", fact.as_bytes()).status, 200);
    assert_eq!(a.handle("POST", "/api/import/csv?name=D", dim.as_bytes()).status, 200);
    let import = t.elapsed();
    assert_eq!(call(&mut a, "POST", "/api/relationships", json!({ "from": ["F", "prod"], "to": ["D", "prod"] })).0, 200);
    call(&mut a, "POST", "/api/measures", json!({ "name": "Ing", "home": "F", "expression": "SUMX(F, F[qty] * F[precio])" }));
    let t = Instant::now();
    let (st, r) = call(&mut a, "POST", "/api/query", json!({ "groups": [["D", "cat"]], "measures": [{ "name": "Ing" }] }));
    let by_cat = t.elapsed();
    assert_eq!(st, 200);
    assert_eq!(r["rows"].as_array().unwrap().len(), 7);
    let t = Instant::now();
    let (st, r) = call(&mut a, "POST", "/api/query", json!({ "groups": [["D", "cat"], ["F", "fecha"]], "measures": [{ "name": "Ing" }], "limit": 100 }));
    let matrix = t.elapsed();
    assert_eq!(st, 200);
    assert!(r["rows"].as_array().unwrap().len() <= 100);
    let t = Instant::now();
    let r = a.handle("GET", "/api/project", &[]);
    assert_eq!(r.status, 200);
    let save = t.elapsed(); // servidor: construir y serializar el proyecto
    let p: Value = serde_json::from_slice(&r.body).unwrap();
    let t = Instant::now();
    let mut b = App::new();
    assert_eq!(call(&mut b, "POST", "/api/project", p).0, 200);
    let open = t.elapsed();
    eprintln!("{rows} rows: import {import:?}, by category {by_cat:?}, category x date {matrix:?}, save {save:?}, open {open:?}");
    for (what, d, max) in [("import", import, 20), ("por categoría", by_cat, 10), ("categoría x fecha", matrix, 20), ("guardar", save, 20), ("abrir", open, 30)] {
        assert!(d.as_secs() < max * scale, "{what}: {d:?}");
    }
}
