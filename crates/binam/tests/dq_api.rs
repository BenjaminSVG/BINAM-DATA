use binam::App;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const VISUAL: &str = "/api/query";

fn call(app: &mut App, method: &str, path: &str, input: Value) -> (u16, Value) {
    let response = app.handle(method, path, input.to_string().as_bytes());
    (
        response.status,
        serde_json::from_slice(&response.body).unwrap(),
    )
}

fn project(address: &str) -> Value {
    let source = format!(
        r#"let S = Sql.Database("{address}", "sandbox"), T = S{{[Schema="dbo",Item="Sales"]}}[Data] in T"#
    );
    json!({
        "tables": {
            "Sales": {"columns": [
                {"name": "Key", "values": [888]},
                {"name": "Amount", "values": [99999]},
                {"name": "Unused", "values": ["private-sentinel"]}
            ]},
            "Region": {"columns": [{"name": "Id", "values": [42]}, {"name": "Label", "values": ["South"]}]}
        },
        "relationships": [{"from": ["Sales", "Key"], "to": ["Region", "Id"]}],
        "measures": {"Total": {"home": "Sales", "expression": "SUM(Sales[Amount])"}},
        "meta": {"storage": {"Sales": {"mode": "directQuery", "source": source}}},
        "queries": [{"name": "Sales", "m": source}]
    })
}

fn open(address: &str) -> App {
    let mut app = App::new();
    let (status, response) = call(&mut app, "POST", "/api/project", project(address));
    assert_eq!(status, 200, "{response}");
    assert_eq!(response["dq"]["status"], "pending_confirmation");
    assert_eq!(
        response["dq"]["directquery"][0]["origin"],
        format!("tds://{address}")
    );
    let (_, saved) = call(&mut app, "GET", "/api/project", Value::Null);
    assert!(!saved["tables"]["Sales"]
        .to_string()
        .contains("private-sentinel"));
    app
}

fn confirm(app: &mut App, origin: &str) {
    let (status, value) = call(app, "POST", "/api/dq/confirm", json!({"origins": [origin]}));
    assert_eq!(status, 200, "{value}");
    assert_eq!(value["directquery"][0]["confirmed"], true);
}

fn no_connection(listener: &TcpListener) {
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn opening_confirmation_network_and_roles_do_not_connect() {
    if std::env::var_os("BINAM_DQ_POLICY_CHILD").is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "opening_confirmation_network_and_roles_do_not_connect",
            ])
            .env("BINAM_DQ_POLICY_CHILD", "1")
            .env_remove("BINAM_NO_NETWORK")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let peer = TcpListener::bind("127.0.0.1:0").unwrap();
    pq_m::allow_files(true);
    peer.set_nonblocking(true).unwrap();
    let address = peer.local_addr().unwrap().to_string();
    let origin = format!("tds://{address}");
    let mut app = open(&address);
    let visual = json!({"measures": [{"name": "Total"}]});
    let mut policy = pq_m::NetworkPolicy::default();
    let query = |app: &mut App, policy: &pq_m::NetworkPolicy| {
        pq_m::with_network_policy(policy, || call(app, "POST", VISUAL, visual.clone()).1)
    };
    assert_eq!(query(&mut app, &policy)["code"], "DQ070");
    assert_eq!(
        call(
            &mut app,
            "POST",
            "/api/dq/confirm",
            json!({"origins": ["tds://invalid.test:1433"]})
        )
        .0,
        400
    );
    confirm(&mut app, &origin);
    assert_eq!(query(&mut app, &policy)["code"], "DQ050");
    policy.allow = true;
    assert_eq!(query(&mut app, &policy)["code"], "DQ051");
    policy.approve_sql_origin(&origin, true).unwrap();
    assert_eq!(query(&mut app, &policy)["code"], "DQ052");
    let source = project(&address)["meta"]["storage"]["Sales"]["source"].clone();
    let (_, preview) = call(&mut app, "POST", "/api/m/run", json!({"m": source}));
    assert_eq!(preview["code"], "DQ010");
    let (_, role) = call(
        &mut app,
        "POST",
        "/api/roles",
        json!({"name": "No", "filters": {"sAlEs": "TRUE()"}}),
    );
    assert!(role["error"].as_str().unwrap().starts_with("DQ032"));
    let (_, related_role) = call(
        &mut app,
        "POST",
        "/api/roles",
        json!({"name": "Sur", "filters": {"Region": "Region[Id] = 42"}}),
    );
    assert_eq!(related_role["code"], "DQ032");
    let (_, dax) = call(
        &mut app,
        "POST",
        "/api/dax",
        json!({"query": "EVALUATE Sales"}),
    );
    assert!(dax["error"].as_str().unwrap().starts_with("DQ030"));
    assert_eq!(call(&mut app, "POST", "/api/refresh", json!({})).0, 200);
    no_connection(&peer);
}

