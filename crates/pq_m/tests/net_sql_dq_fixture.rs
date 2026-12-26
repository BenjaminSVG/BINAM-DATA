//! Standalone local TDS peer for the binam dq_api suite. The test harness invokes it as a child.
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

const PRELOGIN: u8 = 0x12;
const REPLY: u8 = 0x04;
const LOGIN: u8 = 0x10;
const RPC: u8 = 0x03;
const PACKET: usize = 4096;

fn receive(io: &mut impl Read, kind: u8) -> io::Result<Vec<u8>> {
    let mut result = Vec::new();
    loop {
        let mut header = [0u8; 8];
        io.read_exact(&mut header)?;
        assert_eq!(header[0], kind);
        let len = u16::from_be_bytes([header[2], header[3]]) as usize;
        let offset = result.len();
        result.resize(offset + len - 8, 0);
        io.read_exact(&mut result[offset..])?;
        if header[1] & 1 != 0 {
            return Ok(result);
        }
    }
}

fn send(io: &mut impl Write, kind: u8, bytes: &[u8]) -> io::Result<()> {
    let mut parts = bytes.chunks(PACKET - 8).peekable();
    let mut sequence = 1u8;
    while let Some(part) = parts.next() {
        let [hi, lo] = ((part.len() + 8) as u16).to_be_bytes();
        io.write_all(&[
            kind,
            u8::from(parts.peek().is_none()),
            hi,
            lo,
            0,
            0,
            sequence,
            0,
        ])?;
        io.write_all(part)?;
        sequence = sequence.wrapping_add(1);
    }
    io.flush()
}

// TLS records stay inside TDS packets until the handshake completes.
struct Handshake<'a> {
    socket: &'a mut TcpStream,
    remaining: usize,
}

impl Read for Handshake<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            let mut header = [0; 8];
            self.socket.read_exact(&mut header)?;
            assert_eq!(header[0], PRELOGIN);
            self.remaining = u16::from_be_bytes([header[2], header[3]]) as usize - 8;
        }
        let count = self.remaining.min(buf.len());
        let read = self.socket.read(&mut buf[..count])?;
        self.remaining -= read;
        Ok(read)
    }
}

impl Write for Handshake<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        send(self.socket, PRELOGIN, buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

fn text(arg: &mut &[u8]) -> String {
    assert_eq!(&arg[1..3], &[0, 0xe7]);
    let len = u16::from_le_bytes(arg[10..12].try_into().unwrap()) as usize;
    let value = String::from_utf16(
        &arg[12..12 + len]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes(chunk.try_into().unwrap()))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    *arg = &arg[12 + len..];
    value
}

fn result(cols: usize, rows: usize) -> Vec<u8> {
    let mut data = vec![0x81, cols as u8, 0];
    for col in 0..cols {
        data.extend([0; 6]);
        data.extend([0x38, 1, b'a' + col as u8, 0]);
    }
    for _ in 0..rows {
        data.push(0xd1);
        for col in 0..cols {
            data.extend((if col == 0 { 24i32 } else { 42i32 }).to_le_bytes());
        }
    }
    data.extend([0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    data
}

fn fold_result(statement: &str, with_text: bool, sample: bool) -> Vec<u8> {
    let grouped = statement.contains("COUNT_BIG(*)");
    let projection = statement.split_once(" FROM ").unwrap().0;
    let has_key = projection.contains("[Key]");
    let width = 1 + usize::from(has_key) + usize::from(with_text) + usize::from(grouped);
    let mut data = vec![0x81, width as u8, 0];
    for col in 0..width {
        data.extend([0; 6]);
        if with_text && col == 1 + usize::from(has_key) {
            data.extend([0xe7, 32, 0, 0, 0, 0, 0, 0]);
        } else {
            data.extend([0x26, 8]);
        }
        data.extend([1, b'a' + col as u8, 0]);
    }
    let tuples: &[(Option<i64>, i64, &str, usize)] = if sample {
        &[(Some(24), 42, "É", 2), (None, 42, "e", 1), (Some(9), 43, "e", 1),
          (None, 44, "E", 1)]
    } else {
        &[(Some(24), 42, "e", 1)]
    };
    for &(amount, key, label, multiplicity) in tuples {
        if statement.contains("WHERE") && key != 42 {
            continue;
        }
        for _ in 0..if grouped { 1 } else { multiplicity } {
            data.push(0xd1);
            for value in [amount, Some(key)].into_iter().take(1 + usize::from(has_key)) {
                if let Some(value) = value {
                    data.push(8);
                    data.extend(value.to_le_bytes());
                } else {
                    data.push(0);
                }
            }
            if with_text {
                let chars: Vec<_> = label.encode_utf16().collect();
                data.extend(((chars.len() * 2) as u16).to_le_bytes());
                for ch in chars {
                    data.extend(ch.to_le_bytes());
                }
            }
            if grouped {
                data.push(8);
                data.extend((multiplicity as i64).to_le_bytes());
            }
        }
    }
    data.extend([0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    data
}

#[test]
fn fake_tds() {
    let Some(root) = std::env::var_os("BINAM_DQ_FIXTURE_CERT_PATH") else {
        return;
    };
    let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    std::fs::write(root, cert.cert.pem()).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der());
    let config = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS12])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.cert.der().clone()], key.into())
        .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    println!();
    println!("ADDR={}", listener.local_addr().unwrap());
    io::stdout().flush().unwrap();
    listener.set_nonblocking(true).unwrap();
    let plan = std::env::var("BINAM_DQ_FIXTURE_PLAN").unwrap_or_default();
    serve(&listener, Arc::clone(&config), &plan);
    if plan == "fold-text" {
        serve(&listener, config, &plan);
    }
}

