use pbi_formats::{write_parquet, ParquetColumn, ParquetValues as P};
use pq_m::{base64, eval_str, Table, Value};
use std::rc::Rc;

fn read(bytes: &[u8]) -> Rc<Table> {
    let expression = format!(
        r#"Parquet.Document(Binary.FromText("{}", BinaryEncoding.Base64))"#,
        base64(bytes)
    );
    match eval_str(&expression).unwrap() {
        Value::Table(table) => table,
        other => panic!("expected a table, got {other:?}"),
    }
}

#[test]
fn round_trip_typed_nullable_cells() {
    let text = [Some("café ☕"), None, Some("")];
    let integer = [Some(-42), Some(9_007_199_254_740_992), None];
    let decimal = [None, Some(-1234.125), Some(0.0)];
    let boolean = [Some(true), None, Some(false)];
    let date = [Some(-1), None, Some(20_000)];
    let datetime = [Some(-1), Some(1_234_567_890_123_456), None];
    let columns = [
        ParquetColumn {
            name: "Descripción",
            values: P::Text(&text),
        },
        ParquetColumn {
            name: "Entero",
            values: P::Integer(&integer),
        },
        ParquetColumn {
            name: "Decimal",
            values: P::Decimal(&decimal),
        },
        ParquetColumn {
            name: "Lógico",
            values: P::Boolean(&boolean),
        },
        ParquetColumn {
            name: "Fecha",
            values: P::Date(&date),
        },
        ParquetColumn {
            name: "Fecha y hora",
            values: P::DateTime(&datetime),
        },
    ];
    let mut bytes = vec![];
    write_parquet(&mut bytes, "Medición", &columns).unwrap();
    let table = read(&bytes);
    assert_eq!(table.cols, columns.map(|c| c.name.to_owned()));
    assert_eq!(
        table.rows,
        [
            vec![
                Value::text("café ☕"),
                Value::Num(-42.0),
                Value::Null,
                Value::Bool(true),
                Value::Date(-1),
                Value::DateTime(-10),
            ],
            vec![
                Value::Null,
                Value::Num(9_007_199_254_740_992.0),
                Value::Num(-1234.125),
                Value::Null,
                Value::Null,
                Value::DateTime(12_345_678_901_234_560),
            ],
            vec![
                Value::text(""),
                Value::Null,
                Value::Num(0.0),
                Value::Bool(false),
                Value::Date(20_000),
                Value::Null,
            ],
        ],
    );
}

#[test]
fn empty_table_preserves_schema() {
    let columns = [
        ParquetColumn {
            name: "Fecha",
            values: P::Date(&[]),
        },
        ParquetColumn {
            name: "Instante",
            values: P::DateTime(&[]),
        },
    ];
    let mut bytes = vec![];
    write_parquet(&mut bytes, "Vacía", &columns).unwrap();
    let table = read(&bytes);
    assert_eq!(table.cols, ["Fecha", "Instante"]);
    assert!(table.rows.is_empty());
    assert_eq!(
        eval_str(&format!(
            r#"Value.Is(Parquet.Document(Binary.FromText("{}", BinaryEncoding.Base64)), type table [Fecha = date, Instante = datetime])"#,
            base64(&bytes)
        ))
        .unwrap(),
        Value::Bool(true),
    );
}

#[test]
fn round_trip_across_row_groups() {
    let values: Vec<_> = (0..8193)
        .map(|i| if i % 17 == 0 { None } else { Some(i) })
        .collect();
    let mut bytes = vec![];
    write_parquet(
        &mut bytes,
        "Lotes",
        &[ParquetColumn {
            name: "Fila",
            values: P::Integer(&values),
        }],
    )
    .unwrap();
    let table = read(&bytes);
    assert_eq!(table.rows.len(), values.len());
    for (row, value) in table.rows.iter().zip(values) {
        assert_eq!(row[0], value.map_or(Value::Null, |i| Value::Num(i as f64)));
    }
}

#[test]
fn rejects_unequal_column_lengths_before_writing() {
    let mut bytes = vec![];
    let err = write_parquet(
        &mut bytes,
        "Inválida",
        &[
            ParquetColumn {
                name: "Primera",
                values: P::Integer(&[Some(1)]),
            },
            ParquetColumn {
                name: "Segunda",
                values: P::Boolean(&[]),
            },
        ],
    )
    .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert!(bytes.is_empty());
}
