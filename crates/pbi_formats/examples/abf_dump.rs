//! Volcado de un ABF para comparar: cada archivo logico a `<salida>/<n>.bin` y `lista.txt` (ruta, almacenamiento, tamano).
//! Uso: cargo run --release --example abf_dump -- entrada.abf salida_dir [--rewrite]
use pbi_formats::datamodel::{abf::Abf, model_write, read_tables};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut abf = std::fs::read(&a[0]).unwrap();
    if a.iter().any(|x| x == "--rewrite") {
        let t = read_tables(&Abf::parse(&abf).unwrap()).unwrap();
        abf = model_write::write_abf(&t, &Default::default()).unwrap();
    }
    std::fs::create_dir_all(&a[1]).unwrap();
    std::fs::write(std::path::Path::new(&a[1]).join("all.abf"), &abf).unwrap();
    let p = Abf::parse(&abf).unwrap();
    let mut l = String::new();
    for (i, f) in p.files.iter().enumerate() {
        l.push_str(&format!("{i}\t{}\t{}\t{}\n", f.path, f.storage, f.size));
        std::fs::write(std::path::Path::new(&a[1]).join(format!("{i}.bin")), p.bytes(f)).unwrap();
    }
    std::fs::write(std::path::Path::new(&a[1]).join("lista.txt"), l).unwrap();
}
