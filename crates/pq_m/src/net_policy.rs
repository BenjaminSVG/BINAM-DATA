use crate::lib_conn::field;
use crate::value::{MError, Value, R};
use rustls::pki_types::ServerName;
use std::cell::RefCell;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use url::{Host, Origin, Url};

mod sql;
pub(crate) mod odbc;
pub use odbc::origins as odbc_origins;
pub use sql::{sql_origin, with_cancel};
pub(crate) use sql::{cancelled, current_cancel, SqlNetwork};

mod stream;
pub use stream::{fixed_json_post, github_request, Auth, OutboundCancel};
mod tiles;
pub use tiles::{TileBatch, TileReply, AZURE_MAPS_ORIGIN};

pub(crate) const MAX_BODY: usize = 256 * 1024 * 1024;
const MAX_HEAD: usize = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_TIME: Duration = Duration::from_secs(600);
const REDIRECTS: usize = 5;

#[derive(Clone, Default)]
pub struct NetworkPolicy {
    pub allow: bool,
    approved: Vec<Origin>,
    /// HTTPS origins the user allowed to resolve to private (LAN) addresses.
    approved_local: Vec<Origin>,
    sql_approved: BTreeSet<String>,
    sql_local: BTreeSet<String>,
    odbc_approved: BTreeSet<String>,
    odbc_local: BTreeSet<String>,
    pending: Arc<Mutex<Vec<String>>>,
    /// Permission to use the stored identity, apart from the network permission: (origin, path prefix).
    web_grants: Vec<(String, String)>,
    /// Real Basic challenges (HTTP 401) seen by the transport, waiting for the user.
    challenges: Arc<Mutex<Vec<WebChallenge>>>,
    #[cfg(test)]
    test_root: Option<rustls::pki_types::CertificateDer<'static>>,
}

impl NetworkPolicy {
    /// Approve an HTTPS or ODBC origin following an explicit user decision in the host application.
    pub fn approve_origin(&mut self, origin: &str) -> R<()> {
        if origin.starts_with("odbc:") {
            return self.approve_odbc_origin(origin, false);
        }
        let url = parse_url(origin)?;
        if url.scheme() != "https" || url.path() != "/" || url.query().is_some() {
            return Err(fail("Expected an HTTPS origin."));
        }
        let origin = url.origin();
        if !self.approved.contains(&origin) {
            self.approved.push(origin.clone());
        }
        let key = origin.ascii_serialization();
        self.pending.lock().unwrap().retain(|p| *p != key);
        Ok(())
    }

    /// Approve an HTTPS origin that lives in the internal network (private addresses only; never loopback or link-local).
    pub fn approve_internal_origin(&mut self, origin: &str) -> R<()> {
        self.approve_origin(origin)?;
        let origin = parse_url(origin)?.origin();
        let key = format!("interna:{}", origin.ascii_serialization());
        self.approved_local.push(origin);
        self.pending.lock().unwrap().retain(|p| *p != key);
        Ok(())
    }

    /// Whether an HTTPS origin URL was approved by the user.
    pub fn origin_approved(&self, url: &str) -> bool {
        parse_url(url).is_ok_and(|u| self.approved.contains(&u.origin()))
    }

    /// Let requests (GET/HEAD) to `origin` under `prefix` carry the stored Basic credential.
    pub fn grant_web_credential(&mut self, origin: &str, prefix: &str) {
        let grant = (origin.to_string(), prefix.to_string());
        if !self.web_grants.contains(&grant) {
            self.web_grants.push(grant);
        }
    }

    pub fn clear_web_grants(&mut self) {
        self.web_grants.clear();
        self.challenges.lock().unwrap().clear();
    }

    pub fn web_challenges(&self) -> Vec<WebChallenge> {
        self.challenges.lock().unwrap().clone()
    }

    fn may_authenticate(&self, url: &Url) -> bool {
        let origin = url.origin().ascii_serialization();
        url.scheme() == "https" && self.web_grants.iter().any(|(o, p)| *o == origin && url.path().starts_with(p.as_str()))
    }

    fn note_challenge(&self, url: &Url, api_key: bool) {
        if url.scheme() != "https" {
            return;
        }
        let path = url.path();
        let prefix = path[..path.rfind('/').map_or(0, |i| i + 1)].to_string();
        let origin = url.origin().ascii_serialization();
        let mut list = self.challenges.lock().unwrap();
        // un reto repetido pasa al final: el cuadro de credenciales muestra el último
        list.retain(|c| !(c.origin == origin && c.prefix == prefix && c.api_key == api_key));
        if list.len() >= 16 {
            list.remove(0);
        }
        let id = NEXT_CHALLENGE.fetch_add(1, Ordering::Relaxed);
        list.push(WebChallenge { id, origin, prefix, api_key });
    }

