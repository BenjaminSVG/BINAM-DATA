use binam::App;
use serde_json::{json, Value};

/// Own test binary: the file switch is process-wide and api.rs expects it off.
#[test]
fn excel_and_folder_through_the_m_endpoint() {
    pq_m::allow_files(true);
    let mut a = App::new();
    let book = format!("{}/../../oracle/fixtures/book1.xlsx", env!("CARGO_MANIFEST_DIR"));
    let mut run = |m: String| -> (u16, Value) {
        let r = a.handle("POST", "/api/m/run", json!({ "m": m }).to_string().as_bytes());
        (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
    };
    let (st, r) = run(format!("Table.RemoveColumns(Excel.Workbook(File.Contents(\"{book}\"), null, true), {{\"Data\"}})"));
    assert_eq!(st, 200);
    assert_eq!(r["columns"], json!(["Name", "Item", "Kind", "Hidden"]));
    assert_eq!(r["total"], 6);
    let (_, r) = run(format!("Excel.Workbook(File.Contents(\"{book}\"), true){{[Item=\"Sheet1\",Kind=\"Sheet\"]}}[Data]"));
    assert_eq!(r["columns"], json!(["Name", "Qty", "Price", "Date", "Ok"]));
    assert_eq!(r["total"], 3);
    assert_eq!(r["rows"][0][3], "2024-01-15");
    let (st, _) = run("Excel.Workbook(File.Contents(\"/nonexistent.xlsx\"))".into());
    assert_eq!(st, 400);
}
