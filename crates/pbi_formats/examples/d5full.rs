//! D5: modelo con relacion, medida y formato de columna, escrito desde las tablas de un ABF (p. ej. d3d de Desktop) sobre el contenedor de un .pbix.
//! Uso: d5full contenedor.pbix tablas.abf salida.pbix
use pbi_formats::datamodel::{abf::Abf, model_write::{self, MeasureDef, RelDef, WriteOptions}, read_tables};
use pbi_formats::Pbix;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pbix = Pbix::open(std::fs::File::open(&a[0]).unwrap()).unwrap();
    let abf = std::fs::read(&a[1]).unwrap();
    let tables = read_tables(&Abf::parse(&abf).unwrap()).unwrap();
    let mut o = WriteOptions::default();
    if std::env::var("NO_REL").is_err() { o.relationships.push(RelDef { from_table: "Hechos".into(), from_column: "Cat".into(), to_table: "Categorias".into(), to_column: "Cat".into(), active: true, both: false }); }
    if std::env::var("NO_MEAS").is_err() { o.measures.push(MeasureDef { table: "Hechos".into(), name: "Total Valor".into(), expression: "SUM(Hechos[Valor])".into(), format: Some("#,0.00".into()), description: Some("Suma del valor".into()), ..Default::default() }); }
    if std::env::var("NO_FMT").is_err() { o.column_formats.insert(("Hechos".into(), "Valor".into()), "#,0.0".into()); }
    let dm = model_write::write_datamodel(&tables, &o).unwrap();
    pbix.write(std::fs::File::create(&a[2]).unwrap(), &[("DataModel", dm)]).unwrap();
    println!("ok");
}
