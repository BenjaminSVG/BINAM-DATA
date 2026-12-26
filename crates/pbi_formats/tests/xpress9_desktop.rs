//! `.pbix` guardados por Power BI Desktop: el descompresor XPress9 propio (porte MIT, `xpress9_dec`) debe abrirlos.
//! Las muestras son privadas: se leen de una carpeta local (variable `BINAM_DESKTOP_PBIX_DIR`, por omision
//! `D:\obi-build\xp9\samples`, copias de .pbix del usuario). Si no hay muestras el test se salta y lo dice. No se copian al repo.

use pbi_formats::datamodel::{abf::Abf, model_read, read_tables, xpress9};
use std::path::PathBuf;

fn samples() -> Vec<PathBuf> {
    let dir = std::env::var("BINAM_DESKTOP_PBIX_DIR").unwrap_or_else(|_| r"D:\obi-build\xp9\samples".into());
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "pbix")).collect()).unwrap_or_default();
    v.sort();
    v
}

fn datamodel(p: &PathBuf) -> Option<Vec<u8>> {
    let bytes = std::fs::read(p).ok()?;
    pbi_formats::pbix_write::datamodel_of_pbix(&bytes).ok()
}

#[test]
fn abre_pbix_de_desktop() {
    let files = samples();
    if files.is_empty() {
        eprintln!("SALTADO: no hay muestras .pbix de Desktop (BINAM_DESKTOP_PBIX_DIR / D:\\obi-build\\xp9\\samples)");
        return;
    }
    let mut opened = 0;
    for f in &files {
        let Some(dm) = datamodel(f) else { continue };
        let abf_bytes = xpress9::unpack(&dm).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let abf = Abf::parse(&abf_bytes).unwrap_or_else(|e| panic!("{}: ABF {e}", f.display()));
        let tables = match read_tables(&abf) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{}: ABF ok ({} B) pero tablas: {e}", f.display(), abf_bytes.len());
                continue;
            }
        };
        let info = model_read::read_info(&abf).unwrap_or_else(|e| panic!("{}: info {e}", f.display()));
        let rows: usize = tables.iter().map(|t| t.rows()).sum();
        for t in &tables {
            assert!(t.columns.iter().all(|c| c.values.len() == t.rows()), "{}: columnas de longitud distinta en {}", f.display(), t.name);
        }
        assert!(!tables.is_empty());
        eprintln!(
            "{}: abf={} B, {} tablas, {} filas, {} medidas, {} relaciones",
            f.file_name().unwrap().to_string_lossy(),
            abf_bytes.len(),
            tables.len(),
            rows,
            info.measures.len(),
            info.relationships.len()
        );
        opened += 1;
    }
    eprintln!("abiertos {opened} de {}", files.len());
    assert!(opened > 0);
}

#[test]
fn ida_y_vuelta_y_no_panico_sobre_bloques_reales() {
    let files = samples();
    let Some(dm) = files.iter().find_map(datamodel) else {
        eprintln!("SALTADO: no hay muestras .pbix de Desktop");
        return;
    };
    let abf = xpress9::unpack(&dm).unwrap();
    // pack propio (literales) y vuelta: mismo ABF
    assert_eq!(xpress9::unpack(&xpress9::pack(&abf, 7)).unwrap(), abf);
    // corrupcion de bytes y truncados del DataModel real: error, nunca panico
    let step = (dm.len() / 400).max(1);
    for i in (0..dm.len()).step_by(step) {
        let mut q = dm.clone();
        q[i] ^= 0x41;
        let _ = std::panic::catch_unwind(|| xpress9::unpack(&q)).expect("sin panico (corrupcion)");
    }
    for n in (0..dm.len()).step_by(step * 3) {
        let _ = std::panic::catch_unwind(|| xpress9::unpack(&dm[..n])).expect("sin panico (truncado)");
    }
}
