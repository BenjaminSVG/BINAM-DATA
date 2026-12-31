use dax_eval::{Ctx, Model, Value};
use dax_parser::parse;
use serde_json::Value as Json;

/// Expected strings come from the live engine (oracle/format_cases.py). `MAX_BAD` is a ratchet: it only goes down.
const MAX_BAD: usize = 0;

#[test]
fn format_matches_engine() {
    let path = "/w/corpus/eval/format_cases.json";
    if !std::path::Path::new(path).exists() {
        eprintln!("skipped: needs corpus (oracle/format_cases.py)");
        return;
    }
    let j: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let m = Model::empty();
    let (mut bad, cases) = (vec![], j["cases"].as_array().unwrap());
    for c in cases {
        let expr = c["expr"].as_str().unwrap();
        let got = parse(expr).map_err(|e| dax_eval::Unsupported(format!("parse {e}"))).and_then(|e| m.eval_scalar(&e, &Ctx::default()));
        let ok = if c.get("error").is_some() { got.is_err() } else { matches!((&got, c["value"].as_str()), (Ok(Value::Str(g)), Some(w)) if g.as_ref() == w) };
        if !ok {
            bad.push(format!("{expr}: got {got:?}, engine {}", if c.get("error").is_some() { "ERROR".into() } else { c["value"].to_string() }));
        }
    }
    eprintln!("format: {} / {} differ", bad.len(), cases.len());
    for b in bad.iter().take(120) {
        eprintln!("   {b}");
    }
    assert!(bad.len() <= MAX_BAD, "{} > {MAX_BAD}", bad.len());
}
