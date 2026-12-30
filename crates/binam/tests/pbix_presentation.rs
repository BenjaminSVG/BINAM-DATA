//! Ida y vuelta de la presentación en .pbix (nota 104, A1-A3): porcentajes, selección, estilo y sincronización de segmentaciones,
//! colores, ejes, orden y medidor; lo que no se guarda debe avisarse. Necesita `BINAM_CONVERT`.

use binam::App;
use serde_json::{json, Value};

fn local_app() -> App {
    assert!(std::env::var_os("BINAM_CONVERT").is_some(), "define BINAM_CONVERT con el binam-data-convert recien compilado");
    pq_m::allow_files(true);
    let mut a = App::new();
    a.local = true;
    a
}

fn call(app: &mut App, method: &str, url: &str, body: Value) -> Value {
    let r = app.handle(method, url, body.to_string().as_bytes());
    let j = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    assert_eq!(r.status, 200, "{method} {url}: {j}");
    j
}

#[test]
fn la_presentacion_sobrevive_al_pbix() {
    let mut app = local_app();
    assert_eq!(app.handle("POST", "/api/import/csv?name=V", b"a,n\nx,1\ny,2\n").status, 200);
    call(&mut app, "POST", "/api/measures", json!({ "name": "Margen %", "home": "V", "expression": "DIVIDE(1, 3)" }));
    let col = json!([{ "table": "V", "column": "a" }]);
    let m = json!([{ "type": "measure", "name": "Margen %" }]);
    let visual = |id: &str, t: &str, fields: Value, format: Value| json!({ "id": id, "type": t, "x": 0, "y": 0, "w": 4, "h": 4, "fields": fields, "format": format, "filters": [], "interactions": {} });
    let mut slicer = visual("s", "slicer", json!({ "groups": col }), json!({ "slicer": { "style": "dropdown" } }));
    slicer["selected"] = json!(["x"]);
    slicer["syncGroup"] = json!("a");
    let mut column = visual("c", "column", json!({ "groups": col, "values": m }), json!({
        "colors": { "byName": { "x": "#ff0000" } }, "yAxis": { "start": 0, "end": 500000 }, "a_const": { "show": true, "value": 2 }, "a_avg": { "show": true } }));
    column["sort"] = json!({ "col": 1, "desc": false });
    let gauge = visual("g", "gauge", json!({ "values": m }), json!({ "gauge": { "min": 0, "max": 9, "target": 5 } }));
    call(&mut app, "PUT", "/api/report", json!({ "pages": [{ "id": "p1", "name": "P", "filters": [], "visuals": [slicer, column, gauge] }], "filters": [], "active": 0 }));

    let path = std::env::temp_dir().join(format!("binam_pres_{}.pbix", std::process::id())).to_string_lossy().into_owned();
    let saved = app.export_pbix(&path, true, "").unwrap();
    let mut back = local_app();
    back.import_pbix(&path).unwrap();
    let got = call(&mut back, "GET", "/api/report", Value::Null);
    let model = call(&mut back, "GET", "/api/model", Value::Null);
    let _ = std::fs::remove_file(&path);

    assert_eq!(model["meta"]["measures"]["Margen %"]["fmt"]["s"], "0.0 %;-0.0 %;0.0 %", "{model}");
    let v = |id: &str| got["pages"][0]["visuals"].as_array().unwrap().iter().find(|v| v["id"] == id).unwrap().clone();
    let s = v("s");
    assert_eq!(s["selected"], json!(["x"]), "{s}");
    assert_eq!(s["syncGroup"], "a", "{s}");
    assert_eq!(s["pbi"]["objects"]["data"][0]["properties"]["mode"]["expr"]["Literal"]["Value"], "'Dropdown'", "{s}");
    let c = v("c");
    assert_eq!(c["sort"], json!({ "col": 1, "desc": false }), "{c}");
    let o = &c["pbi"]["objects"];
    assert_eq!(o["valueAxis"][0]["properties"]["end"]["expr"]["Literal"]["Value"], "500000D", "{o}");
    assert_eq!(o["y1AxisReferenceLine"][0]["properties"]["value"]["expr"]["Literal"]["Value"], "2D", "{o}");
    assert_eq!(o["dataPoint"][0]["properties"]["fill"]["solid"]["color"]["expr"]["Literal"]["Value"], "'#ff0000'", "{o}");
    let g = v("g");
    assert_eq!(g["pbi"]["objects"]["axis"][0]["properties"]["target"]["expr"]["Literal"]["Value"], "5D", "{g}");
    let warned = saved["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "OBC313" && d["message"].as_str().is_some_and(|m| m.contains("a_avg.show")));
    assert!(warned, "{saved}");
}

#[test]
fn una_medida_importada_con_porcentaje_en_el_nombre_no_gana_formato() {
    let mut app = local_app();
    assert_eq!(app.handle("POST", "/api/import/csv?name=V", b"a,n\nx,1\ny,2\n").status, 200);
    call(&mut app, "POST", "/api/measures", json!({ "name": "% A", "home": "V", "expression": "DIVIDE(1, 3)" }));
    // como la deja la importación de un .pbix de Desktop: tipo decimal y sin cadena de formato
    let meta = json!({ "measures": { "% A": { "nativeDataType": 8 } } });
    call(&mut app, "PUT", "/api/meta", meta);
    let path = std::env::temp_dir().join(format!("binam_pres_nat_{}.pbix", std::process::id())).to_string_lossy().into_owned();
    app.export_pbix(&path, true, "").unwrap();
    let mut back = local_app();
    back.import_pbix(&path).unwrap();
    let model = call(&mut back, "GET", "/api/model", Value::Null);
    let _ = std::fs::remove_file(&path);
    assert!(model["meta"]["measures"]["% A"]["fmt"].is_null(), "{model}");
}
