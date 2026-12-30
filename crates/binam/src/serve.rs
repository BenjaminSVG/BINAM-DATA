//! Embeddable HTTP server: `serve` runs an `App` on its own thread and can be stopped cleanly.

use crate::{network::NetworkSettings, App};
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub struct Handle {
    server: Arc<tiny_http::Server>,
    thread: Option<std::thread::JoinHandle<()>>,
    dispatcher: Option<std::thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    pub addr: std::net::SocketAddr,
    /// Session token of this run: required (header `X-Binam-Token` or the session cookie) by every `/api/*` route.
    /// The launcher gets it here and opens `/?t=<token>` once (the server answers with a `SameSite=Strict; HttpOnly` cookie and a redirect).
    pub token: String,
}

impl Handle {
    /// Block until the server stops (CLI mode: forever).
    pub fn join(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
    /// Stop accepting requests and wait for the thread.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        self.server.unblock();
        if let Some(t) = self.dispatcher.take() {
            let _ = t.join();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Start serving `app` on `addr` (port 0 = ephemeral). On loopback binds, requests whose Host/Origin
/// is not this server are refused (DNS rebinding / cross-site requests from browser pages).
pub fn serve(addr: &str, app: App) -> Result<Handle, String> {
    serve_desktop(addr, app, |_| None)
}

pub fn serve_desktop(
    addr: &str,
    mut app: App,
    #[cfg_attr(not(windows), allow(unused_variables))]
    archivo_recuperacion: fn(&std::path::Path) -> Option<crate::recuperacion::Archivo>,
) -> Result<Handle, String> {
    let server = Arc::new(tiny_http::Server::http(addr).map_err(|e| format!("No se pudo abrir {addr}: {e}"))?);
    let bound = server.server_addr().to_ip().ok_or("dirección no IP")?;
    let guard = bound.ip().is_loopback();
    app.local = guard;
    crate::errores::instalar_hook();
    let token = session_token();
    // Web.Contents may not reach this very server (one thread: it would block itself) nor the single-instance channel of the desktop app
    pq_m::deny_web_port(bound.port());
    pq_m::deny_web_port(47831); // OpenBI
    pq_m::deny_web_port(47832); // Binam Data
    if let Some(list) = std::env::var("BINAM_WEB_PORTS").ok() {
        pq_m::set_web_ports(Some(list.split(',').filter_map(|p| p.trim().parse().ok()).collect()));
    }
    let s = server.clone();
    let tok = token.clone();
    let cookie_name = format!("binam_session_{}", bound.port());
    let stop = Arc::new(AtomicBool::new(false));
    let active = Arc::new(std::sync::Mutex::new(None));
    let (queue, requests) = std::sync::mpsc::sync_channel(32);
    let worker_active = Arc::clone(&active);
    let dispatch_token = tok.clone();
    let dispatch_cookie = cookie_name.clone();
    // big stack: the M/DAX evaluators recurse and a hostile project must not overflow it
    let thread = std::thread::Builder::new().name("binam-http".into()).stack_size(256 << 20).spawn(move || {
        let mut network = NetworkSettings::load();
        let mut github = crate::github::Session::default();
        let actualizador = crate::version_red::Actualizador::default();
        #[cfg(windows)]
        let mut maps = crate::maps::Maps::default();
        let mut custom_visuals = crate::customvisual::Runtime::default();
        let mut serial = app.project_serial;
        app.dq.set_ttl(crate::dq::load_ttl());
        let mut bridge = crate::mcp::window::Bridge::new(bound.port());
        for mut req in requests {
            if serial != app.project_serial {
                serial = app.project_serial;
                network.policy.clear_web_grants();
                // las credenciales ODBC tampoco pasan de un proyecto a otro
                app.odbc_confirmed.clear();
                pq_m::odbc_forget(None);
                bridge.forget_pending();
            }
            if guard && !same_origin(&req, bound.port()) {
                let _ = req.respond(tiny_http::Response::from_string("forbidden").with_status_code(403));
                continue;
            }
            let (path, query) = req.url().split_once('?').map_or((req.url().to_string(), String::new()), |(a, b)| (a.to_string(), b.to_string()));
            if path.starts_with("/cv/") {
                let framed = req.headers().iter().any(|h| h.field.equiv("Sec-Fetch-Dest") && h.value.as_str() == "iframe");
                let frame = (guard && framed && req.method() == &tiny_http::Method::Get)
                    .then(|| custom_visuals.frame(&network, &path, &query)).flatten();
                if let Some((html, csp)) = frame {
                    let hdr = |k: &str, v: &str| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap();
                    let response = tiny_http::Response::from_string(html)
                        .with_header(hdr("Content-Type", "text/html; charset=utf-8"))
                        .with_header(hdr("Content-Security-Policy", &csp))
                        .with_header(hdr("Cross-Origin-Resource-Policy", "same-origin"))
                        .with_header(hdr("X-Content-Type-Options", "nosniff"))
                        .with_header(hdr("Referrer-Policy", "no-referrer"))
                        .with_header(hdr("X-DNS-Prefetch-Control", "off"))
                        .with_header(hdr("Permissions-Policy", "camera=(), microphone=(), geolocation=(), display-capture=(), usb=(), serial=()"))
                        .with_header(hdr("Cache-Control", "no-store"));
                    let _ = req.respond(response);
                } else {
                    let _ = req.respond(tiny_http::Response::empty(404));
                }
                continue;
            }
            // first visit by the launcher: `/?t=<token>` stores the session cookie and drops the token from the URL
            if path == "/" && query.split('&').any(|q| q.strip_prefix("t=").is_some_and(|t| ct_eq(t, &tok))) {
                let r = tiny_http::Response::empty(302)
                    .with_header(tiny_http::Header::from_bytes("Location", "/").unwrap())
                    .with_header(tiny_http::Header::from_bytes("Set-Cookie", format!("{cookie_name}={tok}; Path=/; HttpOnly; SameSite=Strict")).unwrap())
                    .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap());
                let _ = req.respond(r);
                continue;
            }
            // el token MCP solo vale para /api/mcp/*, y esas rutas no aceptan ningún otro
            let mcp_route = path.starts_with("/api/mcp/");
            let refused = if mcp_route {
                !(guard && req.headers().iter().any(|h| h.field.equiv("X-Binam-Token") && bridge.allows(h.value.as_str().trim(), ct_eq)))
            } else {
                path.starts_with("/api/") && !authorized(&req, &tok, &cookie_name)
            };
            if refused {
                let r = tiny_http::Response::from_string(r#"{"error":"sesión no autorizada: falta el token de sesión de Binam Data"}"#)
                    .with_status_code(401)
                    .with_header(tiny_http::Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
                    .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap());
                let _ = req.respond(r);
                continue;
            }
            // projects can hold whole models: allow up to 512 MB (refused up front by Content-Length, never buffered)
            let version_route = path.starts_with("/api/version/");
            let ai_route = path.starts_with("/api/ai/");
            let maps_route = path.starts_with("/api/maps/");
            let visual_route = path == crate::scripting::VISUAL;
            let custom_visual_route = matches!(path.as_str(), crate::customvisual::ROUTE | crate::customvisual::PREPARE);
            let custom_visual_control = matches!(path.as_str(), crate::customvisual::SETTINGS | crate::customvisual::RECOVER);
            let dq_route = path.starts_with("/api/dq/");
            let pbix_upload = path == "/api/import/pbix";
            let mcp_window = path == "/api/ai/mcp" || path.starts_with("/api/ai/mcp/");
            let errores_route = path == "/api/errores" || path.starts_with("/api/errores/");
            let compartir_route = path == crate::compartir_ui::RUTA || path.starts_with("/api/compartir/");
            let sitio_route = path.starts_with(crate::sitio::PREFIX);
            let limit = if sitio_route { crate::sitio::MAX_BODY } else if compartir_route { crate::compartir_ui::MAX_BODY } else if errores_route { 32 << 10 } else if mcp_route || mcp_window { crate::mcp::window::MAX_BODY } else if path == "/api/version/instalar" { 16 << 20 } else if maps_route || version_route { 4096 } else if visual_route { crate::scripting::MAX_VISUAL_BODY } else if custom_visual_route { crate::customvisual::MAX_PACKAGE } else if ai_route { crate::ai::MAX_BODY } else if dq_route || custom_visual_control { 64 << 10 } else { MAX_BODY };
            if req.body_length().is_some_and(|n| n > limit) {
                if visual_route {
                    let _ = req.respond(visual_body_error());
                    continue;
                }
                let _ = req.respond(tiny_http::Response::from_string("payload too large").with_status_code(413));
                continue;
            }
            let mut body = if maps_route { Vec::with_capacity(limit + 1) } else { Vec::new() };
            let read = req.as_reader().take(limit as u64 + u64::from(version_route || mcp_route || maps_route || ai_route || visual_route || dq_route || custom_visual_route || custom_visual_control || pbix_upload || errores_route || compartir_route || sitio_route)).read_to_end(&mut body);
            if maps_route {
                #[cfg(windows)]
                {
                    if read.is_err() || body.len() > limit {
                        use zeroize::Zeroize;
                        body.zeroize();
                        let _ = req.respond(tiny_http::Response::empty(413));
                    } else {
                        let method = req.method().as_str().to_owned();
                        maps.route(&mut network, req, guard, &method, &path, body);
                    }
                }
                #[cfg(not(windows))]
                let _ = req.respond(tiny_http::Response::empty(404));
                continue;
            }
            if (dq_route || custom_visual_route || custom_visual_control || pbix_upload || errores_route || compartir_route || sitio_route) && (read.is_err() || body.len() > limit) {
                let _ = req.respond(tiny_http::Response::empty(413));
                continue;
            }
            if mcp_route && (read.is_err() || body.len() > limit) {
                let _ = req.respond(tiny_http::Response::empty(413));
                continue;
            }
            if visual_route && (read.is_err() || body.len() > limit) {
                let _ = req.respond(visual_body_error());
                continue;
            }
            if ai_route && (read.is_err() || body.len() > limit) {
                let _ = req.respond(tiny_http::Response::from_string(r#"{"error":"Solicitud de IA inválida o demasiado grande."}"#).with_status_code(413));
                continue;
            }
            let (method, url) = (req.method().as_str().to_string(), req.url().to_string());
            let cancel = pq_m::OutboundCancel::default();
            if method == "POST" && path == "/api/query" {
                *worker_active.lock().unwrap() = Some((cancel.clone(), req.remote_addr().copied()));
            }
            // a panic in a handler (hostile input) must answer 500 and keep the server alive
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                match path.as_str() {
                    crate::customvisual::SETTINGS | crate::customvisual::PREPARE | crate::customvisual::RECOVER if !guard =>
                        return crate::fail(403, "Los objetos visuales personalizados requieren una sesión local.").into(),
                    crate::customvisual::SETTINGS => return custom_visuals.settings(&network, &method, &body).into(),
                    crate::customvisual::PREPARE if method == "POST" => return custom_visuals.prepare(&network, &body).into(),
                    crate::customvisual::RECOVER if method == "POST" => return crate::customvisual::recover(&app.report, &body).into(),
                    _ => {}
                }
                if mcp_route {
                    return pq_m::with_network_policy(&pq_m::NetworkPolicy::default(), || bridge.mcp_route(&mut app, &method, &path, &body)).into();
                }
                if mcp_window {
                    if !guard {
                        return crate::fail(403, "MCP requiere el servidor local.").into();
                    }
                    return bridge.window_route(&mut app, &method, &path, &body).into();
                }
                if sitio_route {
                    if !guard { return crate::fail(403, "La publicación requiere una sesión local.").into(); }
                    if path.starts_with(crate::github::PREFIX) {
                        if !body.is_empty() { return crate::fail(400, "Solicitud inválida.").into(); }
                        return github.route(network.allowed(), &method, &path).into();
                    }
                    return crate::sitio::route(&app, network.allowed(), &method, &path, &body).into();
                }
                if path.starts_with("/api/version/") {
                    if !guard { return crate::fail(403, "Las actualizaciones requieren el servidor local.").into(); }
                    if read.is_err() || body.len() > limit { return crate::fail(413, "Solicitud demasiado grande.").into(); }
                    let datos: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
                    if method == "POST" && path == "/api/version/recuperar" {
                        return match crate::recuperacion::restaurar(&mut app, datos["id"].as_str().unwrap_or(""), datos["contrasena"].as_str()) {
                            Ok(estado) => crate::ok(estado),
                            Err(e) => crate::fail(400, e),
                        }.into();
                    }
                    if method == "POST" && path == "/api/version/descartar" {
                        return match crate::recuperacion::descartar(datos["id"].as_str().unwrap_or("")) {
                            Ok(()) => crate::ok(serde_json::json!({})),
                            Err(e) => crate::fail(400, e),
                        }.into();
                    }
                    #[cfg(windows)]
                    if method == "POST" && path == "/api/version/instalar" {
                        let (permiso, modo) = network.update_preferences();
                        if !datos.is_object() || permiso != Some(true) || modo == "desactivadas"
                            || std::env::var_os("BINAM_NO_NETWORK").as_deref() == Some("1".as_ref()) {
                            return crate::fail(403, "No se autorizó la actualización.").into();
                        }
                        let archivo = datos["file"].as_str()
                            .and_then(|p| archivo_recuperacion(std::path::Path::new(p)));
                        return match actualizador.instalar(&mut app, datos, archivo) {
                            Ok(id) => crate::ok(serde_json::json!({"id": id})),
                            Err(e) => crate::fail(409, e),
                        }.into();
                    }
                    return actualizador.route(&network, &method, &path, &body).into();
                }
                if !compartir_route {
                    if let Some(reply) = app.handle_ai(&mut network, &method, &path, &query, &body) {
                        return reply;
                    }
                }
                if let Some(reply) = network.route(guard, &method, &path, &body) {
                    #[cfg(windows)]
                    if path == "/api/settings/network" && method == "POST" {
                        if !network.allowed() { github.cancel(); }
                        maps.network_changed(&network);
                    }
                    if method != "GET" && path != "/api/network/image" {
                        app.dq.clear_cache();
                    }
                    return reply.into();
                }
                if path == "/api/actualizar" {
                    return crate::programar::route(guard, network.allowed(), &method, &body).into();
                }
                if dq_route && !guard {
                    return crate::fail(403, "DirectQuery requiere el servidor local.").into();
                }
                if path == "/api/dq/settings" {
                    return crate::dq::settings_route(&app, &network, &method, &body).into();
                }
                if path == "/api/odbc/credentials" && !guard {
                    return crate::fail(403, "Las credenciales ODBC solo se gestionan en el servidor local.").into();
                }
                let odbc = app.odbc_confirmed.clone();
                let handle = || app.handle_cancellable(&method, &url, &body, cancel);
                if guard {
                    pq_m::with_network_policy(&network.policy, || {
                        #[cfg(windows)]
                        return pq_m::with_web_credentials(crate::network_credentials::read_sql, || {
                            pq_m::with_sql_credentials(crate::network_credentials::read_sql, || {
                                pq_m::with_web_api_keys(crate::network_credentials::read_api_key, || pq_m::with_odbc_credentials(move |p| odbc.contains(p).then(|| crate::network_credentials::read_odbc(p)).flatten(), handle))
                            })
                        });
                        #[cfg(not(windows))]
                        handle()
                    })
                } else {
                    handle()
                }.into()
            }))
                .unwrap_or_else(|_| crate::Resp { status: 500, ctype: "application/json", body: br#"{"error":"error interno al procesar la solicitud"}"#.to_vec() }.into());
            worker_active.lock().unwrap().take();
            if compartir_route || matches!(path.as_str(), "/api/proteccion" | "/api/project" | "/api/version/recuperar") {
                use zeroize::Zeroize;
                body.zeroize();
            }
            #[cfg(windows)]
            if path == "/api/ai/key" || path == "/api/network/credentials" || path == "/api/odbc/credentials" {
                use zeroize::Zeroize;
                body.zeroize();
            }
            let r = match r {
                crate::ai::Reply::Buffered(response) => response,
                crate::ai::Reply::Stream(chat) => {
                    let _ = std::thread::Builder::new().name("binam-ai-sse".into()).spawn(move || {
                        let _ = stream_chat(req, chat, bound);
                    });
                    continue;
                }
            };
            let hdr = |k: &str, v: &str| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap();
            let mut resp = tiny_http::Response::from_data(r.body).with_status_code(r.status).with_header(hdr("Content-Type", r.ctype));
            for (k, v) in SECURITY_HEADERS {
                resp = resp.with_header(hdr(k, v));
            }
            if url.starts_with("/api/") {
                resp = resp.with_header(hdr("Cache-Control", "no-store"));
            }
            let _ = req.respond(resp);
        }
    }).map_err(|e| format!("no se pudo iniciar el servidor: {e}"))?;
    let stopped = Arc::clone(&stop);
    let dispatcher = std::thread::Builder::new().name("binam-http-dispatch".into()).spawn(move || {
        while !stopped.load(Ordering::Acquire) {
            #[cfg(windows)]
            if let Some((cancel, Some(peer))) = active.lock().unwrap().as_ref() {
                if crate::ai_disconnect::client_closed(bound, *peer) { cancel.cancel(); }
            }
            let request = match s.recv_timeout(Duration::from_millis(250)) {
                Ok(Some(request)) => request,
                Ok(None) => continue,
                Err(_) => break,
            };
            if request.method().as_str() == "POST" && request.url() == "/api/dq/cancel" {
                let status = if !guard || !same_origin(&request, bound.port()) { 403 }
                    else if !authorized(&request, &dispatch_token, &dispatch_cookie) { 401 }
                    else if request.body_length() != Some(0) { 413 }
                    else {
                        if let Some((cancel, _)) = active.lock().unwrap().as_ref() { cancel.cancel(); }
                        204
                    };
                let _ = request.respond(tiny_http::Response::empty(status)
                    .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap()));
                continue;
            }
            match queue.try_send(request) {
                Ok(()) => {}
                Err(std::sync::mpsc::TrySendError::Full(request)) => {
                    let _ = request.respond(tiny_http::Response::empty(503));
                }
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break,
            }
        }
        if let Some((cancel, _)) = active.lock().unwrap().as_ref() { cancel.cancel(); }
    }).map_err(|e| format!("no se pudo iniciar el despachador HTTP: {e}"))?;
    Ok(Handle { server, thread: Some(thread), dispatcher: Some(dispatcher), stop, addr: bound, token })
}

const MAX_BODY: usize = 512 << 20;

fn visual_body_error() -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    let r = crate::scripting::visual_error(400, "Solicitud de visual inválida o superior a 51 MiB.", "", "");
    tiny_http::Response::from_data(r.body)
        .with_status_code(r.status)
        .with_header(tiny_http::Header::from_bytes("Content-Type", r.ctype).unwrap())
        .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap())
}

fn stream_chat(req: tiny_http::Request, chat: crate::ai::Chat, _bound: std::net::SocketAddr) -> io::Result<()> {
    #[cfg(windows)]
    let peer = req.remote_addr().copied();
    let mut writer = req.into_writer();
    // Flush each HTTP chunk. The default tiny_http response buffers small chunks.
    writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nTransfer-Encoding: chunked\r\n")?;
    for (name, value) in SECURITY_HEADERS {
        write!(writer, "{name}: {value}\r\n")?;
    }
    writer.write_all(b"\r\n")?;
    writer.flush()?;

    use std::sync::atomic::{AtomicBool, Ordering};
    struct CancelOnDrop(pq_m::OutboundCancel, Arc<AtomicBool>);
    impl Drop for CancelOnDrop {
        fn drop(&mut self) {
            self.0.cancel();
            self.1.store(true, Ordering::Release);
        }
    }
    let cancel = CancelOnDrop(pq_m::OutboundCancel::default(), Arc::new(AtomicBool::new(false)));
    let upstream = cancel.0.clone();
    let cancelled = cancel.1.clone();
    let (send, receive) = std::sync::mpsc::sync_channel(4);
    let worker_send = send.clone();
    if std::thread::Builder::new().name("binam-ai-provider".into())
        .spawn(move || chat.run(&upstream, || cancelled.load(Ordering::Acquire), |data| worker_send.send(data).is_ok())).is_err()
    {
        let _ = send.send(serde_json::json!({"error": "No se pudo iniciar el proveedor."}));
    }
    drop(send);
    let heartbeat = Duration::from_secs(1);
    #[cfg(windows)]
    let mut next_check = std::time::Instant::now() + heartbeat;
    loop {
        let event = receive.recv_timeout(heartbeat);
        #[cfg(windows)]
        if std::time::Instant::now() >= next_check {
            if peer.is_some_and(|peer| crate::ai_disconnect::client_closed(_bound, peer)) {
                return Ok(());
            }
            next_check = std::time::Instant::now() + heartbeat;
        }
        let frame = match event {
            Ok(value) => format!("data: {value}\n\n"),
            // Detect a closed browser even while the provider is idle.
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => ": espera\n\n".into(),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        write!(writer, "{:x}\r\n{frame}\r\n", frame.len())?;
        writer.flush()?;
    }
    writer.write_all(b"0\r\n\r\n")?;
    writer.flush()
}

/// No framing, no sniffing, no referrer; scripts only from this origin (a injected inline script or an external one does not run),
/// nothing leaves to other hosts (connect/img/form), no plugins. No `'unsafe-eval'`: the app never calls eval/new Function, the
/// Playwright suites run with `bypassCSP: true` (tests/_harness.mjs), and inline script/handlers stay blocked.
pub(crate) const SECURITY_HEADERS: [(&str, &str); 5] = [
    ("X-Content-Type-Options", "nosniff"),
    ("X-Frame-Options", "DENY"),
    ("Referrer-Policy", "no-referrer"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    ("Content-Security-Policy", "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"),
];

/// DNS rebinding / cross-site requests: the Host must be this server, the Origin (when the browser sends one) too, and
/// `Sec-Fetch-Site` (when present) must say the request comes from this origin or from the user typing it (`none`).
fn same_origin(req: &tiny_http::Request, port: u16) -> bool {
    let hdr = |n: &str| req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(n)).map(|h| h.value.as_str().to_string());
    let ok = |host: &str| [format!("127.0.0.1:{port}"), format!("localhost:{port}"), format!("[::1]:{port}")].iter().any(|a| a == host);
    hdr("Host").is_some_and(|h| ok(&h))
        && hdr("Origin").map_or(true, |o| o.strip_prefix("http://").is_some_and(ok))
        && hdr("Sec-Fetch-Site").map_or(true, |s| matches!(s.as_str(), "same-origin" | "none"))
}

/// 256-bit random token from the OS (`getrandom`), hex. `BINAM_SESSION_TOKEN` (32+ chars of `[A-Za-z0-9_-]`) lets a launcher that owns
/// the process environment (the UI test runner) fix it; the variable is read once and never echoed.
fn session_token() -> String {
    if let Ok(t) = std::env::var("BINAM_SESSION_TOKEN") {
        if t.len() >= 32 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return t;
        }
    }
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("el sistema no dio números aleatorios");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Comparison that does not stop at the first difference.
fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// The token comes in the `X-Binam-Token` header (CLI, tests) or in the session cookie of this port (the window).
fn authorized(req: &tiny_http::Request, token: &str, cookie_name: &str) -> bool {
    req.headers().iter().any(|h| {
        let f = h.field.as_str().as_str();
        let v = h.value.as_str();
        (f.eq_ignore_ascii_case("X-Binam-Token") && ct_eq(v.trim(), token))
            || (f.eq_ignore_ascii_case("Cookie") && v.split(';').filter_map(|c| c.trim().split_once('=')).any(|(k, val)| k == cookie_name && ct_eq(val, token)))
    })
}
