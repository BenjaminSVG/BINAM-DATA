use dax_eval::{Ctx, Model, Unsupported, Value};
use serde_json::Value as Json;

/// Expected values come from the oracle (pbi2ppt evaluator, validated against the live engine), exported to corpus/eval.
/// `MAX_BAD` is a ratchet: the number of known-unsupported/differing checks per case may only go down.
const MAX_BAD: &[(&str, usize)] = &[("corporate_spend", 0), ("store_sales", 0), ("adventureworks_sales", 0)];

fn same(got: &Result<Value, Unsupported>, exp: &Json) -> bool {
    match (got, exp) {
        (Ok(Value::Blank), Json::Null) => true,
        (Ok(Value::Int(g)), Json::Number(e)) if e.is_i64() => e.as_i64() == Some(*g),
        (Ok(Value::Int(g)), Json::Number(e)) => e.as_f64() == Some(*g as f64),
        (Ok(Value::Num(g) | Value::Currency(g)), Json::Number(e)) => {
            let e = e.as_f64().unwrap();
            (g - e).abs() <= 1e-9 * e.abs().max(1.0)
        }
        (Ok(Value::Str(g)), Json::String(e)) => g.as_ref() == e.as_str(),
        _ => false,
    }
}

fn run(case: &str) -> (usize, Vec<String>) {
    let j: Json = serde_json::from_str(&std::fs::read_to_string(format!("/w/corpus/eval/{case}.json")).unwrap()).unwrap();
    let m = Model::from_case(&j).unwrap();
    let (mut bad, mut checked) = (vec![], 0);
    for (g, rows) in j["grouped"].as_object().unwrap() {
        let (t, c) = g.split_once('|').unwrap();
        for (val, ms) in rows.as_object().unwrap() {
            for (name, exp) in ms.as_object().unwrap() {
                checked += 1;
                // Desktop (medido con la misma forma en tienda_desktop.rs): FILTER(ALL(T), ...) quita tambien el filtro de las
                // tablas relacionadas con T, asi que el valor no varia por distrito. El evaluador de origen no lo hacia.
                let exp = if name == "New stores" && g == "District|District" { &j["measures"][name]["total"] } else { exp };
                let got = m.measure(name, &Ctx::default().grouped(t, c, &Value::Str(val.clone().into())));
                if !same(&got, exp) {
                    bad.push(format!("{g}={val} {name}: got {got:?}, expected {exp}"));
                }
            }
        }
    }
    for (name, exp) in j["measures"].as_object().unwrap() {
        if exp.get("oracle_error").is_some() {
            continue;
        }
        checked += 1;
        let got = m.measure(name, &Ctx::default());
        if !same(&got, &exp["total"]) {
            bad.push(format!("{name}: got {got:?}, expected {}", exp["total"]));
        }
    }
    (checked, bad)
}

#[test]
fn cases_match_oracle() {
    if !std::path::Path::new("/w/corpus/eval").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    let mut fail = vec![];
    for (case, max_bad) in MAX_BAD {
        if !std::path::Path::new(&format!("/w/corpus/eval/{case}.json")).exists() {
            continue;
        }
        let (checked, bad) = run(case);
        eprintln!("{case}: {} / {checked} differ", bad.len());
        for b in bad.iter().take(40) {
            eprintln!("   {b}");
        }
        if bad.len() > *max_bad {
            fail.push(format!("{case}: {} > {max_bad}", bad.len()));
        }
    }
    assert!(fail.is_empty(), "{}", fail.join("; "));
}
