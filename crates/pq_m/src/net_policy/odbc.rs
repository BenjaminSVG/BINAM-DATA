use super::*;

const DISABLED: &str =
    "ODBC por DSN o con servidor remoto puede conectar a la red: activa permitir red y aprueba el origen";

impl NetworkPolicy {
    /// Approve an ODBC origin after user confirmation. Private and loopback
    /// DNS results require a separate confirmation by the host application.
    pub fn approve_odbc_origin(&mut self, origin: &str, allow_local: bool) -> R<()> {
        let key = origin
            .strip_prefix("odbc:")
            .ok_or_else(|| fail("Expected an ODBC origin."))?;
        let origin = origin_key(key)?;
        self.odbc_approved.insert(origin.clone());
        if allow_local {
            self.odbc_local.insert(origin.clone());
        } else {
            self.odbc_local.remove(&origin);
        }
        self.pending.lock().unwrap().retain(|p| p != &origin);
        Ok(())
    }
}

enum Destination {
    Host(String),
    Dsn(String),
}

fn origin_key(value: &str) -> R<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 300 || value.chars().any(char::is_control) {
        return Err(fail("Invalid ODBC origin."));
    }
    Ok(format!("odbc:{}", value.to_ascii_lowercase()))
}

fn destinations(props: &[(String, String)]) -> R<Vec<Destination>> {
    // The driver manager receives the same serialized properties. Reject
    // malformed bracing or record keys that introduce additional attributes.
    let serialized = props
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(";");
    let parsed = crate::lib_odbc::split_conn(&serialized);
    if parsed != props || serialized.chars().any(|c| c == '\0') {
        return Err(fail("Invalid ODBC connection properties."));
    }
    let mut destinations = Vec::new();
    // for Oracle, DBQ names a server (EZConnect or TNS alias), not a file
    let oracle = parsed.iter().any(|(k, v)| k.eq_ignore_ascii_case("driver") && v.to_ascii_lowercase().contains("oracle"));
    let dsn = parsed.iter().any(|(k, _)| k.eq_ignore_ascii_case("dsn"));
    for (key, value) in parsed {
        let key = key.to_ascii_lowercase();
        let value = value
            .strip_prefix('{')
            .and_then(|v| v.strip_suffix('}'))
            .unwrap_or(&value)
            .replace("}}", "}");
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        // ejecutan SQL al conectar, cambian el destino o cargan una biblioteca
        if matches!(key.as_str(), "initstmt" | "stmt" | "connsettings" | "pqopt" | "proxy" | "plugin_dir" | "default_auth" | "translationdll") {
            return Err(blocked("La cadena ODBC lleva una propiedad que Binam Data no admite (ejecuta SQL, cambia el destino o carga una biblioteca)."));
        }
        // no todos los valores son rutas: `host:1521/servicio` o `tcp:host` son válidos
        if crate::lib_data::is_network_path(value) {
            return Err(fail("Network and device paths (UNC) are not allowed: only local files."));
        }
        if value.to_ascii_lowercase().starts_with("file://")
            && (!value.starts_with("file:///") || value.starts_with("file:////"))
        {
            return Err(fail("Only local ODBC file URLs are allowed."));
        }
        match key.as_str() {
            "dsn" => destinations.push(Destination::Dsn(value.to_owned())),
            "filedsn" => return Err(fail("ODBC FILEDSN is not supported.")),
            "dbq" if (oracle || dsn) && !is_file_path(value) && !is_data_file(value) => destinations.push(match value.split_once('/') {
                Some((server, _)) => Destination::Host(server_host(server, false).to_owned()),
                None if value.contains(':') => Destination::Host(server_host(value, false).to_owned()),
                None if value.contains('.') => Destination::Host(value.to_owned()),
                None => Destination::Dsn(value.to_owned()),
            }),
            "server" | "host" | "address" | "addr" | "data source" | "network address"
            | "servername" | "hostaddr" | "failover_partner" | "servernode" => {
                if !is_file_path(value) {
                    let sql_style = matches!(
                        key.as_str(),
                        "server"
                            | "address"
                            | "addr"
                            | "data source"
                            | "network address"
                            | "failover_partner"
                    );
                    let host = server_host(value, sql_style);
                    if !matches!(
                        host.to_ascii_lowercase().as_str(),
                        "localhost" | "127.0.0.1" | "::1"
                    ) {
                        destinations.push(Destination::Host(host.to_owned()));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(destinations)
}

fn is_data_file(value: &str) -> bool {
    let v = value.to_ascii_lowercase();
    [".accdb", ".mdb", ".xls", ".xlsx", ".xlsm", ".xlsb", ".csv", ".db", ".dbf"].iter().any(|e| v.ends_with(e))
}

fn is_file_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    let separator = |byte| matches!(byte, b'/' | b'\\');
    matches!(bytes, [drive, b':', slash, ..] if drive.is_ascii_alphabetic() && separator(*slash))
        || value.starts_with(['/', '\\'])
        || value.starts_with("./")
        || value.starts_with(".\\")
        || value.starts_with("../")
        || value.starts_with("..\\")
        || value.starts_with("file:///")
}

fn server_host(mut host: &str, sql_style: bool) -> &str {
    if sql_style {
        if let Some((prefix, rest)) = host.split_at_checked(4) {
            if prefix.eq_ignore_ascii_case("tcp:") {
                host = rest;
            }
        }
        if let Some((name, port)) = host.split_once(',') {
            if valid_port(port) {
                host = name;
            }
        }
        if let Some((name, instance)) = host.split_once('\\') {
            if !instance.is_empty()
                && instance
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_$".contains(&b))
            {
                host = name;
            }
        }
    }
    if let Some(rest) = host.strip_prefix('[') {
        if let Some((ip, suffix)) = rest.split_once(']') {
            if suffix.is_empty() || suffix.strip_prefix(':').is_some_and(valid_port) {
                return ip;
            }
        }
    }
    if let Some((name, port)) = host.split_once(':') {
        if valid_port(port) {
            return name;
        }
    }
    host
}

fn valid_port(value: &str) -> bool {
    value.parse::<u16>().is_ok_and(|port| port != 0)
}

/// `(localdb)` skips the DNS check, so it is only accepted as what it says: a SQL Server driver, a strict instance
/// name and no property that redirects the connection elsewhere.
fn localdb_profile(props: &[(String, String)]) -> bool {
    let plain = |v: &str| v.trim().trim_start_matches('{').trim_end_matches('}').trim().to_ascii_lowercase();
    let mut server = false;
    let mut driver = false;
    props.iter().all(|(key, value)| {
        let value = plain(value);
        match key.to_ascii_lowercase().as_str() {
            "driver" => {
                driver = value == "sql server" || value.starts_with("sql server native client") || (value.starts_with("odbc driver ") && value.ends_with(" for sql server"));
                driver
            }
            "server" => {
                server = value.strip_prefix("(localdb)\\").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_$.".contains(&b)));
                server
            }
            "database" | "trusted_connection" | "integrated security" | "encrypt" | "trustservercertificate" | "uid" | "pwd" | "connection timeout" | "app" => true,
            _ => false,
        }
    }) && server && driver
}

/// The network origins (`odbc:host` or `odbc:dsn`) a connection string needs approved; empty for local files.
pub fn origins(connection: &str) -> R<Vec<String>> {
    destinations(&crate::lib_odbc::split_conn(connection))?
        .into_iter()
        .map(|d| match d {
            Destination::Host(h) | Destination::Dsn(h) => origin_key(&h),
        })
        .collect()
}

pub(crate) fn is_localdb(props: &[(String, String)]) -> bool {
    destinations(props).is_ok_and(|d| d.iter().any(|d| matches!(d, Destination::Host(h) if h.to_ascii_lowercase().starts_with("(localdb)"))))
}

pub(crate) fn authorize(props: &[(String, String)]) -> R<()> {
    let destinations = destinations(props)?;
    if destinations.iter().any(|d| matches!(d, Destination::Host(h) if h.to_ascii_lowercase().starts_with("(localdb)"))) && !localdb_profile(props) {
        return Err(blocked("LocalDB solo se admite con un controlador de SQL Server y un nombre de instancia sin opciones que cambien el destino."));
    }
    if destinations.is_empty() {
        return Ok(());
    }
    if !enabled() {
        return Err(blocked(DISABLED));
    }
    POLICY.with(|slot| {
        let scope = slot.borrow();
        let policy = scope.as_ref().unwrap();
        let mut first_pending = None;
        for destination in destinations {
            let key = match destination {
                Destination::Host(host) | Destination::Dsn(host) => origin_key(&host)?,
            };
            if !policy.odbc_approved.contains(&key) {
                policy.push_pending(key.clone());
                first_pending.get_or_insert(key);
            }
        }
        if let Some(key) = first_pending {
            note_blocked();
            return Err(MError::new(
                "Permission.Required",
                format!("Network permission is required for {key}."),
            ));
        }
        Ok(())
    })
}

/// DNS preflight for explicit hosts. The system ODBC driver owns the actual
/// socket and may resolve the host again or select a different endpoint.
#[cfg(windows)]
pub(crate) fn validate_hosts(props: &[(String, String)]) -> R<()> {
    for destination in destinations(props)? {
        let Destination::Host(host) = destination else {
            continue;
        };
        // LocalDB is a named pipe on this machine, not a DNS name; `authorize` already asked for the approval.
        if host.eq_ignore_ascii_case("(localdb)") {
            continue;
        }
        let key = origin_key(&host)?;
        let policy = POLICY.with(|slot| slot.borrow().as_ref().unwrap().clone());
        let addresses = match host.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, 0)],
            Err(_) => {
                if !host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                {
                    return Err(blocked("Invalid ODBC server host."));
                }
                let deadline = Instant::now()
                    + crate::eval::time_left()
                        .unwrap_or(CONNECT_TIMEOUT)
                        .min(CONNECT_TIMEOUT);
                let deadline =
                    POLICY_DEADLINE.with(|slot| slot.get().map_or(deadline, |d| d.min(deadline)));
                resolve(host, 0, deadline)?
            }
        };
        if addresses.is_empty()
            || addresses
                .iter()
                .any(|addr| !public_ip(addr.ip()) && !local_ip(addr.ip()))
        {
            return Err(blocked(
                "ODBC DNS resolution did not yield permitted addresses.",
            ));
        }
        if addresses.iter().any(|addr| !public_ip(addr.ip())) && !policy.odbc_local.contains(&key) {
            note_blocked();
            policy.push_pending(key);
            return Err(MError::new(
                "Permission.Required",
                "ODBC requires explicit permission for local addresses.",
            ));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn local_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.segments()[0] & 0xfe00 == 0xfc00,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn localdb_is_not_resolved_as_a_host_name() {
        let mut policy = NetworkPolicy::default();
        policy.allow = true;
        let props = [("server".to_owned(), r"(localdb)\MSSQLLocalDB".to_owned())];
        with_network_policy(&policy, || validate_hosts(&props).unwrap());
    }

    #[test]
    fn oracle_dbq_is_a_server_and_access_dbq_is_a_file() {
        let of = |cs: &str| origins(cs).unwrap();
        assert_eq!(of("Driver={Oracle in OraClient19};DBQ=db.empresa.local:1521/ventas"), ["odbc:db.empresa.local"]);
        assert_eq!(of("Driver={Oracle in OraClient19};DBQ=VENTAS"), ["odbc:ventas"]);
        assert!(of(r"Driver={Microsoft Access Driver (*.mdb, *.accdb)};DBQ=C:\datos\b.accdb").is_empty());
    }

    #[test]
    fn network_paths_are_refused_but_values_with_a_colon_are_not() {
        for path in [r"\\equipo\r\b.accdb", r"\??\UNC\equipo\r\b.accdb", "/??/UNC/equipo/r/b.accdb", r"\\?\UNC\equipo\r\b.accdb"] {
            assert!(origins(&format!("Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={path}")).is_err(), "{path}");
        }
        assert!(origins("Driver={SQL Server};Server=tcp:db.empresa.local,1433;App=a:b").is_ok());
    }

    #[test]
    fn dbq_with_dsn_is_a_destination_and_dangerous_properties_are_refused() {
        assert_eq!(origins("DSN=ventas;DBQ=otro:1521/x").unwrap(), ["odbc:ventas", "odbc:otro"]);
        assert_eq!(origins("DSN=ventas;DBQ=10.0.0.5").unwrap(), ["odbc:ventas", "odbc:10.0.0.5"]);
        for p in ["InitStmt", "ConnSettings", "pqopt", "Proxy", "PLUGIN_DIR", "DEFAULT_AUTH", "TranslationDLL"] {
            assert!(origins(&format!("Driver={{x}};Server=localhost;{p}=y")).is_err(), "{p}");
        }
    }

    #[test]
    fn explicit_host_validation_requires_private_ip_confirmation() {
        crate::lib_data::allow_files(true);
        let mut policy = NetworkPolicy::default();
        policy.allow = true;
        let props = [("server".to_owned(), "192.168.1.5,1433".to_owned())];
        policy.approve_origin("odbc:192.168.1.5").unwrap();
        with_network_policy(&policy, || {
            assert_eq!(
                validate_hosts(&props).unwrap_err().reason,
                "Permission.Required"
            );
        });
        assert_eq!(policy.pending_origins(), ["odbc:192.168.1.5"]);
        policy
            .approve_odbc_origin("odbc:192.168.1.5", true)
            .unwrap();
        with_network_policy(&policy, || validate_hosts(&props)).unwrap();

        let props = [("address".to_owned(), "169.254.169.254".to_owned())];
        policy
            .approve_odbc_origin("odbc:169.254.169.254", true)
            .unwrap();
        with_network_policy(&policy, || {
            assert_eq!(
                validate_hosts(&props).unwrap_err().reason,
                "DataSource.Error"
            );
        });
    }
}
