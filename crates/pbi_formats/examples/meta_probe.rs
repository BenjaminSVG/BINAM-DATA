//! Volcado de metadatos del modelo de un .pbix (solo diagnostico):
//! `cargo run -p pbi_formats --example meta_probe -- <archivo.pbix>`
use pbi_formats::datamodel::{abf::Abf, meta, model_read, xpress9};
use pbi_formats::pbix_write;

fn main() {
    let path = std::env::args().nth(1).expect("uso: meta_probe <archivo.pbix>");
    let bytes = std::fs::read(&path).unwrap();
    let dm = pbix_write::datamodel_of_pbix(&bytes).unwrap();
    let abf_bytes = xpress9::unpack(&dm).unwrap();
    let abf = Abf::parse(&abf_bytes).unwrap();
    let m = meta::open(&abf).unwrap();
    let c = &m.conn;
    let tables: Vec<String> = {
        let mut st = c.prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    };
    println!("TABLAS ({}): {}", tables.len(), tables.join(", "));
    for q in [
        "SELECT h.ID, t.Name, h.Name, h.IsHidden, h.State, hs.Name AS storage, hs.LevelDefinition FROM Hierarchy h JOIN [Table] t ON h.TableID=t.ID LEFT JOIN HierarchyStorage hs ON hs.ID=h.HierarchyStorageID ORDER BY h.ID",
        "SELECT l.ID, h.Name, l.Ordinal, l.Name, COALESCE(c.ExplicitName,c.InferredName), l.ColumnID FROM Level l JOIN Hierarchy h ON l.HierarchyID=h.ID LEFT JOIN [Column] c ON l.ColumnID=c.ID ORDER BY h.Name, l.Ordinal",
        "SELECT v.ID, COALESCE(c.ExplicitName,c.InferredName), v.Name, v.IsDefault, v.DefaultHierarchyID, v.DefaultColumnID FROM Variation v LEFT JOIN [Column] c ON v.ColumnID=c.ID ORDER BY v.ID",
        "SELECT ID, Name, IsHidden, ShowAsVariationsOnly, IsPrivate, SystemManaged FROM [Table] ORDER BY ID",
        "SELECT t.Name, c.ID, COALESCE(c.ExplicitName,c.InferredName), c.IsHidden, c.State, c.DataCategory, c.Type, c.Expression, c.AttributeHierarchyID FROM [Column] c JOIN [Table] t ON c.TableID=t.ID WHERE t.Name IN ('DimDate','DimTime','FactVisits') OR c.IsHidden=1 ORDER BY t.Name, c.ID",
    ] {
        println!("\n--- {q}");
        let mut st = c.prepare(q).unwrap();
        let n = st.column_count();
        let mut it = st.query([]).unwrap();
        while let Some(r) = it.next().unwrap() {
            let mut row = Vec::new();
            for i in 0..n {
                row.push(match r.get_ref(i).unwrap() {
                    rusqlite::types::ValueRef::Null => "NULL".into(),
                    rusqlite::types::ValueRef::Integer(x) => x.to_string(),
                    rusqlite::types::ValueRef::Real(x) => x.to_string(),
                    rusqlite::types::ValueRef::Text(x) => String::from_utf8_lossy(x).into_owned(),
                    rusqlite::types::ValueRef::Blob(x) => format!("<blob {}>", x.len()),
                });
            }
            println!("{}", row.join(" | "));
        }
    }
    let info = model_read::read_info(&abf).unwrap();
    println!("\nANNOTACIONES: {:?}", info.annotations.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>());
}