    /// Record an origin as awaiting approval (oldest entries rotate out).
    pub fn note_pending(&self, url: &str) {
        if let Ok(u) = parse_url(url) {
            if u.scheme() == "https" {
                self.push_pending(u.origin().ascii_serialization());
            }
        }
    }

    fn push_pending(&self, origin: String) {
        let mut pending = self.pending.lock().unwrap();
        if !pending.contains(&origin) {
            if pending.len() >= 64 {
                pending.remove(0);
            }
            pending.push(origin);
        }
    }

    /// Origins blocked before DNS, stripped of paths and other request data.
    pub fn pending_origins(&self) -> Vec<String> {
        self.pending.lock().unwrap().iter().cloned().collect()
    }
}

#[derive(Clone, Debug)]
pub struct WebChallenge {
    pub id: u64,
    pub origin: String,
    pub prefix: String,
    /// The query asked for an API key (`ApiKeyName`), not for user and password.
    pub api_key: bool,
}
static NEXT_CHALLENGE: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static POLICY: RefCell<Option<NetworkPolicy>> = const { RefCell::new(None) };
    static POLICY_DEADLINE: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}
static BLOCKED: AtomicU64 = AtomicU64::new(0);

/// Apply a host-supplied policy to synchronous evaluations on this thread.
pub fn with_network_policy<T>(policy: &NetworkPolicy, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<NetworkPolicy>, Option<Instant>);
    impl Drop for Restore {
        fn drop(&mut self) {
            POLICY.with(|slot| slot.replace(self.0.take()));
            POLICY_DEADLINE.with(|slot| slot.set(self.1));
        }
    }
    let previous_deadline = POLICY_DEADLINE.with(|slot| {
        let deadline = Instant::now() + MAX_TIME;
        slot.replace(Some(
            slot.get()
                .map_or(deadline, |previous| deadline.min(previous)),
        ))
    });
    let _restore = Restore(
        POLICY.with(|slot| slot.replace(Some(policy.clone()))),
        previous_deadline,
    );
    run()
}

/// Largest picture accepted from a report's external image.
const MAX_IMAGE: usize = 5 << 20;

/// Download an external report image under the host's policy (network switch and approved origin apply).
/// Returns the MIME type found in the bytes themselves; the server's header is not trusted.
pub fn fetch_image(policy: &NetworkPolicy, url: &str) -> R<(&'static str, Vec<u8>)> {
    with_network_policy(policy, || {
        let request = Request {
            relative_path: None,
            query: Vec::new(),
            headers: vec![("Accept", "image/*")],
            body: None,
            head: false,
            timeout: Some(5.0),
            api_key: None,
        };
        let response = Fetch::new(url, &request)?.first(&request, MAX_IMAGE)?;
        if response.status != 200 {
            return Err(fail("The image server did not return the picture."));
        }
        let mime = image_type(&response.body).ok_or_else(|| fail("The response is not a supported image."))?;
        Ok((mime, response.body))
    })
}

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    let is = |magic: &[u8]| bytes.starts_with(magic);
    if is(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if is(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if is(b"GIF87a") || is(b"GIF89a") {
        Some("image/gif")
    } else if is(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if is(b"BM") {
        Some("image/bmp")
    } else {
        let text = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}').trim_start();
        (text.starts_with("<svg") || (text.starts_with("<?xml") && text.contains("<svg"))).then_some("image/svg+xml")
    }
}

pub fn blocked_network_attempts() -> u64 {
    BLOCKED.load(Ordering::Relaxed)
}

pub(crate) fn note_blocked() {
    BLOCKED.fetch_add(1, Ordering::Relaxed);
}

/// Corte de red por variable de entorno. Se acepta tambien el nombre anterior: perderlo abriria la red sin aviso.
pub fn network_forced_off() -> bool {
    ["BINAM_NO_NETWORK", "OPENBI_NO_NETWORK"].iter().any(|k| std::env::var_os(k).as_deref() == Some("1".as_ref()))
}

pub(crate) fn enabled() -> bool {
    crate::lib_data::files_allowed()
        && !network_forced_off()
        && POLICY.with(|slot| slot.borrow().as_ref().is_some_and(|p| p.allow))
}

fn fail(message: impl Into<String>) -> MError {
    MError::new("DataSource.Error", message)
}

fn blocked(message: &'static str) -> MError {
    note_blocked();
    fail(message)
}

fn safe_reference(value: &str) -> R<()> {
    if value.starts_with("//")
        || value.contains('\\')
        || value.chars().any(|c| c.is_control() || c == ' ')
    {
        return Err(blocked("Invalid network URL."));
    }
    Ok(())
}

fn parse_url(value: &str) -> R<Url> {
    safe_reference(value)?;
    let (_, rest) = value
        .split_once("://")
        .ok_or_else(|| blocked("Invalid network URL."))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(blocked(
            "Network URLs require a host and cannot contain credentials.",
        ));
    }
    let url = Url::parse(value).map_err(|_| blocked("Invalid network URL."))?;
    validate_url(&url)?;
    Ok(url)
}

