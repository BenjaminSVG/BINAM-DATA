//! Un `.pbix` de Desktop (sin anotacion `OpenBI.Schema`) conserva al abrirse las columnas y tablas calculadas con su expresion
//! (porte de pbixray `dax_columns`/`dax_tables`, notes/54). Gated: `BINAM_SAMPLE_A_PBIX` (COPIA del .pbix de muestra A) y `BINAM_CONVERT`.

use binam::App;

#[test]
fn sample_a_conserva_columnas_y_tablas_calculadas() {
    let Some(pbix) = std::env::var_os("BINAM_SAMPLE_A_PBIX") else {
        eprintln!("SALTADO: falta BINAM_SAMPLE_A_PBIX");
        return;
    };
    if std::env::var_os("BINAM_CONVERT").is_none() {
        eprintln!("SALTADO: falta BINAM_CONVERT");
        return;
    }
    pq_m::allow_files(true);
    let p = pbix.to_string_lossy().into_owned();
    let mut a = App::new();
    a.local = true;
    let mut r = a.import_pbix(&p).unwrap_or_else(|e| panic!("{e:?}"));
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        r = a.import_pbix_checked(&p, Some(&want)).unwrap_or_else(|e| panic!("{e:?}"));
    }
    let _ = r;
    let kinds = |k: &str| a.calcs.iter().filter(|c| c["kind"] == k).count();
    eprintln!("calcs: {} (columnas {}, tablas {}), consultas {}", a.calcs.len(), kinds("column"), kinds("table"), a.queries.len());
    for c in a.calcs.iter().take(6) {
        eprintln!("  {c}");
    }
    assert!(kinds("column") >= 20, "las 24 columnas calculadas de las tablas de fecha deben conservar su formula");
    assert!(kinds("table") >= 4, "las 4 tablas calculadas (fecha automatica) deben conservar su expresion");
}
