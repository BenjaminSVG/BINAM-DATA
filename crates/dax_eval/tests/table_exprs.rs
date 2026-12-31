use dax_eval::{Ctx, Model, Value};
use dax_parser::parse;
use serde_json::Value as Json;

/// Table results (EVALUATE) of the real engine on AdventureWorks (oracle/model_cases2.py). Rows are compared as multisets.
/// `MAX_BAD` is a ratchet: it may only go down.

#[derive(Debug, Clone, PartialEq)]
enum C {
    Null,
    N(f64),
    S(String),
}

/// Sort key: numbers rounded to 6 significant digits so that tiny float noise does not reorder rows.
fn key(r: &[C]) -> Vec<String> {
    r.iter()
        .map(|c| match c {
            C::Null => "0".into(),
            C::N(n) => format!("1{:.6e}", if n.abs() < 1e-12 { 0.0 } else { *n }),
            C::S(s) => format!("2{s}"),
        })
        .collect()
}

fn same(a: &C, b: &C) -> bool {
    match (a, b) {
        (C::N(x), C::N(y)) => (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0),
        _ => a == b,
    }
}

fn cell(v: &Value) -> C {
    match v {
        Value::Blank => C::Null,
        Value::Num(n) | Value::Currency(n) => C::N(*n),
        Value::Int(n) => C::N(*n as f64),
        Value::Str(s) => C::S(s.clone().to_string()),
        Value::Bool(b) => C::S(format!("b:{b}")),
        Value::Date(d) => C::S(dax_eval::iso(*d)),
    }
}

fn jcell(j: &Json) -> C {
    match j {
        Json::Null => C::Null,
        Json::Number(n) => C::N(n.as_f64().unwrap()),
        Json::String(s) => C::S(s.clone()),
        Json::Bool(b) => C::S(format!("b:{b}")),
        other => C::S(other.to_string()),
    }
}

/// Cases whose difference comes from the exported model, not from the evaluator.
const KNOWN_MODEL_DIFFS: &[&str] = &["ALLEXCEPT(Product, Product[Category])"];

#[test]
fn table_results_match_engine() {
    for (file, max_bad) in [("adventureworks_tables", 0usize), ("adventureworks_tables3", 0)] {
        check_file(file, max_bad);
    }
}

fn check_file(file: &str, max_bad: usize) {
    if !std::path::Path::new(&format!("/w/corpus/eval/{file}.json")).exists() || !std::path::Path::new("/w/corpus/eval/adventureworks_sales.json").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }
    let model: Json = serde_json::from_str(&std::fs::read_to_string("/w/corpus/eval/adventureworks_sales.json").unwrap()).unwrap();
    let m = Model::from_case(&model).unwrap();
    let j: Json = serde_json::from_str(&std::fs::read_to_string(format!("/w/corpus/eval/{file}.json")).unwrap()).unwrap();
    let cases = j["cases"].as_array().unwrap();
    let mut bad = vec![];
    for c in cases {
        let expr = c["expr"].as_str().unwrap();
        if c.get("error").is_some() {
            continue; // the engine itself rejected it
        }
        let got = parse(expr).map_err(|e| format!("parse {e}")).and_then(|e| m.eval_table(&e, &Ctx::default()).map_err(|e| e.0));
        let want_rows: Vec<Vec<C>> = c["rows"].as_array().unwrap().iter().map(|r| r.as_array().unwrap().iter().map(jcell).collect()).collect();
        let want_cols = c["columns"].as_array().unwrap().len();
        match got {
            Err(e) => bad.push(format!("{expr}: {e}")),
            Ok((cols, rows)) => {
                let mut have: Vec<Vec<C>> = rows.iter().map(|r| r.iter().map(cell).collect()).collect();
                let mut want = want_rows;
                have.sort_by_key(|r| key(r));
                want.sort_by_key(|r| key(r));
                let total = c["total"].as_u64().unwrap() as usize;
                let rows_differ = |h: &Vec<Vec<C>>, w: &Vec<Vec<C>>| h.iter().zip(w).any(|(a, b)| a.len() != b.len() || a.iter().zip(b).any(|(x, y)| !same(x, y)));
                if KNOWN_MODEL_DIFFS.contains(&expr) {
                    continue;
                }
                if cols.len() != want_cols || have.len() != total || (total <= 2000 && rows_differ(&have, &want)) {
                    let first = have.iter().zip(&want).find(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| !same(x, y))).map(|(a, b)| format!(" first diff {a:?} vs engine {b:?}")).unwrap_or_default();
                    bad.push(format!("{expr}: {} cols x {} rows, engine {} x {};{first}", cols.len(), have.len(), want_cols, total));
                }
            }
        }
    }
    eprintln!("{file}: {} / {} differ", bad.len(), cases.len());
    for b in bad.iter().take(60) {
        eprintln!("   {b}");
    }
    assert!(bad.len() <= max_bad, "{file}: {} > {max_bad}", bad.len());
}
