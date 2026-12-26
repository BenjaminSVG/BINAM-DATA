use super::{failure, sspi, SqlCredentials};
use crate::net_policy::SqlNetwork;
use crate::value::{MError, Table, R};
use std::io::{self, Read, Write};
use std::time::Duration;
use zeroize::Zeroizing;

mod results;
mod rpc;

// Consumed by lib_sql::dq once it integrates.
#[allow(unused_imports)]
pub use rpc::SqlParam;

const PACKET: usize = 4096;
const PRELOGIN: u8 = 0x12;
const REPLY: u8 = 0x04;
const LOGIN: u8 = 0x10;
const SSPI: u8 = 0x11;
const BATCH: u8 = 0x01;
#[allow(dead_code)]
const RPC: u8 = 0x03;
const MAX_RESPONSE: usize = 256 * 1024 * 1024;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn packet_header(io: &mut impl Read, kind: u8) -> io::Result<(usize, bool)> {
    let mut header = [0; 8];
    io.read_exact(&mut header)?;
    let size = u16::from_be_bytes([header[2], header[3]]) as usize;
    if header[0] != kind || header[1] & !1 != 0 || size <= 8 {
        return Err(invalid());
    }
    Ok((size - 8, header[1] == 1))
}

fn send(io: &mut impl Write, kind: u8, bytes: &[u8]) -> io::Result<()> {
    let chunks = bytes.chunks(PACKET - 8);
    let count = chunks.len();
    for (index, chunk) in chunks.enumerate() {
        let length = ((chunk.len() + 8) as u16).to_be_bytes();
        // One write per packet: a named pipe delivers each write as a message.
        let mut packet = Zeroizing::new(Vec::with_capacity(chunk.len() + 8));
        packet.extend([kind, u8::from(index + 1 == count), length[0], length[1]]);
        packet.extend([0, 0, (index + 1) as u8, 0]);
        packet.extend_from_slice(chunk);
        io.write_all(&packet)?;
    }
    io.flush()
}

fn receive(io: &mut impl Read, kind: u8, limit: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    loop {
        let (size, end) = packet_header(io, kind)?;
        let start = data.len();
        if size > limit - start {
            return Err(invalid());
        }
        data.resize(start + size, 0);
        io.read_exact(&mut data[start..])?;
        if end {
            return Ok(data);
        }
    }
}

/// During the TLS handshake only, TLS records travel in PRELOGIN packets.
struct Handshake<'a, S> {
    socket: &'a mut S,
    remaining: usize,
}

impl<S: Read> Read for Handshake<'_, S> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            self.remaining = packet_header(self.socket, PRELOGIN)?.0;
        }
        let len = out.len().min(self.remaining);
        // Read up to this packet boundary without losing partial reads.
        let count = self.socket.read(&mut out[..len])?;
        self.remaining -= count;
        Ok(count)
    }
}

impl<S: Write> Write for Handshake<'_, S> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        send(self.socket, PRELOGIN, data)?;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

/// The server's ENCRYPTION answer: `true` when the session goes through TLS,
/// `false` when the server cannot encrypt (LocalDB).
fn encryption(reply: &[u8]) -> io::Result<bool> {
    let mut pos = 0;
    let mut value = None;
    while let Some(&token) = reply.get(pos) {
        if token == 0xff {
            return match value {
                Some((offset, 1)) if offset > pos => match reply.get(offset) {
                    Some(1 | 3) => Ok(true),
                    Some(2) => Ok(false),
                    _ => Err(invalid()),
                },
                _ => Err(invalid()),
            };
        }
        let entry = reply.get(pos + 1..pos + 5).ok_or_else(invalid)?;
        let offset = u16::from_be_bytes([entry[0], entry[1]]) as usize;
        let len = u16::from_be_bytes([entry[2], entry[3]]) as usize;
        if offset + len > reply.len() || token == 1 && value.replace((offset, len)).is_some() {
            return Err(invalid());
        }
        pos += 5;
    }
    Err(invalid())
}