fn validate_url(url: &Url) -> R<()> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host().is_none()
        || url.fragment().is_some()
    {
        return Err(blocked("Unsupported network URL."));
    }
    Ok(())
}

fn redirect(url: &Url, location: &str) -> R<Url> {
    safe_reference(location)?;
    let next = if location.contains("://") {
        parse_url(location)?
    } else {
        let next = url
            .join(location)
            .map_err(|_| blocked("Invalid redirect URL."))?;
        validate_url(&next)?;
        next
    };
    if url.scheme() == "https" && next.scheme() != "https" {
        return Err(blocked("HTTPS redirects require HTTPS."));
    }
    Ok(next)
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !matches!(a, 0 | 10 | 127 | 224..=255)
                && !matches!(
                    (a, b),
                    (100, 64..=127) | (169, 254) | (172, 16..=31) | (192, 168) | (198, 18..=19)
                )
                && !matches!(
                    (a, b, c),
                    (192, 0, 0 | 2) | (192, 88, 99) | (198, 51, 100) | (203, 0, 113)
                )
                && ip.octets() != [168, 63, 129, 16] // Azure platform endpoint
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            // Current global unicast space, excluding special-use ranges including transition mechanisms.
            (0x2000..=0x3fff).contains(&a)
                && !(a == 0x2001 && (b <= 0x01ff || b == 0x0db8))
                && !matches!(a, 0x2002 | 0x3fff)
        }
    }
}

/// LAN ranges a user may allow: RFC 1918 and IPv6 unique local. Nothing else that is not public.
fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private(),
        IpAddr::V6(ip) => ip.segments()[0] & 0xfe00 == 0xfc00,
    }
}

fn loopback_name(url: &Url) -> bool {
    matches!(url.host(), Some(Host::Domain("localhost")))
        || matches!(url.host(), Some(Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(url.host(), Some(Host::Ipv6(ip)) if ip.is_loopback())
}

/// Canonical origin that may hold a Basic credential: HTTPS only (a local port does not prove who is listening).
pub fn web_origin(value: &str) -> R<String> {
    let url = parse_url(value)?;
    if url.path() != "/" || url.query().is_some() || url.scheme() != "https" {
        return Err(fail("Expected an HTTPS origin."));
    }
    Ok(url.origin().ascii_serialization())
}

fn authorized_target(
    policy: &NetworkPolicy,
    url: &Url,
    local_chain: bool,
    deadline: Instant,
    configured_tls_loopback: bool,
) -> R<Vec<SocketAddr>> {
    if Instant::now() >= deadline {
        return Err(fail("Network request timed out."));
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| fail("Missing network port."))?;
    let loopback = loopback_name(url);
    if loopback {
        #[cfg(test)]
        let test_tls = policy.test_root.is_some();
        #[cfg(not(test))]
        let test_tls = false;
        if !local_chain
            || !(url.scheme() == "http" || test_tls || configured_tls_loopback)
            || !crate::lib_conn::web_port_ok(port)
        {
            return Err(blocked("Loopback destination is blocked."));
        }
    } else {
        if url.scheme() != "https" {
            return Err(blocked("Remote network requests require HTTPS."));
        }
        let origin = url.origin();
        if !policy.approved.contains(&origin) {
            note_blocked();
            policy.push_pending(origin.ascii_serialization());
            return Err(MError::new(
                "Permission.Required",
                format!(
                    "Network permission is required for {}.",
                    origin.ascii_serialization()
                ),
            ));
        }
    }
    let addresses = match url.host().ok_or_else(|| fail("Missing network host."))? {
        Host::Ipv4(ip) => vec![SocketAddr::new(ip.into(), port)],
        Host::Ipv6(ip) => vec![SocketAddr::new(ip.into(), port)],
        Host::Domain("localhost") => vec![
            SocketAddr::from(([127, 0, 0, 1], port)),
            SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port)),
        ],
        Host::Domain(host) => resolve(host.to_owned(), port, deadline)?,
    };
    let internal = !loopback && policy.approved_local.contains(&url.origin());
    let allowed = |ip: IpAddr| {
        if loopback {
            ip.is_loopback()
        } else {
            public_ip(ip) || (internal && private_ip(ip))
        }
    };
    if addresses.is_empty() || addresses.iter().any(|addr| !allowed(addr.ip())) {
        if !loopback && !internal && addresses.iter().any(|addr| private_ip(addr.ip())) {
            let origin = url.origin().ascii_serialization();
            note_blocked();
            policy.push_pending(format!("interna:{origin}"));
            return Err(MError::new("Permission.Required", format!("Internal network permission is required for {origin}.")));
        }
        return Err(blocked("DNS resolution did not yield permitted addresses."));
    }
    Ok(addresses)
}

