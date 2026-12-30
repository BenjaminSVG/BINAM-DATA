use binam::{rename_refs, App};
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}
fn csv(app: &mut App, name: &str, text: &str) -> (u16, Value) {
    let r = app.handle("POST", &format!("/api/import/csv?name={name}"), text.as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}
fn scalar(a: &mut App, expr: &str) -> Value {
    let (st, r) = call(a, "POST", "/api/dax", json!({ "query": format!("EVALUATE ROW(\"x\", {expr})") }));
    assert_eq!(st, 200, "{expr}: {r}");
    r["results"][0]["rows"][0][0].clone()
}

#[test]
fn rename_table_with_brackets_preserves_metadata() {
    let mut app = App::new();
    assert_eq!(csv(&mut app, "Old", "Units\n2\n").0, 200);
    assert_eq!(csv(&mut app, "Old%5B2026%5D", "Units\n1\n").0, 200);
    assert_eq!(call(&mut app, "PUT", "/api/meta", json!({
        "tables": {"Old[2026]": {"description": "sales"}},
        "cols": {"Old[2026][Units]": {"description": "units"}},
        "roles": [{"name": "R", "filters": {"Old[2026]": "[Units] > 0"}}]
    })).0, 200);
    let (status, model) = call(&mut app, "POST", "/api/tables/rename", json!({
        "from": "Old[2026]", "to": "New"
    }));
    assert_eq!(status, 200, "{model}");
    assert_eq!(model["meta"]["tables"], json!({"New": {"description": "sales"}}));
    assert_eq!(model["meta"]["cols"], json!({"New[Units]": {"description": "units"}}));
    assert_eq!(model["meta"]["roles"][0]["filters"], json!({"New": "[Units] > 0"}));
}

#[test]
fn renaming_a_table_keeps_metadata_of_a_table_with_the_same_prefix() {
    let mut app = App::new();
    assert_eq!(csv(&mut app, "Old", "Units\n2\n").0, 200);
    assert_eq!(csv(&mut app, "Old%5B2026%5D", "Units\n1\n").0, 200);
    let other = json!({"description": "keep"});
    assert_eq!(call(&mut app, "PUT", "/api/meta", json!({
        "tables": {"Old": {"description": "sales"}, "Old[2026]": other},
        "cols": {"Old[Units]": {"description": "units"}, "Old[2026][Units]": other}
    })).0, 200);
    let (status, model) = call(&mut app, "POST", "/api/tables/rename", json!({
        "from": "Old", "to": "New"
    }));
    assert_eq!(status, 200, "{model}");
    assert_eq!(model["meta"]["tables"], json!({"New": {"description": "sales"}, "Old[2026]": other}));
    assert_eq!(model["meta"]["cols"], json!({"New[Units]": {"description": "units"}, "Old[2026][Units]": other}));
}

#[test]
fn calculated_column_and_table_recalculate_when_data_changes() {
    let mut a = App::new();
    csv(&mut a, "T", "a;b\n1;10\n2;20\n");
    assert_eq!(call(&mut a, "POST", "/api/calc/column", json!({ "table": "T", "name": "c", "expression": "T[a] + T[b]" })).0, 200);
    assert_eq!(call(&mut a, "POST", "/api/calc/table", json!({ "name": "R", "expression": "SUMMARIZE(T, T[a], \"s\", SUM(T[c]))" })).0, 200);
    assert_eq!(scalar(&mut a, "SUM(T[c])").as_f64(), Some(33.0));
    // new data: both the column and the table that depends on it follow
    csv(&mut a, "T", "a;b\n1;10\n2;20\n3;30\n");
    assert_eq!(scalar(&mut a, "SUM(T[c])").as_f64(), Some(66.0));
    assert_eq!(scalar(&mut a, "COUNTROWS(R)").as_f64(), Some(3.0));
    // the definitions survive a project round trip and recalc on open
    let (_, p) = call(&mut a, "GET", "/api/project", Value::Null);
    assert_eq!(p["calcs"].as_array().unwrap().len(), 2);
}

#[test]
fn refresh_all_runs_queries_then_calcs() {
    let mut a = App::new();
    let m = "let Source = Table.FromRecords({[x = 1], [x = 2]}) in Source";
    assert_eq!(call(&mut a, "POST", "/api/queries", json!({ "name": "Q", "m": m, "load": true })).0, 200);
    assert_eq!(call(&mut a, "POST", "/api/calc/column", json!({ "table": "Q", "name": "d", "expression": "Q[x] * 2" })).0, 200);
    let m2 = "let Source = Table.FromRecords({[x = 5], [x = 6], [x = 7]}) in Source";
    call(&mut a, "POST", "/api/queries", json!({ "name": "Q", "m": m2, "load": false, "noload": false }));
    let (st, _) = call(&mut a, "POST", "/api/refresh", Value::Null);
    assert_eq!(st, 200);
    assert_eq!(scalar(&mut a, "SUM(Q[d])").as_f64(), Some(36.0));
}

#[test]
fn refresh_orders_calculations_by_dependencies() {
    let mut a = App::new();
    a.open_project(&json!({
        "tables": {
            "Q": { "columns": [{"name": "x", "values": [99]}, {"name": "d", "values": [198]}] },
            "R": { "columns": [{"name": "s", "values": [198]}, {"name": "c", "values": [199]}] },
            "Last": { "columns": [{"name": "total", "values": [199]}] }
        },
        "relationships": [],
        "measures": {"Total": {"home": "Q", "expression": "SUM(Q[d])"}},
        "queries": [{"name": "Q", "m": "let t = #table({\"x\"}, {{5}, {6}, {7}}) in t"}],
        "load": {"Q": {"status": "ok"}, "R": {"status": "error"}, "Last": {"status": "ok"}},
        "calcs": [
            {"kind": "table", "name": "Last", "expr": "ROW(\"total\", SUM('r'[C]))"},
            {"kind": "column", "table": "R", "name": "c", "expr": "[s] + 1"},
            {"kind": "table", "name": "R", "expr": "ROW(\"s\", [Total])"},
            {"kind": "column", "table": "Q", "name": "d", "expr": "[base] * 2"},
            {"kind": "column", "table": "Q", "name": "base", "expr": "[x]"}
        ]
    })).unwrap();
    let (status, model) = call(&mut a, "POST", "/api/refresh", Value::Null);
    assert_eq!(status, 200, "{model}");
    assert_eq!(model["load"]["R"]["status"], "ok", "{model}");
    assert_eq!(scalar(&mut a, "SUM(Q[d])").as_f64(), Some(36.0));
    assert_eq!(scalar(&mut a, "SUM(Last[total])").as_f64(), Some(37.0));
}

#[test]
fn rename_measure_propagates() {
    let mut a = App::new();
    csv(&mut a, "T", "a\n1\n2\n");
    call(&mut a, "POST", "/api/measures", json!({ "name": "Total", "home": "T", "expression": "SUM(T[a])" }));
    call(&mut a, "POST", "/api/measures", json!({ "name": "Doble", "home": "T", "expression": "[Total] * 2 & \"[Total]\"" }));
    call(&mut a, "PUT", "/api/report", json!({ "pages": [{ "id": "p", "name": "P", "visuals": [{ "id": "v", "fields": { "values": [{ "type": "measure", "name": "Total" }] } }] }] }));
    let (st, _) = call(&mut a, "POST", "/api/measures/rename", json!({ "from": "Total", "to": "Suma" }));
    assert_eq!(st, 200);
    let (_, m) = call(&mut a, "GET", "/api/model", Value::Null);
    let ms = m["measures"].as_array().unwrap();
    assert!(ms.iter().any(|x| x["name"] == "Suma"));
    assert!(!ms.iter().any(|x| x["name"] == "Total"));
    let d = ms.iter().find(|x| x["name"] == "Doble").unwrap()["expression"].as_str().unwrap().to_string();
    assert_eq!(d, "[Suma] * 2 & \"[Total]\"", "string literal untouched");
    let (_, r) = call(&mut a, "GET", "/api/report", Value::Null);
    assert_eq!(r["pages"][0]["visuals"][0]["fields"]["values"][0]["name"], "Suma");
    assert_eq!(scalar(&mut a, "[Doble]").as_str().map(|s| s.starts_with("6")), Some(true));
    // collisions and unknown names are errors, not panics
    assert_eq!(call(&mut a, "POST", "/api/measures/rename", json!({ "from": "Suma", "to": "Doble" })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/measures/rename", json!({ "from": "Nope", "to": "X" })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/measures/rename", json!({ "from": "Suma", "to": " " })).0, 400);
    assert_eq!(rename_refs("T[Total] + [Total] + 'x'[Total]", "Total", "Y"), "T[Total] + [Y] + 'x'[Total]");
}

#[test]
fn invalid_inputs_are_400_not_panics() {
    let mut a = App::new();
    for (m, u, b) in [
        ("POST", "/api/dax", "not json"), ("POST", "/api/dax", "{}"), ("POST", "/api/dax", "{\"query\":\"EVALUATE\"}"), ("POST", "/api/query", "{}"),
        ("POST", "/api/query", "{\"groups\":[[\"X\",\"y\"]]}"), ("POST", "/api/query", "{\"measures\":[{\"name\":\"nope\"}]}"), ("POST", "/api/measures", "{\"name\":\"a\",\"expression\":\"(\"}"),
        ("POST", "/api/calc/column", "{\"table\":\"Z\",\"name\":\"c\",\"expression\":\"1\"}"), ("POST", "/api/calc/table", "{\"name\":\"t\",\"expression\":\"1+\"}"),
        ("POST", "/api/relationships", "{\"from\":[\"A\",\"x\"],\"to\":[\"B\",\"y\"]}"), ("PUT", "/api/relationships", "{\"i\":99}"), ("PUT", "/api/meta", "[]"), ("PUT", "/api/report", "{}"),
        ("POST", "/api/project", "{}"), ("POST", "/api/queries", "{\"name\":\"q\",\"m\":\"let\",\"load\":true}"), ("POST", "/api/import/csv?name=T", ""), ("GET", "/api/table", ""),
        ("GET", "/api/table?name=zzz", ""), ("DELETE", "/api/queries", ""), ("POST", "/api/m/run", "{}"), ("POST", "/api/measures/rename", "{}"),
    ] {
        let r = a.handle(m, u, b.as_bytes());
        assert!(r.status == 400 || r.status == 200 || r.status == 404, "{m} {u}: {}", r.status);
        assert!(r.status != 500, "{m} {u}");
    }
    assert_eq!(a.handle("POST", "/api/dax", b"not json").status, 400);
    assert_eq!(a.handle("POST", "/api/import/csv?name=T", b"").status, 400);
    assert_eq!(a.handle("GET", "/api/table?name=zzz", b"").status, 400);
}

#[test]
fn hundred_thousand_rows_stay_interactive() {
    let mut a = App::new();
    let mut s = String::from("id;grp;v\n");
    for i in 0..100_000 {
        s.push_str(&format!("{i};g{};{}\n", i % 50, i % 97));
    }
    let t = std::time::Instant::now();
    assert_eq!(csv(&mut a, "Big", &s).0, 200);
    let load = t.elapsed();
    let t = std::time::Instant::now();
    let (st, r) = call(&mut a, "POST", "/api/query", json!({ "groups": [["Big", "grp"]], "measures": [{ "agg": "SUM", "table": "Big", "column": "v" }] }));
    let q = t.elapsed();
    assert_eq!(st, 200);
    assert_eq!(r["rows"].as_array().unwrap().len(), 50);
    eprintln!("100k rows: import {load:?}, grouped query {q:?}");
    assert!(load.as_secs() < 20 && q.as_secs() < 10, "too slow: import {load:?}, query {q:?}");
}
