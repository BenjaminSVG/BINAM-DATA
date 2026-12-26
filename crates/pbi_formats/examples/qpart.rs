//! Vuelca Partition.QueryDefinition/Mode/Type de un .pbix.
use pbi_formats::datamodel::{abf::Abf, meta, xpress9};
use pbi_formats::pbix_write::datamodel_of_pbix;
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let dm = if bytes.starts_with(b"PK\x03\x04") { datamodel_of_pbix(&bytes).unwrap() } else { bytes };
    let raw = xpress9::unpack(&dm).unwrap();
    let abf = Abf::parse(&raw).unwrap();
    let m = meta::open(&abf).unwrap();
    let mut st = m.conn.prepare("SELECT t.Name, p.Type, p.Mode, p.DataSourceID, p.QueryDefinition FROM Partition p JOIN [Table] t ON t.ID=p.TableID WHERE t.Name NOT LIKE 'H$%' AND t.Name NOT LIKE 'R$%' AND t.Name NOT LIKE 'U$%' ORDER BY t.Name").unwrap();
    let mut it = st.query([]).unwrap();
    while let Some(r) = it.next().unwrap() {
        let g = |i: usize| -> String { match r.get_ref(i).unwrap() {
            rusqlite::types::ValueRef::Null => "NULL".into(),
            rusqlite::types::ValueRef::Integer(x) => x.to_string(),
            rusqlite::types::ValueRef::Real(x) => x.to_string(),
            rusqlite::types::ValueRef::Text(x) => String::from_utf8_lossy(x).into_owned(),
            rusqlite::types::ValueRef::Blob(x) => format!("<blob {}>", x.len()),
        }};
        let q = g(4);
        println!("{} | type={} mode={} dsid={} | Q={:?}", g(0), g(1), g(2), g(3), if q.len() > 300 { format!("{}…", &q[..300]) } else { q });
    }
}
