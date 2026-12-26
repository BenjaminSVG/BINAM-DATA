use binam::App;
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
fn sort_by_column_orders_groups_axes_and_validates() {
    let mut a = App::new();
    csv(&mut a, "F", "mes;n;v\nabril;4;1\nenero;1;2\nmarzo;3;3\nfebrero;2;4\n");
    let rows = |a: &mut App| call(a, "POST", "/api/query", json!({ "groups": [["F", "mes"]], "measures": [{ "agg": "SUM", "table": "F", "column": "v" }] })).1["rows"].as_array().unwrap().iter().map(|r| r[0].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(rows(&mut a), ["abril", "enero", "febrero", "marzo"]);
    assert_eq!(call(&mut a, "POST", "/api/sortby", json!({ "table": "F", "column": "mes", "by": "n" })).0, 200);
    assert_eq!(rows(&mut a), ["enero", "febrero", "marzo", "abril"]);
    let d = call(&mut a, "POST", "/api/query", json!({ "groups": [["F", "mes"]], "measures": [{ "agg": "SUM", "table": "F", "column": "v" }], "order": { "col": 0, "desc": true } })).1;
    assert_eq!(d["rows"][0][0], "abril");
    assert_eq!(call(&mut a, "POST", "/api/sortby", json!({ "table": "F", "column": "mes", "by": "mes" })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/sortby", json!({ "table": "F", "column": "mes", "by": "zz" })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/sortby", json!({ "table": "F", "column": "mes", "by": "" })).0, 200);
    assert_eq!(rows(&mut a), ["abril", "enero", "febrero", "marzo"]);
}

#[test]
fn field_parameter_swaps_measures_and_columns() {
    let mut a = App::new();
    csv(&mut a, "S", "cat;ventas;costo\nx;10;4\ny;20;5\n");
    call(&mut a, "POST", "/api/measures", json!({ "name": "Margen", "home": "S", "expression": "SUM(S[ventas]) - SUM(S[costo])" }));
    let (st, _) = call(&mut a, "POST", "/api/parameter/fields", json!({ "name": "Medida", "fields": [{ "label": "Ventas", "ref": "'S'[ventas]" }, { "label": "Margen", "ref": "'S'[Margen]" }] }));
    assert_eq!(st, 200);
    // table shape matches Desktop (INFO oracle): label, NAMEOF text, order
    let (_, t) = call(&mut a, "GET", "/api/table?name=Medida", Value::Null);
    assert_eq!(t["columns"], json!(["Medida", "Medida Fields", "Medida Order"]));
    assert_eq!(t["rows"][0][1], "'S'[ventas]");
    assert_eq!(t["rows"][0][2].as_f64(), Some(0.0));
    let q = |a: &mut App, filters: Value| call(a, "POST", "/api/query", json!({ "groups": [["S", "cat"]], "measures": [{ "param": "Medida" }], "filters": filters })).1;
    let all = q(&mut a, json!([]));
    assert_eq!(all["columns"], json!(["cat", "Ventas", "Margen"]));
    assert_eq!(all["rows"][0], json!(["x", 10.0, 6.0]));
    let one = q(&mut a, json!([{ "table": "Medida", "column": "Medida", "values": ["Margen"] }]));
    assert_eq!(one["columns"], json!(["cat", "Margen"]));
    assert_eq!(call(&mut a, "POST", "/api/parameter/fields", json!({ "name": "P", "fields": [{ "label": "x", "ref": "'S'[nope]" }] })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/parameter/fields", json!({ "name": "P", "fields": [] })).0, 400);
}

#[test]
fn what_if_parameter_is_a_series_plus_selectedvalue() {
    let mut a = App::new();
    assert_eq!(call(&mut a, "POST", "/api/parameter/whatif", json!({ "name": "Descuento", "min": 0, "max": 1, "step": 0.25, "default": 0.5 })).0, 200);
    assert_eq!(scalar(&mut a, "COUNTROWS(Descuento)").as_f64(), Some(5.0));
    assert_eq!(scalar(&mut a, "[Descuento Value]").as_f64(), Some(0.5));
    let q = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "name": "Descuento Value" }], "filters": [{ "table": "Descuento", "column": "Descuento", "values": [0.75] }] })).1;
    assert_eq!(q["rows"][0][0].as_f64(), Some(0.75));
    for bad in [json!({ "name": "x", "min": 5, "max": 1, "step": 1 }), json!({ "name": "x", "min": 0, "max": 1, "step": 0 }), json!({ "name": "", "min": 0, "max": 1, "step": 1 }), json!({ "name": "x", "min": 0, "max": 1e12, "step": 1 })] {
        assert_eq!(call(&mut a, "POST", "/api/parameter/whatif", bad).0, 400);
    }
}

