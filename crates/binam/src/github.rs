use crate::{fail, ok, Resp};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const CLIENT_ID: &str = "Ov23liLQ3rMrUHBPzzTW";
const SCOPES: &str = "public_repo workflow";
pub(crate) const PREFIX: &str = "/api/sitio/github/";
pub(crate) const ERROR: &str =
    "GitHub no pudo completar la operación. Revisa tu sesión y los permisos del repositorio.";
pub(crate) const SIGN_IN: &str = "Inicia sesión en GitHub desde la barra superior.";
pub(crate) const NOT_FOUND: &str = "GitHub no encontró el recurso.";
const NETWORK: &str = "Activa las conexiones de red en Configuración > Seguridad.";
pub(crate) type Result<T> = std::result::Result<T, &'static str>;

pub(crate) fn client_id() -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let id = std::env::var("BINAM_GITHUB_CLIENT_ID").unwrap_or_else(|_| CLIENT_ID.into());
    let id = id.trim();
    (!id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| id.to_owned())
}

pub(crate) struct Account {
    credential: Zeroizing<Vec<u8>>,
    split: usize,
}

fn login_valid(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 39
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

impl Account {
    fn parse(credential: Zeroizing<Vec<u8>>) -> Result<Self> {
        let split = credential.iter().position(|&b| b == b'\n').ok_or(ERROR)?;
        let account = Self { credential, split };
        if !login_valid(account.login())
            || account.token().is_empty()
            || !account.token().iter().all(u8::is_ascii_graphic)
        {
            return Err(ERROR);
        }
        Ok(account)
    }

    pub(crate) fn login(&self) -> &str {
        std::str::from_utf8(&self.credential[..self.split]).unwrap_or_default()
    }

    fn token(&self) -> &[u8] {
        &self.credential[self.split + 1..]
    }

    pub(crate) fn api(&self, method: &str, path: &str, data: Option<Value>) -> Result<Value> {
        let body = data.map_or_else(Vec::new, |data| data.to_string().into_bytes());
        request(
            false,
            method,
            &format!("/{path}"),
            Some(self.token()),
            &body,
        )
    }
}

pub(crate) fn account(client: &str) -> Result<Option<Account>> {
    #[cfg(windows)]
    {
        crate::network_credentials::read_github(client)
            .map_err(|_| ERROR)?
            .map(|secret| Account::parse(Zeroizing::new(secret.expose().to_vec())))
            .transpose()
    }
    #[cfg(not(windows))]
    {
        let _ = client;
        Ok(None)
    }
}

fn save(client: &str, login: &str, token: &[u8]) -> Result<()> {
    #[cfg(windows)]
    {
        let mut credential = Vec::with_capacity(login.len() + 1 + token.len());
        credential.extend_from_slice(login.as_bytes());
        credential.push(b'\n');
        credential.extend_from_slice(token);
        crate::network_credentials::write_github(client, credential).map_err(|_| ERROR)
    }
    #[cfg(not(windows))]
    {
        let _ = (client, login, token);
        Err(ERROR)
    }
}

fn delete(client: &str) -> Result<()> {
    #[cfg(windows)]
    return crate::network_credentials::delete_github(client).map_err(|_| ERROR);
    #[cfg(not(windows))]
    {
        let _ = client;
        Err(ERROR)
    }
}

fn request(
    oauth: bool,
    method: &str,
    path: &str,
    key: Option<&[u8]>,
    body: &[u8],
) -> Result<Value> {
    pq_m::github_request(
        oauth,
        method,
        path,
        key,
        body,
        |status, reader| match status {
            204 => Ok(Value::Null),
            200..=299 => {
                let mut bytes = Zeroizing::new(Vec::new());
                reader.read_to_end(&mut bytes).map_err(|_| ERROR)?;
                serde_json::from_slice(&bytes).map_err(|_| ERROR)
            }
            401 if !oauth => Err(SIGN_IN),
            404 if !oauth => Err(NOT_FOUND),
            _ => Err(ERROR),
        },
    )
    .map_err(|_| ERROR)?
}

fn form(path: &str, fields: &[(&str, &str)]) -> Result<Value> {
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    body.extend_pairs(fields.iter().copied());
    let body = Zeroizing::new(body.finish());
    request(true, "POST", path, None, body.as_bytes())
}

struct Device {
    client: String,
    secret: Zeroizing<String>,
    code: String,
    expires: Instant,
    next: Instant,
    interval: Duration,
}

impl Device {
    fn start(client: String, exchange: Exchange<'_>) -> Result<Self> {
        let started = Instant::now();
        let mut response = exchange(
            "/login/device/code",
            &[("client_id", &client), ("scope", SCOPES)],
        )?;
        let secret = Zeroizing::new(take_string(&mut response, "device_code")?);
        let code = take_string(&mut response, "user_code")?;
        if !(1..=128).contains(&secret.len())
            || !(1..=16).contains(&code.len())
            || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(ERROR);
        }
        let interval = duration(&response, "interval")?;
        let expires = started + duration(&response, "expires_in")?;
        Ok(Self {
            client,
            secret,
            code,
            expires,
            next: Instant::now() + interval,
            interval,
        })
    }

    fn public(&self, now: Instant) -> Value {
        let delay = self.next.min(self.expires).saturating_duration_since(now);
        json!({"codigo": self.code, "espera_ms": delay.as_millis() + 1})
    }

    fn poll(&mut self, now: Instant, exchange: Exchange<'_>) -> Result<Option<Zeroizing<String>>> {
        if now >= self.expires {
            return Err("El código de GitHub caducó. Inicia sesión de nuevo.");
        }
        if now < self.next {
            return Ok(None);
        }
        let mut response = exchange(
            "/login/oauth/access_token",
            &[
                ("client_id", &self.client),
                ("device_code", self.secret.as_str()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )?;
        if Instant::now() >= self.expires {
            return Err("El código de GitHub caducó. Inicia sesión de nuevo.");
        }
        match response["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => {
                self.interval = (self.interval + Duration::from_secs(5))
                    .max(duration(&response, "interval").unwrap_or_default());
            }
            Some("expired_token") => {
                return Err("El código de GitHub caducó. Inicia sesión de nuevo.")
            }
            Some("access_denied") => return Err("Se rechazó la autorización de GitHub."),
            Some(_) => return Err(ERROR),
            None => {
                let token = Zeroizing::new(take_string(&mut response, "access_token")?);
                let scopes: std::collections::BTreeSet<_> = response["scope"]
                    .as_str()
                    .unwrap_or_default()
                    .split(',')
                    .map(str::trim)
                    .collect();
                if scopes != ["public_repo", "workflow"].into_iter().collect()
                    || token.is_empty()
                    || !token.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err("GitHub debe autorizar los permisos public_repo y workflow.");
                }
                return Ok(Some(token));
            }
        }
        self.next = now.max(Instant::now()) + self.interval;
        Ok(None)
    }
}

