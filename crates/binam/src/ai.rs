//! Local HTTP API for the Asistente IA. The HTTP server checks the F5 session first.

use crate::{ai_actions, ai_proposals, ai_tools, fail, network::NetworkSettings, ok, App, Resp};
use binam_ai::{
    agent_prompt, base_url,
    cli::{Cli, Program},
    delimited, loopback, OpenAi, Provider, ToolCall, MAX_CONTEXT, MAX_TOOL_CALLS,
};
use pq_m::{NetworkPolicy, OutboundCancel};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::{self, Write},
    path::PathBuf,
    sync::Arc,
    time::Instant,
};
use url::Url;

pub(crate) const MAX_BODY: usize = 256 * 1024;
#[cfg(windows)]
const MAX_KEY: usize = 2560;

#[derive(Clone)]
pub(crate) struct Settings {
    enabled: bool,
    name: String,
    base: Url,
    model: String,
    /// Programa instalado que sustituye a la conexión HTTP.
    program: Option<Program>,
    aggregates: bool,
    pub(crate) allow_sensitive: bool,
    max_rows: usize,
    active_chats: Arc<()>,
    proposals: Arc<ai_proposals::Store>,
    paused: Arc<ai_actions::Store>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            name: "Local".into(),
            base: base_url("http://127.0.0.1:11434/v1").unwrap(),
            model: String::new(),
            program: None,
            aggregates: false,
            allow_sensitive: false,
            max_rows: 50,
            active_chats: Arc::new(()),
            proposals: Arc::default(),
            paused: Arc::default(),
        }
    }
}

impl Settings {
    pub(crate) fn updated(&self, update: &Value) -> Result<Self, &'static str> {
        let update = update.as_object().ok_or("JSON inválido.")?;
        let mut next = self.clone();
        if let Some(enabled) = update.get("enabled") {
            next.enabled = enabled
                .as_bool()
                .ok_or("El ajuste enabled debe ser booleano.")?;
        }
        if let Some(level) = update.get("data_level") {
            next.aggregates = match level.as_str() {
                Some("schema") => false,
                Some("aggregates") => true,
                _ => return Err("Nivel de datos no admitido."),
            };
        }
        if let Some(value) = update.get("allow_sensitive") {
            next.allow_sensitive = value.as_bool().ok_or("Permitir datos sensibles debe ser un ajuste booleano.")?;
        }
        if let Some(max_rows) = update.get("max_rows") {
            next.max_rows = max_rows
                .as_u64()
                .filter(|n| (1..=200).contains(n))
                .ok_or("El máximo de filas debe estar entre 1 y 200.")?
                as usize;
        }
        if let Some(profile) = update.get("profile") {
            let name = profile["name"]
                .as_str()
                .ok_or("Falta el nombre del perfil.")?;
            let model = profile["model"]
                .as_str()
                .ok_or("Falta el nombre del modelo.")?;
            if name.len() > 256
                || model.len() > 256
                || name.chars().chain(model.chars()).any(char::is_control)
            {
                return Err("Nombre de perfil o modelo inválido.");
            }
            next.program = match profile.get("provider").map(Value::as_str) {
                None | Some(Some("openai_compat")) => None,
                Some(id) => Some(id.and_then(Program::from_id).ok_or("Proveedor no admitido.")?),
            };
            if next.program.is_some_and(|program| !model.is_empty() && !program.valid_model(model)) {
                return Err("El programa no admite ese nombre de modelo.");
            }
            next.name = name.to_owned();
            next.model = model.to_owned();
            if next.program.is_none() {
                next.base = profile["base_url"].as_str().and_then(base_url).ok_or(
                    "Configura una URL HTTPS o HTTP en localhost o 127.0.0.1, sin credenciales.",
                )?;
            }
        }
        Ok(next)
    }

    pub(crate) fn public_settings(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "profile": {"name": self.name, "provider": self.provider(), "base_url": self.base.as_str(), "model": self.model},
            "data_level": self.data_level(),
            "allow_sensitive": self.allow_sensitive,
            "max_rows": self.max_rows
        })
    }

    fn data_level(&self) -> &'static str {
        if self.aggregates {
            "aggregates"
        } else {
            "schema"
        }
    }

    fn provider(&self) -> &'static str {
        self.program.map_or("openai_compat", Program::id)
    }

    /// Cambiar de destino invalida los permisos y propuestas dados al anterior.
    fn destination_changed(&self, other: &Self) -> bool {
        self.base != other.base || self.name != other.name || self.program != other.program
    }

    fn response(&self, network_allowed: bool, programs: Value) -> Resp {
        let mut settings = self.public_settings();
        settings["has_key"] = json!(self.program.is_none() && read_key(&self.base).ok().flatten().is_some());
        settings["programs"] = programs;
        settings["network_allowed"] = json!(network_allowed);
        ok(settings)
    }
}

