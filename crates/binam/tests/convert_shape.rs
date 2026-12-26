//! Bridge test: the JSON written by `binam-data-convert import-model` (ext/dashcraft, a separate workspace)
//! has the shape Binam Data reads. `tests/data/convert_acme.json` is the schema-only output for the synthetic
//! Acme Outfitters example of ext/dashcraft/reference (no data rows; regenerate with
//! `binam-data-convert import-model reference/examples/acme-outfitters/AcmeOutfitters.pbip`).
//!
//! Tables arrive with their columns and empty `values`. `Model::from_case` takes `columns[].values` as
//! optional (`map_or(vec![], ..)`), so a table with no rows is a valid table with `rows() == 0`; the engine
//! starts, measures evaluate over zero rows (SUM and COUNTROWS give blank) and phase 3 (data load from M)
//! only has to replace the columns' values with `Model::set_table` / a fresh `from_case`. Nothing had to be
//! adapted in dax_eval or binam for this.

use dax_eval::{Model, Value};
use binam::App;
use serde_json::Value as Json;

fn fixture() -> Json {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/convert_acme.json")).expect("fixture convert_acme.json");
    serde_json::from_str(&text).expect("fixture is JSON")
}

#[test]
fn from_case_accepts_the_project_with_empty_tables() {
    let v = fixture();
    assert_eq!(v["ok"], true);
    let p = &v["project"];
    let m = Model::from_case(p).expect("from_case accepts the converted project");

    // tables and columns, all empty
    assert_eq!(m.tables.len(), 11);
    let orders = m.tables.iter().find(|t| t.name == "Orders").unwrap();
    assert!(orders.cols.iter().any(|c| c.0 == "Order ID"));
    assert_eq!(orders.cols.len(), p["tables"]["Orders"]["columns"].as_array().unwrap().len());
    assert!(m.tables.iter().filter(|t| t.name != "Time Calc").all(|t| t.rows() == 0));
    // the calculation-group table is the one exception: its rows are the calculation items
    let tc = m.tables.iter().find(|t| t.name == "Time Calc").unwrap();
    assert_eq!(tc.col("Time Calculation").unwrap().len(), 4);

    // measures with their expression and home table
    let list = m.measure_list();
    assert_eq!(list.len(), 33);
    assert_eq!(p["measures"].as_object().unwrap().len(), 33);
    let ts = list.iter().find(|x| x.0 == "Total Sales").unwrap();
    assert_eq!((ts.1.as_str(), ts.2.as_str()), ("Orders", "SUM(Orders[Line Amount])"));
    for (name, home, expr) in &list {
        assert_eq!(p["measures"][name]["home"], home.as_str());
        assert_eq!(p["measures"][name]["expression"], expr.as_str());
        assert!(!expr.is_empty(), "{name}");
    }

    // relationships keep from (many) / to (one), active and both
    assert_eq!(m.rels.len(), 8);
    let rel = |f: (&str, &str), t: (&str, &str)| m.rels.iter().find(|r| (r.from.0.as_str(), r.from.1.as_str()) == f && (r.to.0.as_str(), r.to.1.as_str()) == t).unwrap();
    assert!(rel(("Orders", "Customer ID"), ("Customers", "Customer ID")).both);
    assert!(!rel(("Orders", "Product ID"), ("Products", "Product ID")).both);
    assert!(!rel(("Orders", "Ship Date"), ("Date", "Date")).active);
    assert!(rel(("Returns", "Order ID"), ("Orders", "Order ID")).both, "one-to-one is bidirectional");

    // calculation group
    assert_eq!(m.calc_groups.len(), 1);
    let g = &m.calc_groups[0];
    assert_eq!((g.table.as_str(), g.col.as_str(), g.prec), ("Time Calc", "Time Calculation", 10));
    assert_eq!(g.items.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), ["Current", "YTD", "PY", "YoY %"]);

    // info_meta is an object, so hierarchies must be inside it (from_case ignores meta.hierarchies then)
    assert!(m.info_meta["HIERARCHIES"].as_array().unwrap().len() >= 1);
    assert_eq!(m.info_meta["HIERARCHIES"].as_array().unwrap().len(), p["meta"]["hierarchies"].as_array().unwrap().len());
}

#[test]
fn the_engine_runs_on_the_empty_tables() {
    let mut m = Model::from_case(&fixture()["project"]).unwrap();
    let r = m.run_dax("EVALUATE ROW(\"n\", COUNTROWS(Orders))").expect("COUNTROWS over an empty table");
    assert!(matches!(r[0].rows[0][0], Value::Blank | Value::Num(0.0)), "{:?}", r[0].rows[0][0]);
    let r = m.run_dax("EVALUATE ROW(\"s\", [Total Sales])").expect("a measure over an empty table");
    assert!(matches!(r[0].rows[0][0], Value::Blank | Value::Num(_)), "{:?}", r[0].rows[0][0]);
    // INFO.* sees the hierarchies and annotations projected into info_meta
    let r = m.run_dax("EVALUATE INFO.HIERARCHIES()").expect("INFO.HIERARCHIES");
    assert!(!r[0].rows.is_empty());
    let r = m.run_dax("EVALUATE INFO.ANNOTATIONS()").expect("INFO.ANNOTATIONS");
    assert!(!r[0].rows.is_empty());
}

#[test]
fn the_app_opens_the_converted_project() {
    let v = fixture();
    let mut app = App::new();
    app.open_project(&v["project"]).expect("open_project");
    let r = app.handle("GET", "/api/model", b"");
    assert_eq!(r.status, 200);
    let j: Json = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(j["tables"].as_array().unwrap().len(), 11);
    assert_eq!(j["relationships"].as_array().unwrap().len(), 8);
    assert_eq!(j["measures"].as_array().unwrap().len(), 33);
    // the editor's `meta` buckets arrive in the shape model.js reads
    assert_eq!(j["meta"]["rels"]["Returns[Order ID]>Orders[Order ID]"]["card"], "one-one");
    assert_eq!(j["meta"]["tables"]["Date"]["date"], "Date");
    assert!(j["meta"]["cols"]["Orders[Order Date]"]["fmt"]["s"].is_string());
    assert_eq!(j["queries"].as_array().unwrap().iter().filter(|q| q["noload"] == false).count(), 8);
    assert_eq!(app.name, "AcmeOutfitters");
}