fn resolve(host: String, port: u16, deadline: Instant) -> R<Vec<SocketAddr>> {
    // The platform resolver cannot be cancelled. Bound the number of outstanding
    // resolver jobs even if a timed-out call is still waiting on the OS.
    static BUSY: AtomicBool = AtomicBool::new(false);
    acquire_dns_slot(&BUSY, deadline)?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    if std::thread::Builder::new()
        .spawn(move || {
            let result = (host.as_str(), port)
                .to_socket_addrs()
                .map(|ips| ips.collect());
            BUSY.store(false, Ordering::Release);
            let _ = tx.send(result);
        })
        .is_err()
    {
        BUSY.store(false, Ordering::Release);
        return Err(fail("Could not start DNS resolution."));
    }
    rx.recv_timeout(
        deadline
            .saturating_duration_since(Instant::now())
            .min(CONNECT_TIMEOUT),
    )
    .map_err(|_| fail("DNS resolution timed out."))?
    .map_err(|_| fail("DNS resolution failed."))
}

fn acquire_dns_slot(busy: &AtomicBool, deadline: Instant) -> R<()> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(fail("DNS resolution timed out."));
        }
        if busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(25)));
    }
}

struct TimedSocket {
    stream: TcpStream,
    deadline: Instant,
    cancel: Option<OutboundCancel>,
}

impl TimedSocket {
    fn remaining(&self) -> io::Result<Duration> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(left.min(IO_TIMEOUT))
    }

    fn io(
        &self,
        set_timeout: impl Fn(&TcpStream, Option<Duration>) -> io::Result<()>,
        mut operate: impl FnMut(&TcpStream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        let timeout = self.remaining()?;
        let Some(cancel) = &self.cancel else {
            set_timeout(&self.stream, Some(timeout))?;
            return operate(&self.stream);
        };
        // Poll on the original socket. Shutdown via a cloned Windows socket
        // does not reliably interrupt a synchronous read on the original.
        let until = Instant::now() + timeout;
        loop {
            if cancel.cancelled() {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match operate(&self.stream) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(left.min(Duration::from_millis(25)));
                }
                result => return result,
            }
        }
    }
}

impl Read for TimedSocket {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.io(TcpStream::set_read_timeout, |mut socket| socket.read(out))
    }
}

impl Write for TimedSocket {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.io(TcpStream::set_write_timeout, |mut socket| socket.write(data))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

trait HttpStream: Read + Write {}
impl<T: Read + Write> HttpStream for T {}

fn tls_config(policy: &NetworkPolicy) -> R<Arc<rustls::ClientConfig>> {
    let mut roots = rustls::RootCertStore::empty();
    #[cfg(test)]
    if let Some(root) = &policy.test_root {
        roots
            .add(root.clone())
            .map_err(|_| fail("Invalid test TLS root."))?;
    }
    let _ = policy;
    if roots.is_empty() {
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    }
    if roots.is_empty() {
        return Err(fail("No trusted TLS roots available."));
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| fail(format!("TLS configuration error: {e}")))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Arc::new(config))
}

