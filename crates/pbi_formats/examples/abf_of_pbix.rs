//! Extrae el ABF (DataModel sin comprimir) de un .pbix: `cargo run --release --example abf_of_pbix -- entrada.pbix salida.abf`
use pbi_formats::datamodel::xpress9;
use pbi_formats::pbix_write;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let bytes = std::fs::read(&a[0]).unwrap();
    let dm = pbix_write::datamodel_of_pbix(&bytes).unwrap();
    let abf = xpress9::unpack(&dm).unwrap();
    std::fs::write(&a[1], abf).unwrap();
}