type Exchange<'a> = &'a dyn Fn(&str, &[(&str, &str)]) -> Result<Value>;

fn take_string(value: &mut Value, name: &str) -> Result<String> {
    let Value::String(value) = value[name].take() else {
        return Err(ERROR);
    };
    Ok(value)
}

fn duration(value: &Value, name: &str) -> Result<Duration> {
    value[name]
        .as_u64()
        .filter(|n| (1..=3600).contains(n))
        .map(Duration::from_secs)
        .ok_or(ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn device_flow_obeys_server_interval_and_keeps_codes_private() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", server.server_addr());
        let fake = std::thread::spawn(move || {
            for (path, answer) in [
                (
                    "/login/device/code",
                    json!({"device_code": "private-code", "user_code": "ABCD-EFGH", "interval": 5, "expires_in": 60}),
                ),
                (
                    "/login/oauth/access_token",
                    json!({"error": "authorization_pending"}),
                ),
                (
                    "/login/oauth/access_token",
                    json!({"error": "slow_down", "interval": 12}),
                ),
                (
                    "/login/oauth/access_token",
                    json!({"access_token": "fake-token", "scope": "public_repo,workflow"}),
                ),
            ] {
                let mut req = server
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                assert_eq!(req.url(), path);
                assert_eq!(req.method(), &tiny_http::Method::Post);
                let mut body = String::new();
                req.as_reader().read_to_string(&mut body).unwrap();
                let fields: std::collections::HashMap<_, _> =
                    url::form_urlencoded::parse(body.as_bytes()).collect();
                assert_eq!(fields["client_id"], "test-app");
                if path == "/login/device/code" {
                    assert_eq!(fields["scope"], "public_repo workflow");
                } else {
                    assert_eq!(fields["device_code"], "private-code");
                    assert_eq!(
                        fields["grant_type"],
                        "urn:ietf:params:oauth:grant-type:device_code"
                    );
                }
                assert!(!fields.contains_key("client_secret"));
                req.respond(tiny_http::Response::from_string(answer.to_string()))
                    .unwrap();
            }
        });
        let calls = Cell::new(0);
        let exchange = |path: &str, fields: &[(&str, &str)]| {
            calls.set(calls.get() + 1);
            let mut form = url::form_urlencoded::Serializer::new(String::new());
            form.extend_pairs(fields.iter().copied());
            let body = form.finish();
            pq_m::fixed_json_post(
                &pq_m::NetworkPolicy::default(),
                &format!("{origin}{path}"),
                pq_m::Auth::Bearer,
                None,
                body.as_bytes(),
                Duration::from_secs(5),
                &pq_m::OutboundCancel::default(),
                |status, reader| {
                    assert_eq!(status, 200);
                    serde_json::from_reader(reader).map_err(|_| ERROR)
                },
            )
            .unwrap()
        };
        let mut device = Device::start("test-app".into(), &exchange).unwrap();
        assert_eq!(device.public(Instant::now())["codigo"], "ABCD-EFGH");
        assert!(!device
            .public(Instant::now())
            .to_string()
            .contains("private-code"));
        let early = device.next - Duration::from_millis(1);
        assert!(device.poll(early, &exchange).unwrap().is_none());
        assert_eq!(calls.get(), 1);
        assert!(device.poll(device.next, &exchange).unwrap().is_none());
        let second = device.next;
        assert!(device.poll(second, &exchange).unwrap().is_none());
        assert_eq!(device.next - second, Duration::from_secs(12));
        assert!(device.poll(device.expires, &exchange).is_err());
        assert_eq!(
            device
                .poll(device.next, &exchange)
                .unwrap()
                .unwrap()
                .as_str(),
            "fake-token"
        );
        fake.join().unwrap();
    }

    #[test]
    fn rejects_broader_and_incomplete_grants() {
        for scope in [
            "repo,workflow",
            "public_repo",
            "public_repo,workflow,read:user",
        ] {
            let mut device = Device::start("test-app".into(), &|_, _| Ok(json!({
                "device_code": "private-code", "user_code": "ABCD-EFGH", "interval": 5, "expires_in": 60
            }))).unwrap();
            assert!(device
                .poll(device.next, &|_, _| Ok(
                    json!({"access_token": "fake-token", "scope": scope})
                ))
                .is_err());
        }
    }
}