fn connect(
    config: Option<&Arc<rustls::ClientConfig>>,
    url: &Url,
    addresses: &[SocketAddr],
    deadline: Instant,
    cancel: Option<&OutboundCancel>,
) -> R<Box<dyn HttpStream>> {
    let tls = if let Some(config) = config {
        let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
        let name =
            ServerName::try_from(host.to_owned()).map_err(|_| fail("Invalid TLS server name."))?;
        Some(
            rustls::ClientConnection::new(config.clone(), name)
                .map_err(|e| fail(format!("TLS configuration error: {e}")))?,
        )
    } else {
        None
    };
    let connect_by = deadline.min(Instant::now() + CONNECT_TIMEOUT);
    for addr in addresses {
        if cancel.is_some_and(OutboundCancel::cancelled) {
            return Err(fail("Network request cancelled."));
        }
        let left = connect_by.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        if let Ok(stream) = TcpStream::connect_timeout(addr, left) {
            if cancel.is_some() {
                stream.set_nonblocking(true).map_err(io_error)?;
            }
            let socket = TimedSocket {
                stream,
                deadline,
                cancel: cancel.cloned(),
            };
            return Ok(match tls {
                Some(conn) => Box::new(rustls::StreamOwned::new(conn, socket)),
                None => Box::new(socket),
            });
        }
    }
    Err(fail("Could not connect to the permitted network address."))
}

pub(crate) struct Request<'a> {
    pub relative_path: Option<&'a str>,
    pub query: Vec<(&'a str, &'a str)>,
    pub headers: Vec<(&'a str, &'a str)>,
    pub body: Option<&'a [u8]>,
    pub head: bool,
    pub timeout: Option<f64>,
    /// Name of the query parameter that carries the stored API key.
    pub api_key: Option<&'a str>,
}

impl<'a> Request<'a> {
    pub(crate) fn from_options(options: Option<&'a Value>, head: bool) -> R<Self> {
        let api_key = match field(options, "ApiKeyName") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_text().ok().filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))).ok_or_else(|| blocked("Invalid ApiKeyName."))?),
        };
        let record = |name| match field(options, name) {
            Some(Value::Record(pairs)) => pairs
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_text().unwrap_or("")))
                .collect(),
            _ => Vec::new(),
        };
        Ok(Self {
            query: record("Query"),
            headers: record("Headers"),
            relative_path: field(options, "RelativePath").and_then(|v| v.as_text().ok()),
            body: match field(options, "Content") {
                Some(Value::Binary(data)) => Some(data.as_slice()),
                _ => None,
            },
            timeout: match field(options, "Timeout") {
                Some(Value::Duration(value)) => Some(*value),
                _ => None,
            },
            head,
            api_key,
        })
    }
}

pub(crate) struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub url: Url,
}

pub fn fetch_release(version: Option<[u32; 3]>, budget: usize, progress: impl Fn(usize)) -> R<Vec<u8>> {
    #[cfg(not(feature = "prueba-actualizador"))]
    const ORIGINS: [&str; 2] = ["https://github.com", "https://release-assets.githubusercontent.com"];
    let path = match version {
        Some([x, y, z]) => format!("download/v{x}.{y}.{z}/BinamData-Setup.exe"),
        None => "latest/download/actualizacion.json".into(),
    };
    #[cfg(not(feature = "prueba-actualizador"))]
    let url = format!("{}/BenjaminSVG/BINAM-DATA/releases/{path}", ORIGINS[0]);
    #[cfg(feature = "prueba-actualizador")]
    let url = format!("http://127.0.0.1:48765/{path}");
    let mut policy = NetworkPolicy { allow: true, ..Default::default() };
    #[cfg(not(feature = "prueba-actualizador"))]
    for origin in ORIGINS {
        policy.approve_origin(origin)?;
    }
    with_network_policy(&policy, || {
        let request = Request {
            relative_path: None,
            query: Vec::new(),
            headers: Vec::new(),
            body: None,
            head: false,
            timeout: Some(180.0),
            api_key: None,
        };
        let fetch = Fetch::new(&url, &request)?;
        let response = fetch.get(fetch.url.clone(), &request, budget, cfg!(feature = "prueba-actualizador"), &progress)?;
        if response.status != 200 {
            return Err(fail("No se pudo descargar la actualización."));
        }
        Ok(response.body)
    })
}

#[test]
fn una_descarga_interrumpida_devuelve_error() {
    let headers = vec![("content-length".into(), "100".into())];
    let mut body = std::io::Cursor::new(b"parcial");
    assert!(read_body(&mut body, &headers, 100, &|_| {}).is_err());
}

#[test]
fn el_avance_cuenta_solo_el_contenido_de_la_descarga() {
    let headers = vec![("transfer-encoding".into(), "chunked".into())];
    let mut body = std::io::Cursor::new(b"2\r\nab\r\n3\r\ncde\r\n0\r\n\r\n");
    let avance = std::cell::RefCell::new(Vec::new());
    let bytes = read_body(&mut body, &headers, 5, &|total| avance.borrow_mut().push(total)).unwrap();
    assert_eq!(bytes.as_slice(), b"abcde");
    assert_eq!(avance.into_inner(), vec![2, 5]);
}

