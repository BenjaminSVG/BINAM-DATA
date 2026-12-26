//! Security of the local server (notes/30-seguridad.md): DNS rebinding, cross-site requests, no CORS, loopback only,
//! credentials, hostile input. Own test binary: the file switch and the credentials are process-wide.

use binam::App;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;

/// Session token of each server started here (F5): `raw` sends it to `/api/*`, as the window does with its cookie; the checks of this file are about Host/Origin/CORS, not about the token (tests/security2.rs).
static TOKENS: std::sync::Mutex<Vec<(u16, String)>> = std::sync::Mutex::new(Vec::new());

fn server() -> (binam::Handle, u16) {
    pq_m::allow_files(true);
    let mut a = App::new();
    a.load_sample();
    let h = binam::serve("127.0.0.1:0", a).unwrap();
    let port = h.addr.port();
    TOKENS.lock().unwrap().push((port, h.token.clone()));
    (h, port)
}

/// Raw HTTP/1.1 request with exactly the headers given (a browser or an attacker's page controls these, we add none).
fn raw(port: u16, method: &str, path: &str, headers: &[(&str, String)], body: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if path.starts_with("/api/") {
        if let Some((_, t)) = TOKENS.lock().unwrap().iter().find(|(p, _)| *p == port) {
            req.push_str(&format!("X-Binam-Token: {t}\r\n"));
        }
    }
    if !body.is_empty() {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, head.to_string(), body.to_string())
}

fn host(port: u16) -> (&'static str, String) {
    ("Host", format!("127.0.0.1:{port}"))
}

#[test]
fn only_loopback_and_no_cors() {
    let (h, port) = server();
    assert!(h.addr.ip().is_loopback());
    let (st, head, _) = raw(port, "GET", "/api/model", &[host(port)], "");
    assert_eq!(st, 200);
    assert!(!head.to_lowercase().contains("access-control-"), "CORS headers must not be sent:\n{head}");
    // preflight of a cross-origin fetch: refused and without permission headers
    let (st, head, _) = raw(port, "OPTIONS", "/api/project", &[host(port), ("Origin", "http://evil.example".into()), ("Access-Control-Request-Method", "POST".into())], "");
    assert!(st == 403 || st == 404, "{st}");
    assert!(!head.to_lowercase().contains("access-control-allow"), "{head}");
    h.stop();
}

#[test]
fn dns_rebinding_host_header_is_checked() {
    let (h, port) = server();
    for bad in ["evil.example", &format!("evil.example:{port}"), &format!("127.0.0.1.evil.example:{port}"), "127.0.0.1:1", &format!("127.0.0.1:{port}.evil.example")] {
        let (st, _, body) = raw(port, "GET", "/api/project", &[("Host", bad.to_string())], "");
        assert_eq!(st, 403, "Host {bad:?} must be refused");
        assert!(!body.contains("tables"), "no data may leak: {bad}");
    }
    for ok in [format!("127.0.0.1:{port}"), format!("localhost:{port}")] {
        assert_eq!(raw(port, "GET", "/api/model", &[("Host", ok)], "").0, 200);
    }
    h.stop();
}

