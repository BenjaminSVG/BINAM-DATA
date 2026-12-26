//! Genera los `.pbix` de prueba para las peticiones a Desktop D2-D4 de notes/37 (NO los abre: solo los escribe).
//! Uso: cargo run --release --example make_desktop_files -- original.pbix original.abf carpeta_salida
//!   D2a_abf_sin_comprimir.pbix : DataModel = el ABF original sin comprimir (sin firma XPress9)
//!   D2b_xpress9_literales.pbix : DataModel = el ABF original empaquetado en bloques XPress9 de solo literales
//!   D4_modelo_reescrito.pbix   : DataModel = tablas leidas del ABF y reescritas con el escritor propio (ABF desde cero)
use pbi_formats::datamodel::{abf::Abf, model_write, read_tables, xpress9};
use pbi_formats::Pbix;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (src, abf_path, out) = (&a[0], &a[1], std::path::Path::new(&a[2]));
    std::fs::create_dir_all(out).unwrap();
    let pbix = Pbix::open(std::fs::File::open(src).unwrap()).unwrap();
    let abf = std::fs::read(abf_path).unwrap();
    let tables = read_tables(&Abf::parse(&abf).unwrap()).unwrap();
    let variants: Vec<(&str, Vec<u8>)> = vec![
        ("D2a_abf_sin_comprimir.pbix", abf.clone()),
        ("D2b_xpress9_literales.pbix", xpress9::pack(&abf, 0x5EED_0001)),
        ("D4_modelo_reescrito.pbix", model_write::write_datamodel(&tables, &Default::default()).unwrap()),
    ];
    for (name, dm) in variants {
        let f = std::fs::File::create(out.join(name)).unwrap();
        pbix.write(f, &[("DataModel", dm)]).unwrap();
        println!("escrito {name}");
    }
}
