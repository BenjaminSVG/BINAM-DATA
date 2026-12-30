use dax_eval::{Model, Value};
use serde_json::json;

#[test]
fn currency_keeps_its_type_through_a_variable() {
    let mut model = Model::empty();
    let rows = model.run_dax(
        r#"EVALUATE ROW("currency", VAR c = CURRENCY(1.5) RETURN ISCURRENCY(c),
            "decimal", ISDECIMAL(CURRENCY(1)), "double", ISDOUBLE(CURRENCY(1.5)),
            "number", CURRENCY(1.23456))"#,
    ).unwrap().remove(0).rows;
    assert_eq!(rows, vec![vec![Value::Bool(true), Value::Bool(true), Value::Bool(false), Value::Currency(1.2346)]]);
    assert_eq!(dax_eval::value_json(&rows[0][3]), json!(1.2346));
}

#[test]
fn joins_projected_columns_and_rolls_up_whole_groups() {
    let mut model = Model::empty();
    model.set_table("T", vec![
        ("Id".into(), vec![Value::int(1), Value::int(2), Value::int(3)]),
        ("Category".into(), vec![Value::Str("A".into()), Value::Str("A".into()), Value::Str("B".into())]),
    ]);
    let rows = model.run_dax(
        r#"DEFINE VAR l = SELECTCOLUMNS(FILTER(T, T[Id] <= 2), "X", T[Id] + 0)
           VAR r = SELECTCOLUMNS(FILTER(T, T[Id] >= 2), "X", T[Id] + 0)
           EVALUATE ROW("inner", COUNTROWS(NATURALINNERJOIN(l, r)),
               "outer", COUNTROWS(NATURALLEFTOUTERJOIN(l, r)),
               "grouped", COUNTROWS(SUMMARIZE(T, ROLLUP(ROLLUPGROUP(T[Category], T[Id])))),
               "plain", COUNTROWS(SUMMARIZE(T, ROLLUP(T[Category], T[Id]))))"#,
    ).unwrap().remove(0).rows;
    assert_eq!(rows, vec![vec![
        Value::int(1), Value::int(2), Value::int(4), Value::int(6),
    ]]);
}

#[test]
fn currency_values_aggregate_like_numbers() {
    let mut model = Model::empty();
    model.set_table("T", vec![("Id".into(), vec![Value::int(1), Value::int(2)])]);
    let rows = model.run_dax(
        r#"DEFINE VAR t = ADDCOLUMNS(T, "C", CURRENCY(T[Id] + 0.25))
           EVALUATE ROW("sum", SUMX(t, [C]), "avg", AVERAGEX(t, [C]), "max", MAXX(t, [C]), "count", COUNTX(t, [C]),
               "round", ROUND(SUMX(t, [C]), 1), "text", FORMAT(MINX(t, [C]), "0.00"))"#,
    ).unwrap().remove(0).rows;
    let got: Vec<String> = rows[0].iter().map(|v| dax_eval::value_json(v).to_string()).collect();
    assert_eq!(got, ["3.5", "1.75", "2.25", "2.0", "3.5", "\"1.25\""]);
}