#[test]
fn origen_ajeno_en_redireccion_de_release_se_rechaza_antes_de_dns() {
    let origen = Url::parse("https://github.com/BenjaminSVG/BINAM-DATA/releases/latest/download/actualizacion.json").unwrap();
    let otro = redirect(&origen, "https://www.example.invalid/manifiesto.json").unwrap();
    let mut policy = NetworkPolicy { allow: true, ..Default::default() };
    policy.approve_origin("https://github.com").unwrap();
    policy.approve_origin("https://release-assets.githubusercontent.com").unwrap();
    let error = authorized_target(&policy, &otro, false, Instant::now() + Duration::from_secs(1), false).unwrap_err();
    assert_eq!(error.reason, "Permission.Required");
}

pub(crate) struct Fetch {
    policy: NetworkPolicy,
    deadline: Instant,
    url: Url,
}

impl Fetch {
    pub(crate) fn new(url: &str, req: &Request<'_>) -> R<Self> {
        if !enabled() {
            return Err(blocked("Network access is disabled."));
        }
        let policy = POLICY
            .with(|slot| slot.borrow().clone())
            .unwrap_or_default();
        let timeout = match req.timeout {
            Some(seconds) if seconds.is_finite() && seconds > 0.0 => {
                Duration::from_secs_f64(seconds.min(MAX_TIME.as_secs_f64()))
            }
            Some(_) => return Err(fail("Invalid network timeout.")),
            None => MAX_TIME,
        };
        let mut deadline =
            Instant::now() + crate::eval::time_left().unwrap_or(MAX_TIME).min(timeout);
        if let Some(scope_deadline) = POLICY_DEADLINE.with(|slot| slot.get()) {
            deadline = deadline.min(scope_deadline);
        }
        let mut url = parse_url(url)?;
        if let Some(path) = req.relative_path {
            safe_reference(path)?;
            let combined = format!(
                "{}/{}",
                url.path().trim_end_matches('/'),
                path.trim_start_matches('/')
            );
            url.set_path(&combined);
        }
        if !req.query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(req.query.iter().copied());
        }
        Ok(Self {
            policy,
            deadline,
            url,
        })
    }

    pub(crate) fn first(&self, req: &Request<'_>, budget: usize) -> R<Response> {
        self.get(self.url.clone(), req, budget, false, &|_| {})
    }

    pub(crate) fn next(
        &self,
        previous: &Url,
        link: &str,
        req: &Request<'_>,
        budget: usize,
    ) -> R<Response> {
        let url = redirect(previous, link)?;
        if url.origin() != previous.origin() {
            return Err(blocked("OData pagination requires the same origin."));
        }
        self.get(url, req, budget, true, &|_| {})
    }

    fn get(
        &self,
        mut url: Url,
        req: &Request<'_>,
        budget: usize,
        same_origin_only: bool,
        progress: &dyn Fn(usize),
    ) -> R<Response> {
        let mut local_chain = loopback_name(&self.url) && loopback_name(&url);
        let mut body = req.body;
        let mut include_headers = true;
        let mut headers = String::new();
        for (name, value) in &req.headers {
            if ![
                "accept",
                "accept-language",
                "content-type",
                "odata-version",
                "odata-maxversion",
            ]
            .iter()
            .any(|allowed| name.eq_ignore_ascii_case(allowed))
                || value.chars().any(char::is_control)
            {
                return Err(blocked("Network request header is not allowed."));
            }
            if name
                .len()
                .saturating_add(value.len())
                .saturating_add(headers.len())
                > MAX_HEAD
            {
                return Err(fail("Network request headers are too large."));
            }
            headers.push_str(&format!("{name}: {value}\r\n"));
        }
        for hop in 0..=REDIRECTS {
            // the key is added to the request line only: it never enters `url`, errors or following hops
            let mut key = None;
            let mut target = url[url::Position::BeforePath..].to_string();
            if let Some(name) = req.api_key {
                if url.scheme() != "https" {
                    return Err(blocked("API keys are only sent over HTTPS."));
                }
                if !req.head && body.is_none() && self.policy.may_authenticate(&url) {
                    if let Some(value) = crate::lib_sql::web_api_key(&url.origin().ascii_serialization()) {
                        let encoded = zeroize::Zeroizing::new(url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>());
                        target.push(if url.query().is_some() { '&' } else { '?' });
                        target.push_str(&format!("{name}={}", *encoded));
                        key = Some((encoded, zeroize::Zeroizing::new(value.to_string())));
                    }
                }
            }
            let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
            let method = if req.head {
                "HEAD"
            } else if body.is_some() {
                "POST"
            } else {
                "GET"
            };
            let mut request = format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept-Encoding: identity\r\n");
            if include_headers {
                request.push_str(&headers);
            }
            // looked up per hop: a redirect to another origin never receives this origin's secret
            let (mut secret, mut raw_key) = (None, None);
            if let Some((encoded, raw)) = key {
                (secret, raw_key) = (Some(encoded), Some(raw));
            }
            if method != "POST" && req.api_key.is_none() && self.policy.may_authenticate(&url) {
                if let Some(auth) = crate::lib_sql::web_authorization(&url.origin().ascii_serialization()) {
                    request.push_str(&format!("Authorization: {}\r\n", *auth));
                    secret = Some(zeroize::Zeroizing::new(auth.trim_start_matches("Basic ").to_string()));
                }
            }
            if let Some(body) = body {
                request.push_str(&format!("Content-Length: {}\r\n", body.len()));
            }
            request.push_str("\r\n");
            if request.len() > MAX_HEAD || body.is_some_and(|data| data.len() > MAX_BODY) {
                return Err(fail("Network request exceeds size limits."));
            }
            let addresses = authorized_target(&self.policy, &url, local_chain, self.deadline, false)?;
            let config = (url.scheme() == "https")
                .then(|| tls_config(&self.policy))
                .transpose()?;
            let cancel = current_cancel();
            let mut stream = connect(config.as_ref(), &url, &addresses, self.deadline, cancel.as_ref())?;
            stream
                .write_all(request.as_bytes())
                .and_then(|_| body.map_or(Ok(()), |data| stream.write_all(data)))
                .and_then(|_| stream.flush())
                .map_err(io_error)?;
            let mut stream = BufReader::new(stream);
            let (status, headers) = read_head(&mut stream)?;
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if let Some(location) = header(&headers, "location")? {
                    if hop == REDIRECTS {
                        return Err(fail("Network redirect limit exceeded."));
                    }
                    let next = redirect(&url, location)?;
                    // una redirección que repite la clave la metería en `url` y quizá en otro origen
                    if [&secret, &raw_key].into_iter().flatten().any(|s| !s.is_empty() && (location.contains(s.as_str()) || next.as_str().contains(s.as_str()))) {
                        return Err(fail("The server echoed the credential back; the response was rejected."));
                    }
                    if status == 303 || matches!(status, 301 | 302) && body.is_some() {
                        body = None;
                    }
                    if next.origin() != url.origin() {
                        if same_origin_only || body.is_some() {
                            return Err(blocked("Cross-origin network redirect is blocked."));
                        }
                        include_headers = false;
                    }
                    local_chain &= loopback_name(&next);
                    url = next;
                    continue;
                }
            }
            let body = if req.head || matches!(status, 204 | 304) {
                Vec::new()
            } else {
                read_body(&mut stream, &headers, budget.min(MAX_BODY), progress)?
            };
            if status == 401 && header(&headers, "www-authenticate")?.is_some_and(|v| v.trim_start().to_ascii_lowercase().starts_with("basic")) {
                self.policy.note_challenge(&url, false);
            }
            if req.api_key.is_some() && matches!(status, 401 | 403) {
                self.policy.note_challenge(&url, true);
            }
            // a diagnostic endpoint that echoes the request must not turn the password into data
            for secret in [secret, raw_key].into_iter().flatten().filter(|s| !s.is_empty()) {
                let echoed = |bytes: &[u8]| bytes.windows(secret.len()).any(|w| w == secret.as_bytes());
                if echoed(&body) || headers.iter().any(|h| echoed(format!("{h:?}").as_bytes())) {
                    return Err(fail("The server echoed the credential back; the response was rejected."));
                }
            }
            return Ok(Response {
                status,
                headers,
                body,
                url,
            });
        }
        unreachable!("redirect limit is checked before following the last hop")
    }
}

