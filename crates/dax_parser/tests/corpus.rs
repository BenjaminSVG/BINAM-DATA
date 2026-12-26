use dax_parser::parse;
use serde_json::Value;

/// (label, expression) for every measure, calculated column and calculated table in corpus/models.
fn exprs() -> Vec<(String, String)> {
    let mut v = vec![];
    for e in std::fs::read_dir("/w/corpus/models").unwrap() {
        let p = e.unwrap().path();
        let d: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        for k in ["dax_measures", "dax_columns", "dax_tables"] {
            for r in d[k].as_array().unwrap() {
                if let Some(x) = r["Expression"].as_str() {
                    let who = r["Name"].as_str().or(r["ColumnName"].as_str()).or(r["TableName"].as_str()).unwrap_or("");
                    v.push((format!("{} {k} {who}", p.file_name().unwrap().to_string_lossy()), x.to_string()));
                }
            }
        }
    }
    v
}

#[test]
fn corpus_expressions_parse_and_roundtrip() {
    if !std::path::Path::new("/w/corpus/models").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    let xs = exprs();
    assert!(xs.len() > 300, "corpus size {}", xs.len());
    let mut bad = vec![];
    for (n, x) in &xs {
        match parse(x) {
            Err(e) => bad.push(format!("{n}: {e}  <<{}>>", x.chars().take(90).collect::<String>().replace('\n', " "))),
            Ok(a) => match parse(&a.to_string()) {
                Ok(b) if a == b => {}
                other => bad.push(format!("{n}: roundtrip differs {:?}", other.err().map(|e| e.0))),
            },
        }
    }
    assert!(bad.is_empty(), "{} / {} failed:\n{}", bad.len(), xs.len(), bad.iter().take(15).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn precedence() {
    assert_eq!(parse("1 + 2 * 3 ^ 2").unwrap().to_string(), "(1 + (2 * (3 ^ 2)))");
    assert_eq!(parse("a = 1 && b = 2 || c").unwrap().to_string(), "(((a = 1) && (b = 2)) || c)");
    assert_eq!(parse("VAR x = 1 RETURN x + 1").unwrap().to_string(), "VAR x = 1 RETURN (x + 1)");
    assert_eq!(parse("'My T'[C] IN {1,2}").unwrap().to_string(), "('My T'[C] IN {1, 2})");
    assert!(parse("CALCULATE(").is_err());
}

#[test]
fn power_is_right_associative_and_binds_tighter_than_unary_minus() {
    // both verified against the engine: 2^3^2 = 512, -2^2 = -4
    assert_eq!(parse("2 ^ 3 ^ 2").unwrap().to_string(), "(2 ^ (3 ^ 2))");
    assert_eq!(parse("-2 ^ 2").unwrap().to_string(), "-((2 ^ 2))");
    assert_eq!(parse("2 ^ -1").unwrap().to_string(), "(2 ^ -(1))");
}
