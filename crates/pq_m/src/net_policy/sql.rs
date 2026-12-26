use super::*;

mod browser;
mod pipe;

thread_local! {
    static SQL_CANCEL: RefCell<Option<OutboundCancel>> = const { RefCell::new(None) };
}

/// Instala la cancelación en el hilo actual durante la evaluación.
pub fn with_cancel<T>(cancel: &OutboundCancel, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<OutboundCancel>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SQL_CANCEL.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(SQL_CANCEL.with(|slot| slot.replace(Some(cancel.clone()))));
    run()
}

pub(crate) fn current_cancel() -> Option<OutboundCancel> {
    SQL_CANCEL.with(|slot| slot.borrow().clone())
}

pub(crate) fn cancelled() -> bool {
    SQL_CANCEL.with(|slot| slot.borrow().as_ref().is_some_and(OutboundCancel::cancelled))
}

impl crate::DqSource {
    /// Install cancellation before the socket is opened, including PRELOGIN and TLS.
    pub fn with_cancel<T>(cancel: &OutboundCancel, run: impl FnOnce() -> T) -> T {
        with_cancel(cancel, run)
    }

    pub fn cached_access_allowed(&self, origin: &str) -> bool {
        self.origin().is_ok_and(|source| source == origin)
            && enabled()
            && POLICY.with(|slot| slot.borrow().as_ref().is_some_and(|p| p.sql_approved.contains(origin)))
    }
}

const LOCALDB: &str = "(localdb)";

fn instance_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_$.-".contains(&b))
}

fn this_machine(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || std::env::var("COMPUTERNAME").is_ok_and(|name| host.eq_ignore_ascii_case(&name))
}

/// Canonical SQL origin. M accepts a host with an optional TCP port (comma or colon),
/// `(localdb)\instance` and `host\instance`.
pub fn sql_origin(server: &str) -> R<String> {
    let invalid = || fail("Invalid SQL Server host or TCP port.");
    if let Some((host, instance)) = server.split_once('\\') {
        // An explicit port makes the instance name irrelevant, as in SqlClient.
        if let Some((instance, port)) = instance.split_once(',') {
            if !instance_name(instance) || host.eq_ignore_ascii_case(LOCALDB) {
                return Err(invalid());
            }
            return sql_origin(&format!("{host},{port}"));
        }
        if !instance_name(instance) {
            return Err(invalid());
        }
        let host = if host.eq_ignore_ascii_case(LOCALDB) {
            LOCALDB.to_owned()
        } else if matches!(host, "." | "(local)") {
            "localhost".to_owned()
        } else {
            let tcp = sql_origin(host)?;
            match tcp.strip_suffix(":1433") {
                Some(tcp) if !host.contains(':') => tcp["tds://".len()..].to_owned(),
                _ => return Err(invalid()),
            }
        };
        return Ok(format!("tds://{host}\\{}", instance.to_ascii_lowercase()));
    }
    if server.is_empty()
        || server.len() > 300
        || !server
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_:[],".contains(&b))
    {
        return Err(invalid());
    }
    let normalized = server.replace(',', ":");
    let suffix = if normalized.starts_with('[') {
        normalized.rsplit_once(']').ok_or_else(invalid)?.1
    } else {
        normalized
            .find(':')
            .map_or("", |index| &normalized[index..])
    };
    let port = if suffix.is_empty() {
        1433
    } else {
        suffix
            .strip_prefix(':')
            .and_then(|port| port.parse::<u16>().ok())
            .ok_or_else(invalid)?
    };
    if port == 0 {
        return Err(invalid());
    }
    let host_part = &normalized[..normalized.len() - suffix.len()];
    let url = Url::parse(&format!("https://{host_part}/")).map_err(|_| invalid())?;
    let host = url.host_str().ok_or_else(invalid)?;
    Ok(format!("tds://{host}:{port}"))
}

#[cfg(test)]
impl NetworkPolicy {
    pub(crate) fn set_sql_test_root(&mut self, root: rustls::pki_types::CertificateDer<'static>) {
        self.test_root = Some(root);
    }
}

