use binam::{parse_csv, App};
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn sample() -> App {
    let mut a = App::new();
    a.load_sample();
    a
}

#[test]
fn auto_relationships_require_a_unique_matching_dimension() {
    let mut a = App::new();
    a.open_project(&json!({"tables":{
        "Ventas":{"columns":[{"name":"IdProducto","values":[1,2,1]},{"name":"IdCliente","values":[3,3,4]}]},
        "Productos":{"columns":[{"name":"IdProducto","values":[1,2]}]},
        "Clientes":{"columns":[{"name":"IdCliente","values":[3,4]}]}
    },"measures":{},"relationships":[]})).unwrap();
    for _ in 0..2 {
        let (code, model) = call(&mut a, "POST", "/api/queries/refresh", json!({"newExcelTables":["Ventas"]}));
        assert_eq!(code, 200);
        assert_eq!(model["relationships"].as_array().unwrap().len(), 2);
    }
}

#[test]
fn auto_relationships_never_leave_two_active_paths() {
    let ventas = json!({"columns":[{"name":"IdCliente","values":[1,1,2,2]},{"name":"IdTienda","values":[10,20,10,20]},{"name":"Importe","values":[100,200,300,400]}]});
    let clientes = json!({"columns":[{"name":"IdCliente","values":[1,2,3]},{"name":"IdTienda","values":[10,20,20]}]});
    let tiendas = json!({"columns":[{"name":"IdTienda","values":[10,20]}]});
    // the names change the order in which the tables are examined
    for (v, c, t) in [("Ventas", "Clientes", "Tiendas"), ("A", "B", "C"), ("C", "A", "B"), ("B", "C", "A")] {
        let mut a = App::new();
        a.open_project(&json!({"tables":{v:ventas, c:clientes, t:tiendas},"measures":{},"relationships":[]})).unwrap();
        let (code, model) = call(&mut a, "POST", "/api/queries/refresh", json!({"newExcelTables":[v, c, t]}));
        assert_eq!(code, 200);
        let rels = model["relationships"].as_array().unwrap();
        assert_eq!(rels.len(), 3);
        let inactive: Vec<_> = rels.iter().filter(|r| r["active"] == false).collect();
        assert_eq!(inactive.len(), 1, "{rels:?}");
        assert_eq!((&inactive[0]["from"][0], &inactive[0]["to"][0]), (&json!(c), &json!(t)));
        let (_, r) = call(&mut a, "POST", "/api/query", json!({"groups":[[t,"IdTienda"]],"measures":[{"dax":format!("SUM({v}[Importe])"),"label":"v","home":v}],"filters":[]}));
        assert_eq!(r["rows"], json!([[10.0, 400.0], [20.0, 600.0]]));
    }
}

#[test]
fn auto_relationships_skip_duplicate_keys_and_several_candidates() {
    let mut a = App::new();
    a.open_project(&json!({"tables":{
        "Ventas":{"columns":[{"name":"IdProducto","values":[1,2,1]},{"name":"IdCliente","values":[3,3,4]}]},
        "Productos":{"columns":[{"name":"IdProducto","values":[1,2,2]}]},
        "Clientes":{"columns":[{"name":"IdCliente","values":[3,4]}]},
        "ClientesCopia":{"columns":[{"name":"IdCliente","values":[3,4]}]}
    },"measures":{},"relationships":[]})).unwrap();
    let (code, model) = call(&mut a, "POST", "/api/queries/refresh", json!({"newExcelTables":["Ventas"]}));
    assert_eq!(code, 200);
    assert_eq!(model["relationships"], json!([]));
}

#[test]
fn serves_the_front_end() {
    let mut a = App::new();
    for (path, needle) in [("/", "<title>Binam Data</title>"), ("/app.js", "Binam Data front end"), ("/charts.js", "Binam Data visuals"), ("/viz.js", "Binam Data renderers"), ("/dax.js", "DAX query view"), ("/daxcat.js", "Binam Data DAX catalog"), ("/suggest.js", "Binam Data suggestions"), ("/pq.js", "Power Query view"), ("/shell.js", "Binam Data shell"), ("/icons.js", "Binam Data icons"), ("/fmtval.js", "DAX FORMAT / formatString engine"), ("/style.css", "--accent"), ("/pq.css", "Power Query editor styles")] {
        let r = a.handle("GET", path, b"");
        assert_eq!(r.status, 200, "{path}");
        assert!(String::from_utf8(r.body).unwrap().contains(needle), "{path}");
    }
    assert_eq!(a.handle("GET", "/nope", b"").status, 404);
}