fn serve(listener: &TcpListener, config: Arc<rustls::ServerConfig>, plan: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => panic!("no fixture connection: {e}"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    receive(&mut socket, PRELOGIN).unwrap();
    send(&mut socket, REPLY, &[1, 0, 6, 0, 1, 0xff, 1]).unwrap();
    let mut tls = rustls::ServerConnection::new(config).unwrap();
    let mut handshake = Handshake {
        socket: &mut socket,
        remaining: 0,
    };
    while tls.is_handshaking() {
        tls.complete_io(&mut handshake).unwrap();
    }
    let mut stream = rustls::StreamOwned::new(tls, socket);
    receive(&mut stream, LOGIN).unwrap();
    let mut ack = vec![0xad, 10, 0, 1, 0x74, 0, 0, 4, 0, 0, 0, 0, 0];
    ack.extend([0xfd; 1]);
    ack.extend([0; 12]);
    send(&mut stream, REPLY, &ack).unwrap();
    let rpc = receive(&mut stream, RPC).unwrap();
    assert_eq!(&rpc[22..28], &[255, 255, 10, 0, 0, 0]);
    let mut bytes = &rpc[28..];
    let statement = text(&mut bytes);
    let declarations = if bytes.is_empty() {
        String::new()
    } else {
        text(&mut bytes)
    };
    println!("SQL={statement}");
    println!("PARAMS={declarations}");
    println!("VALUES={bytes:?}");
    io::stdout().flush().unwrap();
    match plan {
        "limit" => send(&mut stream, REPLY, &result(1, 1_000_001)).unwrap(),
        "single" => send(&mut stream, REPLY, &result(1, 1)).unwrap(),
        "visual" | "semijoin" => {
            send(&mut stream, REPLY, &fold_result(&statement, false, false)).unwrap()
        }
        "fold" | "fold-text" | "fold-text-l2" => {
            send(&mut stream, REPLY, &fold_result(&statement, plan != "fold", true)).unwrap()
        }
        "stall" => {
            let mut byte = [0; 1];
            match stream.read(&mut byte) {
                Ok(0) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::ConnectionAborted
                    ) => {}
                other => panic!("expected the canceled socket to close: {other:?}"),
            }
        }
        _ => send(&mut stream, REPLY, &result(2, 1)).unwrap(),
    }
}
