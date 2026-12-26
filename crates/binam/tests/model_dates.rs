use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}
fn csv(app: &mut App, name: &str, text: &str) {
    assert_eq!(app.handle("POST", &format!("/api/import/csv?name={name}"), text.as_bytes()).status, 200);
}
fn col0(v: &Value) -> Vec<String> {
    v["rows"].as_array().unwrap().iter().map(|r| r[0].as_f64().map_or_else(|| r[0].as_str().unwrap_or("").to_string(), |n| n.to_string())).collect()
}

const SALES: &str = "fecha;monto;cliente;ok\n2023-12-30;5;a;true\n2024-01-15;10;a;true\n2024-02-20;20;b;false\n2024-04-02;40;b;true\n2024-04-30;80;c;true\n";

#[test]
fn auto_date_time_hierarchy_sorts_months_and_drills() {
    let mut a = App::new();
    a.open_project(&json!({"tables": {}, "relationships": [], "measures": {}})).unwrap();
    csv(&mut a, "V", SALES);
    assert_eq!(call(&mut a, "POST", "/api/autodate", json!({ "table": "V", "column": "fecha" })).0, 200);
    let (_, m) = call(&mut a, "GET", "/api/model", Value::Null);
    let t = m["tables"].as_array().unwrap().iter().find(|t| t["name"] == "LocalDateTable_V_fecha").expect("auto table");
    assert_eq!(t["rows"], 731, "2023-01-01..2024-12-31");
    let cols: Vec<&str> = t["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(cols, ["Date", "Year", "QuarterNo", "Quarter", "MonthNo", "Month", "Day"]);
    assert_eq!(m["meta"]["tables"]["LocalDateTable_V_fecha"]["hidden"], true);
    let q = |a: &mut App, extra: Value| {
        let mut b = json!({ "measures": [{ "agg": "SUM", "table": "V", "column": "monto" }] });
        for (k, v) in extra.as_object().unwrap() {
            b[k] = v.clone();
        }
        call(a, "POST", "/api/query", b).1
    };
    // months come out in calendar order, not alphabetical
    let months = q(&mut a, json!({ "groups": [["LocalDateTable_V_fecha", "Month"]] }));
    assert_eq!(col0(&months), ["January", "February", "April", "December"]);
    // drill Year -> Quarter -> Month -> Day through the hierarchy
    let mut h = |level: u64, path: Value| q(&mut a, json!({ "hier": { "table": "LocalDateTable_V_fecha", "name": "Date Hierarchy", "level": level, "path": path } }));
    assert_eq!(col0(&h(0, json!([]))), ["2023", "2024"]);
    assert_eq!(col0(&h(1, json!([2024]))), ["Qtr 1", "Qtr 2"]);
    let m2 = h(2, json!([2024, "Qtr 1"]));
    assert_eq!(col0(&m2), ["January", "February"]);
    assert_eq!(m2["rows"][1][1].as_f64(), Some(20.0));
    assert_eq!(col0(&h(3, json!([2024, "Qtr 2", "April"]))), ["2", "30"]);
    assert_eq!(call(&mut a, "POST", "/api/query", json!({ "measures": [], "hier": { "table": "x", "name": "y" } })).0, 400);
    // data change: the auto date table follows (calculated table)
    csv(&mut a, "V", "fecha;monto;cliente;ok\n2025-03-01;1;a;true\n");
    let (_, m) = call(&mut a, "GET", "/api/model", Value::Null);
    let t = m["tables"].as_array().unwrap().iter().find(|t| t["name"] == "LocalDateTable_V_fecha").unwrap();
    assert_eq!(t["rows"], 365);
}

#[test]
fn user_hierarchy_and_date_table_validation() {
    let mut a = App::new();
    csv(&mut a, "V", SALES);
    assert_eq!(call(&mut a, "POST", "/api/hierarchy", json!({ "table": "V", "name": "Geo", "levels": [] })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/hierarchy", json!({ "table": "V", "name": "Geo", "levels": ["cliente", "zz"] })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/hierarchy", json!({ "table": "V", "name": "CM", "levels": ["cliente", "monto"] })).0, 200);
    let r = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "agg": "SUM", "table": "V", "column": "monto" }], "hier": { "table": "V", "name": "CM", "level": 1, "path": ["b"] } })).1;
    assert_eq!(col0(&r), ["20", "40"]);
    // mark as date table needs unique, non-blank dates
    assert_eq!(call(&mut a, "POST", "/api/datetable", json!({ "table": "V", "column": "fecha" })).0, 200);
    assert_eq!(call(&mut a, "POST", "/api/datetable", json!({ "table": "V", "column": "cliente" })).0, 400);
    csv(&mut a, "D", "d\n2024-01-01\n2024-01-01\n");
    assert_eq!(call(&mut a, "POST", "/api/datetable", json!({ "table": "D", "column": "d" })).0, 400);
    csv(&mut a, "E", "d;x\n2024-01-01;1\n;2\n2024-01-03;3\n");
    assert_eq!(call(&mut a, "POST", "/api/datetable", json!({ "table": "E", "column": "d" })).0, 400);
}

