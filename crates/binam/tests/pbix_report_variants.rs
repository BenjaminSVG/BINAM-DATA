//! Genera variantes del muestra A reescrito para abrirlas en Desktop (no es una prueba; archivo aparte porque cambia una variable de entorno).
//! `OBI_EXPREPORT_VARIANTS=<carpeta>` y `BINAM_CONVERT`.

use binam::App;
use std::path::Path;

/// Genera variantes para abrirlas en Desktop (no es una prueba): `OBI_EXPREPORT_VARIANTS=<carpeta>` escribe
/// `B_niveles_de_jerarquia.pbix` (imagenes, con los niveles tal cual) y la carpeta `pbip/` (PBIR del mismo informe).
#[test]
fn genera_variantes_para_desktop() {
    let Some(dir) = std::env::var_os("OBI_EXPREPORT_VARIANTS") else { return };
    let Ok(src) = std::env::var("BINAM_SAMPLE_A_PBIX") else { return };
    if !Path::new(&src).is_file() || std::env::var_os("BINAM_CONVERT").is_none() {
        return;
    }
    pq_m::allow_files(true);
    let mut app = App::new();
    app.local = true;
    let r = app.import_pbix(&src).unwrap();
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        app.import_pbix_checked(&src, Some(&want)).unwrap();
    }
    let dir = Path::new(&dir);
    std::env::set_var("BINAM_PBIX_KEEP_HIERARCHIES", "1");
    let b = dir.join("B_niveles_de_jerarquia.pbix");
    let _ = std::fs::remove_file(&b);
    app.export_pbix(&b.to_string_lossy(), true, "").unwrap();
    std::env::remove_var("BINAM_PBIX_KEEP_HIERARCHIES");
    let pbip = dir.join("pbip");
    let _ = std::fs::create_dir_all(&pbip);
    app.export_pbip(&pbip.to_string_lossy(), Some("muestra A")).unwrap();
}
