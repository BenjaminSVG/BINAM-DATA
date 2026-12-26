//! Contra SQL Server LocalDB real, con la base de `localdb_seed.sql`:
//! `cargo test -p pq_m --test localdb -- --ignored`
use pq_m::{allow_files, eval_queries, with_network_policy, NetworkPolicy, Value};

const SERVER: &str = r"(localdb)\MSSQLLocalDB";

fn run(expr: &str) -> Value {
    allow_files(true);
    let mut policy = NetworkPolicy::default();
    policy.allow = true;
    policy
        .approve_sql_origin(&pq_m::sql_origin(SERVER).unwrap(), true)
        .unwrap();
    let src = format!("let db = Sql.Database(\"{SERVER}\", \"binam_prueba\"), v = db{{[Schema=\"dbo\",Item=\"Ventas\"]}}[Data], c = db{{[Schema=\"dbo\",Item=\"Cliente\"]}}[Data] in {expr}");
    with_network_policy(&policy, || eval_queries(&src, &[], None))
        .unwrap_or_else(|e| panic!("{}: {}", e.reason, e.message))
        .0
}

fn text(expr: &str) -> String {
    match run(expr) {
        Value::Text(t) => t.to_string(),
        other => panic!("not text: {other:?}"),
    }
}

#[test]
#[ignore = "requires SQL Server LocalDB and localdb_seed.sql"]
fn imports_all_rows_and_matches_sqlcmd() {
    let got = text(r#"Text.Combine({Text.From(Table.RowCount(v)), Text.From(List.Sum(v[Unidades])), Text.From(Number.Round(List.Sum(v[Importe]), 2)), Text.From(List.NonNullCount(v[Importe]))}, "|")"#);
    assert_eq!(got, "25000|117641|16269752.84|23914");
}

#[test]
#[ignore = "requires SQL Server LocalDB and localdb_seed.sql"]
fn reads_accents_nulls_and_navigation() {
    let got = text(r#"Text.Combine({c{0}[Nombre], c{0}[Región], c{2}[Ciudad], Text.From(List.Count(List.Select(c[Ciudad], each _ = null)))}, "|")"#);
    assert_eq!(got, "María Núñez 1|Sur|Łódź|45");
    assert_eq!(text(r#"Text.Combine(db[Name], ",")"#), "Cliente,Fecha,Producto,Ventas,VentasPorRegion");
}

#[test]
#[ignore = "requires SQL Server LocalDB and localdb_seed.sql"]
fn runs_native_queries() {
    let got = text(r#"let q = Value.NativeQuery(db, "SELECT [Región], COUNT(*) AS n FROM dbo.Cliente GROUP BY [Región] ORDER BY 1") in Text.Combine({q{0}[Región], Text.From(q{0}[n])}, "|")"#);
    assert_eq!(got, "Este|125");
}

#[test]
#[ignore = "requires SQL Server LocalDB and localdb_seed.sql"]
fn direct_query_folds_group_by() {
    let source = pq_m::recognize_partition(&format!("let db = Sql.Database(\"{SERVER}\", \"binam_prueba\"), v = db{{[Schema=\"dbo\",Item=\"Ventas\"]}}[Data] in v"))
        .unwrap()
        .with_model_columns(["Devuelta", "Unidades"])
        .unwrap();
    let request = pq_m::DqRequest {
        columns: vec!["Devuelta".into()],
        ..Default::default()
    };
    allow_files(true);
    let mut policy = NetworkPolicy::default();
    policy.allow = true;
    policy.approve_sql_origin(&source.origin().unwrap(), true).unwrap();
    let table = with_network_policy(&policy, || pq_m::dq::run(&source, &request, &pq_m::Limits::directquery()))
        .unwrap_or_else(|e| panic!("{}: {}", e.reason, e.message));
    assert_eq!(table.rows.len(), 25000);
}
