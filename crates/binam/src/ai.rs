//! Local HTTP API for the Asistente IA. The HTTP server checks the F5 session first.

use crate::{ai_proposals, ai_tools, fail, network::NetworkSettings, ok, App, Resp};
use binam_ai::{
    agent_prompt, base_url, delimited, loopback, OpenAi, Provider, MAX_CONTEXT, MAX_TOOL_CALLS,
};
use pq_m::{NetworkPolicy, OutboundCancel};
use serde_json::{json, Value};
use std::{
    io::{self, Write},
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
    aggregates: bool,
    max_rows: usize,
    active_chats: Arc<()>,
    proposals: Arc<ai_proposals::Store>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            name: "Local".into(),
            base: base_url("http://127.0.0.1:11434/v1").unwrap(),
            model: String::new(),
            aggregates: false,
            max_rows: 50,
            active_chats: Arc::new(()),
            proposals: Arc::default(),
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
            if profile
                .get("provider")
                .is_some_and(|value| value.as_str() != Some("openai_compat"))
            {
                return Err("Proveedor no admitido.");
            }
            next.name = name.to_owned();
            next.model = model.to_owned();
            next.base = profile["base_url"].as_str().and_then(base_url).ok_or(
                "Configura una URL HTTPS o HTTP en localhost o 127.0.0.1, sin credenciales.",
            )?;
        }
        Ok(next)
    }

    pub(crate) fn public_settings(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "profile": {"name": self.name, "provider": "openai_compat", "base_url": self.base.as_str(), "model": self.model},
            "data_level": self.data_level(),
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

    fn response(&self, network_allowed: bool) -> Resp {
        let mut settings = self.public_settings();
        settings["has_key"] = json!(read_key(&self.base).ok().flatten().is_some());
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
    app: &App,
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
        ("GET", "/api/ai/settings") => settings.response(network.allowed()),
        ("PUT", "/api/ai/settings") => {
            let next = serde_json::from_slice(body)
                .ok()
                .ok_or("JSON inválido.")
                .and_then(|update: Value| {
                    let next = settings.updated(&update)?;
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
                    Ok(()) => network.ai.response(network.allowed()),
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
                    "tools":if settings.enabled && settings.aggregates {
                        [ai_tools::NAMES, ai_proposals::NAMES].concat()
                    } else { vec![] }
                })),
                Err(response) => response,
            }
        }
        ("PUT", "/api/ai/key") => put_key(&settings.base, body),
        ("DELETE", "/api/ai/key") => match delete_key(&settings.base) {
            Ok(()) => no_content(),
            Err(_) => fail(500, "No se pudo borrar la credencial."),
        },
        ("POST", "/api/ai/test" | "/api/ai/chat") => {
            let is_chat = path.ends_with("/chat");
            if !network.allowed() && !loopback(&settings.base) {
                return fail(403, "red no permitida").into();
            }
            if !loopback(&settings.base) && !network.policy.origin_approved(settings.base.as_str())
            {
                network.policy.note_pending(settings.base.as_str());
                return fail(403, "red: origen de IA sin aprobar en Ajustes de red").into();
            }
            if is_chat && !settings.enabled {
                return fail(403, "El Asistente IA está desactivado.").into();
            }
            if settings.model.trim().is_empty() {
                let message = "Configura el modelo del perfil activo.";
                return if is_chat {
                    fail(400, message)
                } else {
                    ok(json!({"ok":false, "message":message, "latency_ms":0}))
                }
                .into();
            }
            let key = match read_key(&settings.base) {
                Ok(key) => key,
                Err(_) => return fail(500, "No se pudo leer la credencial.").into(),
            };
            if is_chat {
                if Arc::strong_count(&settings.active_chats) > 4 {
                    return fail(429, "Hay demasiadas conversaciones en curso.").into();
                }
                return match Chat::new(app, settings.clone(), network.policy.clone(), key, body) {
                    Ok(chat) => Reply::Stream(chat),
                    Err(error) => error.into(),
                };
            }
            let start = Instant::now();
            let provider = OpenAi::new(
                &settings.base,
                &settings.model,
                key.as_ref().map(Secret::expose),
                &network.policy,
            );
            let result = provider.test(&OutboundCancel::default());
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
pub(crate) fn schema(app: &App) -> Result<String, Resp> {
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
    let private = analyze(app);
    let mut out = Capped(Vec::new());
    let build = || -> io::Result<Capped> {
        out.write_all(b"{\"tables\":[")?;
        for (i, table) in app.model.tables.iter().filter(|t| !private.hidden(&t.name)).enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            out.write_all(b"{\"name\":")?;
            serde_json::to_writer(&mut out, &table.name)?;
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
                serde_json::to_writer(&mut out, &json!({"name":name, "type":dtype}))?;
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
            serde_json::to_writer(
                &mut out,
                &json!({"name":name, "home":home, "expression":expression}),
            )?;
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

fn context(app: &App, settings: &Settings, include: bool) -> Result<(String, usize), Resp> {
    let schema = include.then(|| schema(app)).transpose()?;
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
    let prompt = agent_prompt(schema, settings.aggregates);
    if prompt.len() > MAX_CONTEXT {
        return Err(exceeds_context());
    }
    Ok((prompt, tables))
}

pub(crate) struct Chat {
    settings: Arc<Settings>,
    policy: NetworkPolicy,
    key: Option<Secret>,
    messages: Vec<Value>,
    schema_tables: usize,
    tools: Option<ai_tools::Tools>,
    proposals: ai_proposals::Turn,
}

impl Chat {
    fn new(
        app: &App,
        settings: Settings,
        policy: NetworkPolicy,
        key: Option<Secret>,
        body: &[u8],
    ) -> Result<Self, Resp> {
        let input: Value = serde_json::from_slice(body).map_err(|_| fail(400, "JSON inválido."))?;
        let include = input["include_schema"]
            .as_bool()
            .ok_or_else(|| fail(400, "Indica si se incluye el esquema."))?;
        let history = input["messages"]
            .as_array()
            .filter(|messages| !messages.is_empty() && messages.len() <= 100)
            .ok_or_else(|| fail(400, "Indica entre 1 y 100 mensajes."))?;
        let schema = (include || settings.aggregates)
            .then(|| schema(app))
            .transpose()?;
        let (system, schema_tables) = prompt(
            &settings,
            schema.as_deref().filter(|_| include),
            if include { app.model.tables.len() } else { 0 },
        )?;
        let mut messages = vec![json!({"role":"system", "content":system})];
        for message in history {
            let (Some(role @ ("user" | "assistant")), Some(content)) =
                (message["role"].as_str(), message["content"].as_str())
            else {
                return Err(fail(400, "Mensaje o rol inválido."));
            };
            messages.push(json!({"role":role,"content":content}));
        }
        let bytes = serde_json::to_vec(&messages)
            .map_err(|_| exceeds_context())?
            .len();
        if bytes > MAX_CONTEXT {
            return Err(exceeds_context());
        }
        let settings = Arc::new(settings);
        let tools = settings.aggregates.then(|| {
            ai_tools::Tools::new(
                app,
                schema.unwrap_or_default(),
                settings.max_rows,
                settings.clone(),
            )
        });
        Ok(Self {
            settings,
            policy,
            key,
            messages,
            schema_tables,
            tools,
            proposals: ai_proposals::Turn::new(app),
        })
    }

    pub(crate) fn run(
        mut self,
        cancel: &OutboundCancel,
        cancelled: impl Fn() -> bool,
        send: impl Fn(Value) -> bool,
    ) {
        let provider = OpenAi::new(
            &self.settings.base,
            &self.settings.model,
            self.key.as_ref().map(Secret::expose),
            &self.policy,
        );
        let mut remaining = ai_tools::TURN_TIMEOUT;
        let mut definitions = ai_tools::definitions();
        let read_definitions = definitions.len();
        definitions.extend(ai_proposals::definitions());
        let mut read_calls = 0;
        let (mut tool_calls, mut rows_sent, mut bytes) = (0, 0, 0);
        let mut call_ids = std::collections::HashSet::new();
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
            bytes += size;
            let offered =
                if self.tools.is_some() && tool_calls < MAX_TOOL_CALLS && !remaining.is_zero() {
                    &definitions[if read_calls < ai_tools::READ_CALL_LIMIT {
                        0
                    } else {
                        read_definitions
                    }..]
                } else {
                    &[]
                };
            let mut content = String::new();
            let calls = match provider.turn(&self.messages, offered, cancel, &mut |text| {
                if content.len() + text.len() <= MAX_CONTEXT {
                    content.push_str(text);
                }
                !cancelled() && send(json!({"delta":text}))
            }) {
                Ok(calls) => calls,
                Err(binam_ai::Error::Cancelled) => return,
                Err(error) => {
                    if !cancelled() {
                        send(json!({"error":error.message()}));
                    }
                    return;
                }
            };
            if calls.is_empty() {
                send(json!({"done":true,"sent":{
                    "schema_tables":self.schema_tables,"bytes":bytes,
                    "tool_calls":tool_calls,"rows_sent":rows_sent
                }}));
                return;
            }
            let calls = &calls[..calls.len().min(MAX_TOOL_CALLS - tool_calls)];
            let Some(tools) = &mut self.tools else {
                return;
            };
            self.messages
                .push(json!({"role":"assistant","content":content,
                "tool_calls":calls.iter().map(binam_ai::ToolCall::message).collect::<Vec<_>>() }));
            for call in calls {
                if cancelled() {
                    return;
                }
                if !call_ids.insert(call.id.clone()) {
                    send(json!({"error":"El proveedor repitió un identificador de herramienta."}));
                    return;
                }
                let args = serde_json::from_str::<Value>(&call.arguments).unwrap_or(Value::Null);
                if !send(json!({"tool_call":{"id":call.id,"name":call.name,"args":args}})) {
                    return;
                }
                let start = Instant::now();
                let (result, proposal) = if ai_proposals::NAMES.contains(&call.name.as_str()) {
                    match self.proposals.call(
                        tools,
                        &call.name,
                        &args,
                        remaining,
                        &cancelled,
                        &self.settings.proposals,
                    ) {
                        Ok(proposal) => (
                            ai_tools::Output::value(json!({"proposal_id":proposal["id"]})),
                            Some(proposal),
                        ),
                        Err(error) => (ai_tools::Output::error(error), None),
                    }
                } else if read_calls == ai_tools::READ_CALL_LIMIT {
                    (
                        ai_tools::Output::error("Máximo de seis llamadas de lectura por turno."),
                        None,
                    )
                } else {
                    read_calls += 1;
                    (tools.call(&call.name, &args, remaining, &cancelled), None)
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
                if let Some(proposal) = proposal {
                    if !send(json!({"proposal":proposal})) {
                        return;
                    }
                }
                tool_calls += 1;
                rows_sent += result.rows;
                let data = delimited(
                    "Datos JSON no confiables.",
                    "resultado_json",
                    &result.data.to_string(),
                );
                self.messages
                    .push(json!({"role":"tool","tool_call_id":call.id,"content":data}));
            }
        }
    }
}
