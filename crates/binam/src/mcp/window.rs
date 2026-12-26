//! Fase 2 (docs/PLAN-MCP.md §7): la IA trabaja sobre la ventana abierta.
//! El servidor solo lee y valida; los cambios son propuestas que aplica la ventana (nunca se escribe por detrás).

use super::config::Config;
use super::edit::name_of;
use super::protocol::Server as _;
use super::tools::{arg, Fail, Project};
use crate::{ai_proposals, fail, ok, App, Resp};
use serde_json::{json, Value as Json};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(crate) const MAX_BODY: usize = 256 << 10;
const WAIT: Duration = Duration::from_secs(30);
const MAX_REPLY: u64 = 8 << 20;
/// Una propuesta sin recoger vence antes de que el conector deje de esperarla.
const EXPIRES: Duration = Duration::from_secs(25);
const QUEUE: usize = 8;

/// Propuesta que la ventana aún no ha reclamado. Se vuelve a validar al reclamarla.
struct Queued {
    proposal: Json,
    name: String,
    args: Json,
    at: Instant,
}

/// `%APPDATA%\Binam Data\mcp-session.json` (fuera de Windows, `~/.config/Binam Data`).
fn session_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("Binam Data").join("mcp-session.json"))
}

fn write_session(port: u16, token: &str) -> std::io::Result<()> {
    let file = session_file().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(file.parent().expect("tiene carpeta"))?;
    let temporary = file.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&temporary)?.write_all(json!({"port": port, "token": token}).to_string().as_bytes())?;
    std::fs::rename(&temporary, &file)
}

fn read_session() -> Option<(u16, String)> {
    let session: Json = serde_json::from_slice(&std::fs::read(session_file()?).ok()?).ok()?;
    let port = u16::try_from(session["port"].as_u64()?).ok()?;
    let token = session["token"].as_str()?;
    (!token.is_empty() && token.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (port, token.to_string()))
}

/// Estado del lado de la ventana. Apagado al arrancar.
pub(crate) struct Bridge {
    port: u16,
    token: Option<String>,
    project: Option<Project>,
    store: ai_proposals::Store,
    queue: Vec<Queued>,
    /// Cambia al activar, desactivar o abrir otro proyecto: lo entregado antes ya no vale.
    generation: u64,
}

impl Bridge {
    pub fn new(port: u16) -> Self {
        Bridge { port, token: None, project: None, store: Default::default(), queue: Vec::new(), generation: 0 }
    }

    /// Solo el token MCP, y solo mientras está activado.
    pub fn allows(&self, header: &str, equal: impl Fn(&str, &str) -> bool) -> bool {
        self.token.as_deref().is_some_and(|token| equal(header, token))
    }

    /// Las propuestas pendientes eran del proyecto anterior.
    pub fn forget_pending(&mut self) {
        self.generation += 1;
        for queued in std::mem::take(&mut self.queue) {
            self.failed(&queued.proposal["id"], "El informe abierto cambió.");
        }
    }

    fn failed(&self, id: &Json, why: &str) {
        let path = format!("/api/ai/proposals/{}/applied", id.as_str().unwrap_or_default());
        self.store.route("POST", &path, json!({"ok": false, "error": why}).to_string().as_bytes());
    }