fn io_error(error: io::Error) -> MError {
    // OS and rustls errors carry no request URL, credentials, or response text.
    fail(format!("Network I/O error: {error}"))
}

fn line(reader: &mut impl BufRead, budget: usize, out: &mut Vec<u8>) -> R<usize> {
    let count = reader
        .take(budget as u64)
        .read_until(b'\n', out)
        .map_err(io_error)?;
    if count < 2 || !out.ends_with(b"\r\n") {
        return Err(fail(
            "Network response framing is invalid or exceeds its size limit.",
        ));
    }
    Ok(count)
}

fn read_head(reader: &mut impl BufRead) -> R<(u16, Vec<(String, String)>)> {
    let mut bytes = Vec::new();
    loop {
        let room = MAX_HEAD - bytes.len();
        if line(reader, room, &mut bytes)? == 2 {
            break;
        }
    }
    let mut entries = [httparse::EMPTY_HEADER; 256];
    let mut response = httparse::Response::new(&mut entries);
    if !matches!(response.parse(&bytes), Ok(httparse::Status::Complete(_))) {
        return Err(fail("Invalid HTTP response headers."));
    }
    let status = response
        .code
        .filter(|code| (200..=599).contains(code))
        .ok_or_else(|| fail("Unsupported HTTP response status."))?;
    let headers = response
        .headers
        .iter()
        .map(|h| {
            (
                h.name.to_owned(),
                String::from_utf8_lossy(h.value).trim().to_owned(),
            )
        })
        .collect();
    Ok((status, headers))
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> R<Option<&'a str>> {
    let mut values = headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name));
    let first = values.next().map(|(_, value)| value.as_str());
    if values.next().is_some() {
        return Err(fail("Duplicate HTTP response framing or redirect header."));
    }
    Ok(first)
}