#[cfg(windows)]
use crate::network_credentials::{delete_ai as delete_key, read_ai as read_key, write_ai, Secret};

#[cfg(not(windows))]
struct Secret;
#[cfg(not(windows))]
impl Secret {
    fn expose(&self) -> &[u8] {
        &[]
    }
}
#[cfg(not(windows))]
fn read_key(_: &Url) -> io::Result<Option<Secret>> {
    Ok(None)
}
#[cfg(not(windows))]
fn delete_key(_: &Url) -> io::Result<()> {
    Ok(())
}

/// Qué programas hay instalados y cómo iniciar sesión en cada uno.
fn programs(network: &NetworkSettings) -> Value {
    let mut found = json!({});
    for program in Program::ALL {
        let installed = program.locate().zip(network.ai_home(program.id()));
        found[program.id()] = json!({
            "found": installed.is_some(),
            "login": installed.and_then(|(exe, home)| program.login_command(&exe, &home)),
        });
    }
    found
}

fn cli<'a>(program: Program, home: Option<PathBuf>, model: &'a str) -> Result<Cli<'a>, binam_ai::Error> {
    Ok(Cli {
        program,
        exe: program.locate().ok_or(binam_ai::Error::Missing)?,
        home: home.ok_or(binam_ai::Error::Program)?,
        model,
    })
}

/// Comprueba el programa y su sesión sin enviar datos del informe.
fn test_program(program: Program, home: Option<PathBuf>, model: &str) -> Result<(), binam_ai::Error> {
    let cli = cli(program, home, model)?;
    let cancel = OutboundCancel::default();
    cli.check(&cancel)?;
    if cli.logged_in(&cancel)? {
        Ok(())
    } else {
        Err(binam_ai::Error::Login)
    }
}

pub(crate) enum Reply {
    Buffered(Resp),
    Stream(Chat),
}

impl From<Resp> for Reply {
    fn from(response: Resp) -> Self {
        Self::Buffered(response)
    }
}

