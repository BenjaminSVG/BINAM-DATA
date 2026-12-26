//! Genera .pbix con tablas de 0 filas / 1 fila para la prueba DBCC de Desktop.
//! Uso: cargo run --release --example dbcc_empty -- <pbix_base> <dir_salida>
//! Toma las partes no-DataModel de un .pbix existente y sustituye el modelo por tablas sinteticas.
use pbi_formats::datamodel::model_write::{self, WriteOptions};
use pbi_formats::datamodel::{ColumnData, TableData, Value};
use pbi_formats::{pbix_write, Pbix};
use std::io::Cursor;

fn col(name: &str, dt: u32, vals: Vec<Value>) -> ColumnData {
    ColumnData { name: name.into(), data_type: dt, values: vals }
}

fn models() -> Vec<TableData> {
    vec![
        TableData { name: "VaciaTexto".into(), columns: vec![col("Texto", 2, vec![])] },
        TableData { name: "VaciaEntero".into(), columns: vec![col("Numero", 6, vec![])] },
        TableData { name: "VaciaMixta".into(), columns: vec![
            col("Texto", 2, vec![]), col("Numero", 6, vec![]), col("Fecha", 9, vec![]),
        ] },
        TableData { name: "UnaFila".into(), columns: vec![
            col("Texto", 2, vec![Value::Str("hola".into())]),
            col("Numero", 6, vec![Value::Int(42)]),
        ] },
    ]
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let base = std::fs::read(&a[0]).unwrap();
    let out = std::path::Path::new(&a[1]);
    std::fs::create_dir_all(out).unwrap();
    let p = Pbix::open(Cursor::new(base)).unwrap();
    let tables = models();
    for profile in [0u8, 1, 2, 3] {
        let mut opts = WriteOptions::default();
        opts.storage_profile = profile;
        let (dm, omitted) = model_write::write_datamodel_with_report(&tables, &opts).unwrap();
        assert!(omitted.is_empty());
        let w = p.write(Cursor::new(Vec::new()), &[("DataModel", dm)]).unwrap();
        let dst = out.join(format!("vacias_p{profile}.pbix"));
        std::fs::write(&dst, w.into_inner()).unwrap();
        println!("vacias_p{profile}.pbix ok");
    }
    let _ = pbix_write::datamodel_of_pbix; // referencia para el lint
}
