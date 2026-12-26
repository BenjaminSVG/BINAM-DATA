#[test]
fn from_records_use_null_fills_missing_fields() {
    for cols in ["{\"a\",\"f\"}", "null"] {
        let m = format!("Table.FromRecords({{[a=1,f=2],[a=3]}},{cols},MissingField.UseNull){{1}}[f] = null");
        assert!(matches!(pq_m::eval_str(&m), Ok(pq_m::Value::Bool(true))), "{m}");
    }
}