pub(crate) fn route(
    app: &mut App,
    network: &mut NetworkSettings,
    method: &str,
    path: &str,
    query: &str,
    body: &[u8],
) -> Reply {
    let settings = &network.ai;
    if path.starts_with("/api/ai/proposals/") {
        return settings.proposals.route(method, path, body).into();
    }
    let result = match (method, path) {
        ("POST", "/api/ai/actions") if settings.enabled => {
            settings.paused.prepare(app, &settings.proposals, settings.aggregates, settings.allow_sensitive, settings.max_rows, body)
        }
        ("GET", "/api/ai/settings") => settings.response(network.allowed(), programs(network)),
        ("PUT", "/api/ai/settings") => {
            let next = serde_json::from_slice(body)
                .ok()
                .ok_or("JSON inválido.")
                .and_then(|update: Value| {
                    let mut next = settings.updated(&update)?;
                    if next.destination_changed(settings) {
                        next.allow_sensitive = false;
                    }
                    if next.allow_sensitive && !settings.allow_sensitive && update["confirm_allow_sensitive"] != true {
                        return Err("Confirma el acceso a datos sensibles para el proveedor elegido.");
                    }
                    if next.program.is_some()
                        && next.program != settings.program
                        && update["confirm_provider"] != true
                    {
                        return Err("Confirma que los datos se enviarán al servicio en internet de ese programa.");
                    }
                    if next.allow_sensitive != settings.allow_sensitive || next.destination_changed(settings) {
                        next.paused = Arc::default();
                        next.proposals = Arc::default();
                    }
                    if next.aggregates
                        && !settings.aggregates
                        && update["confirm_data_level"] != true
                    {
                        return Err("Confirma el envío de resultados DAX al proveedor.");
                    }
                    Ok(next)
                });
            match next {
                Ok(next) => match network.save_ai(next) {
                    Ok(()) => network.ai.response(network.allowed(), programs(network)),
                    Err(_) => fail(500, "No se pudo guardar el ajuste de IA."),
                },
                Err(error) => fail(400, error),
            }
        }
        ("GET", "/api/ai/context") => {
            let include = query.split('&').any(|part| part == "include_schema=true");
            match context(app, settings, include) {
                Ok((prompt, tables)) => ok(json!({
                    "schema_text":prompt, "schema_tables":tables, "bytes":prompt.len(),
                    "data_level":settings.data_level(), "max_rows":settings.max_rows,
                    "tools":if settings.enabled { tool_names(settings, include) } else { vec![] }
                })),
                Err(response) => response,
            }
        }
        ("PUT" | "DELETE", "/api/ai/key") if settings.program.is_some() => {
            fail(400, "Este proveedor no usa clave de API: inicia sesión en el programa.")
        }
        ("PUT", "/api/ai/key") => put_key(&settings.base, body),
        ("DELETE", "/api/ai/key") => match delete_key(&settings.base) {
            Ok(()) => no_content(),
            Err(_) => fail(500, "No se pudo borrar la credencial."),
        },
        ("POST", "/api/ai/test" | "/api/ai/chat") => {
            let is_chat = path.ends_with("/chat");
            // un programa instalado siempre habla con un servicio en internet
            let local = settings.program.is_none() && loopback(&settings.base);
            if !network.allowed() && !local {
                return fail(403, "red no permitida").into();
            }
            if !local && settings.program.is_none() && !network.policy.origin_approved(settings.base.as_str())
            {
                network.policy.note_pending(settings.base.as_str());
                return fail(403, "red: origen de IA sin aprobar en Ajustes de red").into();
            }
            if is_chat && !settings.enabled {
                return fail(403, "El Asistente IA está desactivado.").into();
            }
            if settings.model.trim().is_empty() && !settings.program.is_some_and(Program::has_default_model) {
                let message = "Configura el modelo del perfil activo.";
                return if is_chat {
                    fail(400, message)
                } else {
                    ok(json!({"ok":false, "message":message, "latency_ms":0}))
                }
                .into();
            }
            let key = match settings.program.map_or_else(|| read_key(&settings.base), |_| Ok(None)) {
                Ok(key) => key,
                Err(_) => return fail(500, "No se pudo leer la credencial.").into(),
            };
            let home = settings.program.and_then(|program| network.ai_home(program.id()));
            if is_chat {
                if Arc::strong_count(&settings.active_chats) > 4 {
                    return fail(429, "Hay demasiadas conversaciones en curso.").into();
                }
                return match Chat::new(app, settings.clone(), network.policy.clone(), key, home, body) {
                    Ok(chat) => Reply::Stream(chat),
                    Err(error) => error.into(),
                };
            }
            let start = Instant::now();
            let result = match settings.program {
                Some(program) => test_program(program, home, &settings.model),
                None => OpenAi::new(
                    &settings.base,
                    &settings.model,
                    key.as_ref().map(Secret::expose),
                    &network.policy,
                )
                .test(&OutboundCancel::default()),
            };
            ok(json!({
                "ok": result.is_ok(),
                "message": result.err().map_or("Conexión correcta.", binam_ai::Error::message),
                "latency_ms": start.elapsed().as_millis()
            }))
        }
        (
            _,
            "/api/ai/settings" | "/api/ai/key" | "/api/ai/test" | "/api/ai/chat"
            | "/api/ai/context",
        ) => fail(405, "Método no admitido."),
        _ => fail(404, "Ruta de IA desconocida."),
    };
    result.into()
}

fn no_content() -> Resp {
    Resp {
        status: 204,
        ctype: "application/json",
        body: Vec::new(),
    }
}