#[test]
fn sort_by_rejects_non_one_to_one_keys_and_series_are_rounded() {
    let mut a = App::new();
    csv(&mut a, "F", "mes;n;trim\nenero;1;T1\nfebrero;2;T1\nabril;4;T2\n");
    // trim -> n is not 1:1 (T1 has two keys); mes -> n is
    assert_eq!(call(&mut a, "POST", "/api/sortby", json!({ "table": "F", "column": "trim", "by": "n" })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/sortby", json!({ "table": "F", "column": "n", "by": "trim" })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/sortby", json!({ "table": "F", "column": "mes", "by": "n" })).0, 200);
    // GENERATESERIES accumulates no float error: 0.1 steps give exactly 0.3
    let (st, r) = call(&mut a, "POST", "/api/dax", json!({ "query": "EVALUATE GENERATESERIES(0, 1, 0.1)" }));
    assert_eq!(st, 200, "{r}");
    let rows = r["results"][0]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 11);
    assert_eq!(rows[3][0], json!(0.3));
    // new summarize options reach the well aggregations
    let mut q = |agg: &str| call(&mut a, "POST", "/api/query", json!({ "groups": [], "measures": [{ "agg": agg, "table": "F", "column": "n" }] }));
    assert_eq!(q("MEDIAN").1["rows"][0][0], json!(2.0));
    assert_eq!(q("STDEV").0, 200);
    assert_eq!(q("VAR").0, 200);
    assert_eq!(q("FIRST").0, 200);
    assert_eq!(q("LAST").0, 200);
    assert_eq!(q("BOGUS").0, 400);
}

#[test]
fn parameter_options_follow_desktop_names_formats_and_defaults() {
    let mut a = App::new();
    // Desktop es-ES (notes/14): «Valor de X», no default argument when empty, integer format "0", fixed decimal is CURRENCY
    let (st, m) = call(&mut a, "POST", "/api/parameter/whatif", json!({ "name": "Parámetro", "type": "int", "measure": "Valor de Parámetro", "min": 0, "max": 20, "step": 1 }));
    assert_eq!(st, 200, "{m}");
    assert_eq!(scalar(&mut a, "COUNTROWS('Parámetro')").as_f64(), Some(21.0));
    assert!(scalar(&mut a, "[Valor de Parámetro]").is_null() || scalar(&mut a, "[Valor de Parámetro]").as_f64().is_none());
    assert_eq!(m["meta"]["measures"]["Valor de Parámetro"]["fmt"]["s"], "0");
    assert_eq!(m["meta"]["whatif"]["Parámetro"]["type"], "int");
    let (st, _) = call(&mut a, "POST", "/api/parameter/whatif", json!({ "name": "Fijo", "type": "fixed", "measure": "Valor de Fijo", "min": 0, "max": 20, "step": 1, "default": 5 }));
    assert_eq!(st, 200);
    assert_eq!(scalar(&mut a, "COUNTROWS(Fijo)").as_f64(), Some(21.0));
    assert_eq!(scalar(&mut a, "[Valor de Fijo]").as_f64(), Some(5.0));
    // decimal 0.1 steps: the filter value 0.3 matches the generated row
    call(&mut a, "POST", "/api/parameter/whatif", json!({ "name": "Descuento", "type": "float", "measure": "Valor de Descuento", "min": 0, "max": 1, "step": 0.1, "default": 0.5 }));
    let q = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "name": "Valor de Descuento" }], "filters": [{ "table": "Descuento", "column": "Descuento", "values": [0.3] }] })).1;
    assert_eq!(q["rows"][0][0].as_f64(), Some(0.3));
    // field parameter helper columns come out as «Campos» / «Orden», hidden, and still drive the query
    let mut b = App::new();
    csv(&mut b, "S", "cat;ventas;costo\nx;10;4\ny;20;5\n");
    let (st, r) = call(&mut b, "POST", "/api/parameter/fields", json!({ "name": "Medidas", "fields_name": "Medidas Campos", "order_name": "Medidas Orden", "fields": [{ "label": "Costo", "ref": "'S'[costo]" }, { "label": "Ventas", "ref": "'S'[ventas]" }] }));
    assert_eq!(st, 200, "{r}");
    let (_, t) = call(&mut b, "GET", "/api/table?name=Medidas", Value::Null);
    assert_eq!(t["columns"], json!(["Medidas", "Medidas Campos", "Medidas Orden"]));
    assert_eq!(r["meta"]["cols"]["Medidas[Medidas Campos]"]["hidden"], true);
    assert_eq!(r["meta"]["cols"]["Medidas[Medidas Orden]"]["fmt"]["s"], "0");
    let q = call(&mut b, "POST", "/api/query", json!({ "groups": [["S", "cat"]], "measures": [{ "param": "Medidas" }] })).1;
    assert_eq!(q["columns"], json!(["cat", "Costo", "Ventas"]));
    // same query driven by a group on the display column
    let g = call(&mut b, "POST", "/api/query", json!({ "groups": [["Medidas", "Medidas"]], "measures": [{ "agg": "SUM", "table": "S", "column": "ventas" }] })).1;
    assert!(g["columns"].is_array());
}

#[test]
fn raw_group_on_a_field_parameter_lists_its_labels() {
    let mut a = App::new();
    csv(&mut a, "S", "cat;ventas;costo\nx;10;4\ny;20;5\n");
    call(&mut a, "POST", "/api/parameter/fields", json!({ "name": "M", "fields": [{ "label": "Costo", "ref": "'S'[costo]" }, { "label": "Ventas", "ref": "'S'[ventas]" }] }));
    let q = call(&mut a, "POST", "/api/query", json!({ "groups": [["M", "M"]], "measures": [], "param_raw": true })).1;
    assert_eq!(q["rows"].as_array().unwrap().iter().map(|r| r[0].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["Costo", "Ventas"]);
}
