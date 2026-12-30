//! Acciones de AI Chat: el modelo pide un cambio, la ventana lo enseña y solo el usuario lo aplica.
//! Las herramientas y su validación son las del conector MCP.

use crate::{ai_proposals, fail, mcp, ok, App, Resp};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    sync::Mutex,
};

/// Herramientas que cambian el informe o el modelo.
pub(crate) const WRITES: [&str; 5] = ["create_measure", "create_column", "create_relationship", "create_page", "add_visual"];
/// Turnos a la espera de confirmación que se recuerdan.
const PAUSED: usize = 4;

use mcp::window::{is_query_edit, is_query_read};

/// La única lectura de limpieza que saca filas.
const PREVIEW: &str = "preview_query";
const MAX_PREVIEW: usize = 16 * 1024;

/// Las definiciones del conector en el formato de herramientas de OpenAI.
/// La vista previa de filas solo se ofrece si el usuario autorizó enviar resultados.
pub(crate) fn definitions(aggregates: bool) -> Vec<Value> {
    mcp::window::definitions()
        .into_iter()
        .filter(|tool| {
            tool["name"].as_str().is_some_and(|name| deferred(name) && (aggregates || name != PREVIEW))
        })
        .map(|tool| {
            let note = if tool["name"].as_str().is_some_and(is_query_read) { "" } else { " El usuario lo confirma antes de aplicarse." };
            json!({"type":"function","function":{
                "name":tool["name"],
                "description":format!("{}{note}", tool["description"].as_str().unwrap_or_default()),
                "parameters":tool["inputSchema"]
            }})
        })
        .collect()
}

/// Lo que necesita el proyecto de la ventana: se atiende fuera del hilo del chat.
pub(crate) fn deferred(name: &str) -> bool {
    file_action(name) || WRITES.contains(&name) || is_query_edit(name) || is_query_read(name)
}

fn file_action(name: &str) -> bool {
    matches!(name, "open_file" | "save")
}

pub(crate) struct Call {
    pub id: String,
    pub name: String,
    pub args: Value,
    /// Propuesta ya validada y enseñada al usuario.
    proposal: Option<Value>,
    file: Option<mcp::window::FileAction>,
    /// Ya contestada sin preguntar (una lectura, o algo que no pasó la validación).
    answer: Option<Value>,
}

impl Call {
    pub fn new(id: String, name: String, args: Value) -> Self {
        Self { id, name, args, proposal: None, file: None, answer: None }
    }
}

/// Una conversación detenida hasta que el usuario decida.
pub(crate) struct Paused {
    pub messages: Vec<Value>,
    pub calls: Vec<Call>,
    pub include_schema: bool,
    pub tool_calls: usize,
    pub read_calls: usize,
    pub rows_sent: usize,
    pub bytes: usize,
    pub call_ids: HashSet<String>,
}

impl Paused {
    /// Un mensaje `tool` por cada llamada pendiente, según lo que de verdad pasó.
    pub fn results(&self, proposals: &ai_proposals::Store) -> Vec<(String, Value)> {
        self.calls
            .iter()
            .map(|call| {
                let outcome = call.proposal.as_ref().and_then(|p| proposals.outcome(p["id"].as_str()?));
                let result = call.answer.clone().unwrap_or_else(|| match outcome.as_ref().and_then(|o| o["status"].as_str()) {
                    Some("applied") => json!({"aplicado":true,"resultado":outcome.as_ref().map(|o| &o["result"])}),
                    Some("failed") => json!({"aplicado":false,"error":outcome.as_ref().map(|o| &o["error"])}),
                    Some("discarded") => json!({"aplicado":false,"motivo":"El usuario lo descartó. No lo repitas sin preguntar."}),
                    _ => json!({"aplicado":false,"motivo":"El usuario no lo confirmó."}),
                });
                (call.id.clone(), result)
            })
            .collect()
    }
}

#[derive(Default)]
pub(crate) struct Store(Mutex<(u64, VecDeque<(String, Paused)>)>);

impl Store {
    pub fn pause(&self, paused: Paused) -> String {
        let mut store = self.0.lock().unwrap();
        store.0 += 1;
        let turn = format!("t{}", store.0);
        if store.1.len() == PAUSED {
            store.1.pop_front();
        }
        store.1.push_back((turn.clone(), paused));
        turn
    }

    /// Cada turno se reanuda una sola vez.
    pub fn take(&self, turn: &str) -> Option<Paused> {
        let mut store = self.0.lock().unwrap();
        let at = store.1.iter().position(|(key, _)| key == turn)?;
        store.1.remove(at).map(|(_, paused)| paused)
    }

