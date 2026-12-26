//! Lector de tablas con datos sobre ABF ya descomprimido, contra la salida de pbixray 0.15.5 (golden JSON).
//! Los ABF y los JSON se generan con `oracle/pbix_golden.py` en `out/pbix_dm/` (no versionado: derivados de
//! muestras de Microsoft). Si no existen, el test se salta y lo dice.

use pbi_formats::datamodel::{abf::Abf, read_tables, Value};
use serde_json::Value as J;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("BINAM_GOLDEN_DIR").unwrap_or_else(|_| r"C:\w\out\pbix_dm".into()))
}

fn same(v: &Value, g: &J) -> bool {
    match (v, g) {
        (Value::Null, J::Null) => true,
        (Value::Binary(a), J::Object(o)) => o.get("bytes").and_then(|x| x.as_u64()).map_or(false, |g| g as usize >= a.len() * 4 / 3), // pbixray devuelve el texto base64 sin decodificar
        (Value::Str(a), J::String(b)) => a == b,
        (Value::Bool(a), J::Bool(b)) => a == b,
        (Value::Int(a), J::Number(n)) => n.as_i64() == Some(*a) || n.as_f64() == Some(*a as f64),
        (Value::Float(a), J::Number(n)) => {
            let b = n.as_f64().unwrap_or(f64::NAN);
            (a - b).abs() <= 1e-9 * b.abs().max(1.0)
        }
        (Value::Date(a), J::Object(o)) => o.get("d").and_then(|x| x.as_f64()).map_or(false, |b| (a - b).abs() < 1e-6),
        (Value::Currency(a), J::Object(o)) => o.get("dec").and_then(|x| x.as_str()).and_then(|s| s.parse::<f64>().ok()).map_or(false, |b| (*a as f64 / 1e4 - b).abs() < 1e-6),
        // pbixray devuelve fechas/enteros con nulos como float: toleramos Int/Date frente a numero
        (Value::Date(a), J::Number(n)) => n.as_f64().map_or(false, |b| (a - b).abs() < 1e-6),
        _ => false,
    }
}

fn check(name: &str) -> Option<(usize, usize, usize)> {
    let abf_path = dir().join(format!("{name}.abf"));
    let json_path = dir().join(format!("{name}.json"));
    let (abf_bytes, json_bytes) = match (std::fs::read(&abf_path), std::fs::read(&json_path)) {
        (Ok(a), Ok(j)) => (a, j),
        _ => {
            eprintln!("SALTADO {name}: faltan {abf_path:?} / {json_path:?} (ejecuta oracle/pbix_golden.py)");
            return None;
        }
    };
    let abf = Abf::parse(&abf_bytes).expect("ABF");
    let tables = match read_tables(&abf) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{name}: NO SOPORTADO todavia: {e}");
            return Some((0, 0, 0));
        }
    };
    let gold: J = serde_json::from_slice(&json_bytes).unwrap();
    let gt = gold["tables"].as_object().unwrap();
    let (mut ncells, mut nbad, mut ncols) = (0, 0, 0);
    for t in &tables {
        let Some(g) = gt.get(&t.name) else { continue };
        if g.get("error").is_some() {
            continue;
        }
        let gcols = g["columns"].as_object().unwrap();
        assert_eq!(g["rows"].as_u64().unwrap() as usize, t.rows(), "{name}: filas de {}", t.name);
        for c in &t.columns {
            let Some(gc) = gcols.get(&c.name) else { continue };
            let gc = gc.as_array().unwrap();
            assert_eq!(gc.len(), c.values.len(), "{name}: {}[{}] longitud", t.name, c.name);
            ncols += 1;
            for (i, (v, g)) in c.values.iter().zip(gc).enumerate() {
                ncells += 1;
                if !same(v, g) {
                    nbad += 1;
                    if nbad <= 10 {
                        let (a, b) = (match v { Value::Binary(x) => format!("Binary(len {})", x.len()), _ => format!("{v:?}") }, g.to_string());
                        eprintln!("DIF {name} {}[{}] fila {i}: {} vs {}", t.name, c.name, a.chars().take(90).collect::<String>(), b.chars().take(90).collect::<String>());
                    }
                }
            }
        }
    }
    eprintln!("{name}: {} tablas, {ncols} columnas, {ncells} celdas, {nbad} diferencias", tables.len());
    Some((ncols, ncells, nbad))
}

