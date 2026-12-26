use super::*;
use zeroize::Zeroizing;

pub const AZURE_MAPS_ORIGIN: &str = "https://atlas.microsoft.com";

/// Host-only authenticated GETs to one approved HTTPS origin with pinned DNS results.
pub struct TileBatch<'a> {
    config: Arc<rustls::ClientConfig>,
    origin: Url,
    addresses: Vec<SocketAddr>,
    deadline: Instant,
    cancel: &'a OutboundCancel,
    key: &'a [u8],
    azure: bool,
}

pub struct TileReply {
    pub status: u16,
    pub body: Vec<u8>,
    pub max_age: Option<Duration>,
}

impl<'a> TileBatch<'a> {
    pub fn new(
        policy: &'a NetworkPolicy,
        origin: &str,
        key: &'a [u8],
        cancel: &'a OutboundCancel,
    ) -> R<Self> {
        let origin = parse_url(origin)?;
        if !policy.allow
            || super::network_forced_off()
            || !policy.origin_approved(origin.as_str())
            || origin.scheme() != "https"
            || origin.path() != "/"
            || origin.query().is_some()
            || key.is_empty()
            || key.len() > 2560
            || !key.iter().all(u8::is_ascii_graphic)
            || cancel.cancelled()
        {
            return Err(blocked("Map request is not authorized."));
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        let local = cfg!(test) && loopback_name(&origin);
        let addresses = authorized_target(policy, &origin, local, deadline, false)?;
        if !local && addresses.iter().any(|address| !public_ip(address.ip())) {
            return Err(blocked("Map requests require a public address."));
        }
        let azure = origin.origin().ascii_serialization() == AZURE_MAPS_ORIGIN;
        Ok(Self {
            config: tls_config(policy)?,
            origin,
            addresses,
            deadline,
            cancel,
            key,
            azure,
        })
    }

    pub fn fetch_tile(&self, path: &str) -> R<TileReply> {
        self.fetch(path, false)
    }

    pub fn fetch_metadata(&self, path: &str) -> R<TileReply> {
        self.fetch(path, true)
    }

    fn fetch(&self, path: &str, metadata: bool) -> R<TileReply> {
        let result = self.get(path, metadata);
        result.map_err(|_| fail("Map download failed."))
    }

    fn get(&self, path: &str, metadata: bool) -> R<TileReply> {
        let url = self
            .origin
            .join(path)
            .map_err(|_| fail("Invalid map path."))?;
        if url.origin() != self.origin.origin()
            || url.fragment().is_some()
            || if self.azure {
                url.path()
                    != if metadata {
                        "/map/attribution"
                    } else {
                        "/map/tile"
                    }
                    || url.query().is_none()
            } else {
                url.query().is_some()
            }
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(blocked("Invalid map destination."));
        }
        let request = tile_request(&url, self.azure, self.key)?;
        let mut socket = connect(
            Some(&self.config),
            &url,
            &self.addresses,
            self.deadline,
            Some(self.cancel),
        )?;
        socket
            .write_all(&request)
            .and_then(|_| socket.flush())
            .map_err(io_error)?;
        drop(request);
        let mut socket = BufReader::new(socket);
        let (status, headers) = read_head(&mut socket)?;
        if (300..400).contains(&status) {
            return Err(fail("Map redirects are blocked."));
        }
        if status != 200 {
            return Ok(TileReply {
                status,
                body: Vec::new(),
                max_age: None,
            });
        }
        let body = Zeroizing::new(read_body(&mut socket, &headers, 2 << 20, &|_| {})?);
        let echoed = |bytes: &[u8]| {
            bytes
                .windows(self.key.len())
                .any(|window| window == self.key)
        };
        if echoed(&body)
            || headers
                .iter()
                .any(|(name, value)| echoed(name.as_bytes()) || echoed(value.as_bytes()))
        {
            return Err(fail("Map server echoed the credential."));
        }
        let max_age = cache_age(&headers)?;
        let valid = if metadata {
            serde_json::from_slice::<serde_json::Value>(&body).is_ok_and(|value| value.is_object())
        } else {
            matches!(image_type(&body), Some("image/png" | "image/jpeg"))
        };
        let body = if valid {
            let mut body = body;
            std::mem::take(&mut *body)
        } else {
            return Err(fail("Invalid map response."));
        };
        Ok(TileReply {
            status,
            body,
            max_age,
        })
    }
}

fn tile_request(url: &Url, azure: bool, key: &[u8]) -> R<Zeroizing<Vec<u8>>> {
    let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
    let target = &url[url::Position::BeforePath..];
    let mut request = Zeroizing::new(Vec::with_capacity(MAX_HEAD));
    write!(request, "GET {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept-Encoding: identity\r\n")
        .map_err(io_error)?;
    request.extend_from_slice(if azure {
        b"subscription-key: "
    } else {
        b"Authorization: Bearer "
    });
    request.extend_from_slice(key);
    request.extend_from_slice(b"\r\n\r\n");
    Ok(request)
}

fn cache_age(headers: &[(String, String)]) -> R<Option<Duration>> {
    let mut lifetime = None;
    for directive in headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("cache-control"))
        .flat_map(|(_, value)| value.split(','))
    {
        let directive = directive.trim().to_ascii_lowercase();
        if matches!(
            directive.split('=').next().map(str::trim),
            Some("no-store" | "no-cache")
        ) {
            return Ok(None);
        }
        if let Some((name, value)) = directive.split_once('=') {
            if name.trim() == "max-age" {
                if lifetime.is_some() {
                    return Ok(None);
                }
                let Ok(seconds) = value.trim().trim_matches('"').parse::<u64>() else {
                    return Ok(None);
                };
                lifetime = Some(seconds);
            }
        }
    }
    let age = match header(headers, "age")? {
        None => 0,
        Some(value) => match value.parse::<u64>() {
            Ok(age) => age,
            Err(_) => return Ok(None),
        },
    };
    Ok(lifetime.map(|seconds| Duration::from_secs(seconds.saturating_sub(age).min(86_400))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn azure_request_preserves_query_and_sends_key_only_in_header() {
        let url = Url::parse("https://atlas.microsoft.com/map/tile?zoom=4&x=3&y=5").unwrap();
        let request = tile_request(&url, true, b"fixture-key").unwrap();
        let request = std::str::from_utf8(&request).unwrap();
        assert!(request.starts_with("GET /map/tile?zoom=4&x=3&y=5 HTTP/1.1\r\n"));
        assert!(request.ends_with("\r\nsubscription-key: fixture-key\r\n\r\n"));
        assert_eq!(request.matches("fixture-key").count(), 1);
    }

    #[test]
    fn cache_control_header_is_case_insensitive() {
        let headers = [("Cache-Control".into(), "max-age=60".into())];
        assert_eq!(
            cache_age(&headers).ok(),
            Some(Some(Duration::from_secs(60)))
        );
    }
}
