//! Volcado de relaciones con su almacenamiento (RelationshipStorage / RelationshipIndexStorage) de un .pbix o ABF.
//! Uso: rel_meta archivo.pbix
use pbi_formats::datamodel::{abf::Abf, meta, xpress9};
use pbi_formats::pbix_write::datamodel_of_pbix;

fn main() {
    let path = std::env::args().nth(1).expect("uso: rel_meta <archivo>");
    let mut bytes = std::fs::read(&path).unwrap();
    if bytes.starts_with(b"PK\x03\x04") {
        bytes = xpress9::unpack(&datamodel_of_pbix(&bytes).unwrap()).unwrap();
    }
    let abf = Abf::parse(&bytes).unwrap();
    let m = meta::open(&abf).unwrap();
    let c = &m.conn;
    let mut st = c
        .prepare(
            "SELECT ft.Name, COALESCE(fc.ExplicitName,fc.InferredName), fc.ExplicitDataType,
                    tt.Name, COALESCE(tc.ExplicitName,tc.InferredName), tc.ExplicitDataType,
                    r.IsActive, r.FromCardinality, r.ToCardinality, r.CrossFilteringBehavior,
                    r.RelationshipStorageID, r.RelationshipStorage2ID,
                    rs.Name, ris.IndexType, ris.RecordCount, ris.SystemTableID, ris.SecondarySystemTableID,
                    rs.DefinitionType, rs.Cardinality, rs.Flags
             FROM Relationship r
             JOIN [Table] ft ON ft.ID=r.FromTableID JOIN [Column] fc ON fc.ID=r.FromColumnID
             JOIN [Table] tt ON tt.ID=r.ToTableID JOIN [Column] tc ON tc.ID=r.ToColumnID
             LEFT JOIN RelationshipStorage rs ON rs.ID=r.RelationshipStorageID
             LEFT JOIN RelationshipIndexStorage ris ON ris.ID=rs.RelationshipIndexStorageID
             ORDER BY r.ID",
        )
        .unwrap();
    let mut it = st.query([]).unwrap();
    while let Some(r) = it.next().unwrap() {
        let g = |i: usize| -> String {
            match r.get_ref(i).unwrap() {
                rusqlite::types::ValueRef::Null => "NULL".into(),
                rusqlite::types::ValueRef::Integer(x) => x.to_string(),
                rusqlite::types::ValueRef::Real(x) => x.to_string(),
                rusqlite::types::ValueRef::Text(x) => String::from_utf8_lossy(x).into_owned(),
                rusqlite::types::ValueRef::Blob(x) => format!("<blob {}>", x.len()),
            }
        };
        println!(
            "{}[{}]({}) -> {}[{}]({}) act={} card={}:{} xf={} RSID={} RS2ID={} rs={} idx={} rec={} sys={} sys2={} def={} rscard={} flags={}",
            g(0), g(1), g(2), g(3), g(4), g(5), g(6), g(7), g(8), g(9), g(10), g(11), g(12), g(13), g(14), g(15), g(16), g(17), g(18), g(19)
        );
    }
    println!("\n--- particiones");
    let mut st = c
        .prepare(
            "SELECT t.Name, COUNT(*), GROUP_CONCAT(DISTINCT p.Type), GROUP_CONCAT(DISTINCT p.Mode), GROUP_CONCAT(DISTINCT p.DataSourceID),
                    (SELECT COUNT(*) FROM DataSource ds),
                    SUM(CASE WHEN p.QueryDefinition IS NULL OR p.QueryDefinition='' THEN 0 ELSE 1 END),
                    MAX(LENGTH(p.QueryDefinition))
             FROM Partition p JOIN [Table] t ON t.ID=p.TableID GROUP BY t.Name ORDER BY t.Name",
        )
        .unwrap();
    let mut it = st.query([]).unwrap();
    while let Some(r) = it.next().unwrap() {
        let g = |i: usize| -> String {
            match r.get_ref(i).unwrap() {
                rusqlite::types::ValueRef::Null => "NULL".into(),
                rusqlite::types::ValueRef::Integer(x) => x.to_string(),
                rusqlite::types::ValueRef::Real(x) => x.to_string(),
                rusqlite::types::ValueRef::Text(x) => String::from_utf8_lossy(x).into_owned(),
                rusqlite::types::ValueRef::Blob(x) => format!("<blob {}>", x.len()),
            }
        };
        println!("{} | n={} type={} mode={} dsid={} nds={} conM={} maxM={}", g(0), g(1), g(2), g(3), g(4), g(5), g(6), g(7));
    }
    println!("\n--- DataSource");
    let mut st = c.prepare("SELECT ID, Name, substr(ConnectionString,1,80), Provider FROM DataSource").unwrap();
    let mut it = st.query([]).unwrap();
    while let Some(r) = it.next().unwrap() {
        let g = |i: usize| -> String {
            match r.get_ref(i).unwrap() {
                rusqlite::types::ValueRef::Null => "NULL".into(),
                rusqlite::types::ValueRef::Integer(x) => x.to_string(),
                rusqlite::types::ValueRef::Real(x) => x.to_string(),
                rusqlite::types::ValueRef::Text(x) => String::from_utf8_lossy(x).into_owned(),
                rusqlite::types::ValueRef::Blob(x) => format!("<blob {}>", x.len()),
            }
        };
        println!("{} | {} | {} | {}", g(0), g(1), g(2), g(3));
    }
}