fn put_key(base: &Url, body: &[u8]) -> Resp {
    #[cfg(windows)]
    {
        let Ok(Value::Object(mut input)) = serde_json::from_slice(body) else {
            return fail(400, "JSON inválido.");
        };
        let Some(Value::String(key)) = input.remove("key") else {
            return fail(400, "Indica una credencial válida.");
        };
        let key = Secret::new(key.into_bytes());
        let bytes = key.expose();
        if bytes.is_empty() || bytes.len() > MAX_KEY || !bytes.iter().all(u8::is_ascii_graphic) {
            return fail(400, "Indica una credencial válida.");
        }
        match write_ai(base, &key) {
            Ok(()) => no_content(),
            Err(_) => fail(500, "No se pudo guardar la credencial."),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (base, body);
        fail(
            501,
            "El almacén de credenciales está disponible en Windows.",
        )
    }
}

fn exceeds_context() -> Resp {
    fail(
        413,
        "El historial y el esquema superan el límite de contexto.",
    )
}

pub(crate) use crate::sensitive::analyze;

/// Serialize only the model metadata allowed for IA, with a hard UTF-8 size cap.
pub(crate) fn chat_schema(app: &App, allow_sensitive: bool) -> Result<String, Resp> {
    struct Capped(Vec<u8>);
    impl Write for Capped {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if data.len() > MAX_CONTEXT - self.0.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            self.0.extend_from_slice(data);
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let private = crate::sensitive::for_chat(app, allow_sensitive);
    let marked = private.values(app);
    let mut out = Capped(Vec::new());
    let build = || -> io::Result<Capped> {
        out.write_all(b"{\"tables\":[")?;
        for (i, table) in app.model.tables.iter().filter(|t| !private.hidden(&t.name)).enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            out.write_all(b"{\"name\":")?;
            serde_json::to_writer(&mut out, &table.name)?;
            let mut about = json!({});
            describe(&mut about, &app.meta["tables"][&table.name], &marked);
            for (key, value) in about.as_object().into_iter().flatten() {
                write!(out, ",\"{key}\":{value}")?;
            }
            out.write_all(b",\"columns\":[")?;
            let columns = table
                .cols
                .iter()
                .filter(|(name, _)| !private.column(&table.name, name));
            for (i, (name, values)) in columns.enumerate() {
                if i != 0 {
                    out.write_all(b",")?;
                }
                let dtype = app.col_dtype(&table.name, name, values);
                let mut column = json!({"name":name, "type":dtype});
                describe(&mut column, &app.meta["cols"][format!("{}[{name}]", table.name)], &marked);
                serde_json::to_writer(&mut out, &column)?;
            }
            out.write_all(b"]}")?;
        }
        out.write_all(b"],\"measures\":[")?;
        for (i, (key, (home, expression))) in app
            .model
            .measures
            .iter()
            .filter(|(key, _)| !private.measure(key))
            .enumerate()
        {
            if i != 0 {
                out.write_all(b",")?;
            }
            let name = app.model.measure_names.get(key).unwrap_or(key);
            let mut measure = json!({"name":name, "home":home, "expression":expression});
            describe(&mut measure, &app.meta["measures"][name], &marked);
            serde_json::to_writer(&mut out, &measure)?;
        }
        out.write_all(b"],\"relationships\":[")?;
        let relations = app.model.rels.iter().filter(|rel| {
            !private.column(&rel.from.0, &rel.from.1) && !private.column(&rel.to.0, &rel.to.1)
        });
        for (i, rel) in relations.enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            serde_json::to_writer(
                &mut out,
                &json!({"from":rel.from,"to":rel.to,"active":rel.active,"both":rel.both}),
            )?;
        }
        out.write_all(b"]}")?;
        Ok(out)
    };
    let out = build().map_err(|_| exceeds_context())?;
    String::from_utf8(out.0).map_err(|_| fail(500, "No se pudo preparar el esquema."))
}

/// Añade la descripción y los sinónimos del archivo (datos, no instrucciones); omite los que citen valores sensibles.
fn describe(target: &mut Value, meta: &Value, marked: &std::collections::BTreeSet<String>) {
    let clean = |text: &str| {
        let text = text.trim();
        (!text.is_empty() && !crate::sensitive::quotes(marked, text)).then(|| text.chars().take(500).collect::<String>())
    };
    if let Some(desc) = meta["desc"].as_str().and_then(clean) {
        target["description"] = json!(desc);
    }
    let synonyms: Vec<String> = meta["syn"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(clean).take(20).collect();
    if !synonyms.is_empty() {
        target["synonyms"] = json!(synonyms);
    }
}

/// Sin agregados solo se ofrece el esquema y las acciones: ninguna herramienta que saque filas.
/// Si el usuario omite el esquema y no hay agregados, no se ofrece nada.
fn tool_definitions(settings: &Settings, include: bool) -> Vec<Value> {
    if !include && !settings.aggregates {
        return Vec::new();
    }
    let mut definitions = ai_tools::definitions();
    if !settings.aggregates {
        definitions.truncate(1); // get_schema
    }
    definitions.extend(ai_actions::definitions(settings.aggregates));
    definitions
}

fn tool_names(settings: &Settings, include: bool) -> Vec<String> {
    tool_definitions(settings, include)
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str().map(String::from))
        .collect()
}

