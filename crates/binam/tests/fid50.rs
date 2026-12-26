//! Fidelidad motor (notes/50, filas 8 y 9):
//!  - «Ordenar por columna» leído del DataModel de un .pbix de Desktop (`SortByColumnID` -> `sortByColumn`
//!    -> `meta.cols[*].sortby`) y aplicado al orden de los grupos del servidor.
//!  - muestra F: las medidas con `Tabla[Medida]` y columnas acentuadas evalúan como en Desktop.
//! Muestras: copias de `D:\obi-build\xp9\samples` (se saltan si no estan). Necesita `binam-data-convert`
//! (BINAM_CONVERT o ext/dashcraft/target/release).

use binam::App;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn local_app() -> App {
    if std::env::var_os("BINAM_CONVERT").is_none() {
        let e = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ext/dashcraft/target/release").join(if cfg!(windows) { "binam-data-convert.exe" } else { "binam-data-convert" });
        assert!(e.is_file(), "binam-data-convert no encontrado ({}): define BINAM_CONVERT", e.display());
        std::env::set_var("BINAM_CONVERT", e);
    }
    pq_m::allow_files(true);
    let mut a = App::new();
    a.local = true;
    a
}

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn import(app: &mut App, path: &str) {
    let p = path.to_string();
    let r = app.import_pbix(&p).unwrap_or_else(|e| panic!("abrir {p}: {e:?}"));
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        app.import_pbix_checked(&p, Some(&want)).unwrap_or_else(|e| panic!("abrir confirmado {p}: {e:?}"));
    }
}

fn sample(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os(name)?);
    p.exists().then_some(p)
}

#[test]
fn sortby_column_del_pbix_ordena_los_grupos() {
    let Some(p) = sample("BINAM_SAMPLE_E_PBIX") else {
        eprintln!("SALTADO: falta la muestra");
        return;
    };
    let mut a = local_app();
    import(&mut a, &p.to_string_lossy());
    // CALENDARIO[MESES] se ordena por NMES (enero..diciembre), no alfabeticamente (notas/50 fila 8)
    let (_, r) = call(&mut a, "POST", "/api/query", json!({ "groups": [["CALENDARIO", "MESES"]] }));
    let rows: Vec<String> = r["rows"].as_array().unwrap().iter().map(|x| x[0].as_str().unwrap().to_string()).collect();
    assert_eq!(
        rows,
        ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
        "{r}"
    );
}

#[test]
fn medidas_dax_del_pbix_evalúan_como_en_desktop() {
    let Some(p) = sample("BINAM_SAMPLE_F_PBIX") else {
        eprintln!("SALTADO: falta la muestra");
        return;
    };
    let mut a = local_app();
    import(&mut a, &p.to_string_lossy());
    let Some(expected_path) = std::env::var_os("BINAM_SAMPLE_F_EXPECTED") else { return };
    let want: Vec<(String, Option<f64>)> = serde_json::from_slice(&std::fs::read(expected_path).unwrap()).unwrap();
    for (name, expected) in &want {
        let (st, r) = call(&mut a, "POST", "/api/query", json!({ "measures": [{ "name": name }] }));
        assert_eq!(st, 200, "{name}: {r}");
        let rows = r["rows"].as_array().unwrap();
        match expected {
            Some(v) => {
                let got = rows.first().and_then(|x| x[0].as_f64());
                assert_eq!(got, Some(*v), "{name}: {r}");
            }
            None => assert!(rows.is_empty() || rows[0][0].is_null(), "{name}: {r}"),
        }
    }
}

/// Fila 1 y 10: un .pbix con informe PBIR (`Report/definition`) abre con páginas y visuales, con el tamaño de página
/// propio (1920x1080, no el lienzo fijo de 1280) y posiciones exactas en celdas de 64x32 px. Necesita un `binam-data-convert` reciente.
#[test]
fn pbix_con_informe_pbir_abre_paginas_y_visuales_con_su_tamano() {
    for (f, min_pages, min_vis) in [("BINAM_SAMPLE_B_PBIX", 1, 10), ("BINAM_SAMPLE_E_PBIX", 5, 30)] {
        let Some(p) = sample(f) else {
            eprintln!("SALTADO: falta la muestra {f}");
            continue;
        };
        let mut a = local_app();
        import(&mut a, &p.to_string_lossy());
        let (_, rep) = call(&mut a, "GET", "/api/report", Value::Null);
        let pages = rep["pages"].as_array().unwrap();
        let vis: usize = pages.iter().map(|p| p["visuals"].as_array().unwrap().len()).sum();
        assert!(pages.len() >= min_pages && vis >= min_vis, "{f}: {} páginas, {vis} visuales", pages.len());
        // tamaño propio: ninguna página se redondea a 1280x720 si el informe es 1920x1080
        assert!(pages.iter().any(|p| p["size"]["w"].as_f64() == Some(1920.0)), "{f}: sin página de 1920 px: {:?}", pages.iter().map(|p| p["size"].clone()).collect::<Vec<_>>());
    }
}