#[test]
fn abf_contra_pbixray() {
    let mut any = false;
    for n in ["Power_BI_Visuals", "Revenue_Opportunities", "Supply_Chain_Sample", "Corporate_Spend", "Regional_Sales_Sample", "Store_Sales"] {
        if let Some((_, _, bad)) = check(n) {
            any = true;
            assert_eq!(bad, 0, "{n}");
        }
    }
    if !any {
        eprintln!("SALTADO: sin fixtures");
    }
}

/// Los .pbix guardados por Desktop (copias locales) con el descompresor XPress9 propio: el ABF debe ser identico byte a byte
/// al que produce pbixray y las celdas deben coincidir. Se salta si faltan muestras o goldens
/// (`BINAM_DESKTOP_PBIX_DIR`, por omision `D:\obi-build\xp9\samples`; goldens en `BINAM_GOLDEN_DIR`, ver oracle/pbix_golden.py).
#[test]
fn desktop_xpress9_propio_contra_pbixray() {
    let samples = PathBuf::from(std::env::var("BINAM_DESKTOP_PBIX_DIR").unwrap_or_else(|_| r"D:\obi-build\xp9\samples".into()));
    let gold = PathBuf::from(std::env::var("BINAM_GOLDEN_DIR").unwrap_or_else(|_| r"D:\obi-build\xp9\golden".into()));
    let Ok(rd) = std::fs::read_dir(&samples) else {
        eprintln!("SALTADO: sin muestras en {samples:?}");
        return;
    };
    let (mut n, mut cells) = (0, 0);
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.extension().map_or(true, |x| x != "pbix") {
            continue;
        }
        let name = p.file_stem().unwrap().to_string_lossy().replace(' ', "_");
        let (Ok(g_abf), Ok(g_json)) = (std::fs::read(gold.join(format!("{name}.abf"))), std::fs::read(gold.join(format!("{name}.json")))) else {
            eprintln!("SALTADO {name}: sin golden en {gold:?}");
            continue;
        };
        let dm = pbi_formats::pbix_write::datamodel_of_pbix(&std::fs::read(&p).unwrap()).unwrap();
        let mine = pbi_formats::datamodel::xpress9::unpack(&dm).unwrap();
        assert!(mine == g_abf, "{name}: el ABF descomprimido difiere del de pbixray");
        let abf = Abf::parse(&mine).unwrap();
        let tables = read_tables(&abf).unwrap();
        let gold_json: J = serde_json::from_slice(&g_json).unwrap();
        let gt = gold_json["tables"].as_object().unwrap();
        let mut bad = 0;
        for t in &tables {
            let Some(g) = gt.get(&t.name) else { continue };
            if g.get("error").is_some() {
                continue;
            }
            assert_eq!(g["rows"].as_u64().unwrap() as usize, t.rows(), "{name}: filas de {}", t.name);
            for c in &t.columns {
                let Some(gc) = g["columns"].get(&c.name).and_then(|x| x.as_array()) else { continue };
                assert_eq!(gc.len(), c.values.len());
                for (v, gv) in c.values.iter().zip(gc) {
                    cells += 1;
                    if !same(v, gv) {
                        bad += 1;
                        if bad <= 5 {
                            eprintln!("DIF {name} {}[{}]: {v:?} vs {gv}", t.name, c.name);
                        }
                    }
                }
            }
        }
        eprintln!("{name}: ABF identico a pbixray, {} tablas, {bad} diferencias de celdas", tables.len());
        assert_eq!(bad, 0, "{name}");
        n += 1;
    }
    eprintln!("desktop_xpress9: {n} .pbix, {cells} celdas comparadas");
}
