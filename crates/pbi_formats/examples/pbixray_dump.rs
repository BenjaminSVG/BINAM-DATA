//! Vuelca lo que Binam Data lee de un `.pbix` con la misma forma JSON que `oracle/pbixray_dump.py` (pbixray) para compararlos
//! (`tests/pbix_vs_pbixray.rs`, notes/54). Uso: `cargo run --release -p pbi_formats --example pbixray_dump -- <entrada.pbix> <salida.json>`.
#[path = "../tests/support/pbixray_dump.rs"]
mod dump_impl;

fn main() {

    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).expect("leer pbix");
    let j = dump_impl::dump(&bytes).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(&a[2], serde_json::to_string_pretty(&j).unwrap()).unwrap();
}