    fn expire(&mut self) {
        let (old, live): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue).into_iter().partition(|q| q.at.elapsed() >= EXPIRES);
        self.queue = live;
        for queued in old {
            self.failed(&queued.proposal["id"], "La ventana no lo recogió a tiempo.");
        }
    }

    /// La ventana reclama una propuesta justo antes de aplicarla: se valida contra el modelo vigente, una sola vez.
    fn claim(&mut self, app: &mut App, id: &str) -> Resp {
        self.expire();
        let Some(at) = self.queue.iter().position(|q| q.proposal["id"] == id) else {
            return fail(410, "La propuesta ya no está vigente.");
        };
        let queued = self.queue.remove(at);
        match self.with_project(app, false, |project| project.propose(&queued.name, &queued.args)) {
            Some(Ok((kind, summary, payload))) => ok(json!({"id": id, "kind": kind, "summary": summary, "payload": payload, "generation": self.generation})),
            _ => {
                self.failed(&queued.proposal["id"], "El modelo cambió y el cambio ya no es válido.");
                fail(409, "El modelo cambió y el cambio ya no es válido.")
            }
        }
    }

    /// Presta el proyecto de la ventana a las herramientas y lo devuelve.
    fn with_project<T>(&mut self, app: &mut App, schema_only: bool, run: impl FnOnce(&mut Project) -> T) -> Option<T> {
        let project = self.project.get_or_insert_with(|| {
            Project::new(Config { read: Vec::new(), write: Vec::new(), work: PathBuf::new(), schema_only: false, allow_open: false, hidden: Vec::new() })
        });
        project.config.schema_only = schema_only;
        std::mem::swap(&mut project.app, app);
        project.open = true;
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(project)));
        std::mem::swap(&mut project.app, app);
        project.tools = None; // la ventana puede cambiar el modelo en cualquier momento
        outcome.ok()
    }

    fn set_enabled(&mut self, enabled: bool) -> Result<(), &'static str> {
        if !enabled {
            if let Some(token) = self.token.take() {
                // otra ventana puede haber escrito el suyo encima: ese no se borra
                if read_session().is_some_and(|(_, other)| other == token) {
                    let _ = session_file().map(std::fs::remove_file);
                }
            }
            self.forget_pending();
            self.project = None;
        } else if self.token.is_none() {
            let mut bytes = [0u8; 32];
            getrandom::getrandom(&mut bytes).map_err(|_| "El sistema no dio números aleatorios.")?;
            let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            write_session(self.port, &token).map_err(|_| "No se pudo guardar el archivo de sesión de MCP.")?;
            self.token = Some(token);
            self.generation += 1;
        }
        Ok(())
    }

    /// `/api/ai/mcp*`: rutas de la ventana (sesión normal, nunca el token MCP).
    pub fn window_route(&mut self, app: &mut App, method: &str, path: &str, body: &[u8]) -> Resp {
        match (method, path) {
            ("GET", "/api/ai/mcp") => ok(json!({"enabled": self.token.is_some(), "generation": self.generation})),
            ("PUT", "/api/ai/mcp") => {
                let Some(enabled) = serde_json::from_slice::<Json>(body).ok().and_then(|b| b["enabled"].as_bool()) else {
                    return fail(400, "Falta «enabled».");
                };
                match self.set_enabled(enabled) {
                    Ok(()) => ok(json!({"enabled": enabled})),
                    Err(e) => fail(500, e),
                }
            }
            ("GET", "/api/ai/mcp/pending") => {
                self.expire();
                let proposals: Vec<&Json> = self.queue.iter().map(|q| &q.proposal).collect();
                ok(json!({"proposals": proposals, "generation": self.generation}))
            }
            ("POST", p) if p.starts_with("/api/ai/mcp/claim/") => self.claim(app, &p["/api/ai/mcp/claim/".len()..]),
            _ => match path.strip_prefix("/api/ai/mcp/proposals/") {
                Some(rest) => self.store.route(method, &format!("/api/ai/proposals/{rest}"), body),
                None => fail(404, "Ruta desconocida."),
            },
        }
    }

    /// `/api/mcp/*`: lo único que abre el token MCP.
    pub fn mcp_route(&mut self, app: &mut App, method: &str, path: &str, body: &[u8]) -> Resp {
        match (method, path) {
            ("GET", "/api/mcp/ping") => ok(json!({"ok": true})),
            ("POST", "/api/mcp/call") => {
                let request: Json = serde_json::from_slice(body).unwrap_or(Json::Null);
                let Some(name) = request["name"].as_str() else {
                    return fail(400, "Falta «name».");
                };
                crate::dq::discard_rows(app);
                ok(self.call(app, name, &request["arguments"], request["schema_only"] == true))
            }
            _ => match path.strip_prefix("/api/mcp/result/").filter(|_| method == "GET") {
                Some(id) => match self.store.outcome(id) {
                    Some(outcome) => ok(outcome),
                    None => fail(404, "Propuesta desconocida o vencida."),
                },
                None => fail(404, "Ruta desconocida."),
            },
        }
    }

    fn call(&mut self, app: &mut App, name: &str, args: &Json, schema_only: bool) -> Json {
        self.expire();
        if !matches!(name, "get_schema" | "run_dax") && self.queue.len() >= QUEUE {
            return json!({"error": {"error": "Hay demasiados cambios sin aplicar.", "como_corregir": "Espera a que la ventana los aplique."}});
        }
        // Ok = propuesta para la ventana; Err = respuesta ya cerrada (lectura o fallo)
        let outcome = self.with_project(app, schema_only, |project| match name {
            "get_schema" | "run_dax" => Err(match project.call(name, args, &|| false) {
                Some(Ok(result)) => json!({"result": result}),
                Some(Err(error)) => json!({"error": error}),
                None => json!({"error": {"error": "Herramienta desconocida.", "como_corregir": "Usa get_schema o run_dax."}}),
            }),
            _ => project.propose(name, args).map_err(|e| json!({"error": e.json()})),
        });
        match outcome {
            Some(Ok((kind, summary, payload))) => {
                let proposal = self.store.register(kind, summary, payload);
                let id = proposal["id"].clone();
                self.queue.push(Queued { proposal, name: name.to_string(), args: args.clone(), at: Instant::now() });
                json!({"pending": id})
            }
            Some(Err(reply)) => reply,
            None => json!({"error": {"error": "Fallo interno de Binam Data.", "como_corregir": "Inténtalo de otra forma."}}),
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.set_enabled(false);
    }
}

