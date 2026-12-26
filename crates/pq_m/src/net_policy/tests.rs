use super::*;
use crate::{eval_str, Value};
use std::net::TcpListener;

#[test]
fn dns_slot_waits_for_release_and_respects_deadline() {
    let busy = AtomicBool::new(true);
    let deadline = Instant::now() + Duration::from_millis(25);
    assert!(acquire_dns_slot(&busy, deadline).is_err());
    assert!(busy.load(Ordering::Acquire));

    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(25));
            busy.store(false, Ordering::Release);
        });
        assert!(acquire_dns_slot(&busy, Instant::now() + Duration::from_secs(2)).is_ok());
    });
    assert!(busy.load(Ordering::Acquire));
}

#[test]
fn tls_switch_and_odata_pagination() {
    // An isolated process permits the TLS fixture even when the parent CI
    // process sets BINAM_NO_NETWORK. The only sockets here are loopback.
    if std::env::var_os("BINAM_F6_TLS_FIXTURE").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "net_policy::tests::tls_switch_and_odata_pagination",
            ])
            .env_remove("BINAM_NO_NETWORK")
            .env("BINAM_F6_TLS_FIXTURE", "1")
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
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let web = format!("Web.Contents(\"{origin}/start\")");
    let odata = format!("OData.Feed(\"{origin}/entities\")");
    let disabled = NetworkPolicy::default();
    with_network_policy(&disabled, || {
        assert!(eval_str(&web).is_err());
        assert!(eval_str(&odata).is_err());
    });
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );

    let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let root = cert.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der());
    let server = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![root.clone()], key.into())
        .unwrap(),
    );
    let policy = NetworkPolicy {
        allow: true,
        test_root: Some(root),
        ..NetworkPolicy::default()
    };

    with_network_policy(&policy, || {
        let invalid =
            format!("Web.Contents(\"{origin}/start\", [Headers=[Authorization=\"secret\"]])");
        assert!(eval_str(&invalid).is_err());
    });
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );

    let thread = std::thread::spawn(move || {
        let mut connections = 0;
        let cases = [
            (
                "/start",
                "HTTP/1.1 302 Found\r\nLocation: /web\r\nContent-Length: 0\r\n\r\n".to_owned(),
            ),
            (
                "/web",
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n"
                    .to_owned(),
            ),
            (
                "/entities",
                json_response(r#"{"value":[{"id":1}],"@odata.nextLink":"?page=2"}"#),
            ),
            ("/entities?page=2", json_response(r#"{"value":[{"id":2}]}"#)),
            (
                "/downgrade",
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\n\r\n".to_owned(),
            ),
            (
                "/too-large",
                "HTTP/1.1 200 OK\r\nContent-Length: 268435457\r\n\r\n".to_owned(),
            ),
            ("/tile/redirect", "HTTP/1.1 302 Found\r\nLocation: /never\r\nContent-Length: 0\r\n\r\n".into()),
            ("/tile/echo", "HTTP/1.1 200 OK\r\nX-Echo: fixture-map-key\r\nContent-Length: 2\r\n\r\n{}".into()),
            ("/tile/html", "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 6\r\n\r\n<html>".into()),
            ("/tile/svg", "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n<svg/>".into()),
            ("/tile/size", "HTTP/1.1 200 OK\r\nContent-Length: 2097153\r\n\r\n".into()),
            ("/tile/cut", "HTTP/1.1 200 OK\r\nContent-Length: 42\r\n\r\n{}".into()),
            ("/tile/401", "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".into()),
            ("/tile/403", "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n".into()),
            ("/tile/429", "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n".into()),
            ("/tile/500", "HTTP/1.1 500 Error\r\nContent-Length: 0\r\n\r\n".into()),
        ];
        for (path, response) in cases {
            let deadline = Instant::now() + Duration::from_secs(5);
            let socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => panic!("No TLS connection for {path}: {e}"),
                }
            };
            connections += 1;
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let tls = rustls::ServerConnection::new(server.clone()).unwrap();
            let mut stream = BufReader::new(rustls::StreamOwned::new(tls, socket));
            let mut line = String::new();
            stream.read_line(&mut line).unwrap();
            assert_eq!(line, format!("GET {path} HTTP/1.1\r\n"));
            let mut bearer = false;
            loop {
                line.clear();
                let n = stream.read_line(&mut line).unwrap();
                if n == 0 || line == "\r\n" {
                    break;
                }
                if line.starts_with("Authorization:") {
                    assert_eq!(line, "Authorization: Bearer fixture-map-key\r\n");
                    assert!(!bearer);
                    bearer = true;
                }
            }
            assert_eq!(bearer, path.starts_with("/tile/"));
            stream.get_mut().write_all(response.as_bytes()).unwrap();
            stream.get_mut().flush().unwrap();
        }
        connections
    });

    with_network_policy(&policy, || {
        let Value::Binary(bytes) = eval_str(&web).unwrap() else {
            panic!("Expected binary")
        };
        assert_eq!(bytes.as_slice(), b"ok");
        let Value::Table(table) = eval_str(&odata).unwrap() else {
            panic!("Expected table")
        };
        assert_eq!(table.cols, ["id"]);
        assert_eq!(table.rows.len(), 2);
        assert!(matches!(table.rows[1][0], Value::Num(2.0)));
        assert!(eval_str(&format!("Web.Contents(\"{origin}/downgrade\")"))
            .unwrap_err()
            .message
            .contains("HTTPS redirects"));
        assert!(eval_str(&format!("Web.Contents(\"{origin}/too-large\")"))
            .unwrap_err()
            .message
            .contains("size limit"));
    });
    let cancel = OutboundCancel::default();
    let key = b"fixture-map-key";
    assert!(TileBatch::new(&disabled, &origin, key, &cancel).is_err());
    assert!(TileBatch::new(&policy, &origin, key, &cancel).is_err());
    let mut approved = policy.clone();
    approved.approve_origin(&origin).unwrap();
    let transport = TileBatch::new(&approved, &origin, key, &cancel).unwrap();
    for path in ["redirect", "echo", "html", "svg", "size", "cut"] {
        let error = transport.fetch_tile(&format!("/tile/{path}")).err().unwrap();
        assert_eq!(error.message, "Map download failed.");
    }
    for status in [401, 403, 429, 500] {
        let reply = transport.fetch_tile(&format!("/tile/{status}")).unwrap();
        assert_eq!(reply.status, status);
        assert!(reply.body.is_empty());
    }
    assert_eq!(thread.join().unwrap(), 16);
    assert!(eval_str(&web).is_err());
}

