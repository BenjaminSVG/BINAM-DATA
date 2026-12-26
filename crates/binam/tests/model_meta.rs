//! Display folders, data categories, synonyms and marked date tables (notes/18-metadatos-modelo.md).
use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}
fn csv(app: &mut App, name: &str, text: &str) {
    assert_eq!(app.handle("POST", &format!("/api/import/csv?name={name}"), text.as_bytes()).status, 200);
}
fn dax(app: &mut App, q: &str) -> Value {
    let (st, r) = call(app, "POST", "/api/dax", json!({ "query": q }));
    assert_eq!(st, 200, "{q}: {r}");
    r["results"][0].clone()
}

const SALES: &str = "fecha;monto;ciudad;lat;cp\n2024-01-15;10;Madrid;40.4;28001\n2024-02-20;20;Lima;-12.0;15001\n2024-04-02;40;Madrid;40.4;28001\n";

fn app() -> App {
    let mut a = App::new();
    csv(&mut a, "V", SALES);
    a
}

#[test]
fn display_folder_is_normalised_persisted_and_roundtrips() {
    let mut a = app();
    let (st, m) = call(&mut a, "POST", "/api/displayfolder", json!({ "kind": "column", "table": "V", "name": "monto", "folder": "  Finanzas \\\\ Ingresos \\ ; Otra ;;" }));
    assert_eq!(st, 200);
    assert_eq!(m["meta"]["cols"]["V[monto]"]["folder"], "Finanzas\\Ingresos;Otra");
    // measure
    assert_eq!(call(&mut a, "POST", "/api/measures", json!({ "name": "Total", "home": "V", "expression": "SUM(V[monto])" })).0, 200);
    let (st, m) = call(&mut a, "POST", "/api/displayfolder", json!({ "kind": "measure", "name": "Total", "folder": "KPI" }));
    assert_eq!(st, 200);
    assert_eq!(m["meta"]["measures"]["Total"]["folder"], "KPI");
    // errors
    assert_eq!(call(&mut a, "POST", "/api/displayfolder", json!({ "kind": "column", "table": "V", "name": "nada", "folder": "x" })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/displayfolder", json!({ "kind": "measure", "name": "NoExiste", "folder": "x" })).0, 400);
    // survives the project document
    let (_, project) = call(&mut a, "GET", "/api/project", Value::Null);
    let mut b = App::new();
    assert_eq!(call(&mut b, "POST", "/api/project", project).0, 200);
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    assert_eq!(m["meta"]["cols"]["V[monto]"]["folder"], "Finanzas\\Ingresos;Otra");
    // an empty folder removes the property (and the empty entry)
    let (_, m) = call(&mut a, "POST", "/api/displayfolder", json!({ "kind": "measure", "name": "Total", "folder": " \\ " }));
    assert!(m["meta"]["measures"].get("Total").is_none());
}

#[test]
fn data_category_is_validated_by_type_and_reaches_info() {
    let mut a = app();
    let set = |a: &mut App, c: &str, cat: &str| call(a, "POST", "/api/datacategory", json!({ "table": "V", "name": c, "category": cat }));
    assert_eq!(set(&mut a, "ciudad", "City").0, 200);
    assert_eq!(set(&mut a, "ciudad", "Latitude").0, 400, "Latitude needs a number column");
    assert_eq!(set(&mut a, "lat", "Latitude").0, 200);
    assert_eq!(set(&mut a, "lat", "City").0, 400, "City needs a text column");
    assert_eq!(set(&mut a, "cp", "PostalCode").0, 200, "numeric postal codes are allowed");
    assert_eq!(set(&mut a, "fecha", "City").0, 400, "no category for dates");
    assert_eq!(set(&mut a, "ciudad", "Inventada").0, 400);
    assert_eq!(set(&mut a, "nada", "City").0, 400);
    let r = dax(&mut a, "EVALUATE SELECTCOLUMNS(FILTER(INFO.VIEW.COLUMNS(), [Table] = \"V\"), \"n\", [Name], \"c\", [DataCategory])");
    let rows: Vec<(String, String)> = r["rows"].as_array().unwrap().iter().map(|x| (x[0].as_str().unwrap_or("").into(), x[1].as_str().unwrap_or("").into())).collect();
    assert!(rows.contains(&("ciudad".into(), "City".into())), "{rows:?}");
    assert!(rows.contains(&("lat".into(), "Latitude".into())), "{rows:?}");
    assert!(rows.contains(&("monto".into(), "Regular".into())), "{rows:?}");
    // removing the category
    assert_eq!(set(&mut a, "ciudad", "").0, 200);
    let (_, m) = call(&mut a, "GET", "/api/model", Value::Null);
    assert!(m["meta"]["cols"]["V[ciudad]"].get("cat").is_none());
}

#[test]
fn synonyms_are_cleaned_and_stored_per_object() {
    let mut a = app();
    let (st, m) = call(&mut a, "POST", "/api/synonyms", json!({ "kind": "column", "table": "V", "name": "monto", "synonyms": " importe, Importe ,ventas,, " }));
    assert_eq!(st, 200);
    assert_eq!(m["meta"]["cols"]["V[monto]"]["syn"], json!(["importe", "ventas"]));
    let (_, m) = call(&mut a, "POST", "/api/synonyms", json!({ "kind": "table", "table": "V", "synonyms": ["pedidos"] }));
    assert_eq!(m["meta"]["tables"]["V"]["syn"], json!(["pedidos"]));
    let (_, m) = call(&mut a, "POST", "/api/synonyms", json!({ "kind": "column", "table": "V", "name": "monto", "synonyms": "" }));
    assert!(m["meta"]["cols"]["V[monto]"].get("syn").is_none());
}

#[test]
fn marked_date_table_is_validated_and_distinguished_by_the_engine() {
    let mut a = app();
    csv(&mut a, "D", "dia;n\n2024-01-01;1\n2024-01-02;2\n2024-01-03;3\n");
    csv(&mut a, "Dup", "dia\n2024-01-01\n2024-01-01\n");
    csv(&mut a, "Vac", "dia\n2024-01-01\n\n");
    let mark = |a: &mut App, t: &str, c: &str| call(a, "POST", "/api/datetable", json!({ "table": t, "column": c }));
    assert_eq!(mark(&mut a, "D", "n").0, 400, "not a date");
    assert_eq!(mark(&mut a, "Dup", "dia").0, 400, "duplicates");
    assert_eq!(mark(&mut a, "Vac", "dia").0, 400, "blanks");
    assert_eq!(mark(&mut a, "D", "nada").0, 400);
    let tables = |a: &mut App| dax(a, "EVALUATE SELECTCOLUMNS(INFO.VIEW.TABLES(), \"n\", [Name], \"c\", [DataCategory])");
    let cat = |t: &Value, n: &str| t["rows"].as_array().unwrap().iter().find(|r| r[0] == n).map(|r| r[1].clone()).unwrap();
    let t0 = tables(&mut a);
    assert!(cat(&t0, "D").is_null() || cat(&t0, "D") == "", "unmarked table has no category: {t0}");
    let (st, m) = mark(&mut a, "D", "dia");
    assert_eq!(st, 200);
    assert_eq!(m["meta"]["tables"]["D"]["date"], "dia");
    assert_eq!(cat(&tables(&mut a), "D"), "Time");
    let k = dax(&mut a, "EVALUATE SELECTCOLUMNS(FILTER(INFO.VIEW.COLUMNS(), [Table] = \"D\"), \"n\", [Name], \"k\", [IsKey])");
    let keys: Vec<(String, bool)> = k["rows"].as_array().unwrap().iter().map(|r| (r[0].as_str().unwrap_or("").into(), r[1].as_bool().unwrap_or(false))).collect();
    assert!(keys.contains(&("dia".into(), true)) && keys.contains(&("n".into(), false)), "{keys:?}");
    // other tables are untouched
    assert!(cat(&tables(&mut a), "V").is_null() || cat(&tables(&mut a), "V") == "");
    // unmark
    assert_eq!(call(&mut a, "DELETE", "/api/datetable?table=D", Value::Null).0, 200);
    let t1 = tables(&mut a);
    assert!(cat(&t1, "D").is_null() || cat(&t1, "D") == "", "{t1}");
    assert_eq!(call(&mut a, "DELETE", "/api/datetable?table=Nope", Value::Null).0, 400);
}

#[test]
fn info_returns_model_format_strings() {
    let mut a = app();
    assert_eq!(call(&mut a, "POST", "/api/measures", json!({ "name": "Total", "home": "V", "expression": "SUM(V[monto])" })).0, 200);
    let percent = "0.00%;-0.00%;0.00%";
    let mut project = call(&mut a, "GET", "/api/project", Value::Null).1;
    project["meta"]["cols"]["v[MONTO]"] = json!({
        "fmt": { "s": "#,0" }, "desc": "Importe", "folder": "Ventas", "sortby": "cp", "summarize": "sum"
    });
    project["meta"]["measures"]["TOTAL"] = json!({
        "fmt": { "s": percent }, "desc": "Total de ventas", "folder": "KPI", "hidden": true,
        "extra": { "formatStringDefinition": { "json": { "expression": "\"0.00%\"" } } }
    });
    project["meta"]["tables"]["V"] = json!({ "desc": "Ventas", "hidden": true });
    assert_eq!(call(&mut a, "POST", "/api/project", project).0, 200);
    for (info, name, format) in [("VIEW.MEASURES", "Total", percent), ("VIEW.COLUMNS", "monto", "#,0")] {
        let query = format!(r#"EVALUATE SELECTCOLUMNS(FILTER(INFO.{info}(), [Name] = "{name}"), "Format", [FormatString])"#);
        let r = dax(&mut a, &query);
        assert_eq!(r["rows"], json!([[format]]), "{info}");
        let (status, result) = call(&mut a, "POST", "/api/dax", json!({ "query": query, "user": "lector@example.com" }));
        assert_eq!(status, 200, "{result}");
        assert_eq!(result["results"][0]["rows"], json!([[format]]), "{info}");
    }
    let cols = dax(&mut a, r#"EVALUATE SELECTCOLUMNS(FILTER(INFO.VIEW.COLUMNS(), [Name] = "monto"), "D", [Description], "F", [DisplayFolder], "S", [SortByColumn], "A", [SummarizeBy])"#);
    assert_eq!(cols["rows"], json!([["Importe", "Ventas", "cp", "Sum"]]));
    let measures = dax(&mut a, r#"EVALUATE SELECTCOLUMNS(INFO.VIEW.MEASURES(), "D", [Description], "F", [DisplayFolder], "H", [IsHidden], "FS", [FormatStringDefinition])"#);
    assert_eq!(measures["rows"], json!([["Total de ventas", "KPI", true, "\"0.00%\""]]));
    let tables = dax(&mut a, r#"EVALUATE SELECTCOLUMNS(INFO.VIEW.TABLES(), "D", [Description], "H", [IsHidden])"#);
    assert_eq!(tables["rows"], json!([["Ventas", true]]));
    let unspecified = dax(&mut a, r#"EVALUATE SELECTCOLUMNS(FILTER(INFO.VIEW.COLUMNS(), [Name] = "ciudad"), "F", [FormatString])"#);
    assert_eq!(unspecified["rows"], json!([[null]]));
    assert_eq!(call(&mut a, "PUT", "/api/meta", json!({})).0, 200);
    let removed = dax(&mut a, r#"EVALUATE SELECTCOLUMNS(INFO.VIEW.MEASURES(), "F", [FormatString])"#);
    assert_eq!(removed["rows"], json!([[null]]));
}

#[test]
#[ignore = "requires the original Retail PBIX and the Binam Data converter"]
fn info_returns_retail_pbix_formats() {
    let path = std::env::var("BINAM_SAMPLE_B_PBIX").expect("set BINAM_SAMPLE_B_PBIX to la copia de la muestra B");
    let mut a = App::new();
    a.local = true;
    let imported = a.import_pbix(&path).unwrap();
    assert_ne!(imported["status"], "pending_confirmation", "{imported}");
    let measure = dax(&mut a, r#"EVALUATE SELECTCOLUMNS(FILTER(INFO.VIEW.MEASURES(), [Table] = "Sales" && [Name] = "Total Sales Variance %"), "F", [FormatString])"#);
    let format = &a.meta["measures"]["Total Sales Variance %"]["fmt"]["s"];
    assert_eq!(format, "0.00 %;-0.00 %;0.00 %");
    assert_eq!(measure["rows"], json!([[format]]));

    let columns = dax(&mut a, r#"EVALUATE SELECTCOLUMNS(INFO.VIEW.COLUMNS(), "T", [Table], "N", [Name], "F", [FormatString])"#);
    let rows = columns["rows"].as_array().unwrap();
    let mut formatted = 0;
    for row in rows {
        let key = format!("{}[{}]", row[0].as_str().unwrap(), row[1].as_str().unwrap());
        let expected = &a.meta["cols"][&key]["fmt"]["s"];
        assert_eq!(&row[2], expected, "{key}");
        formatted += usize::from(expected.is_string());
    }
    assert!(formatted > 0);
}