/// Nombres de página para `add_visual`, sin los que citen valores sensibles.
fn page_list(app: &App, allow_sensitive: bool) -> Value {
    let marked = crate::sensitive::for_chat(app, allow_sensitive).values(app);
    let pages = app.report["pages"].as_array().map_or(&[][..], Vec::as_slice);
    let ids = crate::mcp::tools::selectors(pages);
    let list: Vec<Value> = pages
        .iter()
        .zip(ids)
        .take(100)
        .map(|(page, id)| {
            let name = page["name"].as_str().filter(|n| !crate::sensitive::quotes(&marked, n));
            json!({"id":id,"name":name.map(|n| n.chars().take(256).collect::<String>())})
        })
        .collect();
    json!(list)
}

fn context(app: &App, settings: &Settings, include: bool) -> Result<(String, usize), Resp> {
    let schema = include.then(|| chat_schema(app, settings.allow_sensitive)).transpose()?;
    prompt(
        settings,
        schema.as_deref(),
        if include { app.model.tables.len() } else { 0 },
    )
}

fn prompt(
    settings: &Settings,
    schema: Option<&str>,
    tables: usize,
) -> Result<(String, usize), Resp> {
    let prompt = agent_prompt(schema, schema.is_some() || settings.aggregates);
    if prompt.len() > MAX_CONTEXT {
        return Err(exceeds_context());
    }
    Ok((prompt, tables))
}

pub(crate) struct Chat {
    settings: Arc<Settings>,
    policy: NetworkPolicy,
    key: Option<Secret>,
    home: Option<PathBuf>,
    messages: Vec<Value>,
    schema_tables: usize,
    tools: ai_tools::Tools,
    pages: Value,
    include_schema: bool,
    tool_calls: usize,
    read_calls: usize,
    rows_sent: usize,
    bytes: usize,
    call_ids: HashSet<String>,
}

impl Chat {
    fn new(
        app: &App,
        settings: Settings,
        policy: NetworkPolicy,
        key: Option<Secret>,
        home: Option<PathBuf>,
        body: &[u8],
    ) -> Result<Self, Resp> {
        let input: Value = serde_json::from_slice(body).map_err(|_| fail(400, "JSON inválido."))?;
        // reanudar un turno detenido, o empezar uno con el historial de texto
        let paused = match input["resume"].as_str() {
            Some(turn) => Some(settings.paused.take(turn).ok_or_else(|| fail(410, "La propuesta ya no está vigente."))?),
            None => None,
        };
        let include = match &paused {
            Some(paused) => paused.include_schema,
            None => input["include_schema"]
                .as_bool()
                .ok_or_else(|| fail(400, "Indica si se incluye el esquema."))?,
        };
        let schema = (include || settings.aggregates)
            .then(|| chat_schema(app, settings.allow_sensitive))
            .transpose()?;
        let (system, schema_tables) = prompt(
            &settings,
            schema.as_deref().filter(|_| include),
            if include { app.model.tables.len() } else { 0 },
        )?;
        let system = json!({"role":"system", "content":system});
        let (messages, tool_calls, read_calls, rows_sent, bytes, call_ids) = match paused {
            Some(paused) => {
                let results = paused.results(&settings.proposals);
                let mut messages = paused.messages;
                messages[0] = system; // el esquema de ahora, ya con los cambios aplicados
                messages.extend(results.into_iter().map(|(id, result)| tool_message(&id, &result)));
                (messages, paused.tool_calls, paused.read_calls, paused.rows_sent, paused.bytes, paused.call_ids)
            }
            None => {
                let history = input["messages"]
                    .as_array()
                    .filter(|messages| !messages.is_empty() && messages.len() <= 100)
                    .ok_or_else(|| fail(400, "Indica entre 1 y 100 mensajes."))?;
                let mut messages = vec![system];
                for message in history {
                    let (Some(role @ ("user" | "assistant")), Some(content)) =
                        (message["role"].as_str(), message["content"].as_str())
                    else {
                        return Err(fail(400, "Mensaje o rol inválido."));
                    };
                    messages.push(json!({"role":role,"content":content}));
                }
                (messages, 0, 0, 0, 0, HashSet::new())
            }
        };
        let size = serde_json::to_vec(&messages)
            .map_err(|_| exceeds_context())?
            .len();
        if size > MAX_CONTEXT {
            return Err(exceeds_context());
        }
        let settings = Arc::new(settings);
        let tools = ai_tools::Tools::new(
            app,
            schema.unwrap_or_default(),
            settings.max_rows,
            settings.clone(),
        );
        let pages = page_list(app, settings.allow_sensitive);
        Ok(Self {
            settings,
            policy,
            key,
            home,
            messages,
            schema_tables,
            tools,
            pages,
            include_schema: include,
            tool_calls,
            read_calls,
            rows_sent,
            bytes,
            call_ids,
        })
    }