#[test]
fn cross_site_requests_are_refused() {
    let (h, port) = server();
    let write = r#"{"name":"x"}"#;
    let origins = ["http://evil.example", "https://evil.example", "null", "http://localhost:1", &format!("http://127.0.0.1:{port}.evil.example"), &format!("https://127.0.0.1:{port}"), &format!("http://127.0.0.1:{port}@evil.example")];
    for origin in origins {
        for (m, p, b) in [("POST", "/api/project", write), ("POST", "/api/import_pbip", r#"{"path":"C:/Windows"}"#), ("POST", "/api/export_pbip", r#"{"dir":"C:/temp/x"}"#), ("GET", "/api/project", ""), ("DELETE", "/api/table?name=Ventas", "")] {
            let (st, _, body) = raw(port, m, p, &[host(port), ("Origin", origin.to_string()), ("Content-Type", "text/plain".into())], b);
            assert_eq!(st, 403, "{m} {p} from {origin}: {body}");
        }
    }
    // Fetch Metadata: a browser says where the request comes from, whatever the Origin
    for site in ["cross-site", "same-site"] {
        let (st, _, _) = raw(port, "GET", "/api/project", &[host(port), ("Sec-Fetch-Site", site.into())], "");
        assert_eq!(st, 403, "Sec-Fetch-Site: {site}");
    }
    for site in ["same-origin", "none"] {
        assert_eq!(raw(port, "GET", "/api/model", &[host(port), ("Sec-Fetch-Site", site.into())], "").0, 200);
    }
    // the page talking to itself
    let me = format!("http://127.0.0.1:{port}");
    let (st, _, _) = raw(port, "POST", "/api/measures/validate", &[host(port), ("Origin", me), ("Content-Type", "application/json".into())], r#"{"expression":"1"}"#);
    assert_eq!(st / 100, 2, "same-origin POST must work");
    // nothing changed after the refused attempts
    let (_, _, body) = raw(port, "GET", "/api/model", &[host(port)], "");
    assert!(body.contains("Ventas"), "the model must be intact");
    h.stop();
}

#[test]
fn responses_carry_hardening_headers() {
    let (h, port) = server();
    let (_, head, _) = raw(port, "GET", "/", &[host(port)], "");
    let l = head.to_lowercase();
    assert!(l.contains("x-content-type-options: nosniff"), "{head}");
    assert!(l.contains("x-frame-options: deny"), "{head}");
    assert!(l.contains("content-security-policy:") && l.contains("script-src 'self'") && l.contains("connect-src 'self'") && l.contains("frame-ancestors 'none'"), "{head}");
    let (_, head, _) = raw(port, "GET", "/api/model", &[host(port)], "");
    assert!(head.to_lowercase().contains("cache-control: no-store"), "{head}");
    h.stop();
}

#[test]
fn huge_declared_body_is_refused_without_reading_it() {
    let (h, port) = server();
    let (st, _, _) = raw(port, "POST", "/api/project", &[host(port), ("Content-Length", (700u64 << 20).to_string())], "");
    assert_eq!(st, 413);
    h.stop();
}

fn call(a: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = a.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

#[test]
fn path_endpoints_need_a_local_server() {
    // an App not served on loopback (embedded / network use) never touches the disk by path
    let mut a = App::new();
    assert_eq!(call(&mut a, "POST", "/api/import_pbip", json!({ "path": "C:/Windows" })).0, 403);
    assert_eq!(call(&mut a, "POST", "/api/export_pbip", json!({ "dir": "C:/temp/x" })).0, 403);
    // option-looking paths cannot become flags of the converter
    let (h, port) = server();
    let (st, _, _) = raw(port, "POST", "/api/import_pbip", &[host(port)], r#"{"path":"--help"}"#);
    assert_eq!(st, 400);
    let (st, _, _) = raw(port, "POST", "/api/export_pbip", &[host(port)], r#"{"dir":"-x"}"#);
    assert_eq!(st, 400);
    h.stop();
}

#[test]
fn hostile_queries_do_not_kill_the_server() {
    let (h, port) = server();
    let deep = format!("{}1{}", "(".repeat(200_000), ")".repeat(200_000));
    let (st, _, _) = raw(port, "POST", "/api/m/run", &[host(port)], &json!({ "m": deep }).to_string());
    assert!(st == 400 || st == 200 || st == 500, "{st}");
    let big = "List.Count(List.Numbers(0, 4e9))";
    let (st, _, body) = raw(port, "POST", "/api/m/run", &[host(port)], &json!({ "m": big }).to_string());
    assert_eq!(st, 400, "{body}");
    assert!(body.contains("protect memory"), "{body}");
    let bs = "\u{5c}";
    let m = format!("File.Contents(\"{bs}{bs}127.0.0.1{bs}c$/Windows/win.ini\")");
    let (st, _, body) = raw(port, "POST", "/api/m/run", &[host(port)], &json!({ "m": m }).to_string());
    assert_eq!(st, 400, "{body}");
    assert!(body.contains("UNC"), "{body}");
    // still alive
    assert_eq!(raw(port, "GET", "/api/model", &[host(port)], "").0, 200);
    h.stop();
}

#[test]
fn passwords_never_come_back() {
    pq_m::allow_files(true);
    let mut a = App::new();
    a.load_sample();
    let secret = "Sup3r-S3cret-PW!";
    let cs = format!("Driver={{SQL Server}};Server=localhost,1;Database=d;UID=bob;PWD={secret}");
    let (st, r) = call(&mut a, "POST", "/api/odbc/credentials", json!({ "cs": cs, "pwd": secret }));
    assert_eq!(st, 200);
    assert!(!r.to_string().contains(secret), "{r}");
    let clean = r["cs"].as_str().unwrap().to_string();
    assert!(!clean.contains(secret) && !clean.to_lowercase().contains("pwd"), "{clean}");
    // save the query, ask for everything the API can tell about the project and about a failing connection
    call(&mut a, "POST", "/api/queries", json!({ "name": "Q", "m": format!("Odbc.Query(\"{clean}\", \"select 1\")"), "noload": true }));
    for (m, u) in [("GET", "/api/project"), ("GET", "/api/model"), ("GET", "/api/report"), ("GET", "/api/odbc/sources")] {
        let r = a.handle(m, u, b"");
        assert!(!String::from_utf8_lossy(&r.body).contains(secret), "{u} leaked the password");
    }
    let r = a.handle("POST", "/api/m/run", json!({ "m": format!("Odbc.Query(\"{clean}\", \"select 1\")") }).to_string().as_bytes());
    assert!(!String::from_utf8_lossy(&r.body).contains(secret), "error text leaked the password");
    call(&mut a, "DELETE", "/api/odbc/credentials", json!(null));
}