fn json_response(json: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{json}",
        json.len()
    )
}

#[test]
fn verifies_redirects_and_addresses_without_remote_io() {
    let original = parse_url("https://example.com/").unwrap();
    for target in [
        "file://host/share",
        "//host/share",
        r"\\host\share",
        "http://example.com/",
        "https://user:secret@example.com/",
    ] {
        assert!(redirect(&original, target).is_err(), "{target}");
    }
    let mut policy = NetworkPolicy {
        allow: true,
        ..NetworkPolicy::default()
    };
    for target in [
        "https://127.0.0.1/",
        "https://[::1]/",
        "https://[::ffff:127.0.0.1]/",
        "https://169.254.169.254/",
        "https://10.0.0.1/",
        "https://192.168.0.1/",
        "https://[fc00::1]/",
        "https://[fe80::1]/",
        "https://localhost/",
    ] {
        policy.approve_origin(target).unwrap();
        let url = redirect(&original, target).unwrap();
        assert!(
            authorized_target(&policy, &url, false, Instant::now(), false).is_err(),
            "{target}"
        );
    }
}

#[test]
fn external_images_need_the_switch_and_are_typed_by_content() {
    assert!(fetch_image(&NetworkPolicy::default(), "https://example.invalid/a.png").is_err());
    assert_eq!(image_type(b"\x89PNG\r\n\x1a\nxx"), Some("image/png"));
    assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
    assert_eq!(image_type(b"\n<svg xmlns='x'/>"), Some("image/svg+xml"));
    assert_eq!(image_type(b"<html><svg/></html>"), None);
    assert_eq!(image_type(b""), None);
}

