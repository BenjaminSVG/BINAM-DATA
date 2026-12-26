//! Muestra A (.pbix): página activa, tablas ocultas del panel Datos,
//! niveles de jerarquía y visuales `image` (notas/53, causa y arreglo en binam-data-convert).
//! Necesita `BINAM_SAMPLE_A_PBIX` con la ruta de una COPIA del .pbix y `BINAM_CONVERT` con el
//! ejecutable binam-data-convert; si falta cualquiera, cada prueba imprime SKIP y pasa.

use binam::App;
use serde_json::{json, Value};
use std::path::PathBuf;

fn setup() -> Option<(App, Value)> {
    let pbix = PathBuf::from(std::env::var_os("BINAM_SAMPLE_A_PBIX")?);
    if !pbix.is_file() {
        eprintln!("SKIP: define BINAM_SAMPLE_A_PBIX con la ruta de una copia de muestra A.pbix");
        return None;
    }
    let conv = PathBuf::from(std::env::var_os("BINAM_CONVERT")?);
    if !conv.is_file() {
        eprintln!("SKIP: define BINAM_CONVERT con la ruta de binam-data-convert(.exe)");
        return None;
    }
    std::env::set_var("BINAM_CONVERT", &conv);
    pq_m::allow_files(true);
    let mut app = App::new();
    app.local = true;
    let body = |confirmed: Option<Vec<String>>| {
        let mut b = json!({ "path": pbix.to_string_lossy() });
        if let Some(c) = confirmed {
            b["confirm_paths"] = json!(c);
        }
        b.to_string().into_bytes()
    };
    let mut r = app.handle("POST", "/api/import_pbip", &body(None));
    let mut j: Value = serde_json::from_slice(&r.body).unwrap();
    // el .pbix pasa por /api/import_pbip (despacha por extensión); si hay rutas externas pendientes se confirman como en la UI
    if j["status"] == "pending_confirmation" {
        let c: Vec<String> = j["external_paths"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        r = app.handle("POST", "/api/import_pbip", &body(Some(c)));
        j = serde_json::from_slice(&r.body).unwrap();
    }
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(j["ok"], true, "{j}");
    Some((app, j))
}

fn call(app: &mut App, method: &str, url: &str) -> (u16, Value) {
    let r = app.handle(method, url, b"");
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

#[test]
fn sample_a_imports_with_active_page_hidden_tables_and_images() {
    let Some((mut app, j)) = setup() else { return };
    // (1) la página activa guardada por Desktop queda arriba en el informe
    let (_, rep) = call(&mut app, "GET", "/api/report");
    let active = rep["activePage"].as_str().expect("report.activePage");
    let pages = rep["pages"].as_array().unwrap();
    let pg = pages.iter().find(|p| p["id"] == active || p["name"] == active).expect("activePage debe nombrar una página del informe");
    assert_eq!(pg["name"], "Dashboard", "Desktop abre en Dashboard: {active}");

    // (2) el panel Datos muestra las 11 tablas visibles de Desktop; las 4 de fecha automática quedan ocultas.
    // `meta.tables` solo tiene entradas para tablas con propiedades: la lista completa es `model.tables`.
    let (_, m) = call(&mut app, "GET", "/api/model");
    let all: Vec<&str> = m["tables"].as_array().expect("model.tables").iter().filter_map(|t| t["name"].as_str()).collect();
    let meta_tables = m["meta"]["tables"].as_object().cloned().unwrap_or_default();
    let hidden = |n: &str| meta_tables.get(n).is_some_and(|t| t["hidden"] == true);
    if let Some(tables) = std::env::var_os("BINAM_SAMPLE_A_TABLES") {
        let expected: Vec<String> = serde_json::from_slice(&std::fs::read(tables).unwrap()).unwrap();
        for want in expected.iter().map(String::as_str) {
            assert!(all.contains(&want), "falta la tabla {want}");
            assert!(!hidden(want), "{want} no debería estar oculta");
        }
    }
    let visible: Vec<&&str> = all.iter().filter(|n| !hidden(n)).collect();
    assert_eq!(visible.len(), 11, "tablas visibles: {visible:?} (todas: {all:?})");
    for hid in all.iter().filter(|n| hidden(n)) {
        assert!(hid.starts_with("LocalDateTable_") || hid.starts_with("DateTableTemplate_"), "oculta inesperada: {hid}");
    }
    // las columnas de sistema de las jerarquías ocultas también lo están (H$/U$/R$/RowNumber)
    let cols = m["meta"]["cols"].as_object().expect("meta.cols");
    assert!(cols.values().any(|c| c["hidden"] == true), "hay columnas ocultas marcadas");

    // (3) los niveles de jerarquía de variación de fecha ya no se pierden (OBC204) y los `image` llevan `src`
    let codes: Vec<&str> = j["diagnostics"].as_array().into_iter().flatten().filter_map(|d| d["code"].as_str()).collect();
    assert!(!codes.contains(&"OBC204"), "OBC204 en {:?}", codes.iter().filter(|c| **c == "OBC204").collect::<Vec<_>>());
    let mut images = 0;
    let mut hier_chips = 0;
    for p in pages {
        for v in p["visuals"].as_array().into_iter().flatten() {
            if v["type"] == "image" {
                images += 1;
                assert!(v["src"].as_str().is_some_and(|s| s.starts_with("data:image/")), "image sin src: {}", v["id"]);
            }
            for well in ["groups", "series", "values", "columns", "rows"] {
                for it in v["fields"][well].as_array().into_iter().flatten() {
                    if it["hier"].is_string() {
                        hier_chips += 1;
                        assert!(it["hs"].as_str().is_some_and(|s| s.contains('|')), "chip de jerarquía sin hs: {it}");
                    }
                }
            }
        }
    }
    assert!(images > 0, "el informe tiene visuales image");
    assert!(hier_chips > 0, "el informe usa niveles de jerarquía (DimDate.Date)");
}