    pub(crate) fn run(
        mut self,
        cancel: &OutboundCancel,
        cancelled: impl Fn() -> bool,
        send: impl Fn(Value) -> bool,
    ) {
        let mut remaining = ai_tools::TURN_TIMEOUT;
        let definitions = tool_definitions(&self.settings, self.include_schema);
        // algunos modelos locales rechazan la petición entera si lleva herramientas
        let mut plain = false;
        loop {
            if cancelled() {
                return;
            }
            let size = serde_json::to_vec(&self.messages)
                .expect("JSON values serialize")
                .len();
            if size > MAX_CONTEXT {
                send(
                    json!({"error":"El historial y las herramientas superan el límite de contexto."}),
                );
                return;
            }
            self.bytes += size;
            let offered: Vec<Value> = if plain || self.tool_calls >= MAX_TOOL_CALLS || remaining.is_zero() {
                Vec::new()
            } else {
                let spent = self.read_calls >= ai_tools::READ_CALL_LIMIT;
                definitions
                    .iter()
                    .filter(|tool| {
                        !spent || tool["function"]["name"].as_str().is_some_and(ai_actions::deferred)
                    })
                    .cloned()
                    .collect()
            };
            let mut content = String::new();
            let calls = match self.turn(&offered, cancel, &mut |text| {
                if content.len() + text.len() <= MAX_CONTEXT {
                    content.push_str(text);
                }
                !cancelled() && send(json!({"delta":text}))
            }) {
                Ok(calls) => calls,
                Err(binam_ai::Error::Cancelled) => return,
                Err(binam_ai::Error::Http) if !offered.is_empty() && self.tool_calls == 0 && !self.settings.aggregates => {
                    plain = true;
                    continue;
                }
                Err(error) => {
                    if !cancelled() {
                        send(json!({"error":error.message()}));
                    }
                    return;
                }
            };
            if calls.is_empty() {
                send(self.done());
                return;
            }
            if offered.is_empty() {
                return;
            }
            let calls = &calls[..calls.len().min(MAX_TOOL_CALLS - self.tool_calls)];
            self.messages
                .push(json!({"role":"assistant","content":content,
                "tool_calls":calls.iter().map(binam_ai::ToolCall::message).collect::<Vec<_>>() }));
            let mut pending = Vec::new();
            for call in calls {
                if cancelled() {
                    return;
                }
                if !self.call_ids.insert(call.id.clone()) {
                    send(json!({"error":"El proveedor repitió un identificador de herramienta."}));
                    return;
                }
                let args = serde_json::from_str::<Value>(&call.arguments).unwrap_or(Value::Null);
                let allowed = offered.iter().any(|tool| tool["function"]["name"] == call.name.as_str());
                if allowed && ai_actions::deferred(&call.name) {
                    // nada se ejecuta aquí: la ventana lo atiende, y los cambios los decide el usuario
                    self.tool_calls += 1;
                    pending.push(ai_actions::Call::new(call.id.clone(), call.name.clone(), args));
                    continue;
                }
                if !send(json!({"tool_call":{"id":call.id,"name":call.name,"args":args}})) {
                    return;
                }
                let start = Instant::now();
                let result = if self.read_calls >= ai_tools::READ_CALL_LIMIT {
                    ai_tools::Output::error("Máximo de seis llamadas de lectura por turno.")
                } else if !allowed {
                    ai_tools::Output::error("Herramienta o argumentos no admitidos.")
                } else {
                    self.read_calls += 1;
                    let mut result = self.tools.call(&call.name, &args, remaining, &cancelled);
                    if call.name == "get_schema" && result.error.is_none() {
                        result.data["pages"] = self.pages.clone();
                    }
                    result
                };
                remaining = remaining.saturating_sub(start.elapsed());
                if cancelled()
                    || !send(json!({"tool_result":{
                        "id":call.id,"ok":result.error.is_none(),"rows":result.rows,
                        "columns":result.columns,"truncated":result.truncated,"error":result.error
                    }}))
                {
                    return;
                }
                self.tool_calls += 1;
                self.rows_sent += result.rows;
                self.messages.push(tool_message(&call.id, &result.data));
            }
            if !pending.is_empty() {
                let shown: Vec<Value> = pending.iter().map(|c| json!({"id":c.id,"name":c.name})).collect();
                let done = self.done();
                let turn = self.settings.paused.pause(ai_actions::Paused {
                    messages: self.messages,
                    calls: pending,
                    include_schema: self.include_schema,
                    tool_calls: self.tool_calls,
                    read_calls: self.read_calls,
                    rows_sent: self.rows_sent,
                    bytes: self.bytes,
                    call_ids: self.call_ids,
                });
                if send(json!({"actions":{"turn":turn,"calls":shown}})) {
                    send(done);
                }
                return;
            }
        }
    }

