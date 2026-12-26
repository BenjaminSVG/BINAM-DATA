//! Verificacion en cruz contra pbixray (oraculo de desarrollo, MIT; notes/54): sobre cada `.pbix` se ejecuta `oracle/pbixray_dump.py`
//! (Python) y el lector propio (`tests/support/pbixray_dump.rs`) y se comparan tablas, columnas (tipo, filas, no nulos, distintos,
//! suma), medidas, columnas y tablas calculadas, consultas M, parametros, relaciones (con cardinalidad y direccion) y RLS.
//! Meta: 0 diferencias. Lo que Binam Data lee y pbixray filtra (relaciones con tablas de sistema/fecha) se cuenta aparte y no es diferencia.
//!
//! Gated por variables de entorno (si falta alguna se salta diciendolo; los `.pbix` son privados y no estan en el repo):
//! - `BINAM_PBIXRAY_VENV`: carpeta del venv con `pip install pbixray` (p. ej. `D:\obi-build\pbixray\venv`).
//! - `BINAM_DESKTOP_PBIX_DIR`: carpeta con `.pbix` de Desktop (por omision `D:\obi-build\xp9\samples`).
//! - `BINAM_PBIXRAY_DATA_DIR` (opcional): carpeta `data` del checkout de pbixray (con `.pbix` antiguos con XPress8, multiparticion,
//!   RLS, parametros...). `BINAM_PBIXRAY_SRC` (opcional): ese checkout, para usar su version en vez de la de pip.
//! - `BINAM_SAMPLE_A_PBIX` (opcional): ruta de una COPIA del `.pbix` de muestra A (nunca el original).

#[path = "support/pbixray_dump.rs"]
mod dump_impl;

use serde_json::Value as J;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

fn pbix_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pbix")).collect()).unwrap_or_default();
    v.sort();
    v
}

fn s(j: &J) -> String {
    match j {
        J::Null => String::new(),
        // pbixray entrega IsActive como 0/1 (SQLite) y Binam Data como booleano
        J::Bool(b) => (*b as u8).to_string(),
        J::String(x) => x.replace("\r\n", "\n"),
        o => o.to_string(),
    }
}

fn index<'a>(a: &'a J, sec: &str, key: &[&str]) -> HashMap<String, &'a J> {
    a[sec].as_array().into_iter().flatten().map(|r| (key.iter().map(|k| s(&r[*k])).collect::<Vec<_>>().join("\u{1}"), r)).collect()
}

