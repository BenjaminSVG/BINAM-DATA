use std::cmp::Ordering;

use dax_eval::{cmp_values, json_value, json_value_float_only, value_json, Model, Query, Value};
use serde_json::json;

const BASE: i64 = 1 << 53;
const NEXT: i64 = BASE + 1;

fn scalar(model: &mut Model, dax: &str) -> Value {
    model
        .run_dax(&format!("EVALUATE ROW(\"result\", {dax})"))
        .unwrap_or_else(|e| panic!("{dax}: {e:?}"))[0]
        .rows[0][0]
        .clone()
}

#[test]
fn exact_integer_keys_and_json() {
    for limit in [BASE - 1, BASE, -BASE, 1 - BASE] {
        assert!(matches!(Value::int(limit), Value::Num(_)));
    }
    for n in [NEXT, -NEXT, 1 << 60, i64::MIN, i64::MAX] {
        let value = Value::int(n);
        assert!(matches!(value, Value::Int(_)));
        let serialized = value_json(&value);
        assert_eq!(serialized.to_string(), n.to_string());
        assert_eq!(json_value(&serialized), value);
        assert_eq!(json_value_float_only(&serialized), Value::Num(n as f64));
    }
    assert!(matches!(
        json_value(&json!(9_007_199_254_740_994.0)),
        Value::Num(_)
    ));
    let exact = Value::int(1 << 60);
    let float = Value::Num((1_i64 << 60) as f64);
    assert_eq!(exact, float);
    assert_eq!(exact.key(), float.key());
    assert_ne!(Value::int(NEXT).key(), Value::int(BASE).key());
    assert_eq!(
        cmp_values(&Value::int(NEXT), &Value::int(BASE)),
        Ordering::Greater
    );
    assert_eq!(
        cmp_values(&Value::Num(-(i64::MIN as f64)), &Value::int(i64::MAX)),
        Ordering::Greater
    );
}

#[test]
fn exact_integer_dax_expressions() {
    let mut model = Model::empty();
    for (expr, expected) in [
        ("9007199254740993 + 0", NEXT),
        ("9007199254740993 * 1", NEXT),
        ("9007199254740993 - 1", BASE),
        ("9007199254740993 - 9007199254740992.0", 1),
        ("-9007199254740993", -NEXT),
        ("-9223372036854775808", i64::MIN),
        ("ABS(-9007199254740993)", NEXT),
        ("INT(9223372036854775807)", i64::MAX),
        ("ROUND(9007199254740993, 0)", NEXT),
        ("ROUNDUP(9007199254740993, -1)", 9_007_199_254_741_000),
        ("ROUNDDOWN(-9007199254740993, 0)", -NEXT),
        ("TRUNC(9007199254740993)", NEXT),
        (r#"VALUE("9,007,199,254,740,993")"#, NEXT),
        (r#"CONVERT("9223372036854775807", INTEGER)"#, i64::MAX),
        (r#"PATHITEM("1|9007199254740993", 2, INTEGER)"#, NEXT),
        ("MAX(9007199254740992, 9007199254740993)", NEXT),
        ("MIN(9007199254740992, 9007199254740993)", BASE),
    ] {
        assert_eq!(scalar(&mut model, expr), Value::int(expected), "{expr}");
    }
    assert_eq!(
        scalar(&mut model, "9007199254740993 = 9007199254740992.0"),
        Value::Bool(false)
    );
    assert!(matches!(
        scalar(&mut model, "9223372036854775807 + 1"),
        Value::Num(_)
    ));
    assert!(matches!(
        scalar(&mut model, "9223372036854775808"),
        Value::Num(_)
    ));
    assert_eq!(
        scalar(&mut model, r##"FORMAT(1234567890123456789, "#,##0")"##),
        Value::Str("1,234,567,890,123,456,789".into())
    );
    assert_eq!(
        scalar(&mut model, r#"FORMAT(12345678901234567890, "0")"#),
        Value::Str("12345678901234600000".into())
    );
    assert_eq!(
        scalar(&mut model, r#"FORMAT(-9223372036854775808, "0.00")"#),
        Value::Str("-9223372036854775808.00".into())
    );
}

#[test]
fn exact_integer_grouping_relationships_and_filters() {
    let case = json!({
        "tables": {
            "Fact": {"columns": [
                {"name": "id", "values": [BASE, NEXT]},
                {"name": "amount", "values": [7, 11]},
                {"name": "mixed", "values": [1, NEXT]},
                {"name": "signed", "values": [-NEXT, BASE]}
            ]},
            "Dim": {"columns": [
                {"name": "id", "values": [BASE.to_string(), NEXT.to_string()]},
                {"name": "name", "values": ["base", "next"]}
            ]}
        },
        "relationships": [{"from": ["Fact", "id"], "to": ["Dim", "id"], "active": true}],
        "measures": {}
    });
    let mut model = Model::from_case(&case).unwrap();
    assert_eq!(
        scalar(&mut model, "DISTINCTCOUNT(Fact[id])"),
        Value::Num(2.0)
    );
    assert_eq!(
        scalar(
            &mut model,
            "COUNTROWS(FILTER(Fact, Fact[id] = 9007199254740993))"
        ),
        Value::Num(1.0)
    );
    assert_eq!(
        scalar(
            &mut model,
            r#"CALCULATE(SUM(Fact[amount]), Dim[name] = "next")"#
        ),
        Value::Num(11.0)
    );
    assert_eq!(scalar(&mut model, "SUM(Fact[mixed])"), Value::int(NEXT + 1));
    assert_eq!(scalar(&mut model, "SUM(Fact[signed])"), Value::Num(-1.0));
    assert_eq!(
        scalar(&mut model, "SUMX({1, BLANK(), 9007199254740993}, [Value])"),
        Value::int(NEXT + 1)
    );
    assert_eq!(scalar(&mut model, "MIN(Fact[id])"), Value::int(BASE));
    assert_eq!(scalar(&mut model, "MAX(Fact[id])"), Value::int(NEXT));
    let mut query = Query {
        groups: vec![("Fact".into(), "id".into())],
        order: Some((0, false)),
        ..Default::default()
    };
    assert_eq!(
        model.query(&query).unwrap().rows,
        vec![vec![Value::int(BASE)], vec![Value::int(NEXT)]]
    );
    query.filters = vec![("Fact".into(), "id".into(), vec![json_value(&json!(NEXT))])];
    assert_eq!(
        model.query(&query).unwrap().rows,
        vec![vec![Value::int(NEXT)]]
    );

    let mut legacy_model = Model::from_case_float_only(&case).unwrap();
    assert!(matches!(
        scalar(&mut legacy_model, "VALUE(\"9007199254740993\")"),
        Value::Num(_)
    ));
    assert_eq!(
        scalar(&mut legacy_model, "DISTINCTCOUNT(Fact[id])"),
        Value::Num(1.0)
    );
    assert_eq!(
        scalar(
            &mut legacy_model,
            r#"CALCULATE(SUM(Fact[amount]), Dim[name] = "base")"#
        ),
        Value::Num(18.0)
    );
}