fn login(database: &str, creds: Option<&SqlCredentials>, token: &[u8]) -> Zeroizing<Vec<u8>> {
    let mut data = Zeroizing::new(vec![0; 94]);
    data[4..8].copy_from_slice(&0x7400_0004u32.to_le_bytes());
    data[8..12].copy_from_slice(&(PACKET as u32).to_le_bytes());
    data[24] = 0xf0; // no dump/load, database notification and required database
    data[25] = 0x03; // ANSI defaults and initial language notification
    data[26] = 0x20; // read-only application intent (routing is never followed)
    data[28..32].copy_from_slice(&0x409u32.to_le_bytes());
    // Offset/length pairs are indexed into LOGIN7's fixed header, not into SQL.
    for (field, value) in [
        (36, "Binam Data"),
        (40, creds.map_or("", |creds| creds.user.as_str())),
        (44, creds.map_or("", |creds| creds.password.as_str())),
        (48, "Binam Data"),
        (60, "Binam Data"),
        (68, database),
    ] {
        if creds.is_none() && matches!(field, 40 | 44) {
            continue;
        }
        let offset = data.len() as u16;
        let mut chars = 0u16;
        for unit in value.encode_utf16() {
            for byte in unit.to_le_bytes() {
                data.push(if field == 44 {
                    byte.rotate_left(4) ^ 0xa5
                } else {
                    byte
                });
            }
            chars += 1;
        }
        data[field..field + 2].copy_from_slice(&offset.to_le_bytes());
        data[field + 2..field + 4].copy_from_slice(&chars.to_le_bytes());
    }
    if creds.is_none() {
        data[25] |= 0x80; // fIntSecurity
        let offset = data.len() as u16;
        data[78..80].copy_from_slice(&offset.to_le_bytes());
        data[80..82].copy_from_slice(&(token.len() as u16).to_le_bytes());
        data.extend_from_slice(token);
    }
    let length = data.len() as u32;
    data[..4].copy_from_slice(&length.to_le_bytes());
    data
}

pub(super) enum Authentication<'a> {
    Sql(&'a SqlCredentials),
    Integrated(&'a mut dyn sspi::Context),
}

fn integrated_login(
    stream: &mut (impl Read + Write),
    database: &str,
    context: &mut dyn sspi::Context,
) -> R<()> {
    let mut complete = {
        let step = context.step(None)?;
        if step.token.is_empty() || step.token.len() > sspi::MAX_TOKEN {
            return Err(sspi::failed());
        }
        send(stream, LOGIN, &login(database, None, &step.token)).map_err(|_| sspi::failed())?;
        step.complete
    };
    for _ in 0..16 {
        let reply = Zeroizing::new(receive(stream, REPLY, 128 * 1024).map_err(|_| sspi::failed())?);
        let (ack, token) = results::login_reply(&reply).map_err(|_| sspi::failed())?;
        if let Some(token) = token {
            if complete || token.is_empty() || token.len() > sspi::MAX_TOKEN {
                return Err(sspi::failed());
            }
            let mut challenge = Zeroizing::new(token.to_vec());
            let step = context.step(Some(&mut challenge))?;
            complete = step.complete;
            if ack {
                if !step.token.is_empty() {
                    return Err(sspi::failed());
                }
            } else if step.token.len() > sspi::MAX_TOKEN || step.token.is_empty() && !complete {
                return Err(sspi::failed());
            } else if !step.token.is_empty() {
                // An empty token closes the context; LOGINACK comes on its own.
                send(stream, SSPI, &step.token).map_err(|_| sspi::failed())?;
            }
        }
        if ack {
            return if complete {
                Ok(())
            } else {
                Err(sspi::failed())
            };
        }
    }
    Err(sspi::failed())
}

pub(super) fn query(
    network: SqlNetwork,
    database: &str,
    authentication: Authentication<'_>,
    sql: &str,
    command_timeout: Duration,
) -> R<Table> {
    session(network, database, authentication, command_timeout, |stream| {
        // TDS 7.2+ SQL batch all-headers with an empty transaction descriptor.
        let mut batch = rpc::ALL_HEADERS.to_vec();
        batch.extend(sql.encode_utf16().flat_map(u16::to_le_bytes));
        send(stream, BATCH, &batch)
            .and_then(|()| receive(stream, REPLY, MAX_RESPONSE))
            .and_then(|reply| results::table(&reply))
            .map_err(|_| {
                failure("SQL Server query failed or exceeded protocol, time, or result limits.")
            })
    })
}

/// Size limits for one parameterized query; `query` keeps its own fixed ones.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Limits {
    pub rows: usize,
    pub cells: usize,
    pub bytes: usize,
    /// Checked between response packets; closes the socket when set.
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

#[allow(dead_code)]
impl Limits {
    /// DirectQuery defaults: 1 000 000 rows, 20 million cells, 256 MiB.
    pub fn directquery() -> Self {
        Self {
            rows: 1_000_000,
            cells: 20_000_000,
            bytes: 256 * 1024 * 1024,
            cancel: None,
        }
    }
}

/// Run `stmt` through `sp_executesql` with `params` bound as `@p1...`; values
/// never enter the statement text. Failures carry a stable `reason`:
/// `DQ020` (row, cell or byte limit), `DQ060` (time limit), `DQ.Cancelled`.
#[allow(dead_code)]
pub(super) fn query_params(
    network: SqlNetwork,
    database: &str,
    authentication: Authentication<'_>,
    stmt: &str,
    params: &[rpc::SqlParam],
    limits: Limits,
    command_timeout: Duration,
) -> R<Table> {
    let request = rpc::request(stmt, params)
        .map_err(|_| MError::new("Expression.Error", "Invalid SQL Server query parameters."))?;
    if limits.cancel.as_deref().is_some_and(is_set) {
        return Err(cancelled()); // no socket is opened
    }
    session(network, database, authentication, command_timeout, |stream| {
        let cancel = limits.cancel.as_deref();
        if cancel.is_some_and(is_set) {
            return Err(cancelled());
        }
        send(stream, RPC, &request)
            .and_then(|()| receive_limited(stream, REPLY, limits.bytes, cancel))
            .and_then(|reply| results::table_limited(&reply, limits.rows, limits.cells))
            .map_err(|error| {
                if let Some(what) = results::exceeded_limit(&error) {
                    return MError::new("DQ020", format!("SQL Server result exceeded the {what} limit."));
                }
                match error.kind() {
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => MError::new(
                        "DQ060",
                        "SQL Server query exceeded the maximum time and was cancelled.",
                    ),
                    io::ErrorKind::ConnectionAborted => cancelled(),
                    _ => failure(
                        "SQL Server query failed or exceeded protocol, time, or result limits.",
                    ),
                }
            })
    })
}

fn is_set(flag: &std::sync::atomic::AtomicBool) -> bool {
    flag.load(std::sync::atomic::Ordering::Acquire)
}

fn cancelled() -> MError {
    MError::new("DQ.Cancelled", "SQL Server query was cancelled.")
}

/// Like `receive`, but a limit overrun is reported as `results::Exceeded` and
/// `cancel` is polled between packets.
fn receive_limited(
    io: &mut impl Read,
    kind: u8,
    limit: usize,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    loop {
        if cancel.is_some_and(is_set) {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        let (size, end) = packet_header(io, kind)?;
        let start = data.len();
        if size > limit.saturating_sub(start) {
            return Err(results::exceeded("byte"));
        }
        data.resize(start + size, 0);
        io.read_exact(&mut data[start..])?;
        if end {
            return Ok(data);
        }
    }
}

trait Duplex: Read + Write {}
impl<T: Read + Write> Duplex for T {}

/// The logged-in connection, with its concrete socket type erased.
struct Conn<'a>(&'a mut dyn Duplex);

impl Read for Conn<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.0.read(out)
    }
}

