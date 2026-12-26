#[test]
fn giant_range_and_giant_csv_columns_fail_at_once() {
    for m in ["List.Count({1..1000000000000})", "Table.RowCount(Csv.Document(\"a\", 1000000000000))"] {
        let error = pq_m::eval_str(m).map(|v| v.show()).unwrap_err().to_string();
        assert!(error.contains("20 million"), "{m}: {error}");
    }
    assert_eq!(pq_m::eval_str("List.Count({1..1000, 1..1000})").unwrap().show(), "2000");
    assert_eq!(pq_m::eval_str("Table.ColumnCount(Csv.Document(\"a,b\", 5))").unwrap().show(), "5");
}