#[test]
fn basic_credentials_never_travel_over_http() {
    use std::io::{Read, Write};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                head.push(byte[0]);
            }
            // "u:p"
            let ok = String::from_utf8_lossy(&head).contains("Authorization: Basic dTpw");
            let status = if ok { "200 OK" } else { "401 Unauthorized" };
            let body = r#"{"value":[{"a":1}]}"#;
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    if std::env::var_os("BINAM_NO_NETWORK").is_some() {
        return;
    }
    let policy = NetworkPolicy { allow: true, ..NetworkPolicy::default() };
    let odata = format!("OData.Feed(\"{origin}/e\")");
    with_network_policy(&policy, || {
        assert_eq!(eval_str(&odata).unwrap_err().reason, "Credentials.Required");
        let expected = origin.clone();
        crate::with_web_credentials(
            move |o| (o == expected).then(|| crate::SqlCredentials::new("u".into(), "p".into())),
            || assert!(eval_str(&odata).is_err(), "nunca Basic por HTTP"),
        );
    });
    server.join().unwrap();
    assert!(web_origin(&origin).is_err());
    assert!(web_origin("http://example.invalid").is_err());
}

#[test]
fn credential_needs_a_grant_for_origin_and_path() {
    let mut policy = NetworkPolicy { allow: true, ..NetworkPolicy::default() };
    let url = |u: &str| Url::parse(u).unwrap();
    let private = url("https://datos.example/odata/Ventas");
    assert!(!policy.may_authenticate(&private), "another project has no grant");
    policy.note_challenge(&private, false);
    let c = policy.web_challenges();
    assert_eq!((c[0].origin.as_str(), c[0].prefix.as_str()), ("https://datos.example", "/odata/"));
    policy.grant_web_credential(&c[0].origin, &c[0].prefix);
    assert!(policy.may_authenticate(&private));
    assert!(!policy.may_authenticate(&url("https://datos.example/diagnostico")));
    assert!(!policy.may_authenticate(&url("https://otro.example/odata/Ventas")));
    assert!(!policy.may_authenticate(&url("http://127.0.0.1/odata/Ventas")));
    assert!(web_origin("http://127.0.0.1:8080").is_err());
    policy.clear_web_grants();
    assert!(!policy.may_authenticate(&private) && policy.web_challenges().is_empty());
}

#[cfg(windows)]
#[test]
fn localdb_exception_only_for_sql_server_drivers() {
    let props = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
    let policy = NetworkPolicy { allow: true, ..NetworkPolicy::default() };
    for bad in [
        props(&[("driver", "{Otro}"), ("server", "(localdb)\\x")]),
        props(&[("driver", "{ODBC Driver 18 for SQL Server}"), ("server", "(localdb)\\x"), ("failover_partner", "(localdb)\\y")]),
    ] {
        with_network_policy(&policy, || assert!(odbc::authorize(&bad).unwrap_err().message.contains("LocalDB")));
    }
}

#[test]
fn internal_https_needs_its_own_permission() {
    let url = Url::parse("https://192.168.0.10/odata/").unwrap();
    let mut policy = NetworkPolicy { allow: true, ..NetworkPolicy::default() };
    policy.approve_origin("https://192.168.0.10/").unwrap();
    let e = authorized_target(&policy, &url, false, Instant::now() + Duration::from_secs(5), false).unwrap_err();
    assert_eq!(e.reason, "Permission.Required");
    assert_eq!(policy.pending_origins(), ["interna:https://192.168.0.10"]);
    policy.approve_internal_origin("https://192.168.0.10/").unwrap();
    assert!(policy.pending_origins().is_empty());
    assert!(authorized_target(&policy, &url, false, Instant::now() + Duration::from_secs(5), false).is_ok());
    // ni enlace local ni metadatos, aunque el usuario los marque como internos
    for bad in ["https://169.254.169.254/", "https://[fe80::1]/", "https://127.0.0.1/"] {
        policy.approve_internal_origin(bad).unwrap();
        let url = Url::parse(bad).unwrap();
        assert!(authorized_target(&policy, &url, false, Instant::now() + Duration::from_secs(5), false).is_err(), "{bad}");
    }
}

