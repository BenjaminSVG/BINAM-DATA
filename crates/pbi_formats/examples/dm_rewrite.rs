//! Lee un ABF, reescribe sus tablas con el escritor propio y guarda la parte `DataModel` resultante.
//! Uso: cargo run --release --example dm_rewrite -- entrada.abf salida.datamodel
use pbi_formats::datamodel::{abf::Abf, model_write, read_tables};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let abf = std::fs::read(&a[0]).expect("leer ABF");
    let tables = read_tables(&Abf::parse(&abf).expect("ABF")).expect("tablas");
    let dm = model_write::write_datamodel(&tables, &Default::default()).expect("escribir");
    std::fs::write(&a[1], dm).expect("guardar");
}