impl Write for Conn<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Connect, negotiate TLS, log in, start the command timer and run `run`.
/// Dropping the stream afterwards closes the socket.
fn session(
    network: SqlNetwork,
    database: &str,
    authentication: Authentication<'_>,
    command_timeout: Duration,
    run: impl FnOnce(&mut Conn<'_>) -> R<Table>,
) -> R<Table> {
    let (mut socket, mut tls) = network.socket(command_timeout)?;
    let no_encryption = || failure("SQL Server did not negotiate required encryption.");
    // LocalDB cannot encrypt and drops a client that asks for it.
    let plain = socket.is_localdb() && matches!(authentication, Authentication::Integrated(_));
    let offer = if plain { 2 } else { 1 };
    let encrypted = send(
        &mut socket,
        PRELOGIN,
        &[0, 0, 11, 0, 6, 1, 0, 17, 0, 1, 0xff, 0, 1, 0, 0, 0, 0, offer],
    )
    .and_then(|()| receive(&mut socket, REPLY, PACKET))
    .and_then(|reply| encryption(&reply))
    .map_err(|_| no_encryption())?;
    if !encrypted {
        // Only the LocalDB pipe may skip TLS, and never with a password.
        if !plain {
            return Err(no_encryption());
        }
        return logged_in(socket, database, authentication, run, |socket| socket.begin_query());
    }
    {
        let mut handshake = Handshake {
            socket: &mut socket,
            remaining: 0,
        };
        while tls.is_handshaking() {
            tls.complete_io(&mut handshake)
                .map_err(|_| failure("SQL Server TLS negotiation failed."))?;
        }
        if handshake.remaining != 0 {
            return Err(failure("SQL Server TLS negotiation failed."));
        }
    }
    let stream = rustls::StreamOwned::new(tls, socket);
    logged_in(stream, database, authentication, run, |stream| {
        stream.sock.begin_query()
    })
}

fn logged_in<S: Read + Write>(
    mut stream: S,
    database: &str,
    authentication: Authentication<'_>,
    run: impl FnOnce(&mut Conn<'_>) -> R<Table>,
    begin_query: impl FnOnce(&mut S),
) -> R<Table> {
    match authentication {
        Authentication::Sql(creds) => {
            send(&mut stream, LOGIN, &login(database, Some(creds), &[]))
                .and_then(|()| receive(&mut stream, REPLY, 64 * 1024))
                .and_then(|reply| results::login(&reply))
                .map_err(|_| failure("SQL Server login failed."))?;
        }
        Authentication::Integrated(context) => {
            integrated_login(&mut stream, database, context)?;
        }
    }
    begin_query(&mut stream);
    run(&mut Conn(&mut stream))
}

#[cfg(test)]
mod dq_tests;
#[cfg(test)]
mod tests;
