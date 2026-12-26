//! Tests of `query_params`, `Limits` and the RPC encoder against a local fake
//! TDS server. Nothing here talks to a real SQL Server or to the Internet.

use super::*;
use crate::{with_network_policy, with_sql_credentials, NetworkPolicy};
use rpc::SqlParam;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Server = rustls::StreamOwned<rustls::ServerConnection, TcpStream>;

fn text_bytes(value: &str) -> Vec<u8> {
    value.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// What the fake server decoded from one parameter of an RPC request.
#[derive(Debug, PartialEq)]
enum Seen {
    Text(Option<String>),
    Int(Option<i64>),
    Float(Option<f64>),
    Bool(Option<bool>),
    Decimal { negative: bool, magnitude: u128, precision: u8, scale: u8 },
    Date(u32),
    DateTime2 { days: u32, ticks: u64 },
}

#[derive(Debug)]
struct Rpc {
    proc_id: u16,
    named: Vec<(String, Seen)>,
    positional: Vec<Seen>,
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        head
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u16(&mut self) -> usize {
        u16::from_le_bytes(self.take(2).try_into().unwrap()) as usize
    }
    fn number(&mut self, n: usize) -> u128 {
        let mut b = [0; 16];
        b[..n].copy_from_slice(self.take(n));
        u128::from_le_bytes(b)
    }
}

fn parse_rpc(body: &[u8]) -> Rpc {
    assert_eq!(&body[..22], &rpc::ALL_HEADERS, "ALL_HEADERS");
    let mut c = Cursor(&body[22..]);
    assert_eq!(c.u16(), 0xffff);
    let proc_id = c.u16() as u16;
    assert_eq!(c.u16(), 0, "option flags");
    let (mut named, mut positional) = (Vec::new(), Vec::new());
    while !c.0.is_empty() {
        let len = c.u8() as usize;
        let name = String::from_utf16(
            &c.take(len * 2)
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(c.u8(), 0, "by-value status");
        let seen = match c.u8() {
            0xe7 => {
                let max = c.u16();
                assert_eq!(c.take(5), [0x09, 0x04, 0xd0, 0x00, 0x34]);
                let data = if max == 0xffff {
                    let total = u64::from_le_bytes(c.take(8).try_into().unwrap());
                    if total == u64::MAX {
                        None
                    } else {
                        let mut data = Vec::new();
                        loop {
                            let n = c.number(4) as usize;
                            if n == 0 {
                                break;
                            }
                            data.extend_from_slice(c.take(n));
                        }
                        assert_eq!(data.len() as u64, total);
                        Some(data)
                    }
                } else {
                    match c.u16() {
                        0xffff => None,
                        n => Some(c.take(n).to_vec()),
                    }
                };
                Seen::Text(data.map(|d| {
                    String::from_utf16(
                        &d.chunks_exact(2)
                            .map(|b| u16::from_le_bytes([b[0], b[1]]))
                            .collect::<Vec<_>>(),
                    )
                    .unwrap()
                }))
            }
            0x26 => {
                assert_eq!(c.u8(), 8);
                match c.u8() {
                    0 => Seen::Int(None),
                    8 => Seen::Int(Some(c.number(8) as u64 as i64)),
                    n => panic!("bad intn length {n}"),
                }
            }
            0x6d => {
                assert_eq!(c.u8(), 8);
                match c.u8() {
                    0 => Seen::Float(None),
                    8 => Seen::Float(Some(f64::from_bits(c.number(8) as u64))),
                    n => panic!("bad floatn length {n}"),
                }
            }
            0x68 => {
                assert_eq!(c.u8(), 1);
                match c.u8() {
                    0 => Seen::Bool(None),
                    1 => Seen::Bool(Some(c.u8() == 1)),
                    n => panic!("bad bitn length {n}"),
                }
            }
            0x6a => {
                let max = c.u8() as usize;
                let (precision, scale) = (c.u8(), c.u8());
                let len = c.u8() as usize;
                assert_eq!(len, max);
                let negative = c.u8() == 0;
                Seen::Decimal { negative, magnitude: c.number(len - 1), precision, scale }
            }
            0x28 => {
                assert_eq!(c.u8(), 3);
                Seen::Date(c.number(3) as u32)
            }
            0x2a => {
                assert_eq!(c.u8(), 7);
                assert_eq!(c.u8(), 8);
                let ticks = c.number(5) as u64;
                Seen::DateTime2 { days: c.number(3) as u32, ticks }
            }
            code => panic!("unexpected TYPE_INFO {code:#x}"),
        };
        if name.is_empty() {
            positional.push(seen);
        } else {
            named.push((name, seen));
        }
    }
    Rpc { proc_id, named, positional }
}

/// Buffers response tokens and sends them as non-final TDS packets, so a huge
/// result never exists in memory on the server side either.
struct Packets<'a> {
    stream: &'a mut Server,
    buffer: Vec<u8>,
    number: u8,
}

impl Packets<'_> {
    fn packet(&mut self, end: bool) -> io::Result<()> {
        let take = self.buffer.len().min(PACKET - 8);
        let chunk: Vec<u8> = self.buffer.drain(..take).collect();
        let length = ((chunk.len() + 8) as u16).to_be_bytes();
        self.number = self.number.wrapping_add(1);
        self.stream
            .write_all(&[REPLY, u8::from(end), length[0], length[1], 0, 0, self.number, 0])?;
        self.stream.write_all(&chunk)?;
        self.stream.flush()
    }

    fn push(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.buffer.extend_from_slice(bytes);
        while self.buffer.len() > PACKET - 8 {
            self.packet(false)?;
        }
        Ok(())
    }

    fn finish(mut self) -> io::Result<()> {
        self.packet(true)
    }
}

