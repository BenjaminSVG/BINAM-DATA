//! Sonda temporal muestra A-DAX: evalúa todas las medidas del .pbix importado e imprime nombre -> valor/error.
//! Necesita BINAM_SAMPLE_A_PBIX y BINAM_CONVERT; sin ellos imprime SKIP.

use binam::App;
use serde_json::{json, Value};
use std::path::PathBuf;

fn setup() -> Option<App> {
    let pbix = PathBuf::from(std::env::var_os("BINAM_SAMPLE_A_PBIX")?);
    if !pbix.is_file() {
        eprintln!("SKIP: define BINAM_SAMPLE_A_PBIX");
        return None;
    }
    let conv = PathBuf::from(std::env::var_os("BINAM_CONVERT")?);
    if !conv.is_file() {
        eprintln!("SKIP: define BINAM_CONVERT");
        return None;
    }
    std::env::set_var("BINAM_CONVERT", &conv);
    pq_m::allow_files(true);
    let mut app = App::new();
    app.local = true;
    let body = json!({ "path": pbix.to_string_lossy() }).to_string().into_bytes();
    let mut r = app.handle("POST", "/api/import_pbip", &body);
    let mut j: Value = serde_json::from_slice(&r.body).unwrap();
    if j["status"] == "pending_confirmation" {
        let c: Vec<String> = j["external_paths"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        let b2 = json!({ "path": pbix.to_string_lossy(), "confirm_paths": c }).to_string().into_bytes();
        r = app.handle("POST", "/api/import_pbip", &b2);
        j = serde_json::from_slice(&r.body).unwrap();
    }
    assert_eq!(j["ok"], true, "{j}");
    Some(app)
}

fn dax(app: &mut App, q: &str) -> Value {
    let r = app.handle("POST", "/api/dax", json!({ "query": q }).to_string().as_bytes());
    serde_json::from_slice(&r.body).unwrap_or(Value::Null)
}

fn visual(app: &mut App, groups: Value, measures: Value, filters: Value) -> Value {
    let body = json!({ "groups": groups, "measures": measures, "filters": filters, "limit": 500 });
    let response = app.handle("POST", "/api/query", body.to_string().as_bytes());
    serde_json::from_slice(&response.body).unwrap()
}

#[test]
fn dashboard_and_home_cards() {
    let Some(mut app) = setup() else { return };
    let report: Value = serde_json::from_slice(&app.handle("GET", "/api/report", b"").body).unwrap();
    let project: Value = serde_json::from_slice(&app.handle("GET", "/api/project", b"").body).unwrap();
    let mut reopened = App::new();
    reopened.open_project(&project).unwrap();
    assert_eq!(reopened.report, report, "saved filters must survive reopening");
    let Some(path) = std::env::var_os("BINAM_SAMPLE_A_CARDS") else { return };
    let expected: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let cards = expected["cards"].as_object().expect("cards");
    let multicard = expected["multicard"].as_array().expect("multicard");
    let ratio_measure = expected["ratio_measure"].as_str().expect("ratio_measure");
    let expected_ratio = expected["ratio"].as_f64().expect("ratio");
    for page in report["pages"].as_array().unwrap().iter().filter(|p| matches!(p["name"].as_str(), Some("Home" | "Dashboard"))) {
        let visuals = page["visuals"].as_array().unwrap();
        let mut checked = 0;
        for v in visuals.iter().filter(|v| matches!(v["type"].as_str(), Some("card" | "multicard"))) {
            let id = v["id"].as_str().unwrap();
            let mut filters = vec![];
            // Same context the report client sends to /api/query.
            for slicer in visuals.iter().filter(|s| s["type"] == "slicer" && s["interactions"]["to"][id] != "none") {
                for (i, group) in slicer["fields"]["groups"].as_array().into_iter().flatten().enumerate() {
                    let level = i.to_string();
                    let values = if slicer["range"]["h"].is_object() { &slicer["range"]["h"]["lv"][&level] } else { &slicer["selected"] };
                    if values.as_array().is_some_and(|a| !a.is_empty()) {
                        filters.push(json!({"table":group["table"],"column":group["column"],"values":values}));
                    }
                }
            }
            // M5.qf omits empty basic cards ("Todo"). Sending values: [] to the
            // query endpoint instead would explicitly select an empty set.
            filters.extend([&report, page, v].into_iter()
                .flat_map(|scope| scope["filters"].as_array().into_iter().flatten())
                .filter(|f| f["kind"] != "basic" || f["values"].as_array().is_some_and(|a| !a.is_empty()))
                .cloned());
            let measures = v["fields"]["values"].as_array().expect("card fields");
            let groups: Vec<Value> = v["fields"]["groups"].as_array().into_iter().flatten().map(|g| json!([g["table"],g["column"]])).collect();
            let result = visual(&mut app, json!(groups), json!(measures), json!(filters));
            println!("CARD|{}|{}|{}", page["name"], result["columns"], result["rows"]);
            assert!(result["rows"].is_array(), "{id}: {result}");
            if v["type"] == "multicard" {
                let rows = result["rows"].as_array().unwrap();
                assert!(rows.starts_with(multicard), "{result}");
            } else {
                let field = &measures[0];
                let name = field["name"].as_str().or_else(|| field["column"].as_str()).unwrap();
                if name == ratio_measure {
                    let ratio = result["rows"][0][0].as_f64().unwrap();
                    assert!((ratio - expected_ratio).abs() < 1e-12);
                } else {
                    let value = cards.get(name).unwrap_or_else(|| panic!("unverified card: {name}"));
                    assert_eq!(&result["rows"][0][0], value, "{}: {name}", page["name"]);
                }
            }
            checked += 1;
        }
        assert!(checked >= 13, "{}: {checked} cards", page["name"]);
    }
}

#[test]
fn visual_filters_on_the_same_field_intersect() {
    let mut app = App::new();
    app.open_project(&json!({
        "tables": {"Visits": {"columns": [{"name":"Day","values":[1,2,3,4]}]}},
        "measures": {},
        "relationships": []
    })).unwrap();
    let measure = json!([{"dax":"COUNTROWS(Visits)"}]);
    let filter = |table, values| json!({"table":table,"column":"Day","values":values});
    let slicer = filter("Visits", vec![1, 2, 3]);
    let page = filter("VISITS", vec![1, 2]);
    let cross = filter("Visits", vec![1, 3, 4]);
    let result = visual(&mut app, json!([]), measure.clone(), json!([slicer, page, cross]));
    assert_eq!(result["rows"], json!([[1.0]]));
    let result = visual(&mut app, json!([["Visits", "Day"]]), measure, json!([page, filter("Visits", vec![4])]));
    assert_eq!(result["rows"], json!([]));
}

#[test]
fn adhoc() {
    let Some(mut app) = setup() else { return };
    let Some(qf) = std::env::var_os("PROBE_QUERIES").map(PathBuf::from) else { return };
    let Ok(txt) = std::fs::read_to_string(&qf) else { return };
    for q in txt.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let j = dax(&mut app, q);
        let v = if j["error"].is_string() {
            format!("ERR {}", j["error"].as_str().unwrap())
        } else {
            json!(j["results"][0]["rows"].clone()).to_string()
        };
        println!("Q|{}|{}", q, v.chars().take(400).collect::<String>());
    }
}

#[test]
fn dump_all_measures() {
    let Some(mut app) = setup() else { return };
    let r = app.handle("GET", "/api/model", b"");
    let m: Value = serde_json::from_slice(&r.body).unwrap();
    for meas in m["measures"].as_array().unwrap() {
        let name = meas["name"].as_str().unwrap();
        // nombre entre comillas simples por si lleva caracteres especiales
        let q = format!("EVALUATE ROW(\"v\", [{}])", name.replace('\'', "''"));
        let j = dax(&mut app, &q);
        let v = if j["error"].is_string() {
            format!("ERR {}", j["error"].as_str().unwrap())
        } else {
            json!(j["results"][0]["rows"][0].clone()).to_string()
        };
        println!("MEASURE|{}|{}", name, v.chars().take(300).collect::<String>());
    }
}
