mod common;

/// ODBC cases measured in the real engine (python oracle/m_cases.py odbc) with the Windows drivers that ship with the system
/// (Excel, Access Text, Access). MAX_BAD only goes down. Everything here needs Windows and the drivers: elsewhere the tests return early.
const MAX_BAD: usize = 0;

static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(()); // the approval switch is global
fn guard() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn have(driver: &str) -> bool {
    pq_m::allow_files(true);
    pq_m::odbc_sources().map(|(d, _)| d.iter().any(|x| x == driver)).unwrap_or(false)
}

fn fx(p: &str) -> String {
    // drive-qualified backslash path: drivers do not like forward slashes
    format!("{}\\..\\..\\oracle\\odbc_fixtures\\{p}", env!("CARGO_MANIFEST_DIR"))
}

fn s(src: &str) -> String {
    pq_m::allow_files(true);
    pq_m::odbc_allow_all(true);
    pq_m::eval_str(src).map(|v| v.show()).unwrap_or_else(|e| format!("ERR {e}"))
}

const XL: &str = "Microsoft Excel Driver (*.xls, *.xlsx, *.xlsm, *.xlsb)";
const TX: &str = "Microsoft Access Text Driver (*.txt, *.csv)";
const AC: &str = "Microsoft Access Driver (*.mdb, *.accdb)";

#[test]
fn odbc_matches_engine() {
    let _g = guard();
    if !have(TX) {
        eprintln!("skipped: ODBC drivers not available");
        return;
    }
    pq_m::odbc_allow_all(true);
    // The oracle includes a missing driver with Server=x and a missing DSN.
    // Approve both so the cases still test the measured driver-manager errors.
    assert!(!pq_m::odbc_sources().unwrap().1.iter().any(|(dsn, _, _)| dsn.eq_ignore_ascii_case("NoExiste")));
    let mut policy = pq_m::NetworkPolicy::default();
    policy.allow = true;
    policy.approve_origin("odbc:x").unwrap();
    policy.approve_origin("odbc:noexiste").unwrap();
    pq_m::with_network_policy(&policy, || common::check("/w/corpus/eval/m_odbc.json", MAX_BAD, Some("/w")));
}

// ---- self-contained checks on the committed fixtures (oracle/odbc_fixtures) ----

#[test]
fn text_driver_navigation_and_query() {
    let _g = guard();
    if !have(TX) {
        return;
    }
    let cs = format!("Driver={{{TX}}};DBQ={}", fx("").trim_end_matches('\\'));
    assert_eq!(s(&format!("Table.ColumnNames(Odbc.DataSource(\"{cs}\"))")), "{\"Name\", \"Item\", \"Schema\", \"Catalog\", \"Description\", \"Data\", \"Kind\"}");
    assert_eq!(s(&format!("Odbc.DataSource(\"{cs}\"){{[Item=\"people.csv\",Schema=null]}}[Kind]")), "\"Table\"");
    assert_eq!(s(&format!("Odbc.Query(\"{cs}\", \"select name from people.csv where id > 1 order by id\")[name]")), "{\"bo\", \"cy\"}");
    assert_eq!(s(&format!("Table.Schema(Odbc.Query(\"{cs}\", \"select * from people.csv\"))[TypeName]")), "{\"Int32.Type\", \"Text.Type\", \"Double.Type\", \"DateTime.Type\"}");
    assert_eq!(s(&format!("Odbc.InferOptions(\"{cs}\")[SqlCapabilities][LimitClauseKind]")), "1");
    // the Text driver refuses the query timeout like the engine does (measured: HYC00)
    assert!(s(&format!("Odbc.Query(\"{cs}\", \"select * from people.csv\", [CommandTimeout=#duration(0,0,0,5)])")).contains("HYC00"));
}

#[test]
fn access_types_views_and_hierarchy() {
    let _g = guard();
    if !have(AC) {
        return;
    }
    let cs = format!("Driver={{{AC}}};DBQ={}", fx("tipos.accdb"));
    assert_eq!(s(&format!("Table.Column(Odbc.DataSource(\"{cs}\"), \"Item\")")), "{\"Pedidos\", \"Tipos\", \"VistaP\"}");
    assert_eq!(s(&format!("Table.Column(Odbc.DataSource(\"{cs}\"), \"Kind\")")), "{\"Table\", \"Table\", \"View\"}");
    assert_eq!(s(&format!("Table.Column(Table.Schema(Odbc.Query(\"{cs}\", \"select * from Tipos\")), \"TypeName\")")),
        "{\"Int32.Type\", \"Byte.Type\", \"Int16.Type\", \"Int32.Type\", \"Single.Type\", \"Double.Type\", \"Decimal.Type\", \"Text.Type\", \"Text.Type\", \"Logical.Type\", \"DateTime.Type\", \"Binary.Type\", \"Binary.Type\"}");
    assert_eq!(s(&format!("Odbc.Query(\"{cs}\", \"select c_dt, c_cur, c_ok from Tipos where id = 1\"){{0}}")), "[c_dt = #datetime(\"2024-03-09T10:30:00\"), c_cur = 12.5, c_ok = true]");
    assert_eq!(s(&format!("Table.Column(Odbc.DataSource(\"{cs}\", [HierarchicalNavigation=true]), \"Kind\")")), "{\"Database\"}");
    assert_eq!(s(&format!("Table.Column(Odbc.DataSource(\"{cs}\", [HierarchicalNavigation=true]){{0}}[Data], \"Name\")")), "{\"Pedidos\", \"Tipos\", \"VistaP\"}");
}

