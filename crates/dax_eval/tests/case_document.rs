//! Escribir el proyecto celda a celda produce el mismo texto que montar primero el documento entero.

use dax_eval::{Model, Value};

#[test]
fn case_document_writes_the_same_bytes_as_to_case() {
    let mut m = Model::empty();
    let columns = vec![
        ("n".to_string(), vec![Value::Num(1.0), Value::Num(0.1 + 0.2), Value::Num(f64::NAN), Value::Blank, Value::Num(1e300)]),
        ("i".to_string(), vec![Value::Int(9_007_199_254_740_993), Value::Int(-1), Value::Blank, Value::Currency(2.5), Value::Bool(true)]),
        ("d".to_string(), vec![Value::Date(0), Value::Date(86_401), Value::Date(0), Value::Blank, Value::Date(-1)]),
        ("Año \"x\"".to_string(), ["á", "", "2024-01-01", "<\n\u{1}", "a"].map(|s| Value::Str(s.into())).to_vec()),
    ];
    m.set_table("Zeta", columns.clone());
    m.set_table("álfa", columns[..1].to_vec());
    m.set_table("Vacía", vec![]);
    let text = serde_json::to_string(&m.to_case()).unwrap();
    assert_eq!(serde_json::to_string(&m.case_document(&m.case_skeleton())).unwrap(), text);
    assert!(text.contains(r#"{"date":"#), "{text}");
}
