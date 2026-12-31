use dax_eval::{Ctx, Model, Value};
use dax_parser::parse;
use serde_json::Value as Json;

/// Expected values were produced by the real engine (oracle/edge_cases.py). `MAX_BAD` is a ratchet.
/// The residue (see EDGE_LIMIT to list it) is engine quirks not modelled yet: SEARCH/FIND with empty text, FIXED(1E+300) digits, WEEKDAY/DAY of negative serials,
/// TIMEVALUE/DATEVALUE of numbers, a few BLANK/"" coercions. Cases with the text "12.5" are skipped: the engine parses it with the machine's regional settings
/// (as a time or with a different decimal separator), so the expected value is locale dependent.
const MAX_BAD: usize = 0;

fn is_iso_datetime(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 19 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':' && b[4..].iter().all(|c| c.is_ascii())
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
        (Json::Number(a), Value::Num(b) | Value::Currency(b)) => {
            let a = a.as_f64().unwrap();
            (a - b).abs() <= 1e-9 * a.abs().max(1.0)
        }
        (Json::String(a), Value::Num(b)) => (a == "Infinity" && *b == f64::INFINITY) || (a == "-Infinity" && *b == f64::NEG_INFINITY) || (a == "NaN" && b.is_nan()),
        (Json::String(a), Value::Date(d)) if is_iso_datetime(a) => dax_eval::iso(*d) == *a,
        (Json::String(a), Value::Str(b)) => a.as_str() == b.as_ref(),
        _ => false,
    }
}

#[test]
fn edge_cases_match_engine() {
    if !std::path::Path::new("/w/corpus/eval/edge_cases.json").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    let j: Json = serde_json::from_str(&std::fs::read_to_string("/w/corpus/eval/edge_cases.json").unwrap()).unwrap();
    let m = Model::empty();
    let mut bad = vec![];
    let cases = j["cases"].as_array().unwrap();
    for c in cases {
        let expr = c["expr"].as_str().unwrap();
        if expr.contains("\"12.5\"") {
            continue;
        }
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            parse(expr).map_err(|e| dax_eval::Unsupported(format!("parse {e}"))).and_then(|e| m.eval_scalar(&e, &Ctx::default()))
        }))
        .unwrap_or_else(|_| Err(dax_eval::Unsupported("PANIC".into())));
        if !matches(&got, c) {
            bad.push(format!("{expr}: got {got:?}, engine {}", if c.get("error").is_some() { "ERROR".to_string() } else { c["value"].to_string() }));
        }
    }
    eprintln!("edge: {} / {} differ", bad.len(), cases.len());
    for b in bad.iter().take(std::env::var("EDGE_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(150)) {
        eprintln!("   {b}");
    }
    assert!(bad.len() <= MAX_BAD, "{} > {MAX_BAD}", bad.len());
}
