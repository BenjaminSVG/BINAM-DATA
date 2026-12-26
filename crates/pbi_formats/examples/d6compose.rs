//! Compone un .pbix con el informe de un .pbit y el DataModel de las tablas de un ABF. Uso: d6compose x.pbit tablas.abf salida.pbix
use pbi_formats::datamodel::{abf::Abf, model_write::{self, MeasureDef, RelDef, WriteOptions}, read_tables};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pbit = std::fs::read(&a[0]).unwrap();
    let tables = read_tables(&Abf::parse(&std::fs::read(&a[1]).unwrap()).unwrap()).unwrap();
    let mut o = WriteOptions::default();
    if std::env::var("WITH_REL").is_ok() { o.relationships.push(RelDef { from_table: "Hechos".into(), from_column: "Cat".into(), to_table: "Categorias".into(), to_column: "Cat".into(), active: true, both: false }); }
    o.measures.push(MeasureDef { table: "Hechos".into(), name: "Total Valor".into(), expression: "SUM(Hechos[Valor])".into(), format: Some("#,0.00".into()), ..Default::default() });
    let dm = model_write::write_datamodel(&tables, &o).unwrap();
    std::fs::write(&a[2], pbi_formats::pbix_write::from_pbit(&pbit, &dm).unwrap()).unwrap();
    println!("ok");
}
