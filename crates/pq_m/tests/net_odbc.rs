use pq_m::{eval_str, with_network_policy, NetworkPolicy};

const DISABLED: &str =
    "ODBC por DSN o con servidor remoto puede conectar a la red: activa permitir red y aprueba el origen";
const FAKE: &str = "Binam Data Hermetic ODBC Test Driver 9de803e9";
static ODBC_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn remote_odbc_is_blocked_before_the_driver_manager() {
    let _lock = ODBC_TEST_LOCK.lock().unwrap();
    pq_m::allow_files(true);
    pq_m::odbc_allow_all(true);
    for (expr, expected_origin) in [
        (
            "Odbc.DataSource(\"DSN=Binam-Hermetic\")".to_owned(),
            "odbc:binam-hermetic",
        ),
        (
            "Odbc.Query(\"DSN=Binam-Hermetic\", \"select 1\")".to_owned(),
            "odbc:binam-hermetic",
        ),
        (
            "Odbc.InferOptions(\"DSN=Binam-Hermetic\")".to_owned(),
            "odbc:binam-hermetic",
        ),
        (
            format!("Odbc.DataSource(\"Driver={{{FAKE}}};SERVER=tcp:192.0.2.10,1433\")"),
            "odbc:192.0.2.10",
        ),
        (
            format!("Odbc.DataSource([Driver=\"{FAKE}\", HOST=\"192.0.2.11\"])"),
            "odbc:192.0.2.11",
        ),
        (
            format!("Odbc.DataSource([Driver=\"{FAKE}\", HOST=\"localhost,192.0.2.11\"])"),
            "odbc:localhost,192.0.2.11",
        ),
        (
            format!("Odbc.DataSource(\"Driver={{{FAKE}}};ADDRESS={{192.0.2.12}}\")"),
            "odbc:192.0.2.12",
        ),
        (
            format!("Odbc.DataSource(\"Driver={{{FAKE}}};DATA SOURCE=[2001:db8::1]:1433\")"),
            "odbc:2001:db8::1",
        ),
    ] {
        let error = eval_str(&expr).unwrap_err();
        assert_eq!(error.message, DISABLED, "{expr}");
        let mut policy = NetworkPolicy::default();
        policy.allow = true;
        let error = with_network_policy(&policy, || eval_str(&expr)).unwrap_err();
        assert_eq!(error.reason, "Permission.Required", "{expr}");
        assert_eq!(policy.pending_origins(), [expected_origin]);
    }
    pq_m::odbc_allow_all(false);
    let expr = "Odbc.Query(\"DSN=Binam-Hermetic\", \"select 1\")";
    assert_eq!(
        eval_str(&format!("Value.Is({expr}, type table)"))
            .unwrap()
            .show(),
        "true"
    );
    assert_eq!(
        eval_str(&format!("Table.RowCount({expr})"))
            .unwrap_err()
            .message,
        DISABLED
    );
}

#[cfg(windows)]
#[test]
fn local_dbq_and_approved_remote_reach_the_fake_driver_check() {
    let _lock = ODBC_TEST_LOCK.lock().unwrap();
    pq_m::allow_files(true);
    pq_m::odbc_allow_all(true);
    let (drivers, _) = pq_m::odbc_sources().unwrap();
    assert!(!drivers.iter().any(|name| name.eq_ignore_ascii_case(FAKE)));
    let local = format!("Odbc.Query(\"Driver={{{FAKE}}};DBQ=D:\\fixture.xlsx\", \"select 1\")");
    assert_eq!(
        eval_str(&local).unwrap_err().reason,
        "DataSource.MissingClientLibrary"
    );
    for destination in [
        "Server=localhost",
        "Server=127.0.0.1,1433",
        "Server=[::1]:1433",
        "Data Source=D:\\fixture.sqlite",
    ] {
        let local = format!("Odbc.DataSource(\"Driver={{{FAKE}}};{destination}\")");
        assert_eq!(
            eval_str(&local).unwrap_err().reason,
            "DataSource.MissingClientLibrary",
            "{destination}"
        );
    }
    let remote = format!("Odbc.DataSource(\"Driver={{{FAKE}}};DSN=Binam-Hermetic\")");
    let mut policy = NetworkPolicy::default();
    policy.allow = true;
    policy.approve_origin("odbc:Binam-Hermetic").unwrap();
    let error = with_network_policy(&policy, || eval_str(&remote)).unwrap_err();
    assert_eq!(error.reason, "DataSource.MissingClientLibrary");
    pq_m::odbc_allow_all(false);
}

#[test]
fn inline_odbc_credentials_are_still_rejected() {
    for key in ["UID", "PWD"] {
        let expr = format!("Odbc.Query(\"DSN=Binam-Hermetic;{key}=secret\", \"select 1\")");
        let error = eval_str(&expr).unwrap_err();
        assert_eq!(error.reason, "Expression.Error");
        assert!(error
            .message
            .contains("cannot be provided with credentials"));
    }
}