#[test]
fn odata_page_cap_is_an_error_never_partial_data() {
    use std::io::{Read, Write};
    if std::env::var_os("BINAM_NO_NETWORK").is_some() {
        return;
    }
    crate::allow_files(true);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for _ in 0..100 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                head.push(byte[0]);
            }
            assert!(String::from_utf8_lossy(&head).contains("Accept: application/json"), "OData v2");
            let body = r#"{"d":{"results":[{"a":1}],"__next":"?p=2"}}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let policy = NetworkPolicy { allow: true, ..NetworkPolicy::default() };
    with_network_policy(&policy, || assert!(eval_str(&format!("OData.Feed(\"{origin}/e\")")).is_err()));
    server.join().unwrap();
}

#[test]
fn a_repeated_challenge_moves_to_the_end() {
    let policy = NetworkPolicy::default();
    for origin in ["https://a.test/x", "https://b.test/x", "https://a.test/x"] {
        policy.note_challenge(&parse_url(origin).unwrap(), false);
    }
    let last = policy.web_challenges().pop().unwrap();
    assert_eq!((policy.web_challenges().len(), last.origin.as_str()), (2, "https://a.test"));
}

#[test]
fn api_key_needs_a_grant_and_never_follows_to_another_origin() {
    if std::env::var_os("BINAM_NO_NETWORK").is_some() {
        return;
    }
    crate::allow_files(true);
    let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let root = cert.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der());
    let config = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![root.clone()], key.into())
            .unwrap(),
    );
    let (first, other) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
    let origin = format!("https://{}", first.local_addr().unwrap());
    let elsewhere = format!("https://{}", other.local_addr().unwrap());
    let serve = move |listener: &TcpListener, response: &str| {
        let socket = listener.accept().unwrap().0;
        let mut stream = BufReader::new(rustls::StreamOwned::new(rustls::ServerConnection::new(config.clone()).unwrap(), socket));
        let mut first_line = String::new();
        stream.read_line(&mut first_line).unwrap();
        let mut line = String::new();
        while stream.read_line(&mut line).unwrap() > 0 && !line.ends_with("\r\n\r\n") {}
        stream.get_mut().write_all(response.as_bytes()).unwrap();
        stream.get_mut().flush().unwrap();
        first_line
    };
    let location = format!("HTTP/1.1 302 Found\r\nLocation: {elsewhere}/b\r\nContent-Length: 0\r\n\r\n");
    let server = std::thread::spawn(move || {
        let ungranted = serve(&first, "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n");
        let granted = serve(&first, &location);
        let redirected = serve(&other, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        // el servidor devuelve la clave ya descodificada, en el cuerpo y en una redirección
        serve(&first, "HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nab+/c==");
        serve(&first, "HTTP/1.1 302 Found\r\nLocation: /b?key=ab+/c==\r\nContent-Length: 0\r\n\r\n");
        (ungranted, granted, redirected)
    });
    let mut policy = NetworkPolicy { allow: true, test_root: Some(root), ..NetworkPolicy::default() };
    let query = format!("Web.Contents(\"{origin}/a\", [ApiKeyName=\"key\"])");
    let expected = origin.clone();
    crate::with_web_api_keys(
        move |o| (o == expected).then(|| zeroize::Zeroizing::new("ab+/c==".to_string())),
        || {
            with_network_policy(&policy, || assert_eq!(eval_str(&query).unwrap_err().reason, "Credentials.Required"));
            assert!(policy.web_challenges()[0].api_key);
            policy.grant_web_credential(&origin, "/");
            with_network_policy(&policy, || assert!(eval_str(&query).is_ok()));
            for _ in 0..2 {
                with_network_policy(&policy, || assert!(eval_str(&query).unwrap_err().message.contains("echoed")));
            }
        },
    );
    let (ungranted, granted, redirected) = server.join().unwrap();
    assert_eq!(ungranted, "GET /a HTTP/1.1\r\n");
    assert_eq!(granted, "GET /a?key=ab%2B%2Fc%3D%3D HTTP/1.1\r\n");
    assert_eq!(redirected, "GET /b HTTP/1.1\r\n");
}