#[test]
fn sample_model_and_totals() {
    let mut a = sample();
    let (st, m) = call(&mut a, "GET", "/api/model", Value::Null);
    assert_eq!(st, 200);
    assert_eq!(m["tables"].as_array().unwrap().len(), 4);
    assert_eq!(m["relationships"].as_array().unwrap().len(), 3);
    assert!(m["measures"].as_array().unwrap().len() >= 9);
    // card: total sales is positive and equals the sum of the per-category bars
    let (_, total) = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "name": "Ventas" }] }));
    let t = total["rows"][0][0].as_f64().unwrap();
    assert!(t > 100_000.0, "total {t}");
    let (_, bars) = call(&mut a, "POST", "/api/query", json!({ "groups": [["Productos", "Categoria"]], "measures": [{ "name": "Ventas" }] }));
    let sum: f64 = bars["rows"].as_array().unwrap().iter().map(|r| r[1].as_f64().unwrap()).sum();
    assert!((sum - t).abs() < 1e-6 * t, "{sum} vs {t}");
    assert_eq!(bars["rows"].as_array().unwrap().len(), 3);
}

#[test]
fn filters_cross_relationships_and_slicers() {
    let mut a = sample();
    let q = |a: &mut App, filters: Value| call(a, "POST", "/api/query", json!({ "measures": [{ "name": "Ventas" }, { "name": "Pedidos" }], "filters": filters })).1["rows"][0].clone();
    let all = q(&mut a, json!([]));
    let es = q(&mut a, json!([{ "table": "Clientes", "column": "Pais", "values": ["España"] }]));
    let es_bikes = q(&mut a, json!([{ "table": "Clientes", "column": "Pais", "values": ["España"] }, { "table": "Productos", "column": "Categoria", "values": ["Bicicletas"] }]));
    assert!(es[1].as_f64().unwrap() < all[1].as_f64().unwrap());
    assert!(es_bikes[1].as_f64().unwrap() < es[1].as_f64().unwrap());
    // a filter on a dimension that matches nothing gives blank, not an error
    let none = q(&mut a, json!([{ "table": "Clientes", "column": "Pais", "values": ["Atlantida"] }]));
    assert!(none[0].is_null());
}

#[test]
fn aggregations_and_errors() {
    let mut a = sample();
    let (_, r) = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "agg": "SUM", "table": "Ventas", "column": "Cantidad" }, { "agg": "DISTINCTCOUNT", "table": "Ventas", "column": "ClienteID", "label": "Clientes" }] }));
    assert!(r["rows"][0][0].as_f64().unwrap() > 4000.0);
    assert_eq!(r["columns"][1], "Clientes");
    let (st, e) = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "name": "No existe" }] }));
    assert_eq!(st, 400);
    assert!(e["error"].as_str().unwrap().contains("No existe"));
    let (st, _) = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "agg": "DROP", "table": "Ventas", "column": "Cantidad" }] }));
    assert_eq!(st, 400);
}

#[test]
fn measures_can_be_validated_saved_and_used() {
    let mut a = sample();
    let (_, v) = call(&mut a, "POST", "/api/measures/validate", json!({ "home": "Ventas", "expression": "SUM(Ventas[Cantidad]) * 2" }));
    assert_eq!(v["ok"], true);
    let (_, v) = call(&mut a, "POST", "/api/measures/validate", json!({ "home": "Ventas", "expression": "SUM(Ventas[Nada])" }));
    assert_eq!(v["ok"], false);
    let (st, _) = call(&mut a, "POST", "/api/measures", json!({ "name": "Doble", "home": "Ventas", "expression": "SUM(Ventas[Cantidad]) * 2" }));
    assert_eq!(st, 200);
    let (_, r) = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "name": "Doble" }, { "agg": "SUM", "table": "Ventas", "column": "Cantidad" }] }));
    assert_eq!(r["rows"][0][0].as_f64().unwrap(), 2.0 * r["rows"][0][1].as_f64().unwrap());
    assert_eq!(call(&mut a, "POST", "/api/measures", json!({ "name": "Mala", "home": "Ventas", "expression": "SUM(" })).0, 400);
    let (_, m) = call(&mut a, "DELETE", "/api/measures?name=Doble", Value::Null);
    assert!(!m["measures"].as_array().unwrap().iter().any(|x| x["name"] == "Doble"));
}