#[test]
fn imported_visual_is_identical_with_directquery_present() {
    let mut with_dq = open("127.0.0.1:1433");
    let mut without_dq = App::new();
    let mut snapshot = project("127.0.0.1:1433");
    snapshot["meta"] = json!({});
    snapshot["queries"] = json!([]);
    // Sales (DirectQuery) no aporta filas importadas: con ellas, la clave 888 sin pareja daria la fila en blanco de Region
    snapshot["tables"]["Sales"]["columns"] = json!([{"name": "Key", "values": []}, {"name": "Amount", "values": []}]);
    without_dq.open_project(&snapshot).unwrap();
    let input = json!({"groups": [["Region", "Label"]]}).to_string();
    let imported = without_dq.handle("POST", VISUAL, input.as_bytes());
    assert_eq!(imported.status, 200);
    assert_eq!(
        with_dq.handle("POST", VISUAL, input.as_bytes()).body,
        imported.body
    );
}

#[test]
fn token_protects_directquery_routes() {
    let handle = binam::serve("127.0.0.1:0", App::new()).unwrap();
    for (method, path, allowed, expected) in [
        ("GET", "/api/dq/settings", false, 401),
        ("GET", "/api/dq/settings", true, 200),
        ("POST", "/api/dq/cancel", false, 401),
        ("POST", "/api/dq/cancel", true, 204),
    ] {
        let response = http(&handle, method, path, allowed, "");
        assert!(
            response.starts_with(&format!("HTTP/1.1 {expected} ")),
            "{response}"
        );
    }
    handle.stop();
}