/// (diferencias, relaciones solo de Binam Data) entre el vuelco de pbixray `a` y el de Binam Data `o`.
fn compare(a: &J, o: &J) -> (Vec<String>, usize) {
    let mut d: Vec<String> = Vec::new();
    if a["tables"] != o["tables"] {
        d.push(format!("tablas: {} / {}", a["tables"], o["tables"]));
    }
    let ci = |j: &J| -> HashMap<String, J> { j["columns"].as_array().into_iter().flatten().map(|c| (format!("{}[{}]", s(&c["table"]), s(&c["column"])), c.clone())).collect() };
    let (ka, ko) = (ci(a), ci(o));
    for k in ka.keys().chain(ko.keys()).collect::<HashSet<_>>() {
        let (Some(x), Some(y)) = (ka.get(k), ko.get(k)) else {
            d.push(format!("columna {k}: solo en {}", if ka.contains_key(k) { "pbixray" } else { "Binam Data" }));
            continue;
        };
        for f in ["type", "rows", "nonnull", "distinct", "sum"] {
            let (p, q) = (&x[f], &y[f]);
            let ok = match f {
                // pbixray da Float64 o decimal.Decimal segun el tipo; Binam Data lee ambos como numero
                "type" => p == q || (matches!(s(p).as_str(), "Float64" | "decimal.Decimal") && matches!(s(q).as_str(), "Float64" | "decimal.Decimal")),
                "sum" => match (p.as_f64(), q.as_f64()) {
                    (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(1.0),
                    _ => true,
                },
                "distinct" => p.is_null() || q.is_null() || p == q,
                _ => p == q,
            };
            if !ok {
                d.push(format!("columna {k}.{f}: pbixray {p} / Binam Data {q}"));
            }
        }
    }
    let mut binam_only = 0;
    for (sec, key) in [
        ("measures", vec!["TableName", "Name"]),
        ("dax_columns", vec!["TableName", "ColumnName"]),
        ("dax_tables", vec!["TableName"]),
        ("power_query", vec!["TableName"]),
        ("m_parameters", vec!["ParameterName"]),
        ("relationships", vec!["FromTableName", "FromColumnName", "ToTableName", "ToColumnName"]),
        ("rls", vec!["RoleName", "TableName"]),
    ] {
        let (ia, io) = (index(a, sec, &key), index(o, sec, &key));
        for (k, ra) in &ia {
            let Some(ro) = io.get(k) else {
                d.push(format!("{sec} {k:?}: falta en Binam Data"));
                continue;
            };
            for (f, v) in ra.as_object().into_iter().flatten() {
                if s(v) != s(&ro[f]) {
                    d.push(format!("{sec} {k:?}.{f}: pbixray {:.60} / Binam Data {:.60}", s(v), s(&ro[f])));
                }
            }
        }
        binam_only += io.keys().filter(|k| !ia.contains_key(*k)).count();
        let _ = sec;
    }
    (d, binam_only)
}

#[test]
fn binam_lee_lo_mismo_que_pbixray() {
    let Some(venv) = std::env::var_os("BINAM_PBIXRAY_VENV").map(PathBuf::from) else {
        eprintln!("SALTADO: falta BINAM_PBIXRAY_VENV (venv con pbixray)");
        return;
    };
    let py = if cfg!(windows) { venv.join("Scripts").join("python.exe") } else { venv.join("bin").join("python") };
    if !py.is_file() {
        eprintln!("SALTADO: no existe {}", py.display());
        return;
    }
    let desktop = std::env::var("BINAM_DESKTOP_PBIX_DIR").unwrap_or_else(|_| r"D:\obi-build\xp9\samples".into());
    let mut files = pbix_in(Path::new(&desktop));
    if let Some(d) = std::env::var_os("BINAM_PBIXRAY_DATA_DIR") {
        files.extend(pbix_in(Path::new(&d)));
    }
    if let Some(h) = std::env::var_os("BINAM_SAMPLE_A_PBIX") {
        files.push(PathBuf::from(h));
    }
    if files.is_empty() {
        eprintln!("SALTADO: no hay .pbix (BINAM_DESKTOP_PBIX_DIR / BINAM_PBIXRAY_DATA_DIR / BINAM_SAMPLE_A_PBIX)");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../oracle/pbixray_dump.py");
    let tmp = std::env::temp_dir().join(format!("binam_pbixray_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let (mut total, mut compared, mut skipped) = (0usize, 0usize, 0usize);
    eprintln!("{:<48} {:>6} {:>6} {:>10} {:>5} {:>5}", "archivo", "tablas", "cols", "celdas", "dif", "extra");
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let out = tmp.join(format!("{name}.json"));
        let mut cmd = Command::new(&py);
        cmd.arg("-I").arg(&script).arg(f).arg(&out);
        if let Some(src) = std::env::var_os("BINAM_PBIXRAY_SRC") {
            cmd.env("BINAM_PBIXRAY_SRC", src);
        }
        let st = cmd.output().expect("ejecutar python");
        let Ok(txt) = std::fs::read_to_string(&out) else {
            // pbixray tampoco abre el archivo (p. ej. informe de conexion en vivo): Binam Data tambien debe rechazarlo, sin entrar en panico
            let r = dump_impl::dump(&std::fs::read(f).unwrap());
            eprintln!("{name:<48} pbixray no lo abre ({}) -> Binam Data: {}", String::from_utf8_lossy(&st.stderr).lines().last().unwrap_or("").chars().take(60).collect::<String>(), if r.is_err() { "error limpio" } else { "lo abre" });
            skipped += 1;
            continue;
        };
        let a: J = serde_json::from_str(&txt).unwrap();
        let o = dump_impl::dump(&std::fs::read(f).unwrap()).unwrap_or_else(|e| panic!("{name}: Binam Data no abre lo que pbixray abre: {e}"));
        let (diffs, extra) = compare(&a, &o);
        let cells: u64 = a["columns"].as_array().into_iter().flatten().map(|c| c["rows"].as_u64().unwrap_or(0)).sum();
        eprintln!("{name:<48} {:>6} {:>6} {cells:>10} {:>5} {extra:>5}", a["tables"].as_array().map_or(0, |t| t.len()), a["columns"].as_array().map_or(0, |t| t.len()), diffs.len());
        for x in diffs.iter().take(10) {
            eprintln!("    {x}");
        }
        total += diffs.len();
        compared += 1;
    }
    let _ = std::fs::remove_dir_all(&tmp);
    eprintln!("comparados {compared}, sin comparar {skipped}, diferencias {total}");
    assert!(compared > 0, "ningun .pbix comparable");
    assert_eq!(total, 0, "Binam Data difiere de pbixray");
}