#[derive(Default)]
pub(crate) struct Session {
    device: Option<Device>,
}

impl Session {
    pub(crate) fn cancel(&mut self) {
        self.device = None;
    }

    pub(crate) fn route(&mut self, network: bool, method: &str, path: &str) -> Resp {
        let Some(client) = client_id() else {
            return ok(json!({"disponible": false}));
        };
        let action = path.strip_prefix(PREFIX).unwrap_or_default();
        let result = match (method, action) {
            ("GET", "estado") => account(&client).map(|account| json!({
                "disponible": true, "usuario": account.as_ref().map(Account::login), "red": network,
            })),
            ("POST", "salir") => {
                self.cancel();
                delete(&client).map(|()| json!({}))
            }
            ("POST", "cancelar") => {
                self.cancel();
                Ok(json!({}))
            }
            ("POST", "iniciar" | "consultar") if !network => {
                self.cancel();
                return fail(403, NETWORK);
            }
            ("POST", "iniciar") => self.start(client),
            ("POST", "consultar") => self.poll(),
            _ => return fail(404, "Operación desconocida."),
        };
        result.map(ok).unwrap_or_else(|error| fail(409, error))
    }

    fn start(&mut self, client: String) -> Result<Value> {
        if account(&client)?.is_some() {
            return Err(ERROR);
        }
        let now = Instant::now();
        if let Some(device) = self
            .device
            .as_ref()
            .filter(|d| d.client == client && now < d.expires)
        {
            return Ok(device.public(now));
        }
        let device = Device::start(client, &form)?;
        let public = device.public(Instant::now());
        self.device = Some(device);
        Ok(public)
    }

    fn poll(&mut self) -> Result<Value> {
        let mut device = self.device.take().ok_or(SIGN_IN)?;
        if let Some(token) = device.poll(Instant::now(), &form)? {
            let user = request(false, "GET", "/user", Some(token.as_bytes()), &[])?;
            let login = user["login"]
                .as_str()
                .filter(|login| login_valid(login))
                .ok_or(ERROR)?;
            save(&device.client, login, token.as_bytes())?;
            return Ok(json!({"usuario": login}));
        }
        let public = device.public(Instant::now());
        self.device = Some(device);
        Ok(public)
    }
}
