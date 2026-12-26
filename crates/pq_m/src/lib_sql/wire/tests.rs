use super::*;
use crate::{eval_str, with_network_policy, with_sql_credentials, NetworkPolicy, Value};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Instant;

const DONE: [u8; 13] = [0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn text_bytes(value: &str) -> Vec<u8> {
    value.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn column(out: &mut Vec<u8>, text: bool, name: &str) {
    out.extend([0; 6]);
    if text {
        out.extend([0xe7, 0, 1, 0, 0, 0, 0, 0]);
    } else {
        out.push(0x38);
    }
    out.push(name.len() as u8);
    out.extend(text_bytes(name));
}

fn text_row(values: &[&str]) -> Vec<u8> {
    let mut result = vec![0x81, values.len() as u8, 0];
    for (index, _) in values.iter().enumerate() {
        column(&mut result, true, &format!("col{index}"));
    }
    result.push(0xd1);
    for value in values {
        let value = text_bytes(value);
        result.extend((value.len() as u16).to_le_bytes());
        result.extend(value);
    }
    result.extend(DONE);
    result
}

fn number_row() -> Vec<u8> {
    let mut result = vec![0x81, 1, 0];
    column(&mut result, false, "n");
    result.push(0xd1);
    result.extend(42i32.to_le_bytes());
    result.extend(DONE);
    result
}

struct TestContext(u8);

impl sspi::Context for TestContext {
    fn step(&mut self, challenge: Option<&mut [u8]>) -> R<sspi::Step> {
        let (expected, token, complete): (Option<&[u8]>, &[u8], bool) = match self.0 {
            0 => (None, b"initial", false),
            1 => (Some(b"challenge"), b"response", false),
            2 => (Some(b"final"), b"", true),
            _ => panic!("unexpected SSPI step"),
        };
        assert_eq!(challenge.as_deref(), expected);
        self.0 += 1;
        Ok(sspi::Step {
            token: Zeroizing::new(token.to_vec()),
            complete,
        })
    }
}

#[test]
fn sql_fixture() {
    // Isolate the no-network override without changing this process environment.
    if std::env::var_os("BINAM_SQL_FIXTURE").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "lib_sql::wire::tests::sql_fixture"])
            .env("BINAM_SQL_FIXTURE", "1")
            .env_remove("BINAM_NO_NETWORK")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        return;
    }

    crate::allow_files(true);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let origin = format!("tds://{address}");
    let source = format!("Sql.Database(\"{address}\", \"sandbox\")");
    let databases = format!("Sql.Databases(\"{address}\")");
    let db_columns = format!("Table.ColumnNames({source})");
    let server_columns = format!("Table.ColumnNames({databases})");
    let assert_schema = || {
        assert_eq!(
            eval_str(&db_columns).unwrap(),
            Value::list(
                ["Name", "Data", "Schema", "Item", "Kind"]
                    .map(Value::text)
                    .to_vec()
            )
        );
        assert_eq!(
            eval_str(&server_columns).unwrap(),
            Value::list(["Name", "Data", "Kind"].map(Value::text).to_vec())
        );
    };
    let native = format!("Sql.Database(\"{address}\", \"sandbox\", [Query=\"SELECT 42 AS n\"])");
    let explicit_sql = format!(
        "Sql.Database(\"{address}\", \"sandbox\", [AuthenticationKind=\"Sql\", Query=\"SELECT 42 AS n\"])"
    );
    let integrated = format!(
        "Sql.Database(\"{address}\", \"sandbox\", [AuthenticationKind=\"Windows\", Query=\"SELECT 42 AS n\"])"
    );
    sspi::TEST_PROVIDER.set(Some(|_| panic!("blocked access must never acquire SSPI")));
    let no_socket = || {
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        )
    };
    with_network_policy(&NetworkPolicy::default(), || {
        assert_schema();
        assert_eq!(
            eval_str(
                r#"Table.ColumnNames(Sql.Database("", "sandbox", [HierarchicalNavigation=true]))"#
            )
            .unwrap(),
            Value::list(["Schema", "Data"].map(Value::text).to_vec())
        );
        assert_eq!(
            eval_str(&format!(
                "Table.ColumnNames(Table.SelectColumns({source}, {{\"Name\"}}))"
            ))
            .unwrap(),
            Value::list(vec![Value::text("Name")])
        );
        let denied = eval_str(&format!("Table.ToRows({source})")).unwrap_err();
        assert!(denied.message.contains("disabled"));
        let denied = eval_str(&format!("{databases}{{0}}")).unwrap_err();
        assert!(denied.message.contains("disabled"));
    });
    let denied = with_network_policy(&NetworkPolicy::default(), || eval_str(&native)).unwrap_err();
    assert!(denied.message.contains("disabled"));
    let denied =
        with_network_policy(&NetworkPolicy::default(), || eval_str(&integrated)).unwrap_err();
    assert!(denied.message.contains("disabled"));
    no_socket();

    let mut policy = NetworkPolicy::default();
    policy.allow = true;
    with_network_policy(&policy, assert_schema);
    assert!(policy.pending_origins().is_empty());
    let error = with_network_policy(&policy, || eval_str(&source)).unwrap_err();
    assert_eq!(error.reason, "Permission.Required");
    let error = with_network_policy(&policy, || eval_str(&integrated)).unwrap_err();
    assert_eq!(error.reason, "Permission.Required");
    assert_eq!(policy.pending_origins(), [origin.clone()]);
    no_socket();
    policy.approve_sql_origin(&origin, false).unwrap();
    with_sql_credentials(
        |_| panic!("locally disallowed address must never read credentials"),
        || {
            let error = with_network_policy(&policy, || eval_str(&source)).unwrap_err();
            assert!(error.message.contains("explicit permission for local"));
        },
    );
    let error = with_network_policy(&policy, || eval_str(&integrated)).unwrap_err();
    assert!(error.message.contains("explicit permission for local"));
    no_socket();
    policy.approve_sql_origin(&origin, true).unwrap();
    policy
        .approve_sql_origin("tds://169.254.169.254:1433", true)
        .unwrap();
    with_sql_credentials(
        |_| panic!("link-local address must never read credentials"),
        || {
            let denied = with_network_policy(&policy, || {
                eval_str(r#"Sql.Database("169.254.169.254", "metadata")"#)
            })
            .unwrap_err();
            assert!(denied.message.contains("did not yield permitted addresses"));
        },
    );
    let denied = with_network_policy(&policy, || eval_str(&native)).unwrap_err();
    assert_eq!(denied.reason, "Credentials.Required");
    with_network_policy(&policy, assert_schema);
    let denied = with_network_policy(&policy, || eval_str(&format!("Table.RowCount({source})")))
        .unwrap_err();
    assert_eq!(denied.reason, "Credentials.Required");
    no_socket();

    let malicious =
        format!("Sql.Database(\"{address}\", \"sandbox\", [Query=\"SELECT 1; DROP TABLE t\"])");
    with_sql_credentials(
        |_| panic!("rejected SQL must never read credentials"),
        || {
            let error = with_network_policy(&policy, || eval_str(&malicious)).unwrap_err();
            assert_eq!(error.reason, "Permission.Required");
        },
    );
    no_socket();
    let forbidden_option =
        format!("Sql.Database(\"{address}\", \"sandbox\", [Password=\"must-not-echo\"])");
    let error = with_network_policy(&policy, || eval_str(&forbidden_option)).unwrap_err();
    assert!(!error.message.contains("must-not-echo"));
    no_socket();

    let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let root = cert.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der());
    let config = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS12])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![root.clone()], key.into())
        .unwrap(),
    );
    policy.set_sql_test_root(root);

    let thread = std::thread::spawn(move || {
        let plan = [
            ("", ""), // refusal to negotiate encryption
            ("sandbox", "SELECT 42 AS n"),
            ("sandbox", "SELECT s.name"),
            ("sandbox", "SELECT * FROM [dbo].[a]]; DROP TABLE t;--]"),
            ("master", "SELECT name FROM sys.databases"),
            ("sandbox", "SELECT s.name"),
            ("sandbox", "SELECT s.name"),
            ("sandbox", "WITH x AS (SELECT 42 AS n) SELECT n FROM x"),
            ("sandbox", "SELECT 'error'"),
            ("sandbox", "SELECT 42 AS n"),
            ("sandbox", ""),
        ];
        let mut connections = 0;
        for (database, query) in plan {
            let deadline = Instant::now() + Duration::from_secs(8);
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(3))
                    }
                    Err(e) => panic!("No TDS connection for fixture case {connections}: {e}"),
                }
            };
            connections += 1;
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let prelogin = receive(&mut socket, PRELOGIN, PACKET).unwrap();
            assert_eq!(prelogin.last(), Some(&1));
            send(
                &mut socket,
                REPLY,
                &[1, 0, 6, 0, 1, 0xff, if database.is_empty() { 2 } else { 1 }],
            )
            .unwrap();
            if database.is_empty() {
                let mut byte = [0];
                assert_eq!(
                    socket.read(&mut byte).unwrap(),
                    0,
                    "client sent data after TLS refusal"
                );
                continue;
            }
            let mut tls = rustls::ServerConnection::new(config.clone()).unwrap();
            let mut handshake = Handshake {
                socket: &mut socket,
                remaining: 0,
            };
            while tls.is_handshaking() {
                tls.complete_io(&mut handshake).unwrap();
            }
            assert_eq!(handshake.remaining, 0);
            let mut stream = rustls::StreamOwned::new(tls, socket);
            let auth = receive(&mut stream, LOGIN, PACKET).unwrap();
            let decode = |pos: usize, password: bool| {
                let offset = u16::from_le_bytes([auth[pos], auth[pos + 1]]) as usize;
                let len = u16::from_le_bytes([auth[pos + 2], auth[pos + 3]]) as usize;
                String::from_utf16(
                    &auth[offset..offset + 2 * len]
                        .chunks_exact(2)
                        .map(|unit| {
                            let decode = |b: u8| {
                                if password {
                                    (b ^ 0xa5).rotate_right(4)
                                } else {
                                    b
                                }
                            };
                            u16::from_le_bytes([decode(unit[0]), decode(unit[1])])
                        })
                        .collect::<Vec<_>>(),
                )
                .unwrap()
            };
            assert_eq!(decode(68, false), database);
            let mut ack = vec![0xad, 10, 0, 1, 0x74, 0, 0, 4, 0, 0, 0, 0, 0];
            if connections >= 10 {
                assert_ne!(auth[25] & 0x80, 0);
                assert_eq!(&auth[40..48], &[0; 8]);
                let offset = u16::from_le_bytes([auth[78], auth[79]]) as usize;
                let len = u16::from_le_bytes([auth[80], auth[81]]) as usize;
                assert_eq!(&auth[offset..offset + len], b"initial");
                if connections == 10 {
                    send(&mut stream, REPLY, b"\xed\x09\x00challenge").unwrap();
                    assert_eq!(receive(&mut stream, SSPI, PACKET).unwrap(), b"response");
                    ack.splice(..0, b"\xed\x05\x00final".iter().copied());
                }
            } else {
                assert_eq!(auth[25] & 0x80, 0);
                assert_eq!(decode(40, false), "login");
                assert_eq!(decode(44, true), "secret");
            }
            ack.extend(DONE);
            send(&mut stream, REPLY, &ack).unwrap();
            if connections == 11 {
                // A premature LOGINACK must not allow execution of the batch.
                assert!(receive(&mut stream, BATCH, PACKET).is_err());
                continue;
            }
            let batch = receive(&mut stream, BATCH, 4096).unwrap();
            assert_eq!(&batch[..4], &[22, 0, 0, 0]);
            let actual = String::from_utf16(
                &batch[22..]
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            assert!(actual.starts_with(query), "{actual:?} expected {query:?}");
            let reply = if query.starts_with("SELECT s.name") {
                text_row(&["dbo", "a]; DROP TABLE t;--", "Table"])
            } else if query.starts_with("SELECT name") {
                text_row(&["sandbox"])
            } else if query == "SELECT 'error'" {
                [vec![0xaa], b"server message with secret".to_vec()].concat()
            } else {
                number_row()
            };
            send(&mut stream, REPLY, &reply).unwrap();
        }
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        connections
    });
    with_sql_credentials(
        move |key| {
            assert_eq!(key, origin);
            Some(SqlCredentials::new("login".into(), "secret".into()))
        },
        || {
            with_network_policy(&policy, || {
                let encryption = eval_str(&native).unwrap_err();
                assert!(encryption.message.contains("required encryption"));
                assert_eq!(
                    eval_str(&format!("{explicit_sql}{{0}}[n]")).unwrap(),
                    Value::Num(42.0)
                );
                let item = r#"Item="a]; DROP TABLE t;--""#;
                assert_eq!(
                    eval_str(&format!(
                        "let nav = {source}, expanded = Table.ExpandTableColumn(nav, \"Data\", {{\"n\"}}) in nav{{[Schema=\"dbo\",{item}]}}[Data]{{0}}[n] + expanded{{0}}[n]"
                    ))
                    .unwrap(),
                    Value::Num(84.0)
                );
                let catalog = format!("{databases}{{[Name=\"sandbox\"]}}[Data]");
                assert_eq!(
                    eval_str(&format!("Table.RowCount({catalog})")).unwrap(),
                    Value::Num(1.0)
                );
                assert_eq!(
                    eval_str(&format!(
                        "Table.RowCount(Table.SelectRows({source}, each [Schema] = \"dbo\"))"
                    ))
                    .unwrap(),
                    Value::Num(1.0)
                );
                let query = format!(
                    "Value.NativeQuery({source}, \"WITH x AS (SELECT 42 AS n) SELECT n FROM x\")"
                );
                assert_eq!(
                    eval_str(&format!("{query}{{0}}[n]")).unwrap(),
                    Value::Num(42.0)
                );
                let error = eval_str(&format!(
                    "Sql.Database(\"{address}\", \"sandbox\", [Query=\"SELECT 'error'\"])"
                ))
                .unwrap_err();
                assert_eq!(error.reason, "DataSource.Error");
                assert!(
                    !error.message.contains("secret") && !error.message.contains("server message")
                );
            })
        },
    );
    sspi::TEST_PROVIDER.set(Some(|target| {
        assert!(target.starts_with("MSSQLSvc/127.0.0.1:"));
        Box::new(TestContext(0))
    }));
    with_sql_credentials(
        |_| panic!("integrated authentication must never read the credential store"),
        || {
            with_network_policy(&policy, || {
                assert_eq!(
                    eval_str(&format!("{integrated}{{0}}[n]")).unwrap(),
                    Value::Num(42.0)
                );
                let error = eval_str(&integrated).unwrap_err();
                assert!(error
                    .message
                    .contains("Windows integrated authentication failed"));
            })
        },
    );
    assert_eq!(thread.join().unwrap(), 11);
}

#[test]
fn rejects_bad_or_excessive_tokens() {
    assert!(results::table(&number_row()).is_ok());
    let mut bytes = number_row();
    bytes.truncate(bytes.len() - DONE.len());
    let row = [0xd1, 0, 0, 0, 0];
    bytes.extend(row);
    bytes.extend(DONE);
    assert!(results::table_limited(&bytes, 1, 10).is_err());
    assert!(results::table(&number_row()[..20]).is_err());
    assert!(results::login(&[0xe3, 1, 0, 20]).is_err());
}