impl NetworkPolicy {
    /// Approve this specific SQL endpoint following an explicit host-side confirmation.
    /// Local ranges require a separate confirmation, even for an approved endpoint.
    pub fn approve_sql_origin(&mut self, origin: &str, allow_local: bool) -> R<()> {
        let server = origin
            .strip_prefix("tds://")
            .ok_or_else(|| fail("Expected a TDS origin."))?;
        let origin = sql_origin(server)?;
        self.sql_approved.insert(origin.clone());
        if allow_local {
            self.sql_local.insert(origin.clone());
        } else {
            self.sql_local.remove(&origin);
        }
        self.pending
            .lock()
            .unwrap()
            .retain(|pending| pending != &origin);
        Ok(())
    }
}

fn local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private(),
        IpAddr::V6(ip) => {
            if let Some(ip) = ip.to_ipv4_mapped() {
                return local_ip(ip.into());
            }
            ip.is_loopback() || ip.segments()[0] & 0xfe00 == 0xfc00
        }
    }
}

pub(crate) struct SqlNetwork {
    policy: NetworkPolicy,
    host: String,
    port: u16,
    addresses: Vec<SocketAddr>,
    pipe: Option<String>,
    connect_by: Instant,
    deadline: Instant,
}

impl SqlNetwork {
    pub(crate) fn policy_in_scope() -> bool {
        POLICY.with(|slot| slot.borrow().is_some())
    }

