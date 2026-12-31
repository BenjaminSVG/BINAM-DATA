//! Las sumas fila a fila calculadas leyendo las columnas dan lo mismo que evaluando fila por fila.

use dax_eval::{Model, Value};

fn model() -> Model {
    let mut m = Model::empty();
    let n = |v: &[Option<f64>]| v.iter().map(|x| x.map_or(Value::Blank, Value::Num)).collect::<Vec<_>>();
    m.set_table("T", vec![
        ("n".into(), n(&[Some(2.0), None, Some(0.0), Some(-3.5), Some(7.0)])),
        ("i".into(), vec![Value::Int(1), Value::Int(2), Value::Blank, Value::Int(9007199254740993), Value::Int(4)]),
        ("m".into(), vec![Value::Currency(1.25), Value::Currency(2.5), Value::Currency(3.0), Value::Blank, Value::Currency(0.1)]),
        ("d".into(), vec![Value::Date(86400), Value::Blank, Value::Date(172800), Value::Date(0), Value::Date(86400)]),
        ("s".into(), vec![Value::Str("1".into()), Value::Str("".into()), Value::Str("x".into()), Value::Blank, Value::Str("2".into())]),
    ]);
    m
}

fn run(m: &mut Model, expr: &str) -> String {
    let q = format!("EVALUATE ROW(\"v\", {expr})");
    match m.run_dax(&q) {
        Ok(r) => format!("{:?}", r[0].rows),
        Err(e) => format!("error: {}", e.0),
    }
}

#[test]
fn batched_rows_equal_row_by_row() {
    let mut m = model();
    let exprs = [
        "T[n]", "T[n] * T[i]", "T[n] + 1", "T[n] - T[m]", "T[m] * T[m]", "T[i] + T[i]", "T[i] * 2", "T[n] / T[n]",
        "T[n] / 0", "T[d] + 1", "T[d] - T[d]", "T[d] + T[i]", "T[s] * 2", "T[s] + T[n]", "2 * 3",
    ];
    for f in ["SUMX", "AVERAGEX", "MINX", "MAXX", "COUNTX", "COUNTAX"] {
        for e in exprs {
            for table in ["T", "FILTER(T, T[i] > 1)"] {
                // `IF(TRUE(), …)` obliga a evaluar fila por fila
                let batched = run(&mut m, &format!("{f}({table}, {e})"));
                let slow = run(&mut m, &format!("{f}({table}, IF(TRUE(), {e}))"));
                assert_eq!(batched, slow, "{f}({table}, {e})");
                assert!(f != "SUMX" || e != "T[n]" || !batched.starts_with("error"), "{batched}");
            }
        }
    }
}
