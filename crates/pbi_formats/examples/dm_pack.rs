//! Empaqueta un ABF sin comprimir como parte `DataModel` (bloques XPress9 solo de literales).
//! Uso: cargo run --release --example dm_pack -- entrada.abf salida.datamodel
use pbi_formats::datamodel::xpress9;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let abf = std::fs::read(&a[0]).expect("leer ABF");
    std::fs::write(&a[1], xpress9::pack(&abf, 0x0BAD_CAFE)).expect("escribir");
}