fn read_body(reader: &mut impl BufRead, headers: &[(String, String)], limit: usize, progress: &dyn Fn(usize)) -> R<Vec<u8>> {
    if header(headers, "content-encoding")?.is_some_and(|v| !v.eq_ignore_ascii_case("identity")) {
        return Err(fail("Compressed HTTP responses are unsupported."));
    }
    let length = header(headers, "content-length")?;
    let mut body = Vec::new();
    if let Some(encoding) = header(headers, "transfer-encoding")? {
        if !encoding.eq_ignore_ascii_case("chunked") || length.is_some() {
            return Err(fail("Unsupported HTTP transfer framing."));
        }
        let mut framing = MAX_HEAD;
        let mut chunk_head = Vec::new();
        loop {
            chunk_head.clear();
            framing -= line(reader, framing, &mut chunk_head)?;
            let size_text = std::str::from_utf8(&chunk_head[..chunk_head.len() - 2])
                .map_err(|_| fail("Invalid HTTP chunk length."))?;
            let size = size_text.split(';').next().unwrap_or("");
            if size.is_empty() || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(fail("Invalid HTTP chunk length."));
            }
            let size =
                usize::from_str_radix(size, 16).map_err(|_| fail("Invalid HTTP chunk length."))?;
            if size == 0 {
                loop {
                    chunk_head.clear();
                    let count = line(reader, framing, &mut chunk_head)?;
                    if count == 2 {
                        return Ok(body);
                    }
                    framing -= count;
                }
            }
            read_sized(reader, size, limit, &mut body, progress)?;
            let mut end = [0; 2];
            reader.read_exact(&mut end).map_err(io_error)?;
            if end != *b"\r\n" {
                return Err(fail("Invalid HTTP chunk ending."));
            }
        }
    }
    if let Some(length) = length {
        let size = length
            .parse::<usize>()
            .map_err(|_| fail("Invalid HTTP content length."))?;
        read_sized(reader, size, limit, &mut body, progress)?;
    } else {
        read_content(reader, limit + 1, &mut body, progress)?;
        if body.len() > limit {
            return Err(fail("HTTP response exceeds its size limit."));
        }
    }
    Ok(body)
}

fn read_sized(reader: &mut impl Read, size: usize, limit: usize, body: &mut Vec<u8>, progress: &dyn Fn(usize)) -> R<()> {
    let start = body.len();
    if size > limit - start {
        return Err(fail("HTTP response exceeds its size limit."));
    }
    read_content(reader, size, body, progress)?;
    if body.len() - start != size {
        return Err(fail("Incomplete HTTP response body."));
    }
    Ok(())
}

fn read_content(reader: &mut impl Read, size: usize, body: &mut Vec<u8>, progress: &dyn Fn(usize)) -> R<()> {
    let mut reader = reader.take(size as u64);
    let mut buffer = [0; 8192];
    loop {
        let count = match reader.read(&mut buffer) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            result => result.map_err(io_error)?,
        };
        if count == 0 {
            return Ok(());
        }
        body.extend_from_slice(&buffer[..count]);
        progress(body.len());
    }
}

#[cfg(test)]
mod tests;