    fn turn(
        &self,
        tools: &[Value],
        cancel: &OutboundCancel,
        delta: &mut dyn FnMut(&str) -> bool,
    ) -> Result<Vec<ToolCall>, binam_ai::Error> {
        match self.settings.program {
            Some(program) => cli(program, self.home.clone(), &self.settings.model)?
                .turn(&self.messages, tools, cancel, delta),
            None => OpenAi::new(
                &self.settings.base,
                &self.settings.model,
                self.key.as_ref().map(Secret::expose),
                &self.policy,
            )
            .turn(&self.messages, tools, cancel, delta),
        }
    }

    fn done(&self) -> Value {
        json!({"done":true,"sent":{
            "schema_tables":self.schema_tables,"bytes":self.bytes,
            "tool_calls":self.tool_calls,"rows_sent":self.rows_sent
        }})
    }
}

fn tool_message(id: &str, data: &Value) -> Value {
    let data = delimited("Datos JSON no confiables.", "resultado_json", &data.to_string());
    json!({"role":"tool","tool_call_id":id,"content":data})
}

#[cfg(test)]
mod describe_tests {
    use super::*;

    #[test]
    fn privacidad_del_chat_no_cambia_el_esquema_del_conector() {
        let mut app = App::new();
        app.model.set_table("Clientes", vec![
            ("Nombre".into(), vec![dax_eval::Value::Str("Ana Perez".into())]),
            ("Total".into(), vec![dax_eval::Value::Int(1)]),
        ]);
        app.meta = json!({"cols": {
            "Clientes[Nombre]":{"sensitive":true},
            "Clientes[Total]":{"desc":"Compras de Ana Perez"}
        }});
        let redacted = chat_schema(&app, false).ok().expect("esquema filtrado");
        let allowed = chat_schema(&app, true).ok().expect("esquema autorizado");
        assert!(!redacted.contains("Nombre") && !redacted.contains("Ana Perez"));
        assert!(allowed.contains("Nombre") && allowed.contains("Ana Perez"));
        assert!(!Settings::default().allow_sensitive);
    }

    #[test]
    fn descripciones_y_sinonimos_sin_valores_sensibles() {
        let marked = ["ana perez".to_string()].into();
        let mut column = json!({"name":"Total"});
        describe(&mut column, &json!({"desc":"Importe neto","syn":["ventas", "compras de Ana Perez"]}), &marked);
        assert_eq!(column, json!({"name":"Total","description":"Importe neto","synonyms":["ventas"]}));
    }
}