#[test]
fn summarize_by_defaults_follow_column_type_and_property() {
    let mut a = App::new();
    csv(&mut a, "V", SALES);
    let agg = |a: &mut App, c: &str| call(a, "POST", "/api/query", json!({ "measures": [{ "agg": "AUTO", "table": "V", "column": c }] }));
    assert_eq!(agg(&mut a, "monto").1["rows"][0][0].as_f64(), Some(155.0));
    assert_eq!(agg(&mut a, "cliente").1["rows"][0][0].as_f64(), Some(5.0), "text counts");
    assert_eq!(agg(&mut a, "fecha").1["rows"][0][0], "2023-12-30", "dates show the earliest");
    assert_eq!(agg(&mut a, "ok").1["rows"][0][0].as_f64(), Some(5.0), "booleans count");
    // property on the column: average, then Don't summarize
    let mut meta = json!({ "cols": { "V[monto]": { "summarize": "average" } } });
    assert_eq!(call(&mut a, "PUT", "/api/meta", meta.clone()).0, 200);
    assert_eq!(agg(&mut a, "monto").1["rows"][0][0].as_f64(), Some(31.0));
    meta["cols"]["V[monto]"]["summarize"] = json!("none");
    call(&mut a, "PUT", "/api/meta", meta);
    assert_eq!(agg(&mut a, "monto").0, 400);
    assert_eq!(agg(&mut a, "nope").0, 400);
}

#[test]
fn marked_date_table_with_gaps_drops_table_filters_in_time_intelligence() {
    // measured in Desktop (Corporate Spend, monthly Date table marked): DATESYTD removes the Month filter; an unmarked fact date column keeps it
    let mut a = App::new();
    csv(&mut a, "D", "d;m\n2014-01-01;Jan\n2014-02-01;Feb\n2014-03-01;Mar\n2014-06-01;Jun\n");
    csv(&mut a, "F", "d;v\n2014-01-01;1\n2014-02-01;2\n2014-03-01;4\n2014-06-01;8\n");
    let dax = |a: &mut App, e: &str| {
        let q = format!("EVALUATE CALCULATETABLE(ROW(\"r\", {e}), D[m] = \"Mar\")");
        call(a, "POST", "/api/dax", json!({ "query": q })).1.to_string()
    };
    // sin relacion ni marca se conserva el filtro de mes; al relacionar por la columna de fecha ya se quita, aunque la tabla
    // no este marcada (medido en Desktop: dax_eval/tests/tienda, TOTALYTD por año y mes)
    let before = dax(&mut a, "CALCULATE(COUNTROWS(D), DATESYTD(D[d]))");
    assert_eq!(call(&mut a, "POST", "/api/relationships", json!({ "from": ["F", "d"], "to": ["D", "d"] })).0, 200);
    let related = dax(&mut a, "CALCULATE(SUM(F[v]), DATESYTD(D[d]))");
    assert_eq!(call(&mut a, "POST", "/api/datetable", json!({ "table": "D", "column": "d" })).0, 200);
    let after = dax(&mut a, "CALCULATE(SUM(F[v]), DATESYTD(D[d]))");
    assert!(before.contains("1.0"), "{before}");
    assert!(related.contains("7.0"), "{related}");
    assert!(after.contains("7.0"), "Jan..Mar = 1+2+4: {after}");
}