#[test]
fn csv_import_infers_types_and_builds_a_model() {
    let cols = parse_csv("\u{feff}Región;Unidades;Fecha;Nota\nNorte;10;2024-01-05;\"con; punto y coma\"\nSur;7,5;2024-01-06;\nSur;3;2024-02-01;x\n").unwrap();
    assert_eq!(cols.len(), 4);
    assert_eq!(cols[0].0, "Región");
    let mut a = App::new();
    let csv = "Region,Unidades,Fecha\nNorte,10,2024-01-05\nSur,5,2024-01-06\nSur,3,2024-02-01\n";
    let r = a.handle("POST", "/api/import/csv?name=Mis%20datos", csv.as_bytes());
    assert_eq!(r.status, 200);
    let m: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(m["tables"][0]["name"], "Mis datos");
    assert_eq!(m["tables"][0]["columns"][1]["type"], "number");
    assert_eq!(m["tables"][0]["columns"][2]["type"], "date");
    let (_, q) = call(&mut a, "POST", "/api/query", json!({ "groups": [["Mis datos", "Region"]], "measures": [{ "agg": "SUM", "table": "Mis datos", "column": "Unidades" }] }));
    assert_eq!(q["rows"], json!([["Norte", 10.0], ["Sur", 8.0]]));
    assert_eq!(a.handle("POST", "/api/import/csv?name=x", b"").status, 400);
}

#[test]
fn relationships_can_be_added_and_removed() {
    let mut a = App::new();
    a.handle("POST", "/api/import/csv?name=Dim", b"id,nombre\n1,a\n2,b\n");
    a.handle("POST", "/api/import/csv?name=Hechos", b"id,valor\n1,10\n1,5\n2,7\n");
    assert_eq!(call(&mut a, "POST", "/api/relationships", json!({ "from": ["Hechos", "id"], "to": ["Dim", "nope"] })).0, 400);
    let (st, m) = call(&mut a, "POST", "/api/relationships", json!({ "from": ["Hechos", "id"], "to": ["Dim", "id"] }));
    assert_eq!(st, 200);
    assert_eq!(m["relationships"].as_array().unwrap().len(), 1);
    let (_, q) = call(&mut a, "POST", "/api/query", json!({ "groups": [["Dim", "nombre"]], "measures": [{ "agg": "SUM", "table": "Hechos", "column": "valor" }] }));
    assert_eq!(q["rows"], json!([["a", 15.0], ["b", 7.0]]));
    let (_, m) = call(&mut a, "DELETE", "/api/relationships?i=0", Value::Null);
    assert!(m["relationships"].as_array().unwrap().is_empty());
}

#[test]
fn edit_relationship_cross_filter_both_and_meta_roundtrip() {
    let mut a = App::new();
    a.handle("POST", "/api/import/csv?name=Dim", b"id,nombre\n1,a\n2,b\n");
    a.handle("POST", "/api/import/csv?name=Hechos", b"id,valor\n1,10\n1,5\n2,7\n");
    call(&mut a, "POST", "/api/relationships", json!({ "from": ["Hechos", "id"], "to": ["Dim", "id"] }));
    let q = json!({ "groups": [["Dim", "nombre"]], "measures": [{ "agg": "COUNT", "table": "Dim", "column": "id" }], "filters": [{ "table": "Hechos", "column": "valor", "values": [7] }] });
    // single direction: a filter on the many side does not reach the one side
    assert_eq!(call(&mut a, "POST", "/api/query", q.clone()).1["rows"].as_array().unwrap().len(), 2);
    let (st, m) = call(&mut a, "PUT", "/api/relationships", json!({ "i": 0, "from": ["Hechos", "id"], "to": ["Dim", "id"], "active": true, "both": true }));
    assert_eq!(st, 200);
    assert_eq!(m["relationships"][0]["both"], true);
    assert_eq!(call(&mut a, "POST", "/api/query", q.clone()).1["rows"], json!([["b", 1.0]]));
    // inactive relationship stops filtering; bad column is rejected
    call(&mut a, "PUT", "/api/relationships", json!({ "i": 0, "from": ["Hechos", "id"], "to": ["Dim", "id"], "active": false, "both": true }));
    assert_eq!(call(&mut a, "POST", "/api/query", q).1["rows"].as_array().unwrap().len(), 2);
    assert_eq!(call(&mut a, "PUT", "/api/relationships", json!({ "i": 0, "from": ["Hechos", "x"], "to": ["Dim", "id"] })).0, 400);
    // editor metadata (layouts, cardinality, hidden, formats) is saved with the project
    let meta = json!({ "pos": { "Dim": [10, 20] }, "layouts": [{ "name": "Mi vista", "tables": ["Dim"] }], "cols": { "Dim[id]": { "hidden": true } }, "rels": {} });
    assert_eq!(call(&mut a, "PUT", "/api/meta", meta.clone()).1["meta"], meta);
    let (_, project) = call(&mut a, "GET", "/api/project", Value::Null);
    assert_eq!(project["meta"], meta);
    assert_eq!(project["relationships"][0]["both"], true);
    let mut b = App::new();
    call(&mut b, "POST", "/api/project", project);
    assert_eq!(call(&mut b, "GET", "/api/model", Value::Null).1["meta"], meta);
    assert_eq!(call(&mut b, "GET", "/api/model", Value::Null).1["relationships"][0]["both"], true);
}