    pub(crate) fn authorize(origin: &str, connection_timeout: Duration) -> R<Self> {
        if !enabled() {
            note_blocked();
            return Err(MError::new(
                "Credentials.Required",
                "SQL Server network access is disabled.",
            ));
        }
        let policy = POLICY.with(|slot| slot.borrow().as_ref().unwrap().clone());
        if !policy.sql_approved.contains(origin) {
            note_blocked();
            policy.push_pending(origin.to_owned());
            return Err(MError::new(
                "Permission.Required",
                format!("Network permission is required for {origin}."),
            ));
        }
        let mut deadline =
            Instant::now() + crate::eval::time_left().unwrap_or(MAX_TIME).min(MAX_TIME);
        if let Some(scope) = POLICY_DEADLINE.with(|slot| slot.get()) {
            deadline = deadline.min(scope);
        }
        let connect_by = deadline.min(Instant::now() + connection_timeout);
        let server = &origin["tds://".len()..];
        let allow_local = policy.sql_local.contains(origin);
        let local_permission = || {
            note_blocked();
            policy.push_pending(origin.to_owned());
            MError::new(
                "Permission.Required",
                "SQL Server requires explicit permission for local addresses.",
            )
        };
        let instance = server.split_once('\\');
        // Instances on this computer are reached through their named pipe.
        if let Some((host, instance)) = instance {
            if host == LOCALDB || this_machine(host) {
                if !allow_local {
                    return Err(local_permission());
                }
                let pipe = if host == LOCALDB {
                    Some(pipe::localdb(instance)?)
                } else {
                    pipe::local_instance(instance)
                };
                if let Some(pipe) = pipe {
                    return Ok(Self {
                        policy,
                        host: "localhost".to_owned(),
                        port: 1433,
                        addresses: Vec::new(),
                        pipe: Some(pipe),
                        connect_by,
                        deadline,
                    });
                }
            }
        }
        let (host, port) = match instance {
            Some((host, _)) => (host, None),
            None => {
                let (host, port) = server.rsplit_once(':').unwrap();
                (host, Some(port.parse::<u16>().unwrap()))
            }
        };
        let host = host.trim_matches(['[', ']']);
        let mut addresses = match host.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, port.unwrap_or(1434))],
            Err(_) => resolve(host.to_owned(), port.unwrap_or(1434), connect_by)?,
        };
        if addresses.is_empty()
            || addresses
                .iter()
                .any(|addr| !(public_ip(addr.ip()) || allow_local && local_ip(addr.ip())))
        {
            if !allow_local
                && !addresses.is_empty()
                && addresses
                    .iter()
                    .all(|a| public_ip(a.ip()) || local_ip(a.ip()))
            {
                return Err(local_permission());
            }
            return Err(blocked(
                "SQL Server DNS resolution did not yield permitted addresses.",
            ));
        }
        // SQL Browser is asked only after every address passed the checks above.
        let port = match instance {
            None => port.unwrap(),
            Some((_, instance)) => {
                let port = browser::port(&addresses, instance, connect_by)?;
                addresses.iter_mut().for_each(|a| a.set_port(port));
                port
            }
        };
        Ok(Self {
            policy,
            host: host.to_owned(),
            port,
            addresses,
            pipe: None,
            connect_by,
            deadline,
        })
    }

    pub(crate) fn is_pipe(&self) -> bool {
        self.pipe.is_some()
    }

    pub(crate) fn service_principal(&self) -> String {
        // Use the same canonical host as TLS and retain the authorized TCP port.
        if self.host.contains(':') {
            format!("MSSQLSvc/[{}]:{}", self.host, self.port)
        } else {
            format!("MSSQLSvc/{}:{}", self.host, self.port)
        }
    }

    pub(crate) fn socket(
        self,
        command_timeout: Duration,
    ) -> R<(SqlSocket, rustls::ClientConnection)> {
        let mut roots = rustls::RootCertStore::empty();
        #[cfg(test)]
        if let Some(root) = &self.policy.test_root {
            roots
                .add(root.clone())
                .map_err(|_| fail("Invalid test TLS root."))?;
        }
        let _ = self.policy;
        if roots.is_empty() {
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        }
        if roots.is_empty() {
            return Err(fail("No trusted SQL Server TLS roots available."));
        }
        // TDS 7.x negotiates TLS in PRELOGIN packets. Explicit TLS 1.2 avoids
        // post-handshake ticket records straddling the transition to raw TLS.
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS12])
            .map_err(|_| fail("Could not configure SQL Server TLS."))?;
        // A local pipe never leaves this computer and LocalDB only has a
        // self-signed certificate, so there is no chain to verify.
        let config = if self.pipe.is_some() {
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(pipe::LocalPipeCert(provider)))
                .with_no_client_auth()
        } else {
            builder.with_root_certificates(roots).with_no_client_auth()
        };
        let name =
            ServerName::try_from(self.host).map_err(|_| fail("Invalid SQL Server TLS name."))?;
        let tls = rustls::ClientConnection::new(Arc::new(config), name)
            .map_err(|_| fail("Could not configure SQL Server TLS."))?;
        let cancel = current_cancel();
        if let Some(path) = self.pipe {
            let localdb = path.contains("LOCALDB#");
            let stream = pipe::PipeStream::connect(&path, self.connect_by, cancel)?;
            return Ok((
                SqlSocket {
                    localdb,
                    socket: Transport::Pipe(stream),
                    deadline: self.deadline,
                    command_timeout,
                },
                tls,
            ));
        }
        for addr in self.addresses {
            let left = self.connect_by.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            if let Ok(stream) = TcpStream::connect_timeout(&addr, left) {
                let cancel = cancel.clone();
                if cancel.is_some() && stream.set_nonblocking(true).is_err() {
                    continue;
                }
                return Ok((
                    SqlSocket {
                        localdb: false,
                        socket: Transport::Tcp(TimedSocket {
                            stream,
                            deadline: self.connect_by,
                            cancel,
                        }),
                        deadline: self.deadline,
                        command_timeout,
                    },
                    tls,
                ));
            }
        }
        Err(fail(
            "Could not connect to the permitted SQL Server address.",
        ))
    }
}

enum Transport {
    Tcp(TimedSocket),
    Pipe(pipe::PipeStream),
}

pub(crate) struct SqlSocket {
    socket: Transport,
    deadline: Instant,
    command_timeout: Duration,
    localdb: bool,
}

impl SqlSocket {
    pub(crate) fn is_localdb(&self) -> bool {
        self.localdb
    }

    pub(crate) fn begin_query(&mut self) {
        let deadline = self.deadline.min(Instant::now() + self.command_timeout);
        match &mut self.socket {
            Transport::Tcp(socket) => socket.deadline = deadline,
            Transport::Pipe(pipe) => pipe.deadline = deadline,
        }
    }
}

impl Read for SqlSocket {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match &mut self.socket {
            Transport::Tcp(socket) => socket.read(out),
            Transport::Pipe(pipe) => pipe.read(out),
        }
    }
}

impl Write for SqlSocket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match &mut self.socket {
            Transport::Tcp(socket) => socket.write(bytes),
            Transport::Pipe(pipe) => pipe.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.socket {
            Transport::Tcp(socket) => socket.flush(),
            Transport::Pipe(pipe) => pipe.flush(),
        }
    }
}
