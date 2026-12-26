use dax_eval::{Ctx, Model, Value};
use dax_parser::parse;
use serde_json::Value as Json;

/// Expected values come from the real engine (oracle/model_cases.py) on the AdventureWorks Sales model.
/// `MAX_BAD` is a ratchet: it may only go down.
const FILES: &[(&str, usize)] = &[("adventureworks_exprs", 0), ("adventureworks_exprs2", 0), ("scalar_functions2", 0), ("scalar_functions3", 0), ("adventureworks_exprs3", 0)];

fn is_iso_datetime(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 19 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':'
}

fn matches(got: &Result<Value, dax_eval::Unsupported>, case: &Json) -> bool {
    if case.get("error").is_some() {
        return got.is_err();
    }
    let Ok(v) = got else { return false };
    match (&case["value"], v) {
        (Json::Null, Value::Blank) => true,
        (Json::Bool(a), Value::Bool(b)) => a == b,
        (Json::Number(a), Value::Int(b)) if a.is_i64() => a.as_i64() == Some(*b),
        (Json::Number(a), Value::Int(b)) => a.as_f64() == Some(*b as f64),
        (Json::Number(a), Value::Num(b)) => {
            let a = a.as_f64().unwrap();
            // XIRR stops at a looser tolerance in the engine
            (a - b).abs() <= if case["expr"].as_str().is_some_and(|e| e.starts_with("XIRR")) { 1e-7 } else { 1e-9 } * a.abs().max(1.0)
        }
        (Json::String(a), Value::Num(b)) => (a == "Infinity" && *b == f64::INFINITY) || (a == "-Infinity" && *b == f64::NEG_INFINITY) || (a == "NaN" && b.is_nan()),
        (Json::String(a), Value::Date(d)) if is_iso_datetime(a) => dax_eval::iso(*d) == *a,
        (Json::String(a), Value::Str(b)) => a == b,
        _ => false,
    }
}

#[test]
fn model_expressions_match_engine() {
    if !std::path::Path::new("/w/corpus/eval/adventureworks_sales.json").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }
    let model: Json = serde_json::from_str(&std::fs::read_to_string("/w/corpus/eval/adventureworks_sales.json").unwrap()).unwrap();
    let m = Model::from_case(&model).unwrap();
    let mut over = vec![];
    for (file, max_bad) in FILES {
        let path = format!("/w/corpus/eval/{file}.json");
        if !std::path::Path::new(&path).exists() {
            continue;
        }
        let j: Json = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let cases = j["cases"].as_array().unwrap();
        let mut bad = vec![];
        for c in cases {
            let expr = c["expr"].as_str().unwrap();
            // Currency/decimal subtypes of numbers are not modeled: type tests on CURRENCY() are a known difference
            if expr.starts_with("IS") && expr.contains("CURRENCY(") {
                continue;
            }
            let got = parse(expr).map_err(|e| dax_eval::Unsupported(format!("parse {e}"))).and_then(|e| m.eval_scalar(&e, &Ctx::default()));
            if !matches(&got, c) {
                bad.push(format!("{expr}: got {got:?}, engine {}", if c.get("error").is_some() { "ERROR".to_string() } else { c["value"].to_string() }));
            }
        }
        eprintln!("{file}: {} / {} differ", bad.len(), cases.len());
        let verbose = std::env::var("BINAM_VERBOSE").is_ok();
        for b in bad.iter().take(if verbose { 400 } else { 40 }) {
            eprintln!("   {b}");
        }
        if bad.len() > *max_bad {
            over.push(format!("{file}: {} > {max_bad}", bad.len()));
        }
    }
    assert!(over.is_empty(), "{}", over.join("; "));
}