type Proposal = (&'static str, String, Json);

impl Project {
    /// Valida un cambio sin tocar el proyecto.
    fn propose(&mut self, name: &str, args: &Json) -> Result<Proposal, Fail> {
        if args["replace"] == true {
            return Err(Fail::new("En la ventana no se reemplaza.", "Usa un nombre nuevo; el usuario puede borrar lo anterior."));
        }
        match name {
            "create_measure" => {
                let (table, name, dax, _) = self.check_measure(args, &|| false)?;
                let mut payload = json!({"table": table, "name": name, "dax": dax});
                for (key, max) in [("format_string", 200), ("description", 500)] {
                    if let Some(text) = args[key].as_str().filter(|t| !t.is_empty() && t.len() <= max) {
                        payload[key] = json!(text);
                    }
                }
                Ok(("measure", format!("Medida: {name}"), payload))
            }
            "create_column" => {
                let (table, name, dax) = self.check_new_column(args)?;
                Ok(("column", format!("Columna: {name}"), json!({"table": table, "name": name, "dax": dax})))
            }
            "create_relationship" => {
                let (from, to, active, both) = self.check_relationship(args)?;
                let summary = format!("Relación: {}[{}] → {}[{}]", from.0, from.1, to.0, to.1);
                Ok(("relationship", summary, json!({"from": [from.0, from.1], "to": [to.0, to.1], "active": active, "both": both})))
            }
            "create_page" => {
                let name = name_of(args, "name")?;
                let specs = args["visuals"].as_array().ok_or_else(|| Fail::new("Falta «visuals».", "Envía una lista (puede estar vacía)."))?;
                if specs.len() > 12 {
                    return Err(Fail::new("Máximo 12 visuales por página.", "Reparte en dos páginas."));
                }
                let taken = self.app.report["pages"].as_array().into_iter().flatten()
                    .any(|p| p["name"].as_str().is_some_and(|n| super::edit::same(n, &name)));
                if taken {
                    return Err(Fail::new(format!("Ya existe la página «{name}»."), "Usa otro nombre."));
                }
                let visuals = specs.iter().map(|s| self.window_visual(s)).collect::<Result<Vec<_>, _>>()?;
                Ok(("page", format!("Página: {name}"), json!({"name": name, "visuals": visuals})))
            }
            "add_visual" => {
                let index = self.page_index(arg(args, "page")?)?;
                let mut payload = self.window_visual(args)?;
                payload["page"] = json!(index);
                Ok(("visual", "Visual".to_string(), payload))
            }
            _ => Err(Fail::new("Con la ventana conectada abre y guarda el usuario.", "Pide al usuario que lo haga en Binam Data.")),
        }
    }

    /// El visual validado, con las referencias tal como las entiende la ventana.
    fn window_visual(&self, spec: &Json) -> Result<Json, Fail> {
        let (visual, _, position) = self.visual(spec)?;
        let fields: serde_json::Map<String, Json> = visual["fields"].as_object().into_iter().flatten().map(|(well, items)| {
            let refs: Vec<String> = items.as_array().into_iter().flatten().map(|item| match item["column"].as_str() {
                Some(column) => format!("{}[{column}]", item["table"].as_str().unwrap_or_default()),
                None => format!("[{}]", item["name"].as_str().unwrap_or_default()),
            }).collect();
            (well.clone(), json!(refs))
        }).collect();
        let mut out = json!({"type": visual["type"], "title": visual["format"]["title"]["text"], "fields": fields});
        if position.is_some() {
            out["position"] = spec["position"].clone();
        }
        Ok(out)
    }
}

/// Conexión de `binam-data-mcp` con la ventana: solo `127.0.0.1`.
pub(crate) struct Window {
    port: u16,
    token: String,
}

impl Window {
    pub fn connect() -> Result<Window, Fail> {
        let fail = || Fail::new(
            "No hay ninguna ventana de Binam Data que permita MCP.",
            "Pide al usuario que abra Binam Data y active Opciones > Asistente IA > «Permitir que tu IA trabaje en esta ventana (MCP)».",
        );
        let (port, token) = read_session().ok_or_else(fail)?;
        let window = Window { port, token };
        // un archivo huérfano no responde con ese token
        window.http("GET", "/api/mcp/ping", "").filter(|r| r["ok"] == true).ok_or_else(fail)?;
        Ok(window)
    }

    /// HTTP/1.0: la respuesta llega entera y el servidor cierra.
    fn http(&self, method: &str, path: &str, body: &str) -> Option<Json> {
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut stream = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(2)).ok()?;
        stream.set_read_timeout(Some(WAIT)).ok()?;
        stream.set_write_timeout(Some(WAIT)).ok()?;
        write!(
            stream,
            "{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{}\r\nX-Binam-Token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port, self.token, body.len()
        ).ok()?;
        let mut reply = Vec::new();
        stream.take(MAX_REPLY).read_to_end(&mut reply).ok()?;
        let start = reply.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
        if reply.get(9..12) != Some(b"200") {
            return None;
        }
        serde_json::from_slice(&reply[start..]).ok()
    }

    pub fn call(&self, name: &str, args: &Json, schema_only: bool, cancelled: &dyn Fn() -> bool) -> Result<Json, Json> {
        let lost = || Fail::new("Se perdió la conexión con la ventana.", "Comprueba que Binam Data sigue abierto con MCP activado y usa connect_window.").json();
        let body = json!({"name": name, "arguments": args, "schema_only": schema_only}).to_string();
        let reply = self.http("POST", "/api/mcp/call", &body).ok_or_else(lost)?;
        if let Some(error) = reply.get("error") {
            return Err(error.clone());
        }
        let Some(id) = reply["pending"].as_str() else {
            return Ok(reply["result"].clone());
        };
        let until = Instant::now() + WAIT;
        while Instant::now() < until && !cancelled() {
            std::thread::sleep(Duration::from_millis(300));
            let outcome = self.http("GET", &format!("/api/mcp/result/{id}"), "").ok_or_else(lost)?;
            match outcome["status"].as_str() {
                Some("applied") => return Ok(json!({"aplicado": true, "deshacer": "El usuario puede deshacerlo con Ctrl+Z."})),
                Some("failed") => return Err(Fail::new(
                    format!("La ventana no pudo aplicarlo: {}", outcome["error"].as_str().unwrap_or("sin detalle")),
                    "Revisa get_schema y corrige la petición.",
                ).json()),
                Some("discarded") => return Err(Fail::new("El usuario lo descartó.", "Pregunta antes de repetirlo.").json()),
                _ => {}
            }
        }
        Ok(json!({"aplicado": false, "aviso": "La ventana todavía no lo ha aplicado; comprueba con get_schema antes de repetirlo."}))
    }
}