#[test]
fn excel_driver_query_with_ranges() {
    let _g = guard();
    if !have(XL) {
        return;
    }
    let cs = format!("Driver={{{XL}}};DBQ={}", fx("ventas.xlsx"));
    assert_eq!(s(&format!("Odbc.Query(\"{cs}\", \"select * from [Ventas$A1:B2]\")")), "#table({\"id\", \"nombre\"}, {{1, \"ana\"}})");
    assert_eq!(s(&format!("Table.RowCount(Odbc.Query(\"{cs}\", \"select * from [Ventas$]\"))")), "3");
}

#[test]
fn only_read_only_statements_run() {
    let _g = guard();
    if !have(TX) {
        return;
    }
    let cs = format!("Driver={{{TX}}};DBQ={}", fx("").trim_end_matches('\\'));
    for sql in ["drop table people.csv", "delete from people.csv", "select 1; drop table people.csv", "select * into x from people.csv", "update people.csv set id = 1"] {
        let r = s(&format!("Odbc.Query(\"{cs}\", \"{sql}\")"));
        assert!(r.starts_with("ERR Expression.Error: Binam Data only runs read-only queries"), "{sql}: {r}");
    }
    // the fixture is still there
    assert_eq!(s(&format!("Table.RowCount(Odbc.Query(\"{cs}\", \"select * from people.csv\"))")), "3");
}

#[test]
fn credentials_and_errors() {
    let _g = guard();
    pq_m::allow_files(true);
    // A nonexistent DSN still reaches the driver manager after approval.
    assert!(!pq_m::odbc_sources().unwrap().1.iter().any(|(dsn, _, _)| dsn.eq_ignore_ascii_case("Sin_Credenciales")));
    let mut policy = pq_m::NetworkPolicy::default();
    policy.allow = true;
    policy.approve_origin("odbc:sin_credenciales").unwrap();
    // a source nobody approved never connects
    pq_m::odbc_allow_all(false);
    let r = pq_m::with_network_policy(&policy, || pq_m::eval_str("Odbc.Query(\"dsn=sin_credenciales\", \"select 1\")")).map(|v| v.show()).unwrap_or_else(|e| format!("ERR {e}"));
    assert_eq!(r, "ERR Credentials.Required: Credentials are required to connect to the Odbc source. (Source at dsn=sin_credenciales.)");
    // credentials are keyed by the normalised path and never part of the M text or of the error
    let path = pq_m::odbc_path("DSN=Sin_Credenciales ; UID=x").unwrap_err();
    assert!(path.message.contains("cannot be provided with credentials"));
    let p = pq_m::odbc_path("DSN=Sin_Credenciales").unwrap();
    assert_eq!(p, "dsn=Sin_Credenciales");
    pq_m::odbc_set_credentials(&p, "ana", "s3cret");
    assert!(pq_m::odbc_has_credentials(&p));
    let r = pq_m::with_network_policy(&policy, || pq_m::eval_str("Odbc.Query(\"DSN=Sin_Credenciales\", \"select 1\")")).map(|v| v.show()).unwrap_or_else(|e| format!("ERR {e}"));
    assert!(r.starts_with("ERR DataSource.Error: ODBC: ERROR [IM002]"), "{r}");
    assert!(!r.contains("s3cret"));
    pq_m::odbc_forget(Some(&p));
    assert!(!pq_m::odbc_has_credentials(&p));
    let (clean, removed) = pq_m::odbc_strip_secrets("Driver={SQL Server};Server=x;UID=ana;PWD=s3cret");
    assert_eq!((clean.as_str(), removed.len()), ("Driver={SQL Server};Server=x", 2));
    // a driver that is not installed
    pq_m::odbc_allow_all(true);
    assert!(s("Odbc.DataSource(\"Driver={NoExiste};Server=localhost\")").starts_with("ERR DataSource.MissingClientLibrary"));
}