fn http(handle: &binam::Handle, method: &str, path: &str, allowed: bool, body: &str) -> String {
    let mut socket = TcpStream::connect(handle.addr).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let header = if allowed {
        format!("X-Binam-Token: {}\r\n", handle.token)
    } else {
        String::new()
    };
    write!(socket, "{method} {path} HTTP/1.1\r\nHost: {}\r\n{header}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
        handle.addr, body.len()).unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn ttl_is_persisted_and_ai_context_contains_only_directquery_schema() {
    if std::env::var_os("BINAM_DQ_SETTINGS_CHILD").is_none() {
        let path = std::env::temp_dir().join(format!("binam-dq-settings-{}", std::process::id()));
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "ttl_is_persisted_and_ai_context_contains_only_directquery_schema",
            ])
            .env("BINAM_DQ_SETTINGS_CHILD", "1")
            .env("APPDATA", &path)
            .status()
            .unwrap();
        let _ = std::fs::remove_file(path.join("Binam Data").join("settings.json"));
        let _ = std::fs::remove_dir(path.join("Binam Data"));
        let _ = std::fs::remove_dir(path);
        assert!(result.success());
        return;
    }
    let app = open("127.0.0.1:1433");
    let server = binam::serve("127.0.0.1:0", app).unwrap();
    let settings = "/api/dq/settings";
    assert!(http(&server, "GET", settings, true, "").contains(r#""dq_cache_ttl_secs":0"#));
    assert!(http(
        &server,
        "PUT",
        settings,
        true,
        r#"{"dq_cache_ttl_secs":301}"#
    )
    .contains("HTTP/1.1 400"));
    assert!(http(
        &server,
        "PUT",
        settings,
        true,
        r#"{"dq_cache_ttl_secs":60}"#
    )
    .contains("HTTP/1.1 200"));
    let context = http(
        &server,
        "GET",
        "/api/ai/context?include_schema=true",
        true,
        "",
    );
    assert!(
        context.contains("HTTP/1.1 200") && context.contains("Sales") && context.contains("Amount"),
        "{context}"
    );
    assert!(
        !context.contains("private-sentinel") && !context.contains("99999"),
        "{context}"
    );
    server.stop();
    let again = binam::serve("127.0.0.1:0", App::new()).unwrap();
    assert!(http(&again, "GET", settings, true, "").contains(r#""dq_cache_ttl_secs":60"#));
    again.stop();
}

struct Fixture {
    process: Child,
    stdout: BufReader<ChildStdout>,
    certificate: PathBuf,
    address: String,
}

impl Fixture {
    fn spawn(exe: &std::ffi::OsStr, plan: &str) -> Self {
        let certificate =
            std::env::temp_dir().join(format!("binam-dq-{}-{plan}.pem", std::process::id()));
        let mut process = Command::new(exe)
            .args(["--exact", "fake_tds", "--nocapture"])
            .env("BINAM_DQ_FIXTURE_CERT_PATH", &certificate)
            .env("BINAM_DQ_FIXTURE_PLAN", plan)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(process.stdout.take().unwrap());
        let mut fixture = Self {
            process,
            stdout,
            certificate,
            address: String::new(),
        };
        fixture.address = fixture.line("ADDR=");
        fixture
    }

    fn line(&mut self, prefix: &str) -> String {
        loop {
            let mut line = String::new();
            assert_ne!(
                self.stdout.read_line(&mut line).unwrap(),
                0,
                "fixture exited before {prefix}"
            );
            if let Some(value) = line.trim_end().strip_prefix(prefix) {
                return value.to_owned();
            }
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_file(&self.certificate);
    }
}

#[test]
fn visual_rpc_projection_composite_limit_and_cancellation() {
    let Some(exe) = std::env::var_os("BINAM_DQ_TDS_FIXTURE") else {
        eprintln!("SKIP: set BINAM_DQ_TDS_FIXTURE to the net_sql_dq_fixture test executable");
        return;
    };
    if std::env::var_os("BINAM_DQ_RPC_CHILD").is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "visual_rpc_projection_composite_limit_and_cancellation",
            ])
            .env("BINAM_DQ_RPC_CHILD", "1")
            .env_remove("BINAM_NO_NETWORK")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    pq_m::allow_files(true);
    for plan in ["visual", "semijoin", "unsafe", "single", "limit", "stall"] {
        let mut peer = Fixture::spawn(&exe, plan);
        std::env::set_var("SSL_CERT_FILE", &peer.certificate);
        std::env::remove_var("SSL_CERT_DIR");
        let mut app = open(&peer.address);
        let origin = format!("tds://{}", peer.address);
        let mut policy = pq_m::NetworkPolicy::default();
        policy.allow = true;
        policy.approve_sql_origin(&origin, true).unwrap();
        confirm(&mut app, &origin);
        let cancel = pq_m::OutboundCancel::default();
        let controller = cancel.clone();
        let mut input = json!({"measures": [{"name": "Total"}]});
        if matches!(plan, "visual" | "semijoin" | "unsafe") {
            input["groups"] = json!([["Region", "Label"]]);
            input["filters"] = json!([{"table": "Sales", "column": "Key", "values": [42]}]);
        }
        if plan == "semijoin" {
            input["filters"] = json!([{"table": "Region", "column": "Label", "values": ["South"]}]);
        }
        if plan == "unsafe" {
            input["measures"] = json!([{"dax": "CALCULATE([Total], REMOVEFILTERS(Sales[Key]))"}]);
        }
        if plan == "single" {
            let mut original = project(&peer.address);
            original["tables"]["Twin"] = original["tables"]["Sales"].clone();
            original["meta"]["storage"]["Twin"] = original["meta"]["storage"]["Sales"].clone();
            app.open_project(&original).unwrap();
            confirm(&mut app, &origin);
            input["measures"] = json!([{"dax": "SUM(Sales[Amount]) + SUM(Twin[Amount])"}]);
        }
        let started = Instant::now();
        let (response, sql, params, values) = std::thread::scope(|scope| {
            let worker = scope.spawn(move || {
                pq_m::with_network_policy(&policy, || {
                    pq_m::with_sql_credentials(
                        |_| {
                            Some(pq_m::SqlCredentials::new(
                                "fixture".into(),
                                "fixture".into(),
                            ))
                        },
                        || {
                            app.handle_cancellable(
                                "POST",
                                VISUAL,
                                input.to_string().as_bytes(),
                                cancel,
                            )
                        },
                    )
                })
            });
            let sql = peer.line("SQL=");
            let params = peer.line("PARAMS=");
            let values = peer.line("VALUES=");
            if plan == "stall" {
                controller.cancel();
            }
            (worker.join().unwrap(), sql, params, values)
        });
        let data: Value = serde_json::from_slice(&response.body).unwrap();
        match plan {
            "visual" | "semijoin" => {
                assert_eq!(response.status, 200, "{data}");
                assert_eq!(data["rows"], json!([["South", 24.0]]));
                assert_eq!(data["dq"]["sql_count"], 1);
                assert!(
                    sql.contains("[Amount], [Key]") && sql.contains("WHERE") && sql.contains("@p1"),
                    "{sql}"
                );
                assert!(!sql.contains("[Unused]") && !sql.contains("42"), "{sql}");
                assert!(
                    params.contains("@p1") && values.contains("69, 64"),
                    "{params} {values}"
                );
            }
            "unsafe" => {
                assert_eq!(response.status, 200, "{data}");
                assert_eq!(data["rows"], json!([["South", 24.0]]));
                assert!(
                    !sql.contains("WHERE") && params.is_empty() && values == "[]",
                    "{sql} {params} {values}"
                );
            }
            "single" => {
                assert_eq!(response.status, 200, "{data}");
                assert_eq!(data["rows"], json!([[48.0]]));
                assert_eq!(data["dq"]["sql_count"], 1);
            }
            "limit" => assert_eq!(data["code"], "DQ020", "{data}"),
            "stall" => {
                assert_eq!(data["code"], "DQ.Cancelled", "{data}");
                assert!(started.elapsed() < Duration::from_secs(5));
            }
            _ => unreachable!(),
        }
        assert!(peer.process.wait().unwrap().success());
    }
}

#[test]
fn grouped_rpc_matches_row_retrieval() {
    let Some(exe) = std::env::var_os("BINAM_DQ_TDS_FIXTURE") else {
        eprintln!("SKIP: set BINAM_DQ_TDS_FIXTURE to the net_sql_dq_fixture test executable");
        return;
    };
    if std::env::var_os("BINAM_DQ_FOLD_CHILD").is_none() {
        assert!(Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "grouped_rpc_matches_row_retrieval"])
            .env("BINAM_DQ_FOLD_CHILD", "1")
            .env_remove("BINAM_NO_NETWORK")
            .status()
            .unwrap()
            .success());
        return;
    }
    pq_m::allow_files(true);
    let run = |plan: &str, input: &Value| {
        let mut peer = Fixture::spawn(&exe, plan);
        std::env::set_var("SSL_CERT_FILE", &peer.certificate);
        std::env::remove_var("SSL_CERT_DIR");
        let mut project = project(&peer.address);
        project["tables"]["Sales"]["columns"][2]["name"] = json!("Label");
        project["tables"]["Region"]["columns"] = json!([
            {"name": "Id", "values": [42, 43, 44, 45]},
            {"name": "Label", "values": ["Same", "Same", "Other", "Empty"]}
        ]);
        let mut app = App::new();
        app.open_project(&project).unwrap();
        let origin = format!("tds://{}", peer.address);
        let mut policy = pq_m::NetworkPolicy::default();
        policy.allow = true;
        policy.approve_sql_origin(&origin, true).unwrap();
        confirm(&mut app, &origin);
        let (status, data) = pq_m::with_network_policy(&policy, || {
            pq_m::with_sql_credentials(
                |_| Some(pq_m::SqlCredentials::new("fixture".into(), "fixture".into())),
                || call(&mut app, "POST", VISUAL, input.clone()),
            )
        });
        let sql = peer.line("SQL=");
        assert_eq!(status, 200, "{plan}: {sql}: {data}");
        let params = peer.line("PARAMS=");
        let _ = peer.line("VALUES=");
        if plan == "fold-text" {
            assert!(!peer.line("SQL=").contains("GROUP BY"));
        }
        assert!(peer.process.wait().unwrap().success());
        (data, sql, params)
    };

    for (table, column, with_text, filtered) in [
        ("Sales", "Key", false, false),
        ("Region", "Label", false, false),
        ("Sales", "Key", false, true),
        ("Sales", "Label", true, false),
    ] {
        let mut expressions = vec![
            "[Total]", "COUNT(Sales[Amount])", "MIN(Sales[Amount])",
            "MAX(Sales[Amount])", "AVERAGE(Sales[Amount])", "COUNTROWS(Sales)",
            "DIVIDE([Total], COUNTROWS(Sales))",
        ];
        if table == "Sales" {
            expressions.push("DISTINCTCOUNT(Sales[Amount])");
        }
        let input = |fold: bool| {
            let measures: Vec<_> = expressions.iter().enumerate().map(|(i, expression)| {
                let dax = if fold { expression.to_string() } else { format!("CALCULATE({expression})") };
                json!({"label": format!("m{i}"), "dax": dax, "home": "Sales"})
            }).collect();
            let filters = if filtered {
                json!([{"table": "Sales", "column": "Key", "values": [42]}])
            } else {
                json!([])
            };
            json!({"groups": [[table, column]], "measures": measures, "filters": filters})
        };
        let (folded, sql, params) = run(if with_text { "fold-text" } else { "fold" }, &input(true));
        let (raw, raw_sql, _) = run(if with_text { "fold-text-l2" } else { "fold" }, &input(false));
        for field in ["columns", "rows", "truncated"] {
            assert_eq!(folded[field], raw[field], "{table}[{column}]: {field}");
        }
        assert!(!raw_sql.contains("GROUP BY"), "{raw_sql}");
        assert_eq!(raw["dq"]["folded"], false);
        assert!(sql.contains("COUNT_BIG(*)") && sql.contains("GROUP BY"), "{sql}");
        if with_text {
            assert_eq!(folded["dq"]["folded"], false);
            assert_eq!(folded["dq"]["sql_count"], 2);
        } else {
            assert_eq!(folded["dq"]["folded"]["aggregate"], "COUNT_BIG");
            assert_eq!(folded["dq"]["folded"]["group_by"], json!(["Amount", "Key"]));
            assert!(folded["dq"]["rows"].as_u64().unwrap() < raw["dq"]["rows"].as_u64().unwrap());
        }
        if filtered {
            assert!(sql.contains("WHERE [Key] IN (@p1)") && !sql.contains("42"), "{sql}");
            assert!(params.contains("@p1"), "{params}");
            assert_eq!(folded["rows"], json!([[42.0, 48.0, 2.0, 24.0, 24.0, 24.0, 3.0, 16.0, 2.0]]));
        }
    }
}
