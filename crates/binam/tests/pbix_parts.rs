//! A4 (docs/PLAN-FIDELIDAD.md §3): inventario de partes del .pbix. Abre cada muestra de Desktop (COPIAS de
//! `D:\obi-build\xp9\samples`, solo lectura), la reescribe con `export_pbix` y compara parte por parte:
//! IDENTICA (bytes), EQUIVALENTE (mismo JSON/XML tras decodificar), REGENERADA (cambia el contenido) o PERDIDA.
//! Las partes que Binam Data escribe y la muestra no traia se listan como NUEVA. No exige conservacion: documenta
//! (notes/52-partes-pbix.md). Las comprobaciones duras: la reescritura reabre y trae DataModel/Version/[Content_Types].xml.
//! Con `OBI_PARTS_OUT=<ruta>` escribe el detalle en Markdown. Necesita `binam-data-convert` (BINAM_CONVERT).

use binam::App;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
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

fn import(app: &mut App, path: &str) {
    let r = app.import_pbix(path).unwrap_or_else(|e| panic!("abrir {path}: {e:?}"));
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        app.import_pbix_checked(path, Some(&want)).unwrap_or_else(|e| panic!("abrir confirmado {path}: {e:?}"));
    }
}

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut m = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        if name.ends_with('/') {
            continue;
        }
        let mut b = Vec::new();
        f.read_to_end(&mut b).unwrap();
        m.insert(name, b);
    }
    m
}

fn decode(b: &[u8]) -> String {
    if b.starts_with(&[0xFF, 0xFE]) || (b.len() > 3 && b[1] == 0 && b[3] == 0) {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u).trim_start_matches('\u{FEFF}').to_string()
    } else {
        String::from_utf8_lossy(b).trim_start_matches('\u{FEFF}').to_string()
    }
}

fn equivalent(a: &[u8], b: &[u8]) -> bool {
    let (x, y) = (decode(a), decode(b));
    if x == y {
        return true;
    }
    match (serde_json::from_str::<Value>(&x), serde_json::from_str::<Value>(&y)) {
        (Ok(p), Ok(q)) => p == q,
        _ => x.split_whitespace().collect::<String>() == y.split_whitespace().collect::<String>(),
    }
}

/// Grupo lógico de una parte: la primera carpeta (`Report/definition/**`, `Report/StaticResources/**`...) o el nombre.
fn group(n: &str) -> String {
    let segs: Vec<&str> = n.split('/').collect();
    match segs.as_slice() {
        ["Report", s, _, ..] => format!("Report/{s}/**"),
        [d, _, ..] => format!("{d}/**"),
        _ => n.to_string(),
    }
}

#[test]
fn inventario_de_partes_al_reescribir_cada_muestra() {
    let dir = PathBuf::from(r"D:\obi-build\xp9\samples");
    if !dir.is_dir() {
        eprintln!("SALTADO: faltan las muestras");
        return;
    }
    let out_dir = std::env::temp_dir().join(format!("binam_parts_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut md = String::new();
    // grupo -> estado -> muestras
    let mut agg: BTreeMap<String, BTreeMap<&'static str, Vec<String>>> = BTreeMap::new();
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "pbix")).collect();
    names.sort();
    for p in names {
        let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
        let orig = parts(&std::fs::read(&p).unwrap());
        let mut a = local_app();
        import(&mut a, &p.to_string_lossy());
        let dest = out_dir.join(format!("{stem}.pbix"));
        let r = a.export_pbix(&dest.to_string_lossy(), true, "").unwrap_or_else(|e| panic!("reescribir {stem}: {e:?}"));
        let new = parts(&std::fs::read(&dest).unwrap());
        for must in ["DataModel", "[Content_Types].xml", "Version"] {
            assert!(new.contains_key(must), "{stem}: la reescritura no trae {must}: {:?}", new.keys().collect::<Vec<_>>());
        }
        // la reescritura vuelve a abrirse
        let mut b = local_app();
        import(&mut b, &dest.to_string_lossy());
        md.push_str(&format!("\n### {stem}\n\n| Parte | Estado | Bytes orig → nuevo |\n|---|---|---|\n"));
        let mut per_group: BTreeMap<String, BTreeMap<&'static str, usize>> = BTreeMap::new();
        for (n, ob) in &orig {
            let (st, nb) = match new.get(n) {
                None => ("PERDIDA", 0),
                Some(nbytes) if nbytes == ob => ("IDENTICA", nbytes.len()),
                Some(nbytes) if equivalent(ob, nbytes) => ("EQUIVALENTE", nbytes.len()),
                Some(nbytes) => ("REGENERADA", nbytes.len()),
            };
            *per_group.entry(group(n)).or_default().entry(st).or_default() += 1;
            if !n.contains("/definition/") || n.ends_with("report.json") {
                md.push_str(&format!("| `{n}` | {st} | {} → {nb} |\n", ob.len()));
            }
        }
        for (n, nb) in &new {
            if !orig.contains_key(n) {
                *per_group.entry(group(n)).or_default().entry("NUEVA").or_default() += 1;
                md.push_str(&format!("| `{n}` | NUEVA | 0 → {} |\n", nb.len()));
            }
        }
        for (g, sts) in per_group {
            for (st, c) in sts {
                let st: &'static str = st;
                agg.entry(g.clone()).or_default().entry(st).or_default().push(format!("{stem}×{c}"));
            }
        }
        md.push_str(&format!("\nDiagnósticos de la reescritura: {}\n", r["diagnostics"].as_array().map_or(0, Vec::len)));
    }
    let mut summary = String::from("| Parte (grupo) | IDENTICA | EQUIVALENTE | REGENERADA | PERDIDA | NUEVA |\n|---|---|---|---|---|---|\n");
    for (g, sts) in &agg {
        let cell = |k: &str| sts.get(k).map_or("-".to_string(), |v| v.len().to_string());
        summary.push_str(&format!("| `{g}` | {} | {} | {} | {} | {} |\n", cell("IDENTICA"), cell("EQUIVALENTE"), cell("REGENERADA"), cell("PERDIDA"), cell("NUEVA")));
    }
    println!("RESUMEN (nº de muestras por estado)\n{summary}");
    println!("DETALLE\n{md}");
    if let Some(o) = std::env::var_os("OBI_PARTS_OUT") {
        std::fs::write(o, format!("{summary}\n{md}")).unwrap();
    }
    let _ = std::fs::remove_dir_all(&out_dir);
}
