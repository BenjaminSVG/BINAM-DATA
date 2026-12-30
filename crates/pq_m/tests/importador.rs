//! Importer behaviour with invented data.

fn s(src: &str) -> String {
    pq_m::eval_str(src).map(|v| v.show()).unwrap_or_else(|e| format!("ERR {e}"))
}

#[test]
fn json_records_keep_the_order_of_the_document() {
    let j = r#""[{""zona"":""Norte"",""alta"":1,""detalle"":{""z"":1,""a"":2}}]""#;
    assert_eq!(s(&format!("Table.ColumnNames(Table.FromRecords(Json.Document({j})))")), r#"{"zona", "alta", "detalle"}"#);
    assert_eq!(s(&format!("Record.FieldNames(Json.Document({j}){{0}}[detalle])")), r#"{"z", "a"}"#);
    // a repeated key: first position, last value
    assert_eq!(s(r#"Json.Document("{""b"":1,""a"":2,""b"":3}")"#), "[b = 3, a = 2]");
    assert!(s(r#"Json.Document("{} x")"#).starts_with("ERR DataFormat.Error"));
}

#[test]
fn select_rows_leaves_out_a_null_condition() {
    let t = r#"#table({"n"}, {{1}, {null}, {5}})"#;
    assert_eq!(s(&format!("Table.SelectRows({t}, each [n] > 2)[n]")), "{5}");
    assert_eq!(s(&format!("Table.SelectRows({t}, each [n] <= 2)[n]")), "{1}");
    assert_eq!(s(&format!("Table.SelectRows({t}, each null)[n]")), "{}");
    assert!(s(&format!("Table.SelectRows({t}, each \"x\")")).starts_with("ERR Expression.Error"));
}