#[test]
fn calculated_column_table_and_dax_check() {
    let mut a = App::new();
    a.handle("POST", "/api/import/csv?name=Hechos", b"id,valor\n1,10\n1,5\n2,7\n");
    let (st, m) = call(&mut a, "POST", "/api/calc/column", json!({ "table": "Hechos", "name": "Doble", "expression": "Hechos[valor] * 2" }));
    assert_eq!(st, 200, "{m}");
    let (_, t) = call(&mut a, "GET", "/api/table?name=Hechos", Value::Null);
    assert_eq!(t["columns"], json!(["id", "valor", "Doble"]));
    assert_eq!(t["rows"][2], json!([2.0, 7.0, 14.0]));
    assert_eq!(call(&mut a, "POST", "/api/calc/column", json!({ "table": "Hechos", "name": "Mal", "expression": "Hechos[nada] +" })).0, 400);
    let (st, _) = call(&mut a, "POST", "/api/calc/table", json!({ "name": "Ids", "expression": "DISTINCT(Hechos[id])" }));
    assert_eq!(st, 200);
    let (_, t) = call(&mut a, "GET", "/api/table?name=Ids", Value::Null);
    assert_eq!(t["columns"], json!(["id"]));
    assert_eq!(t["total"], 2);
    assert_eq!(call(&mut a, "POST", "/api/dax/check", json!({ "query": "SUM(Hechos[valor])" })).1["ok"], true);
    let bad = call(&mut a, "POST", "/api/dax/check", json!({ "query": "SUM(Hechos[valor]" })).1;
    assert_eq!(bad["ok"], false);
    assert!(bad["error"].as_str().unwrap().contains("expected"));
    assert_eq!(call(&mut a, "POST", "/api/dax/check", json!({ "query": "EVALUATE Hechos", "kind": "query" })).1["ok"], true);
    assert_eq!(a.handle("GET", "/model.js", b"").status, 200);
}

#[test]
fn project_roundtrip_keeps_model_measures_and_report() {
    let mut a = sample();
    call(&mut a, "PUT", "/api/report", json!({ "title": "Mi informe", "pages": [{ "id": "x", "name": "Solo una", "visuals": [] }] }));
    let (_, project) = call(&mut a, "GET", "/api/project", Value::Null);
    assert_eq!(project["name"], "Mi informe");
    let before = call(&mut a, "POST", "/api/query", json!({ "groups": [["Clientes", "Pais"]], "measures": [{ "name": "Margen %" }, { "name": "Ventas año anterior" }] })).1;
    let mut b = App::new();
    let (st, _) = call(&mut b, "POST", "/api/project", project);
    assert_eq!(st, 200);
    let after = call(&mut b, "POST", "/api/query", json!({ "groups": [["Clientes", "Pais"]], "measures": [{ "name": "Margen %" }, { "name": "Ventas año anterior" }] })).1;
    assert_eq!(before, after);
    assert_eq!(call(&mut b, "GET", "/api/report", Value::Null).1["pages"][0]["name"], "Solo una");
    assert_eq!(call(&mut b, "POST", "/api/project", json!({ "nada": 1 })).0, 400);
}

