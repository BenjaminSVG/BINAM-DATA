//! Ida y vuelta de los campos de todos los tipos de visual en .pbix y .pbit: nada se pierde sin aviso. Necesita `BINAM_CONVERT`.

use binam::App;
use serde_json::{json, Value};

fn local_app() -> App {
    // Sin la variable, `find_convert` tomaria un binam-data-convert viejo de ext/dashcraft/target y la prueba mediria otro codigo.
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

/// (tipo, pozos de columna, pozos de valor), como los declara `web/charts.js`.
const CART: (&[&str], &[&str]) = (&["groups", "series", "smallmult"], &["values", "tooltips"]);
const TYPES: &[(&str, &[&str], &[&str])] = &[
    ("stackbar", CART.0, CART.1), ("stackcol", CART.0, CART.1), ("bar", CART.0, CART.1), ("column", CART.0, CART.1),
    ("pctbar", CART.0, CART.1), ("pctcol", CART.0, CART.1), ("line", CART.0, &["values", "y2", "tooltips"]), ("area", CART.0, &["values", "y2", "tooltips"]),
    ("pctarea", CART.0, CART.1), ("stackarea", CART.0, CART.1),
    ("combo", CART.0, &["values", "y2", "tooltips"]), ("combostack", CART.0, &["values", "y2", "tooltips"]),
    ("ribbon", CART.0, CART.1), ("waterfall", &["groups", "breakdown"], &["values", "tooltips"]),
    ("funnel", &["groups"], &["values", "tooltips"]), ("pie", &["groups", "series"], &["values", "tooltips"]), ("donut", &["groups", "series"], &["values", "tooltips"]),
    ("scatter", &["groups", "series", "play"], &["x", "y", "size", "tooltips"]), ("treemap", &["groups", "series"], &["values", "tooltips"]),
    ("gauge", &[], &["values", "minimum", "maximum", "target", "tooltips"]), ("card", &[], &["values"]), ("multicard", &["groups"], &["values"]),
    ("kpi", &["groups"], &["values", "target"]), ("slicer", &["groups"], &["label", "tooltips"]), ("table", &["groups"], &["values"]),
    ("matrix", &["groups", "series"], &["values"]), ("map", &["groups", "series"], &["lat", "lon", "values", "tooltips"]),
    ("azuremap", &["groups", "series", "pathId", "pointOrder"], &["lat", "lon", "values", "tooltips"]), ("filledmap", &["groups", "series"], &["lat", "lon", "tooltips"]),
    ("shapemap", &["groups"], &["values", "tooltips"]), ("keyinf", &["groups", "expandBy"], &["values"]), ("decomp", &["groups"], &["values", "tooltips"]),
    ("smart", &["groups"], &["values"]), ("goals", &["groups"], &["values", "target"]), ("gantt", &["groups", "startDate", "endDate", "category", "columns"], &["values", "tooltips"]),
    ("arcgis", &["groups", "time", "join", "similar"], &["lat", "lon", "values", "color", "tooltips"]), ("powerapps", &["groups"], &[]), ("automate", &["groups"], &[]),
    ("rvis", &["values"], &[]), ("pyvis", &["values"], &[]),
];

/// Pozos que Desktop 2.161 no tiene (`scorecard` y `aiNarratives` sin campos): no se guardan y debe avisarse.
const UNSUPPORTED: &[(&str, &[&str])] = &[("smart", &["groups", "values"]), ("goals", &["groups", "target", "values"])];

fn fields_of(report: &Value, id: usize) -> Vec<String> {
    let v = &report["pages"][0]["visuals"][id];
    let mut out: Vec<String> = v["fields"].as_object().into_iter().flatten()
        .flat_map(|(well, l)| l.as_array().into_iter().flatten().map(move |f| format!("{well}={}", f["name"].as_str().or(f["column"].as_str()).unwrap_or("?"))))
        .collect();
    out.sort();
    out
}

#[test]
fn todos_los_tipos_conservan_sus_campos() {
    let mut app = local_app();
    let r = app.handle("POST", "/api/import/csv?name=V", b"a,b,c,n\nx,y,z,1\n");
    assert_eq!(r.status, 200);
    call(&mut app, "POST", "/api/measures", json!({ "name": "M", "home": "V", "expression": "SUM(V[n])" }));
    let visuals: Vec<Value> = TYPES.iter().enumerate().map(|(i, (t, cols, vals))| {
        let mut fields = serde_json::Map::new();
        for w in cols.iter() { fields.insert(w.to_string(), json!([{ "table": "V", "column": "a" }])); }
        for w in vals.iter() { fields.insert(w.to_string(), json!([{ "type": "measure", "name": "M" }])); }
        json!({ "id": format!("v{i}"), "type": t, "x": (i % 8) * 3, "y": (i / 8) * 3, "w": 3, "h": 3, "fields": fields, "format": {}, "filters": [], "interactions": {} })
    }).collect();
    // la tarjeta nueva (cardVisual) con «Información sobre herramientas» y «Eje de tendencia», y con «Categorías»
    let mut visuals = visuals;
    let m = || json!([{ "type": "measure", "name": "M" }]);
    let col = || json!([{ "table": "V", "column": "a" }]);
    for (i, (t, fields)) in [("card", json!({ "values": m(), "tooltips": m(), "trend": col() })), ("multicard", json!({ "values": m(), "groups": col(), "tooltips": m() }))].into_iter().enumerate() {
        visuals.push(json!({ "id": format!("c{i}"), "type": t, "x": i * 3, "y": 30, "w": 3, "h": 3, "fields": fields, "pbi": { "visualType": "cardVisual" }, "format": {}, "filters": [], "interactions": {} }));
    }
    call(&mut app, "PUT", "/api/report", json!({ "pages": [{ "id": "p1", "name": "Página 1", "filters": [], "visuals": visuals }], "filters": [], "active": 0 }));
    let want = call(&mut app, "GET", "/api/report", Value::Null);

    let dir = std::env::temp_dir().join(format!("binam_vis_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut bad = vec![];
    for ext in ["pbix", "pbit"] {
        let path = dir.join(format!("a.{ext}")).to_string_lossy().into_owned();
        let mut back = local_app();
        let saved = if ext == "pbix" {
            let saved = app.export_pbix(&path, true, "").unwrap();
            back.import_pbix(&path).unwrap();
            saved
        } else {
            let saved = app.export_pbit(&path, true, "").unwrap();
            call(&mut back, "POST", "/api/import_pbip", json!({ "path": path }));
            saved
        };
        let warned: Vec<&str> = saved["diagnostics"].as_array().into_iter().flatten().filter(|d| d["code"] == "OBC307").filter_map(|d| d["message"].as_str()).collect();
        let got = call(&mut back, "GET", "/api/report", Value::Null);
        for (i, (t, ..)) in TYPES.iter().enumerate() {
            let id = got["pages"][0]["visuals"].as_array().unwrap().iter().position(|v| v["id"] == format!("v{i}"));
            let g = id.map(|id| fields_of(&got, id)).unwrap_or_default();
            let mut w = fields_of(&want, i);
            for well in UNSUPPORTED.iter().filter(|u| u.0 == *t).flat_map(|u| u.1) {
                if !warned.iter().any(|m| m.starts_with(&format!("visual v{i} ({t}):")) && m.contains(&format!("«{well}»"))) {
                    bad.push(format!("{ext} {t}: se pierde «{well}» sin aviso OBC307"));
                }
                w.retain(|f| !f.starts_with(&format!("{well}=")));
            }
            if g != w {
                bad.push(format!("{ext} {t}: {w:?} -> {g:?}"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn un_circular_nuevo_guarda_su_orden_por_valor() {
    let mut app = local_app();
    assert_eq!(app.handle("POST", "/api/import/csv?name=V", b"a,n\nx,1\ny,2\n").status, 200);
    let visuals: Vec<Value> = ["pie", "treemap", "column", "bar", "funnel", "stackcol"].iter().enumerate().map(|(i, t)| json!({ "id": format!("v{i}"), "type": t, "x": (i % 3) * 6, "y": (i / 3) * 6, "w": 6, "h": 6, "format": {}, "filters": [], "interactions": {},
        "fields": { "groups": [{ "table": "V", "column": "a" }], "values": [{ "type": "agg", "agg": "SUM", "table": "V", "column": "n" }] } })).collect();
    call(&mut app, "PUT", "/api/report", json!({ "pages": [{ "id": "p1", "name": "P", "filters": [], "visuals": visuals }], "filters": [], "active": 0 }));
    let path = std::env::temp_dir().join(format!("binam_ord_{}.pbix", std::process::id())).to_string_lossy().into_owned();
    app.export_pbix(&path, true, "").unwrap();
    let mut back = local_app();
    back.import_pbix(&path).unwrap();
    let got = call(&mut back, "GET", "/api/report", Value::Null);
    let _ = std::fs::remove_file(&path);
    assert_eq!(got["pages"][0]["visuals"].as_array().unwrap().len(), 6);
    for v in got["pages"][0]["visuals"].as_array().unwrap() {
        assert_eq!(v["pbi"]["qextra"]["sortDefinition"]["sort"][0]["direction"], "Descending", "{v}");
    }
}
