//! Fixed-destination HTTP POST for trusted host features. M cannot call this API.

use super::*;

const MAX_STREAM: usize = 4 << 20;

/// Cancelling this handle interrupts the established connection, including an idle TLS read.
#[derive(Default, Clone)]
pub struct OutboundCancel(Arc<AtomicBool>);

impl OutboundCancel {
    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.0)
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// The host has explicitly configured this destination. Loopback uses the same port
/// restrictions as M. Remote connections require the network switch and public IPs.
/// No redirects, proxy, compression or response-body logging.
pub fn fixed_json_post<T>(
    policy: &NetworkPolicy,
    destination: &str,
    key: Option<&[u8]>,
    body: &[u8],
    timeout: Duration,
    cancel: &OutboundCancel,
    consume: impl FnOnce(u16, &mut dyn Read) -> T,
) -> R<T> {
    let url = parse_url(destination)?;
    let local = loopback_name(&url);
    let mut configured = NetworkPolicy::default();
    if !local {
        if !policy.allow || super::network_forced_off() {
            return Err(blocked("Network access is disabled."));
        }
        configured.approve_origin(&url.origin().ascii_serialization())?;
    }
    if key.is_some_and(|key| {
        key.is_empty() || key.len() > 2560 || !key.iter().all(u8::is_ascii_graphic)
    }) || body.len() > MAX_STREAM
    {
        return Err(fail("Invalid HTTP request."));
    }
    let deadline = Instant::now() + timeout.min(MAX_TIME);
    if cancel.cancelled() {
        return Err(fail("Network request cancelled."));
    }
    let addresses = authorized_target(&configured, &url, local, deadline, true)?;
    let config = (url.scheme() == "https")
        .then(|| tls_config(&configured))
        .transpose()?;
    let mut socket = connect(config.as_ref(), &url, &addresses, deadline, Some(cancel))?;
    let target = &url[url::Position::BeforePath..];
    let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
    write!(socket, "POST {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept-Encoding: identity\r\nAccept: text/event-stream, application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", body.len()).map_err(io_error)?;
    if let Some(key) = key {
        socket
            .write_all(b"Authorization: Bearer ")
            .map_err(io_error)?;
        socket.write_all(key).map_err(io_error)?;
        socket.write_all(b"\r\n").map_err(io_error)?;
    }
    socket.write_all(b"\r\n").map_err(io_error)?;
    socket.write_all(body).map_err(io_error)?;
    socket.flush().map_err(io_error)?;
    let mut socket = BufReader::new(socket);
    let (status, headers) = read_head(&mut socket)?;
    if !(200..=299).contains(&status) {
        return Ok(consume(status, &mut io::empty()));
    }
    if header(&headers, "content-encoding")?.is_some_and(|v| !v.eq_ignore_ascii_case("identity")) {
        return Err(fail("Compressed HTTP responses are unsupported."));
    }
    let length = header(&headers, "content-length")?
        .map(str::parse::<usize>)
        .transpose()
        .map_err(|_| fail("Invalid HTTP content length."))?;
    let transfer = header(&headers, "transfer-encoding")?;
    if transfer.is_some_and(|v| !v.eq_ignore_ascii_case("chunked") || length.is_some())
        || length.is_some_and(|n| n > MAX_STREAM)
    {
        return Err(fail("Unsupported HTTP response framing or size."));
    }
    let mut body = StreamBody {
        socket,
        chunked: transfer.is_some(),
        left: length,
        remaining: MAX_STREAM,
        framing: MAX_HEAD,
        needs_chunk_end: false,
        done: false,
    };
    Ok(consume(status, &mut body))
}

struct StreamBody {
    socket: BufReader<Box<dyn HttpStream>>,
    chunked: bool,
    left: Option<usize>,
    remaining: usize,
    framing: usize,
    needs_chunk_end: bool,
    done: bool,
}

impl Read for StreamBody {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid HTTP response framing or size",
            )
        };
        if self.done || out.is_empty() {
            return Ok(0);
        }
        if self.chunked && self.left.unwrap_or(0) == 0 {
            if self.needs_chunk_end {
                let mut end = [0; 2];
                self.socket.read_exact(&mut end)?;
                if end != *b"\r\n" {
                    return Err(invalid());
                }
            }
            let mut size = Vec::new();
            self.framing -=
                line(&mut self.socket, self.framing, &mut size).map_err(|_| invalid())?;
            let size = std::str::from_utf8(&size[..size.len() - 2]).map_err(|_| invalid())?;
            let size = size.split(';').next().unwrap_or_default();
            if size.is_empty() || !size.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(invalid());
            }
            let size = usize::from_str_radix(size, 16).map_err(|_| invalid())?;
            if size > self.remaining {
                return Err(invalid());
            }
            if size == 0 {
                self.done = true;
                return Ok(0);
            }
            self.left = Some(size);
            self.needs_chunk_end = true;
        }
        let limit = out.len().min(self.left.unwrap_or(usize::MAX));
        // Read one byte beyond the budget for close-delimited responses to detect overflow.
        let read = self
            .socket
            .read(&mut out[..limit.min(self.remaining + 1)])?;
        if read > self.remaining || (read == 0 && self.left.is_some_and(|n| n > 0)) {
            return Err(invalid());
        }
        self.remaining -= read;
        if let Some(left) = &mut self.left {
            *left -= read;
        }
        Ok(read)
    }
}
