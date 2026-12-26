//! Hibrido de ABF para biseccion con Desktop: reconstruye el ABF original con el escritor propio (AbfBuilder) y sustituye partes.
//! Uso: hybrid src.pbix orig.abf salida.pbix [crypt] [dbxml] [rebuild]
//!   rebuild = solo reconstruir con AbfBuilder (sin sustituir nada)
//!   crypt   = CryptKey.bin propio; dbxml = db.xml propio (con el GUID original)
use pbi_formats::datamodel::{abf::Abf, abf_write::AbfBuilder, model_write, xpress9};
use pbi_formats::Pbix;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pbix = Pbix::open(std::fs::File::open(&a[0]).unwrap()).unwrap();
    let abf = std::fs::read(&a[1]).unwrap();
    let p = Abf::parse(&abf).unwrap();
    let opts = &a[3..];
    let ds_root = p.files[1].path.rsplit_once(".db\\").map(|(x, _)| x.to_string() + ".db").unwrap();
    let ds_dir = ds_root.rsplit_once('\\').unwrap().0.to_string();
    let guid = ds_root.rsplit('\\').next().unwrap().split('.').next().unwrap().to_string();
    // archivos propios (reescritura de las mismas tablas) para sustituir por nombre normalizado (sin los numeros entre parentesis)
    fn norm(s: &str) -> String {
        let mut o = String::new();
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            if c == '(' {
                let mut t = String::new();
                while let Some(&d) = it.peek() { if d.is_ascii_digit() { t.push(d); it.next(); } else { break; } }
                if it.peek() == Some(&')') && !t.is_empty() { it.next(); continue; }
                o.push('('); o.push_str(&t);
            } else { o.push(c); }
        }
        o
    }
    let tables = pbi_formats::datamodel::read_tables(&p).unwrap();
    let ours_abf = model_write::write_abf(&tables, &Default::default()).unwrap();
    let ours = Abf::parse(&ours_abf).unwrap();
    fn key(path: &str) -> String {
        let parts: Vec<&str> = path.split(char::from(92)).collect();
        let n = parts.len();
        let tbl = if n >= 3 && parts[n - 2].ends_with(".prt") { parts[n - 3] } else { parts[n - 2] };
        let f = parts[n - 1];
        let f = f.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches('.');
        format!("{}|{}", norm(tbl), norm(f))
    }
    let swaps: Vec<&str> = opts.iter().filter_map(|o| o.strip_prefix("swap=")).collect();
    let mut head = Vec::new();
    let mut files = Vec::new();
    for (i, f) in p.files.iter().enumerate() {
        let mut b = p.bytes(f).to_vec();
        let nn = norm(&f.path);
        for sw in &swaps {
            if key(&f.path).contains(sw) {
                if let Some(of) = ours.files.iter().find(|x| key(&x.path) == key(&f.path)) { b = ours.bytes(of).to_vec(); println!("swap {}", f.path.rsplit(char::from(92)).next().unwrap()); }
            }
        }
        if i == 0 && opts.iter().any(|o| o == "dbxml") {
            b = model_write::db_xml(&guid).into_bytes();
        }
        if i == 1 && opts.iter().any(|o| o == "crypt") {
            b = model_write::crypt_key(12345);
        }
        if i < 2 {
            head.push((f.path[ds_dir.len() + 1..].to_string(), b));
        } else {
            files.push((f.path[ds_root.len() + 1..].to_string(), b));
        }
    }
    let bld = AbfBuilder { root: ds_root.clone(), db_name: guid.clone(), object_id: "8521AFB9-DB12-4859-9BD6-C23D70AA0E49".into(), backup_object_id: "ADE4D9C8-98D9-11F1-B058-381868B427D7".into(), timestamp: 134312932127987542, object_version: 3, persist_location: 2, files, head_files: head };
    let out = bld.build();
    std::fs::write(format!("{}.abf", a[2]), &out).unwrap();
    let dm = xpress9::pack(&out, 0x5EED_0002);
    pbix.write(std::fs::File::create(&a[2]).unwrap(), &[("DataModel", dm)]).unwrap();
    println!("ok {} bytes abf", out.len());
}