    /// `POST /api/ai/actions {turn, call, apply?}`: atiende una llamada contra el proyecto de ahora.
    /// Las lecturas se contestan; los cambios se validan y se preparan para enseñarlos. `apply`
    /// (el botón «Aplicar») confirma las acciones de archivos y limpieza en el servidor.
    pub fn prepare(&self, app: &mut App, proposals: &ai_proposals::Store, aggregates: bool, allow_sensitive: bool, max_rows: usize, body: &[u8]) -> Resp {
        let input: Value = serde_json::from_slice(body).unwrap_or_default();
        let (Some(turn), Some(id)) = (input["turn"].as_str(), input["call"].as_str()) else {
            return fail(400, "JSON inválido.");
        };
        let gone = || fail(410, "La propuesta ya no está vigente.");
        let mut store = self.0.lock().unwrap();
        let Some((_, paused)) = store.1.iter_mut().find(|(key, _)| key == turn) else {
            return gone();
        };
        let Some(call) = paused.calls.iter_mut().find(|c| c.id == id) else {
            return gone();
        };
        if input["apply"] == true {
            return apply(app, proposals, aggregates, allow_sensitive, call);
        }
        if call.proposal.is_none() && call.answer.is_none() {
            if is_query_read(&call.name) {
                call.answer = Some(match read(app, aggregates, allow_sensitive, max_rows, call) {
                    Ok(result) => {
                        paused.rows_sent += result["rows"].as_array().map_or(0, Vec::len);
                        result
                    }
                    Err(error) => error,
                });
            } else if file_action(&call.name) {
                match mcp::window::FileAction::prepare(app, &call.name, &call.args) {
                    Ok((file, (kind, summary, payload))) => {
                        call.file = Some(file);
                        call.proposal = Some(proposals.register(kind, summary, payload));
                    }
                    Err(error) => call.answer = Some(json!({"aplicado":false,"error":error})),
                }
            } else {
                match check(app, aggregates, allow_sensitive, call) {
                    Ok((kind, summary, payload)) => call.proposal = Some(proposals.register(kind, summary, payload)),
                    Err(error) => call.answer = Some(json!({"aplicado":false,"error":error})),
                }
            }
        }
        match (&call.proposal, &call.answer) {
            (Some(proposal), _) => ok(json!({"proposal":proposal})),
            (_, answer) => match answer.as_ref().and_then(|a| a.get("error")) {
                Some(error) => ok(json!({"error":error.get("error").unwrap_or(error)})),
                None => ok(json!({"done":true})),
            },
        }
    }
}

fn read(app: &mut App, aggregates: bool, allow_sensitive: bool, max_rows: usize, call: &Call) -> Result<Value, Value> {
    if call.name == PREVIEW && !aggregates {
        return Err(json!({"error":"El usuario no ha autorizado enviar filas."}));
    }
    let mut args = call.args.clone();
    if call.name == PREVIEW && args.is_object() {
        args["limit"] = json!(args["limit"].as_u64().unwrap_or(10).min(max_rows.min(20) as u64));
    }
    let result = mcp::window::query_read(app, !aggregates, allow_sensitive, &call.name, &args)?;
    if result.to_string().len() > MAX_PREVIEW {
        return Err(json!({"error":"El resultado es demasiado grande; pide menos filas."}));
    }
    Ok(result)
}

fn check(app: &mut App, aggregates: bool, allow_sensitive: bool, call: &Call) -> Result<mcp::window::Proposal, Value> {
    if !is_query_edit(&call.name) {
        return mcp::window::propose(app, !aggregates, allow_sensitive, &call.name, &call.args);
    }
    // ensayo: se calcula el paso sin tocar la consulta ni los datos
    mcp::window::query_check(app, allow_sensitive, &call.name, &call.args)?;
    let query = call.args["query"].as_str().unwrap_or_default();
    let mut args = call.args.clone();
    if let Some(args) = args.as_object_mut() {
        args.remove("query");
    }
    Ok(("query", format!("Consulta: {query}"), json!({"query":query,"operation":call.name,"args":args})))
}

fn apply(app: &mut App, proposals: &ai_proposals::Store, aggregates: bool, allow_sensitive: bool, call: &mut Call) -> Resp {
    let Some(id) = call.proposal.as_ref().filter(|_| is_query_edit(&call.name) || file_action(&call.name)).and_then(|p| p["id"].as_str()) else {
        return fail(409, "La propuesta ya se resolvió.");
    };
    if proposals.outcome(id).is_none_or(|o| o["status"] != "pending") {
        return fail(409, "La propuesta ya se resolvió.");
    }
    if let Some(mut file) = call.file.take() {
        return match file.apply(app, call.name == "save", allow_sensitive) {
            Ok(result) => {
                proposals.query_applied(id, result);
                ok(json!({"done": true}))
            }
            Err(error) => {
                let why = error["error"].as_str().unwrap_or("No se pudo aplicar.");
                proposals.route("POST", &format!("/api/ai/proposals/{id}/applied"), json!({"ok":false,"error":why}).to_string().as_bytes());
                ok(json!({"error":why}))
            }
        };
    }
    if file_action(&call.name) {
        return fail(409, "La propuesta ya se resolvió.");
    }
    let named = |app: &App| app.cleanup_query_json(call.args["query"].as_str().unwrap_or_default());
    let previous = named(app);
    match mcp::window::query_edit(app, allow_sensitive, &call.name, &call.args) {
        Ok(result) => {
            // sin agregados el modelo solo sabe que se aplicó: nada de recuentos
            proposals.query_applied(id, if aggregates { result } else { Value::Null });
            ok(json!({"query":named(app),"previous":previous}))
        }
        Err(error) => {
            let why = error["error"].as_str().unwrap_or("No se pudo aplicar.");
            let path = format!("/api/ai/proposals/{id}/applied");
            proposals.route("POST", &path, json!({"ok":false,"error":why}).to_string().as_bytes());
            ok(json!({"error":why}))
        }
    }
}
