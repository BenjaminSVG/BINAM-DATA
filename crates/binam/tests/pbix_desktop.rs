//! Abrir con la API de Binam Data (`import_pbix`) .pbix guardados por Power BI Desktop (descompresor XPress9 propio).
//! Las muestras son privadas: copias locales en `BINAM_DESKTOP_PBIX_DIR` (por omision `D:\obi-build\xp9\samples`);
//! si no hay muestras o falta `binam-data-convert`, el test se salta y lo dice. No se copian .pbix al repositorio.

use binam::App;
use serde_json::Value;
use std::path::Path;

#[test]
fn abre_pbix_de_desktop_por_la_api() {
    let dir = std::env::var("BINAM_DESKTOP_PBIX_DIR").unwrap_or_else(|_| r"D:\obi-build\xp9\samples".into());
    let mut files: Vec<_> = std::fs::read_dir(&dir).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "pbix")).collect()).unwrap_or_default();
    files.sort();
    if files.is_empty() {
        eprintln!("SALTADO: sin muestras .pbix de Desktop en {dir}");
        return;
    }
    if std::env::var_os("BINAM_CONVERT").is_none() {
        let e = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ext/dashcraft/target/release").join(if cfg!(windows) { "binam-data-convert.exe" } else { "binam-data-convert" });
        if !e.is_file() {
            eprintln!("SALTADO: binam-data-convert no encontrado ({}); define BINAM_CONVERT", e.display());
            return;
        }
        std::env::set_var("BINAM_CONVERT", e);
    }
    pq_m::allow_files(true);
    let mut ok = 0;
    for f in &files {
        let p = f.to_string_lossy().into_owned();
        let mut a = App::new();
        a.local = true;
        let mut r = a.import_pbix(&p).unwrap_or_else(|e| panic!("{p}: {e:?}"));
        if r["status"] == "pending_confirmation" {
            let want: Vec<String> = r["external_paths"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            r = a.import_pbix_checked(&p, Some(&want)).unwrap_or_else(|e| panic!("{p} (confirmado): {e:?}"));
        }
        let m: Value = serde_json::from_slice(&a.handle("GET", "/api/model", b"").body).unwrap();
        let tables = m["tables"].as_array().map_or(0, |t| t.len());
        let measures: usize = m["measures"].as_array().map_or(0, |v| v.len());
        let rels = m["relationships"].as_array().map_or(0, |v| v.len());
        let rows: u64 = m["tables"].as_array().map_or(0, |t| t.iter().map(|x| x["rows"].as_u64().unwrap_or(0)).sum());
        eprintln!("{}: {tables} tablas, {rows} filas, {measures} medidas, {rels} relaciones ({})", f.file_name().unwrap().to_string_lossy(), r["status"]);
        assert!(tables > 0 && rows > 0, "{p}: sin tablas/filas");
        ok += 1;
    }
    eprintln!("abiertos por la API: {ok} de {}", files.len());
}