#[test]
fn time_intelligence_measure_works_in_the_app() {
    let mut a = sample();
    let (_, r) = call(&mut a, "POST", "/api/query", json!({ "groups": [["Calendario", "Año"]], "measures": [{ "name": "Ventas" }, { "name": "Ventas año anterior" }, { "name": "Crecimiento %" }] }));
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    // 2024 compares with 2023; 2023 has no previous year
    assert!(rows[0][2].is_null());
    let (v24, py24) = (rows[1][1].as_f64().unwrap(), rows[1][2].as_f64().unwrap());
    assert!((py24 - rows[0][1].as_f64().unwrap()).abs() < 1e-6 * py24);
    assert!((rows[1][3].as_f64().unwrap() - (v24 - py24) / py24).abs() < 1e-9);
}

#[test]
fn dax_queries_run_with_define_order_by_and_start_at() {
    let mut a = sample();
    let q = "DEFINE MEASURE Ventas[Doble] = [Ventas] * 2 EVALUATE SUMMARIZECOLUMNS(Productos[Categoria], \"d\", [Doble], \"v\", [Ventas]) ORDER BY [v] DESC";
    let (st, r) = call(&mut a, "POST", "/api/dax", json!({ "query": q }));
    assert_eq!(st, 200, "{r}");
    let t = &r["results"][0];
    assert_eq!(t["columns"], json!(["Productos[Categoria]", "[d]", "[v]"]));
    let rows = t["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][0], "Bicicletas");
    assert!((rows[0][1].as_f64().unwrap() - 2.0 * rows[0][2].as_f64().unwrap()).abs() < 1e-6);
    // the temporary measure does not stay in the model
    assert!(!call(&mut a, "GET", "/api/model", Value::Null).1["measures"].as_array().unwrap().iter().any(|m| m["name"] == "Doble"));
    let (_, r) = call(&mut a, "POST", "/api/dax", json!({ "query": "EVALUATE VALUES(Calendario[Año]) ORDER BY Calendario[Año] START AT 2024" }));
    assert_eq!(r["results"][0]["rows"], json!([[2024.0]]));
    let (st, e) = call(&mut a, "POST", "/api/dax", json!({ "query": "EVALUATE NoExiste()" }));
    assert_eq!(st, 400);
    assert!(e["error"].as_str().unwrap().contains("NOEXISTE"));
    assert_eq!(call(&mut a, "POST", "/api/dax", json!({ "query": "SELECT 1" })).0, 400);
}

#[test]
fn power_query_runs_loads_refreshes_and_saves() {
    let mut a = App::new();
    let m1 = "let Source = Csv.Document(Text.ToBinary(\"a,b#(lf)1,2#(lf)3,4\")), H = Table.PromoteHeaders(Source), T = Table.TransformColumnTypes(H, {{\"a\", Int64.Type}, {\"b\", Int64.Type}}) in T";
    let (st, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": m1 }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["columns"], json!(["a", "b"]));
    assert_eq!(r["total"], 2);
    assert_eq!(r["steps"], json!(["Source", "H", "T"]));
    // a step preview shows the state at that step (text before the type change)
    let (_, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": m1, "step": "H" }));
    assert_eq!(r["rows"][0], json!(["1", "2"]));
    // load into the model, then a second query that refers to the first by name
    let (st, m) = call(&mut a, "POST", "/api/queries", json!({ "name": "Datos", "m": m1, "load": true }));
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["tables"][0]["name"], "Datos");
    assert_eq!(m["tables"][0]["columns"][0]["type"], "number");
    let m2 = "Table.AddColumn(Datos, \"c\", each [a] + [b])";
    let (st, m) = call(&mut a, "POST", "/api/queries", json!({ "name": "Suma", "m": m2, "load": true }));
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["tables"].as_array().unwrap().len(), 2);
    assert_eq!(m["queries"].as_array().unwrap().len(), 2);
    // DAX sees the loaded table
    let (_, d) = call(&mut a, "POST", "/api/dax", json!({ "query": "EVALUATE ROW(\"t\", SUM(Suma[c]))" }));
    assert_eq!(d["results"][0]["rows"][0][0], 10.0);
    // refresh re-runs everything; an M error is reported
    assert_eq!(call(&mut a, "POST", "/api/queries/refresh", Value::Null).0, 200);
    let (st, e) = call(&mut a, "POST", "/api/m/run", json!({ "m": "let x = 1/\"a\" in x" }));
    assert_eq!(st, 400);
    assert!(e["error"].as_str().unwrap().contains("Expression.Error"));
    assert_eq!(call(&mut a, "POST", "/api/m/run", json!({ "m": "File.Contents(\"x\")" })).0, 400);
    // queries travel with the project
    let (_, p) = call(&mut a, "GET", "/api/project", Value::Null);
    let mut b = App::new();
    assert_eq!(call(&mut b, "POST", "/api/project", p).0, 200);
    assert_eq!(b.queries.len(), 2);
}

#[test]
fn m_preview_reports_kinds_errors_and_step_status() {
    let mut a = App::new();
    let m = "let
    Origen = #table({\"A\", \"B\", \"C\"}, {{1, \"x\", #date(2024, 1, 5)}, {2.5, null, #date(2024, 2, 1)}}),
    Tipos = Table.TransformColumnTypes(Origen, {{\"A\", type number}}),
    Mal = Table.RemoveColumns(Tipos, {\"Z\"}),
    Cel = Table.AddColumn(Tipos, \"E\", each error \"boom\")
in
    Cel";
    let (st, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": m, "step": "Tipos", "limit": 1 }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["columns"], json!(["A", "B", "C"]));
    assert_eq!(r["total"], 2);
    assert_eq!(r["rows"].as_array().unwrap().len(), 1);
    assert_eq!(r["kinds"], json!(["number", "text", "date"]));
    assert_eq!(r["types"][0], "nullable number");
    assert_eq!(r["types"][1], "any");
    assert_eq!(r["rows"][0][2], "2024-01-05");
    let (st, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": m }));
    assert!(st == 400 && r["error"].as_str().unwrap().contains("boom") || r["rows"][0][3]["error"] == "boom", "{r}");
    // per-step status: the failing step carries its message, the others their size
    let (st, s) = call(&mut a, "POST", "/api/m/steps", json!({ "m": m, "steps": ["Origen", "Tipos", "Mal"] }));
    assert_eq!(st, 200);
    assert_eq!(s["steps"][0]["total"], 2);
    assert_eq!(s["steps"][1]["columns"], 3);
    assert!(s["steps"][2]["error"].as_str().unwrap().contains("'Z'"), "{s}");
    // working copies sent by the editor are in scope for references and replace the saved ones
    let (_, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": "let
    Origen = Otra
in
    Origen", "queries": [{ "name": "Otra", "m": "#table({\"X\"}, {{1}, {2}, {3}})" }] }));
    assert_eq!(r["total"], 3);
}

#[test]
fn parameter_queries_are_not_loaded_and_group_survives_the_project() {
    let mut a = App::new();
    let (_, r) = call(&mut a, "POST", "/api/m/run", json!({ "m": "2025 meta [IsParameterQuery=true, Type=\"Number\", IsParameterQueryRequired=true]" }));
    assert_eq!(r["columns"], json!(["Value"]));
    assert_eq!(r["rows"][0][0], 2025.0);
    let q = |name: &str, m: &str, extra: Value| {
        let mut j = json!({ "name": name, "m": m, "load": true });
        j.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        j
    };
    call(&mut a, "POST", "/api/queries", q("Anio", "2025 meta [IsParameterQuery=true, Type=\"Number\"]", json!({ "group": "Parámetros" })));
    call(&mut a, "POST", "/api/queries", q("Datos", "#table({\"A\"}, {{1}, {2}})", json!({ "group": "Hechos" })));
    let (_, m) = call(&mut a, "POST", "/api/queries", q("Aux", "#table({\"B\"}, {{1}})", json!({ "noload": true })));
    let names: Vec<&str> = m["tables"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["Datos"], "only the enabled, non-parameter query becomes a table");
    assert_eq!(m["queries"][1]["group"], "Hechos");
    assert_eq!(m["queries"][2]["noload"], true);
    call(&mut a, "POST", "/api/queries/refresh", Value::Null);
    let (_, project) = call(&mut a, "GET", "/api/project", Value::Null);
    let mut b = App::new();
    call(&mut b, "POST", "/api/project", project);
    assert_eq!(b.queries.len(), 3);
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    assert_eq!(m["queries"][0]["group"], "Parámetros");
}

const GALLERY_TYPES: [&str; 26] = [
    "slicer", "card", "kpi", "gauge", "multicard", "bar", "stackbar", "pctbar", "column", "stackcol", "pctcol", "line", "area", "stackarea", "combo", "combostack", "ribbon", "waterfall", "funnel", "scatter", "pie", "donut", "treemap", "matrix", "table", "map",
];

#[test]
fn visual_format_round_trips_through_the_project_file() {
    let mut a = sample();
    let format = json!({
        "title": { "text": "Mi título", "color": "#ff0000", "size": 16 },
        "labels": { "show": true, "fontSize": 12 },
        "legend": { "position": "top", "show": false },
        "yAxis": { "start": 0, "end": 100, "showTitle": true, "titleText": "Euros" },
        "colors": { "palette": "fria", "byName": { "Bicicletas": "#123456" } },
        "a_avg": { "show": true, "color": "#00aa00" },
        "numbers": { "num": "eur", "units": "k", "decimals": "1" }
    });
    let visual = json!({ "id": "v1", "type": "column", "x": 0, "y": 0, "w": 9, "h": 8,
        "fields": { "groups": [{ "table": "Productos", "column": "Categoria" }], "series": [], "values": [{ "type": "measure", "name": "Ventas" }] },
        "format": format, "filters": [], "interactions": { "mode": "filter" } });
    let (st, _) = call(&mut a, "PUT", "/api/report", json!({ "title": "R", "pages": [{ "id": "p", "name": "P", "visuals": [visual.clone()] }] }));
    assert_eq!(st, 200);
    // save -> open -> same format
    let (_, project) = call(&mut a, "GET", "/api/project", Value::Null);
    assert_eq!(project["report"]["pages"][0]["visuals"][0]["format"], format);
    let mut b = App::new();
    assert_eq!(call(&mut b, "POST", "/api/project", project).0, 200);
    let (_, report) = call(&mut b, "GET", "/api/report", Value::Null);
    assert_eq!(report["pages"][0]["visuals"][0], visual);
    // and a second save -> open keeps it byte for byte
    let (_, again) = call(&mut b, "GET", "/api/project", Value::Null);
    assert_eq!(again["report"], report);
}

#[test]
fn sample_gallery_shows_every_visual_type_with_real_data() {
    let mut a = sample();
    let (_, report) = call(&mut a, "GET", "/api/report", Value::Null);
    let page = report["pages"].as_array().unwrap().iter().find(|p| p["name"] == "Galería").expect("Galería page");
    let visuals = page["visuals"].as_array().unwrap();
    for t in GALLERY_TYPES.iter() {
        assert!(visuals.iter().any(|v| v["type"] == *t), "Galería lacks {t}");
    }
    let mut styles = std::collections::BTreeSet::new();
    for v in visuals {
        assert!(v["format"]["title"]["text"].as_str().is_some_and(|s| !s.is_empty()), "{} has a title in format", v["id"]);
        assert!(v["filters"].is_array() && v["interactions"].is_object(), "{} follows the contract", v["id"]);
        if v["type"] == "slicer" {
            styles.insert(v["format"]["slicer"]["style"].as_str().unwrap_or("list").to_string());
        }
        // the wells of every visual produce rows from the engine
        let list = |k: &str| v["fields"][k].as_array().cloned().unwrap_or_default();
        let groups: Vec<Value> = list("groups").iter().chain(list("series").iter()).map(|f| json!([f["table"], f["column"]])).collect();
        let measures: Vec<Value> = ["values", "y2", "x", "y", "size", "target"].iter().flat_map(|k| list(k)).map(|f| json!({ "name": f["name"] })).collect();
        let (st, r) = call(&mut a, "POST", "/api/query", json!({ "groups": groups, "measures": measures, "limit": 50 }));
        assert_eq!(st, 200, "{} {r}", v["id"]);
        assert!(!r["rows"].as_array().unwrap().is_empty(), "{} returns data", v["id"]);
    }
    assert_eq!(styles.len(), 4, "slicer styles in the gallery: {styles:?}");
    // the waterfall measure has increases and decreases
    let (_, r) = call(&mut a, "POST", "/api/query", json!({ "groups": [["Productos", "Subcategoria"]], "measures": [{ "name": "Margen vs promedio" }] }));
    let vals: Vec<f64> = r["rows"].as_array().unwrap().iter().map(|x| x[1].as_f64().unwrap()).collect();
    assert!(vals.iter().any(|x| *x > 0.0) && vals.iter().any(|x| *x < 0.0), "{vals:?}");
}

#[test]
fn advanced_and_top_n_filters_resolve_to_values() {
    let mut a = sample();
    let q = |a: &mut App, f: Value| call(a, "POST", "/api/query", json!({ "groups": [["Productos", "Producto"]], "measures": [{ "name": "Ventas" }], "filters": [f], "limit": 100 })).1;
    let all = call(&mut a, "POST", "/api/query", json!({ "groups": [["Productos", "Producto"]], "measures": [{ "name": "Ventas" }], "filters": [], "limit": 100 })).1;
    let n_all = all["rows"].as_array().unwrap().len();
    let top = q(&mut a, json!({ "table": "Productos", "column": "Producto", "kind": "topn", "n": 3, "dir": "top", "by": { "name": "Ventas" } }));
    assert_eq!(top["rows"].as_array().unwrap().len(), 3);
    let bottom = q(&mut a, json!({ "table": "Productos", "column": "Producto", "kind": "topn", "n": 2, "dir": "bottom", "by": { "name": "Ventas" } }));
    assert_eq!(bottom["rows"].as_array().unwrap().len(), 2);
    let none = q(&mut a, json!({ "table": "Productos", "column": "Producto", "kind": "adv", "logic": "and", "conds": [{ "op": "contains", "value": "~~no existe~~" }] }));
    assert_eq!(none["rows"].as_array().unwrap().len(), 0);
    let or = q(&mut a, json!({ "table": "Productos", "column": "Precio", "kind": "adv", "logic": "or", "conds": [{ "op": "lt", "value": 0 }, { "op": "ge", "value": 0 }] }));
    assert_eq!(or["rows"].as_array().unwrap().len(), n_all);
}

/// Medida rápida: las 10 medidas con DAX medido en Desktop 2.159 (notes/08-inicio-medido.md) sobre el modelo de ejemplo.
#[test]
fn quick_measures_with_measured_dax_evaluate() {
    let mut a = sample();
    let (v, q, c, f) = ("SUM('Ventas'[Descuento])", "SUM('Ventas'[Cantidad])", "'Productos'[Categoria]", "'Ventas'[Fecha]");
    let by = |func: &str| format!("{func}(\n    KEEPFILTERS(VALUES({c})),\n    CALCULATE({v})\n)");
    let cases: Vec<(&str, String)> = vec![
        ("Promedio de Descuento por Categoria", by("AVERAGEX")),
        ("desviación de Descuento por Categoria", by("VARX.P")),
        ("Descuento máx. por Categoria", by("MAXX")),
        ("Descuento mín. por Categoria", by("MINX")),
        ("Total acumulado de Cantidad en Fecha", format!("CALCULATE(\n    {q},\n    FILTER(\n        ALLSELECTED({f}),\n        ISONORAFTER({f}, MAX({f}), DESC)\n    )\n)")),
        ("Total de Cantidad para Categoria", format!("CALCULATE(\n    {q},\n    ALLSELECTED({c})\n)")),
        ("Cantidad más Descuento", format!("{q} + {v}")),
        ("Cantidad menos Descuento", format!("{q} - {v}")),
        ("Cantidad x Descuento", format!("{q} * {v}")),
        ("Cantidad dividido por Descuento", format!("DIVIDE(\n    {q},\n    {v}\n)")),
    ];
    for (name, expr) in &cases {
        let (st, e) = call(&mut a, "POST", "/api/measures", json!({ "name": name, "home": "Ventas", "expression": expr }));
        assert_eq!(st, 200, "{name}: {e}");
        let (st, r) = call(&mut a, "POST", "/api/dax", json!({ "query": format!("EVALUATE ROW(\"v\", [{name}])") }));
        assert_eq!(st, 200, "{name}: {r}");
        assert!(!r["results"][0]["rows"][0][0].is_null(), "{name} devolvió BLANK");
    }
}
