//! MCP por stdio: una linea JSON por mensaje. Habla `2026-07-28` (sin `initialize`) y `2025-11-25`.

use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};

pub(crate) const MODERN: &str = "2026-07-28";
pub(crate) const LEGACY: &str = "2025-11-25";
const MAX_LINE: usize = 4 << 20;
/// Lo que puede esperar en cola mientras una herramienta trabaja.
const MAX_QUEUED: usize = 8 << 20;
const MAX_WAITING: usize = 64;
const MAX_ID: usize = 256;
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPS_KEY: &str = "io.modelcontextprotocol/clientCapabilities";

/// Lo que ejecuta las herramientas.
pub(crate) trait Server {
    fn instructions(&self) -> &str;
    fn definitions(&self) -> Vec<Value>;
    /// `None` = herramienta desconocida; `Ok` = resultado; `Err` = fallo explicado (`isError`).
    fn call(&mut self, name: &str, args: &Value, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Result<Value, Value>>;
}

enum Line {
    Message(Value),
    Bad(&'static str),
    /// Peticion descartada por cola llena; solo se guarda su id.
    Busy(Value),
    /// Ya no se puede ni rechazar: se cierra la sesion para que el cliente vea fallar lo pendiente.
    Close,
}

/// Devuelve el mensaje y los bytes que ocupa.
fn read_line(input: &mut impl BufRead) -> Option<(Line, usize)> {
    let mut buf = Vec::new();
    let mut long = false;
    loop {
        let chunk = input.fill_buf().ok()?;
        if chunk.is_empty() {
            if buf.is_empty() && !long {
                return None;
            }
            break;
        }
        let end = chunk.iter().position(|b| *b == b'\n');
        let take = end.map_or(chunk.len(), |i| i + 1);
        if !long && buf.len() + take <= MAX_LINE {
            buf.extend_from_slice(&chunk[..take]);
        } else {
            long = true;
        }
        input.consume(take);
        if end.is_some() {
            break;
        }
    }
    if long {
        return Some((Line::Bad("Línea demasiado grande."), 0));
    }
    let text = String::from_utf8_lossy(&buf);
    if text.trim().is_empty() {
        return Some((Line::Message(Value::Null), 0));
    }
    Some((serde_json::from_str(text.trim()).map_or(Line::Bad("JSON no válido."), Line::Message), buf.len()))
}

fn error(id: &Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

fn server_info() -> Value {
    json!({"name": "binam-data", "version": env!("CARGO_PKG_VERSION")})
}

struct Session {
    legacy: bool,
}

impl Session {
    fn handle(&mut self, server: &mut dyn Server, message: &Value, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Value> {
        let id = message.get("id")?; // notificaciones: sin respuesta
        let method = message.get("method").and_then(Value::as_str);
        let (Some(method), true) = (method, id.is_string() || id.is_number()) else {
            // una respuesta del cliente no se contesta
            return message.get("result").is_none().then(|| error(&Value::Null, -32600, "Petición no válida.", None));
        };
        let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
        let meta = &params["_meta"];
        let version = meta[VERSION_KEY].as_str();
        if let Some(version) = version {
            if version != MODERN {
                let data = json!({"supported": [MODERN, LEGACY], "requested": version});
                return Some(error(id, -32022, "Versión de protocolo no admitida.", Some(data)));
            }
        }
        if matches!(method, "server/discover" | "tools/list" | "tools/call")
            && !self.legacy
            && (version.is_none() || !meta[CAPS_KEY].is_object())
        {
            return Some(error(id, -32602, "Faltan los campos obligatorios de _meta.", None));
        }
        let modern = version.is_some();
        let mut result = match method {
            "initialize" => {
                self.legacy = true;
                json!({"protocolVersion": LEGACY, "capabilities": {"tools": {}},
                    "serverInfo": server_info(), "instructions": server.instructions()})
            }
            "ping" => json!({}),
            "server/discover" => json!({"supportedVersions": [MODERN, LEGACY], "capabilities": {"tools": {}},
                "instructions": server.instructions(), "_meta": {"io.modelcontextprotocol/serverInfo": server_info()}}),
            "tools/list" => json!({"tools": server.definitions()}),
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return Some(error(id, -32602, "Falta el nombre de la herramienta.", None));
                };
                let args = match &params["arguments"] {
                    Value::Null => json!({}),
                    other => other.clone(),
                };
                match server.call(name, &args, cancelled) {
                    None => return Some(error(id, -32602, "Herramienta desconocida.", None)),
                    Some(outcome) => {
                        let (mut value, failed) = match outcome {
                            Ok(value) => (value, false),
                            Err(value) => (value, true),
                        };
                        if super::idioma::english() {
                            super::idioma::traducir(&mut value);
                        }
                        json!({"content": [{"type": "text", "text": value.to_string()}],
                            "structuredContent": value, "isError": failed})
                    }
                }
            }
            _ => return Some(error(id, -32601, "Método desconocido.", None)),
        };
        if modern {
            result["resultType"] = json!("complete");
            if matches!(method, "server/discover" | "tools/list") {
                result["ttlMs"] = json!(3_600_000);
                result["cacheScope"] = json!("private");
            }
        }
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }
}

/// Atiende de una en una hasta que se cierra la entrada. Las cancelaciones se leen aparte para que lleguen
/// mientras una herramienta trabaja.
pub(crate) fn run(server: &mut dyn Server, input: impl BufRead + Send + 'static, mut output: impl Write) {
    let cancelled: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = cancelled.clone();
    // el lector nunca se bloquea (detras pueden venir cancelaciones): la cola se limita en mensajes y bytes
    let (send, receive) = mpsc::channel::<(Line, usize)>();
    let waiting = Arc::new(AtomicUsize::new(0));
    let queued = Arc::new(AtomicUsize::new(0));
    let (count, bytes) = (waiting.clone(), queued.clone());
    std::thread::spawn(move || {
        let mut input = input;
        while let Some((mut line, mut size)) = read_line(&mut input) {
            if let Line::Message(m) = &line {
                if m["method"] == "notifications/cancelled" {
                    let id = &m["params"]["requestId"];
                    if id.to_string().len() <= MAX_ID {
                        let mut seen = seen.lock().unwrap();
                        if seen.len() == 256 {
                            seen.remove(0);
                        }
                        seen.push(id.clone());
                    }
                    continue;
                }
            }
            let ahead = count.load(Ordering::SeqCst);
            if ahead >= MAX_WAITING || (ahead > 0 && bytes.load(Ordering::SeqCst) + size > MAX_QUEUED) {
                // solo una peticion espera respuesta; lo demas se puede descartar
                let id = match &line {
                    Line::Message(m) if m.get("method").is_some() => match m.get("id") {
                        Some(id) => id.clone(),
                        None => continue,
                    },
                    _ => continue,
                };
                // los rechazos tambien esperan turno de escritura: su cupo y el tamaño del id estan limitados
                if ahead >= MAX_WAITING * 4 || id.to_string().len() > MAX_ID {
                    count.fetch_add(1, Ordering::SeqCst);
                    let _ = send.send((Line::Close, 0));
                    break;
                }
                (line, size) = (Line::Busy(id), 0);
            }
            count.fetch_add(1, Ordering::SeqCst);
            bytes.fetch_add(size, Ordering::SeqCst);
            if send.send((line, size)).is_err() {
                break;
            }
        }
    });
    let mut session = Session { legacy: false };
    for (line, size) in receive {
        waiting.fetch_sub(1, Ordering::SeqCst);
        queued.fetch_sub(size, Ordering::SeqCst);
        let reply = match line {
            Line::Close => {
                eprintln!("{}", super::idioma::t("binam-data-mcp: demasiadas peticiones pendientes; se cierra la sesión."));
                break;
            }
            Line::Bad(why) => Some(error(&Value::Null, -32700, why, None)),
            Line::Busy(id) => Some(error(&id, -32000, "Servidor ocupado: repite la petición más tarde.", None)),
            Line::Message(Value::Null) => None,
            Line::Message(message) => {
                let id = message["id"].clone();
                let is_cancelled = || !id.is_null() && cancelled.lock().unwrap().contains(&id);
                if is_cancelled() {
                    None
                } else {
                    let reply = session.handle(server, &message, &is_cancelled);
                    reply.filter(|_| !is_cancelled())
                }
            }
        };
        if let Some(mut reply) = reply {
            if super::idioma::english() {
                super::idioma::traducir(&mut reply);
            }
            if writeln!(output, "{reply}").and_then(|()| output.flush()).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Slow;
    impl Server for Slow {
        fn instructions(&self) -> &str {
            ""
        }
        fn definitions(&self) -> Vec<Value> {
            std::thread::sleep(std::time::Duration::from_millis(300));
            Vec::new()
        }
        fn call(&mut self, _: &str, _: &Value, _: &(dyn Fn() -> bool + Sync)) -> Option<Result<Value, Value>> {
            None
        }
    }

    #[test]
    fn a_full_queue_answers_busy_and_keeps_reading() {
        let line = |id: u32| format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"tools/list\"}}\n");
        // con `initialize` la sesion no exige _meta; la primera lista tarda y las demas esperan
        let mut input = "{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"initialize\"}\n".to_string();
        input.extend((1..=100).map(line));
        let mut output = Vec::new();
        run(&mut Slow, std::io::Cursor::new(input), &mut output);
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("-32000"), "{text}");
    }

    #[test]
    fn a_request_that_cannot_be_refused_closes_the_session() {
        let line = |id: &str| format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"tools/list\"}}\n");
        let mut input = "{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"initialize\"}\n".to_string();
        input.extend((1..=70).map(|i| line(&i.to_string())));
        input.push_str(&line(&format!("\"{}\"", "x".repeat(MAX_ID))));
        input.push_str(&line("999"));
        let mut output = Vec::new();
        run(&mut Slow, std::io::Cursor::new(input), &mut output);
        let text = String::from_utf8(output).unwrap();
        assert!(!text.contains("\"id\":999"), "{text}");
    }
}
