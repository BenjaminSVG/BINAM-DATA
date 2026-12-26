//! Regresión muestra A-DAX: los filtros bare-table (`CALCULATE(..., FactVisits)`,
//! `KEPFILTERS(FactVisits)` — patrón del pbix) y las variables en predicados
//! (`col = var`) se evalúan como en Desktop. COUNTROWS de tabla vacía sigue
//! siendo Blank (medido en el engine: `CALCULATE(COUNTROWS(Sales), Product[Color]="Red",
//! Product[Color]="Blue")` -> null).
use dax_eval::{Ctx, Model, Value};
use dax_parser::parse;
use serde_json::json;

fn model() -> Model {
    let col = |name: &str, vals: Vec<serde_json::Value>| json!({ "name": name, "values": vals });
    let m = json!({
        "tables": {
            "FactVisits": { "columns": [
                col("VisitID", vec![json!(1), json!(2), json!(3), json!(4)]),
                col("PatientID", vec![json!("P1"), json!("P1"), json!("P2"), json!("P3")]),
                col("VisitType", vec![json!("Inpatient"), json!("Outpatient"), json!("Inpatient"), json!("Patient")]),
                col("VisitDate", vec![json!("2025-12-30"), json!("2025-12-31"), json!("2025-12-20"), json!("2025-01-05")]),
            ]},
            "DimPatient": { "columns": [
                col("PatientID", vec![json!("P1"), json!("P2"), json!("P3")]),
                col("PatientName", vec![json!("Ana"), json!("Bob"), json!("Cid")]),
            ]},
            "DimDate": { "columns": [
                col("Date", vec![json!("2025-12-20"), json!("2025-12-30"), json!("2025-12-31"), json!("2025-01-05"), json!("2025-12-25")]),
            ]},
        },
        "relationships": [
            { "from": ["FactVisits", "PatientID"], "to": ["DimPatient", "PatientID"], "active": true, "both": false },
            { "from": ["FactVisits", "VisitDate"], "to": ["DimDate", "Date"], "active": true, "both": false },
        ],
        "measures": {},
    });
    Model::from_case(&m).unwrap()
}

fn ev(m: &Model, q: &str) -> Value {
    let e = parse(q).unwrap();
    m.eval_scalar(&e, &Ctx::default()).unwrap()
}

#[test]
fn countrows_empty_is_blank() {
    let m = model();
    // Oracle: COUNTROWS sobre una tabla que queda vacía devuelve Blank, no 0.
    assert_eq!(
        ev(&m, "CALCULATE(COUNTROWS(FactVisits), DimDate[Date] = \"2025-12-25\")"),
        Value::Blank
    );
    assert_eq!(ev(&m, "COUNTROWS(FactVisits)"), Value::Num(4.0));
}

#[test]
fn bare_table_filter_arg() {
    let m = model();
    // `FactVisits` desnudo como filtro de CALCULATE/CALCULATETABLE (patrón KEEPFILTERS del pbix).
    assert_eq!(
        ev(&m, "CALCULATE(COUNTROWS(FactVisits), DimPatient[PatientName] = \"Ana\", FactVisits)"),
        Value::Num(2.0)
    );
    assert_eq!(
        ev(&m, "CALCULATE(SELECTEDVALUE(DimPatient[PatientID]), KEEPFILTERS(FactVisits), DimPatient[PatientName] = \"Ana\")"),
        Value::Str("P1".into())
    );
}

#[test]
fn fact_rows_filter_the_related_dimension() {
    let m = model();
    let q = "CONCATENATEX(CALCULATETABLE(VALUES(DimPatient[PatientName]), FactVisits), DimPatient[PatientName], \", \")";
    let expression = parse(q).unwrap();
    let date = |date: &str| Ctx::default().grouped("DimDate", "Date", &Value::Str(date.into()));
    assert_eq!(m.eval_scalar(&expression, &date("2025-12-20")).unwrap(), Value::Str("Bob".into()));
    assert_eq!(m.eval_scalar(&expression, &date("2025-12-25")).unwrap(), Value::Blank);
}

#[test]
fn dim_filters_and_vars() {
    let m = model();
    assert_eq!(
        ev(&m, "CALCULATE(COUNTROWS(FactVisits), DimPatient[PatientName] = \"Ana\")"),
        Value::Num(2.0)
    );
    // Filtro por fecha de dimensión que deja la tabla vacía -> Blank (paridad engine).
    assert_eq!(
        ev(&m, "CALCULATE(COUNTROWS(FactVisits), DimDate[Date] = \"2025-12-25\")"),
        Value::Blank
    );
}
