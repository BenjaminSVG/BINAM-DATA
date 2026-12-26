//! API contra SQL Server LocalDB real, con la base de `pq_m/tests/localdb_seed.sql`:
//! `cargo test -p binam --test localdb_api -- --ignored`
use binam::App;
use serde_json::{json, Value};

const SERVER: &str = r"(localdb)\MSSQLLocalDB";
const ORIGIN: &str = r"tds://(localdb)\mssqllocaldb";

fn policy() -> pq_m::NetworkPolicy {
    pq_m::allow_files(true);
    let mut policy = pq_m::NetworkPolicy::default();
    policy.allow = true;
    policy.approve_sql_origin(ORIGIN, true).unwrap();
    policy
}

fn call(app: &mut App, method: &str, path: &str, input: Value) -> Value {
    let response = pq_m::with_network_policy(&policy(), || {
        app.handle(method, path, input.to_string().as_bytes())
    });
    let body: Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(response.status, 200, "{method} {path}: {body}");
    body
}

fn source() -> String {
    format!(
        r#"let S = Sql.Database("{SERVER}", "binam_prueba"), T = S{{[Schema="dbo",Item="Ventas"]}}[Data] in T"#
    )
}

#[test]
#[ignore = "requires SQL Server LocalDB and localdb_seed.sql"]
fn imports_and_refreshes() {
    let mut app = App::new();
    call(&mut app, "POST", "/api/queries", json!({"name": "Ventas", "m": source()}));
    for path in ["/api/queries/refresh", "/api/refresh"] {
        call(&mut app, "POST", path, json!({}));
        let total = call(
            &mut app,
            "POST",
            "/api/dax",
            json!({"query": "EVALUATE ROW(\"n\", COUNTROWS(Ventas), \"u\", SUM(Ventas[Unidades]))"}),
        );
        assert!(total.to_string().contains("[25000.0,117641.0]"), "{total}");
    }
}

#[test]
#[ignore = "requires SQL Server LocalDB and localdb_seed.sql"]
fn queries_directquery_live() {
    let mut app = App::new();
    let m = source();
    call(
        &mut app,
        "POST",
        "/api/project",
        json!({
            "tables": {"Ventas": {"columns": [{"name": "Devuelta", "values": []}, {"name": "Unidades", "values": []}]}},
            "relationships": [],
            "measures": {"Total": {"home": "Ventas", "expression": "SUM(Ventas[Unidades])"}},
            "meta": {"storage": {"Ventas": {"mode": "directQuery", "source": m}}},
            "queries": [{"name": "Ventas", "m": m}]
        }),
    );
    call(&mut app, "POST", "/api/dq/confirm", json!({"origins": [ORIGIN]}));
    let visual = call(&mut app, "POST", "/api/query", json!({"measures": [{"name": "Total"}]}));
    assert!(visual.to_string().contains("117641"), "{visual}");
}