fn int_columns(count: usize) -> Vec<u8> {
    let mut out = vec![0x81, count as u8, 0];
    for i in 0..count {
        out.extend([0; 6]);
        out.push(0x38);
        let name = format!("c{i}");
        out.push(name.len() as u8);
        out.extend(text_bytes(&name));
    }
    out
}

/// A complete sp_executesql response: COLMETADATA, `rows` rows, DONEINPROC,
/// RETURNSTATUS, DONEPROC. Rows are generated while sending.
fn send_rows(stream: &mut Server, rows: usize, cols: usize) -> io::Result<()> {
    let mut out = Packets { stream: &mut *stream, buffer: Vec::new(), number: 0 };
    out.push(&int_columns(cols))?;
    let mut row = vec![0xd1];
    for i in 0..rows {
        row.truncate(1);
        for _ in 0..cols {
            row.extend((i as i32).to_le_bytes());
        }
        out.push(&row)?;
    }
    out.push(&[0xff, 0x11, 0, 0xc1, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
    out.push(&[0x79, 0, 0, 0, 0])?;
    out.push(&[0xfe, 0, 0, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
    out.finish()
}

/// True when the client has closed the socket (EOF or error) within a few seconds.
fn client_closed(stream: &mut Server) -> bool {
    stream.sock.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    let mut byte = [0; 1];
    !matches!(stream.read(&mut byte), Ok(n) if n > 0)
}

type Plan = Box<dyn FnOnce(&mut Server, Rpc) -> bool + Send>;

fn accept(listener: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match listener.accept() {
            Ok((socket, _)) => return socket,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(3))
            }
            Err(e) => panic!("no TDS connection for the fixture: {e}"),
        }
    }
}

/// Serves one plan per connection: PRELOGIN, TLS, LOGIN7 (SQL login), then reads
/// one RPC request and hands it to the plan. Returns each plan's `closed` flag.
fn serve(
    listener: TcpListener,
    config: Arc<rustls::ServerConfig>,
    plans: Vec<Plan>,
) -> std::thread::JoinHandle<Vec<bool>> {
    std::thread::spawn(move || {
        let mut closed = Vec::new();
        for plan in plans {
            let mut socket = accept(&listener);
            socket.set_nonblocking(false).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
            socket.set_write_timeout(Some(Duration::from_secs(8))).unwrap();
            receive(&mut socket, PRELOGIN, PACKET).unwrap();
            send(&mut socket, REPLY, &[1, 0, 6, 0, 1, 0xff, 1]).unwrap();
            let mut tls = rustls::ServerConnection::new(config.clone()).unwrap();
            let mut handshake = Handshake { socket: &mut socket, remaining: 0 };
            while tls.is_handshaking() {
                tls.complete_io(&mut handshake).unwrap();
            }
            let mut stream = rustls::StreamOwned::new(tls, socket);
            receive(&mut stream, LOGIN, PACKET).unwrap();
            let mut ack = vec![0xad, 10, 0, 1, 0x74, 0, 0, 4, 0, 0, 0, 0, 0];
            ack.extend([0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            send(&mut stream, REPLY, &ack).unwrap();
            let body = receive(&mut stream, RPC, 1 << 26).unwrap();
            closed.push(plan(&mut stream, parse_rpc(&body)));
        }
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock,
            "extra connection"
        );
        closed
    })
}

fn creds() -> SqlCredentials {
    SqlCredentials::new("login".into(), "secret".into())
}

fn call(
    policy: &NetworkPolicy,
    origin: &str,
    stmt: &str,
    params: &[SqlParam],
    limits: Limits,
    timeout: Duration,
) -> R<Table> {
    with_sql_credentials(
        |_| Some(creds()),
        || {
            with_network_policy(policy, || {
                let network = SqlNetwork::authorize(origin, Duration::from_secs(5))?;
                let creds = creds();
                query_params(network, "sandbox", Authentication::Sql(&creds), stmt, params, limits, timeout)
            })
        },
    )
}

#[test]
fn rpc_encoding_rejects_invalid_requests_without_a_socket() {
    assert!(rpc::request("SELECT 1", &[]).is_ok());
    assert!(rpc::request("", &[]).is_err());
    assert!(rpc::request("SELECT 1", &[SqlParam::Float(f64::NAN)]).is_err());
    assert!(rpc::request("SELECT 1", &[SqlParam::Float(f64::INFINITY)]).is_err());
    let too_wide = SqlParam::Decimal { unscaled: 1000, precision: 3, scale: 0 };
    assert!(rpc::request("SELECT 1", &[too_wide]).is_err());
    let bad_scale = SqlParam::Decimal { unscaled: 1, precision: 3, scale: 4 };
    assert!(rpc::request("SELECT 1", &[bad_scale]).is_err());
    assert!(rpc::request("SELECT 1", &[SqlParam::Date(3_652_059)]).is_err());
    assert!(rpc::request("SELECT 1", &[SqlParam::DateTime2 { days: 0, ticks: 864_000_000_000 }]).is_err());
    let many = vec![SqlParam::Int(1); rpc::MAX_PARAMS];
    assert!(rpc::request("SELECT 1", &many).is_ok());
    let too_many = vec![SqlParam::Int(1); rpc::MAX_PARAMS + 1];
    assert!(rpc::request("SELECT 1", &too_many).is_err());
}

#[test]
fn rpc_request_keeps_values_out_of_the_statement() {
    let hostile = "x'); DROP TABLE t;--";
    let body = rpc::request(
        "SELECT [a] FROM [dbo].[t] WHERE [a] = @p1",
        &[SqlParam::Text(hostile.into())],
    )
    .unwrap();
    let rpc = parse_rpc(&body);
    assert_eq!(rpc.proc_id, 10);
    assert_eq!(
        rpc.positional,
        [
            Seen::Text(Some("SELECT [a] FROM [dbo].[t] WHERE [a] = @p1".into())),
            Seen::Text(Some("@p1 nvarchar(4000)".into())),
        ]
    );
    assert_eq!(rpc.named, [("@p1".into(), Seen::Text(Some(hostile.into())))]);
    assert!(!rpc.positional.iter().any(|s| matches!(s, Seen::Text(Some(t)) if t.contains("DROP"))));
}

#[test]
fn dq_wire_fixture() {
    // Isolate the no-network override without changing this process environment.
    if std::env::var_os("BINAM_SQL_FIXTURE").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "lib_sql::wire::dq_tests::dq_wire_fixture"])
            .env("BINAM_SQL_FIXTURE", "1")
            .env_remove("BINAM_NO_NETWORK")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }

    crate::allow_files(true);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("tds://{}", listener.local_addr().unwrap());
    let no_socket = |listener: &TcpListener| {
        assert_eq!(listener.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock)
    };
    let slow = Duration::from_secs(60);

    // Network off and origin not approved: zero connections.
    let mut policy = NetworkPolicy::default();
    let off = call(&policy, &origin, "SELECT 1", &[], Limits::directquery(), slow).unwrap_err();
    assert!(off.message.contains("disabled"));
    policy.allow = true;
    let unapproved = call(&policy, &origin, "SELECT 1", &[], Limits::directquery(), slow).unwrap_err();
    assert_eq!(unapproved.reason, "Permission.Required");
    no_socket(&listener);
    policy.approve_sql_origin(&origin, true).unwrap();

    // Already cancelled: no socket is opened.
    let flag = Arc::new(AtomicBool::new(true));
    let limits = Limits { cancel: Some(flag), ..Limits::directquery() };
    let error = call(&policy, &origin, "SELECT 1", &[], limits, slow).unwrap_err();
    assert_eq!(error.reason, "DQ.Cancelled");
    // Invalid parameters never reach the network either.
    let nan = [SqlParam::Float(f64::NAN)];
    assert!(call(&policy, &origin, "SELECT 1", &nan, Limits::directquery(), slow).is_err());
    no_socket(&listener);

    let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let root = cert.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der());
    let config = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![root.clone()], key.into())
            .unwrap(),
    );
    policy.set_sql_test_root(root);

    let seen = Arc::new(Mutex::new(Vec::<Rpc>::new()));
    let record = seen.clone();
    let long_text: String = "ñ€😀x".repeat(1500); // 6000 UTF-16 units: nvarchar(max)
    let params = vec![
        SqlParam::Text("O'Brien'); DROP TABLE x;--".into()),
        SqlParam::Text(long_text.clone()),
        SqlParam::Int(i64::MIN),
        SqlParam::Float(-1.5e-3),
        SqlParam::Bool(true),
        SqlParam::Decimal { unscaled: -12_345_678_901_234_567_890_123, precision: 28, scale: 4 },
        SqlParam::Decimal { unscaled: 12345, precision: 9, scale: 2 },
        SqlParam::Date(738_000),
        SqlParam::DateTime2 { days: 738_000, ticks: 123_456_789_012 },
        SqlParam::Null,
        SqlParam::Text(String::new()),
    ];

    let cancel = Arc::new(AtomicBool::new(false));
    let plans: Vec<Plan> = vec![
        // 1. every parameter type arrives intact
        Box::new(move |stream, rpc| {
            record.lock().unwrap().push(rpc);
            send_rows(stream, 2, 1).unwrap();
            client_closed(stream)
        }),
        // 2. exactly 1 000 000 rows pass
        Box::new(|stream, _| {
            send_rows(stream, 1_000_000, 1).unwrap();
            client_closed(stream)
        }),
        // 3. 1 000 001 rows fail
        Box::new(|stream, _| {
            let _ = send_rows(stream, 1_000_001, 1);
            client_closed(stream)
        }),
        // 4. cell limit
        Box::new(|stream, _| {
            let _ = send_rows(stream, 4, 3);
            client_closed(stream)
        }),
        // 5. byte limit
        Box::new(|stream, _| {
            let _ = send_rows(stream, 1_000_000, 1);
            client_closed(stream)
        }),
        // 6. server never answers: time limit
        Box::new(|stream, _| client_closed(stream)),
        // 7. cancellation in the middle of a response
        Box::new(|stream, _| {
            let mut out = Packets { stream: &mut *stream, buffer: Vec::new(), number: 0 };
            for _ in 0..3 {
                out.buffer.extend([0; 16]);
                if out.packet(false).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            { drop(out); client_closed(stream) }
        }),
        // 8. a server error becomes a local message that never echoes server text
        Box::new(|stream, _| {
            let mut out = Packets { stream: &mut *stream, buffer: Vec::new(), number: 0 };
            out.push(&[vec![0xaa], b"server message with secret".to_vec()].concat()).unwrap();
            out.finish().unwrap();
            client_closed(stream)
        }),
    ];
    let thread = serve(listener, config, plans);
    let run = |stmt: &str, params: &[SqlParam], limits: Limits, timeout: Duration| {
        call(&policy, &origin, stmt, params, limits, timeout)
    };

    // 1
    let stmt = "SELECT [a] FROM [dbo].[t] WHERE [a] = @p1";
    let table = run(stmt, &params, Limits::directquery(), slow).unwrap();
    assert_eq!(table.rows.len(), 2);
    // 2
    let table = run("SELECT [n] FROM [dbo].[big]", &[], Limits::directquery(), slow).unwrap();
    assert_eq!(table.rows.len(), 1_000_000);
    // 3
    let error = run("SELECT [n] FROM [dbo].[big]", &[], Limits::directquery(), slow).unwrap_err();
    assert_eq!(error.reason, "DQ020");
    assert!(error.message.contains("row"), "{}", error.message);
    // 4
    let limits = Limits { cells: 10, ..Limits::directquery() };
    let error = run("SELECT 1", &[], limits, slow).unwrap_err();
    assert_eq!(error.reason, "DQ020");
    assert!(error.message.contains("cell"), "{}", error.message);
    // 5
    let limits = Limits { bytes: 20_000, ..Limits::directquery() };
    let error = run("SELECT 1", &[], limits, slow).unwrap_err();
    assert_eq!(error.reason, "DQ020");
    assert!(error.message.contains("byte"), "{}", error.message);
    // 6
    let started = Instant::now();
    let error = run("SELECT 1", &[], Limits::directquery(), Duration::from_millis(500)).unwrap_err();
    assert_eq!(error.reason, "DQ060");
    assert!(started.elapsed() < Duration::from_secs(6), "{:?}", started.elapsed());
    // 7
    let flag = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        flag.store(true, Ordering::Release);
    });
    let limits = Limits { cancel: Some(cancel), ..Limits::directquery() };
    let error = run("SELECT 1", &[], limits, slow).unwrap_err();
    assert_eq!(error.reason, "DQ.Cancelled");
    // 8
    let error = run("SELECT 1", &[], Limits::directquery(), slow).unwrap_err();
    assert_eq!(error.reason, "DataSource.Error");
    assert!(!error.message.contains("secret") && !error.message.contains("server message"));

    // Every failing query closed its socket; the successful ones were dropped too.
    let closed = thread.join().unwrap();
    assert_eq!(closed, vec![true; 8], "socket not closed by the client");

    // The server saw each value intact and none of them in the statement text.
    let seen = seen.lock().unwrap();
    let rpc = &seen[0];
    assert_eq!(rpc.proc_id, 10);
    assert_eq!(
        rpc.positional,
        [
            Seen::Text(Some(stmt.into())),
            Seen::Text(Some(
                "@p1 nvarchar(4000), @p2 nvarchar(max), @p3 bigint, @p4 float, @p5 bit, \
                 @p6 decimal(28,4), @p7 decimal(9,2), @p8 date, @p9 datetime2(7), \
                 @p10 nvarchar(4000), @p11 nvarchar(4000)"
                    .into()
            )),
        ]
    );
    let names: Vec<_> = rpc.named.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, (1..=11).map(|i| format!("@p{i}")).collect::<Vec<_>>());
    let values: Vec<_> = rpc.named.iter().map(|(_, v)| v).collect();
    assert_eq!(
        values,
        [
            &Seen::Text(Some("O'Brien'); DROP TABLE x;--".into())),
            &Seen::Text(Some(long_text)),
            &Seen::Int(Some(i64::MIN)),
            &Seen::Float(Some(-1.5e-3)),
            &Seen::Bool(Some(true)),
            &Seen::Decimal { negative: true, magnitude: 12_345_678_901_234_567_890_123, precision: 28, scale: 4 },
            &Seen::Decimal { negative: false, magnitude: 12345, precision: 9, scale: 2 },
            &Seen::Date(738_000),
            &Seen::DateTime2 { days: 738_000, ticks: 123_456_789_012 },
            &Seen::Text(None),
            &Seen::Text(Some(String::new())),
        ]
    );
}
