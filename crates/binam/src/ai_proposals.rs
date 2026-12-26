//! Validation and session-local receipts for the assistant's edit suggestions.

use crate::{ai_tools, fail, ok, App, Resp};
use dax_parser::Expr;
use serde_json::{json, Map, Value};
use std::{collections::VecDeque, sync::Mutex, time::Duration};

pub(crate) const NAMES: [&str; 3] = ["propose_visual", "propose_page", "propose_measure"];
pub(crate) const TURN_LIMIT: usize = 10;
const LIVE_LIMIT: usize = 100;
const VISUAL_LIMIT: usize = 12;
const TEXT_LIMIT: usize = 256;
type Validation<T> = Result<T, &'static str>;
const INVALID: &str = "Argumentos de propuesta inválidos.";

pub(crate) fn definitions() -> Vec<Value> {
    let text = json!({"type":"string"});
    let reference = json!({"anyOf":[text,{"type":"array","items":text,"maxItems":12}]});
    let types: Vec<_> = visual_types().collect();
    let visual = json!({
        "type":{"type":"string","enum":types},
        "title":text,
        "fields":{"type":"object","additionalProperties":reference,
            "description":"Pozos como category, values o series. Referencias Tabla[Columna] o [Medida]."},
        "position":{"type":"object","properties":{
            "x":{"type":"number"},"y":{"type":"number"},"w":{"type":"number"},"h":{"type":"number"}
        },"required":["x","y","w","h"],"additionalProperties":false}
    });
    let mut top_visual = visual.clone();
    top_visual["page"] =
        json!({"type":"string","description":"Identificador o nombre de la página existente."});
    [
        (NAMES[0], "Propone un visual en una página existente", top_visual, json!(["page","type","title","fields"])),
        (NAMES[1], "Propone una página con hasta 12 visuales", json!({"name":text,"visuals":{
            "type":"array","maxItems":VISUAL_LIMIT,"items":{"type":"object","properties":visual,
                "required":["type","title","fields"],"additionalProperties":false}
        }}), json!(["name","visuals"])),
        (NAMES[2], "Propone una medida DAX escalar", json!({
            "table":text,"name":text,"dax":text,"format_string":text,"description":text
        }), json!(["table","name","dax"])),
    ]
    .into_iter()
    .map(|(name, description, properties, required)| json!({
        "type":"function","function":{"name":name,"description":description,"parameters":{
            "type":"object","properties":properties,"required":required,"additionalProperties":false
        }}
    }))
    .collect()
}

fn visual_types() -> impl Iterator<Item = &'static str> {
    // GRID drives the editor, with explicit stand-alone registrations (e.g. textbox).
    // PLACEHOLDER entries cannot produce a working visual.
    let charts = include_str!("../web/charts.js");
    let list = |prefix: &str| {
        charts
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .into_iter()
            .flat_map(|line| line.split('"').skip(1).step_by(2))
    };
    let grid: Vec<_> = list("const GRID = [").collect();
    let placeholders: Vec<_> = list("const PLACEHOLDER = new Set([").collect();
    let standalone = charts
        .lines()
        .filter_map(|line| line.strip_prefix("T(\"")?.split('"').next());
    let extra = standalone.filter(move |name| !grid.contains(name));
    list("const GRID = [")
        .chain(extra)
        .filter(move |name| !placeholders.contains(name))
}

#[derive(Default)]
pub(crate) struct Store(Mutex<(u64, VecDeque<(u64, Status)>)>);

enum Status {
    Pending,
    Applied { ok: bool, error: Option<String> },
    Discarded,
}

impl Store {
    pub(crate) fn register(&self, kind: &str, summary: String, payload: Value) -> Value {
        let mut store = self.0.lock().unwrap();
        store.0 += 1;
        let id = store.0;
        if store.1.len() == LIVE_LIMIT {
            // Reclaim a completed receipt first, then the oldest pending proposal.
            let index = store
                .1
                .iter()
                .position(|(_, status)| !matches!(status, Status::Pending));
            store.1.remove(index.unwrap_or(0));
        }
        store.1.push_back((id, Status::Pending));
        json!({"id":format!("p{id}"),"kind":kind,"summary":summary,"payload":payload})
    }

    /// Para el conector MCP: cómo quedó una propuesta.
    pub(crate) fn outcome(&self, id: &str) -> Option<Value> {
        let id: u64 = id.strip_prefix('p')?.parse().ok()?;
        let store = self.0.lock().unwrap();
        let (_, status) = store.1.iter().find(|(key, _)| *key == id)?;
        Some(match status {
            Status::Pending => json!({"status":"pending"}),
            Status::Applied { ok: true, .. } => json!({"status":"applied"}),
            Status::Applied { error, .. } => json!({"status":"failed","error":error}),
            Status::Discarded => json!({"status":"discarded"}),
        })
    }

    pub(crate) fn route(&self, method: &str, path: &str, body: &[u8]) -> Resp {
        let Some((id, action @ ("applied" | "discarded"))) = path
            .strip_prefix("/api/ai/proposals/")
            .and_then(|path| path.split_once('/'))
        else {
            return fail(404, "Ruta de propuesta desconocida.");
        };
        if method != "POST" {
            return fail(405, "Método no admitido.");
        }
        let Some(id) = id.strip_prefix('p').and_then(|id| id.parse::<u64>().ok()) else {
            return fail(404, "Propuesta desconocida o vencida.");
        };
        let next = if action == "applied" {
            let args = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
            let parsed = object(&args, &["ok", "error"]).and_then(|args| {
                let ok = args.get("ok").and_then(Value::as_bool).ok_or(INVALID)?;
                let error = args
                    .get("error")
                    .map(|v| clean(v, TEXT_LIMIT))
                    .transpose()?;
                Ok(Status::Applied { ok, error })
            });
            match parsed {
                Ok(status) => status,
                Err(message) => return fail(400, message),
            }
        } else {
            Status::Discarded
        };
        let mut store = self.0.lock().unwrap();
        let Some((_, status)) = store.1.iter_mut().find(|(key, _)| *key == id) else {
            return fail(404, "Propuesta desconocida o vencida.");
        };
        match (&*status, &next) {
            (Status::Pending, _) => *status = next,
            (Status::Discarded, Status::Discarded) => {}
            (
                Status::Applied { ok, error },
                Status::Applied {
                    ok: other,
                    error: detail,
                },
            ) if ok == other && error == detail => {}
            _ => return fail(409, "La propuesta ya se resolvió."),
        }
        ok(json!({"ok":true}))
    }
}

pub(crate) struct Turn {
    pages: Vec<(String, String)>,
    measure_names: std::collections::HashSet<String>,
    count: usize,
}

impl Turn {
    pub(crate) fn new(app: &App) -> Self {
        let pages = app.report["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|page| {
                Some((
                    page["id"].as_str()?.to_owned(),
                    page["name"].as_str()?.to_owned(),
                ))
            })
            .collect();
        Self {
            pages,
            measure_names: app.model.measures.keys().cloned().collect(),
            count: 0,
        }
    }

    pub(crate) fn call(
        &mut self,
        tools: &mut ai_tools::Tools,
        name: &str,
        args: &Value,
        remaining: Duration,
        cancelled: &impl Fn() -> bool,
        store: &Store,
    ) -> Validation<Value> {
        if self.count == TURN_LIMIT {
            return Err("Máximo de 10 propuestas por turno.");
        }
        if remaining.is_zero() || cancelled() {
            return Err("Se agotó el tiempo de herramientas.");
        }
        let (kind, summary, payload) = match name {
            "propose_visual" => {
                let payload = self.visual(tools, args, true)?;
                (
                    "visual",
                    format!("Visual: {}", payload["title"].as_str().unwrap()),
                    payload,
                )
            }
            "propose_page" => {
                let args = object(args, &["name", "visuals"])?;
                let name = clean(args.get("name").ok_or(INVALID)?, TEXT_LIMIT)?;
                if self.pages.iter().any(|(_, old)| same(old, &name)) {
                    return Err("Ya existe una página con ese nombre.");
                }
                let visuals = args
                    .get("visuals")
                    .and_then(Value::as_array)
                    .ok_or(INVALID)?;
                if visuals.len() > VISUAL_LIMIT {
                    return Err("Máximo de 12 visuales por propuesta de página.");
                }
                let visuals = visuals
                    .iter()
                    .map(|v| self.visual(tools, v, false))
                    .collect::<Validation<Vec<_>>>()?;
                (
                    "page",
                    format!("Página: {name}"),
                    json!({"name":name,"visuals":visuals}),
                )
            }
            "propose_measure" => {
                let args = object(
                    args,
                    &["table", "name", "dax", "format_string", "description"],
                )?;
                let table = literal(args.get("table").ok_or(INVALID)?, TEXT_LIMIT)?;
                let table = tools
                    .model()
                    .and_then(|model| model.tables.iter().find(|t| same(&t.name, table)))
                    .map(|t| t.name.clone())
                    .ok_or("La tabla de la medida no existe.")?;
                // The canonical spelling also has to be safe to include in the payload.
                literal(&json!(table), TEXT_LIMIT)?;
                let name = clean(args.get("name").ok_or(INVALID)?, TEXT_LIMIT)?;
                if self.measure_names.contains(&name.to_lowercase()) {
                    return Err("Ya existe una medida con ese nombre.");
                }
                let dax = literal(args.get("dax").ok_or(INVALID)?, 4096)?;
                let mut payload = json!({"table":table,"name":name,"dax":dax});
                for key in ["format_string", "description"] {
                    if let Some(value) = args.get(key) {
                        payload[key] = json!(clean(value, TEXT_LIMIT)?);
                    }
                }
                let sample = tools.sample_measure(dax, &table, remaining, cancelled)?;
                payload["sample_value"] = match sample {
                    Value::String(s) if s.is_empty() => Value::String(s),
                    Value::String(s) => json!(clean(&json!(s), 512)?),
                    value => value,
                };
                ("measure", format!("Medida: {name}"), payload)
            }
            _ => return Err(INVALID),
        };
        if cancelled() {
            return Err("Solicitud cancelada.");
        }
        self.count += 1;
        Ok(store.register(kind, summary, payload))
    }

    fn visual(&self, tools: &ai_tools::Tools, args: &Value, top: bool) -> Validation<Value> {
        let args = object(args, &["page", "type", "title", "fields", "position"])?;
        let ty = args
            .get("type")
            .and_then(Value::as_str)
            .filter(|ty| visual_types().any(|known| known == *ty))
            .ok_or("Tipo de visual no admitido.")?;
        let title = clean(args.get("title").ok_or(INVALID)?, TEXT_LIMIT)?;
        let fields = args
            .get("fields")
            .and_then(Value::as_object)
            .ok_or(INVALID)?;
        let model = tools.model().ok_or("El motor DAX sigue ocupado.")?;
        let mut payload = json!({"type":ty,"title":title,"fields":fields});
        for (key, field) in fields {
            if !matches!(
                key.as_str(),
                "category"
                    | "groups"
                    | "values"
                    | "series"
                    | "smallmult"
                    | "tooltips"
                    | "lat"
                    | "lon"
                    | "y2"
                    | "x"
                    | "y"
                    | "size"
                    | "target"
            ) {
                return Err("Pozo de campos no admitido.");
            }
            let fields = field
                .as_array()
                .map_or(std::slice::from_ref(field), Vec::as_slice);
            if fields.len() > VISUAL_LIMIT {
                return Err("Demasiados campos en un pozo del visual.");
            }
            for field in fields {
                if !field_exists(model, literal(field, TEXT_LIMIT)?) {
                    return Err("Un campo del visual no existe en el esquema permitido.");
                }
            }
        }
        if top {
            let page = literal(args.get("page").ok_or(INVALID)?, TEXT_LIMIT)?;
            if !self
                .pages
                .iter()
                .any(|(id, name)| page == id || page == name)
            {
                return Err("La página del visual no existe.");
            }
            payload["page"] = json!(page);
        } else if args.contains_key("page") {
            return Err(INVALID);
        }
        if let Some(position) = args.get("position") {
            let object = object(position, &["x", "y", "w", "h"])?;
            for key in ["x", "y", "w", "h"] {
                let min = if key == "w" || key == "h" {
                    f64::EPSILON
                } else {
                    0.0
                };
                object
                    .get(key)
                    .and_then(Value::as_f64)
                    .filter(|n| (min..=10000.0).contains(n))
                    .ok_or("Posición de visual inválida.")?;
            }
            payload["position"] = position.clone();
        }
        Ok(payload)
    }
}

fn field_exists(model: &dax_eval::Model, source: &str) -> bool {
    let measure = |name: &str| model.measures.get(&name.to_lowercase());
    match dax_parser::parse(source) {
        Ok(Expr::Column {
            table,
            col,
            level: None,
        }) => {
            model
                .tables
                .iter()
                .any(|t| same(&t.name, &table) && t.cols.iter().any(|(c, _)| same(c, &col)))
                || measure(&col).is_some_and(|(home, _)| same(home, &table))
        }
        Ok(Expr::Bracket(name)) => measure(&name).is_some(),
        _ => measure(source).is_some(),
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn object<'a>(args: &'a Value, keys: &[&str]) -> Validation<&'a Map<String, Value>> {
    args.as_object()
        .filter(|args| args.keys().all(|key| keys.contains(&key.as_str())))
        .ok_or(INVALID)
}

fn text(value: &Value, max: usize) -> Validation<&str> {
    value
        .as_str()
        .filter(|s| {
            s.len() <= max
                && !s.trim().is_empty()
                && !s
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        })
        .ok_or(INVALID)
}

fn url_like(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    [
        "://",
        "javascript:",
        "vbscript:",
        "data:",
        "file:",
        "mailto:",
        "www.",
    ]
    .iter()
    .any(|token| s.contains(token))
        || s.split("//").skip(1).any(|part| {
            let host = part
                .split(|c: char| c == '/' || c.is_whitespace())
                .next()
                .unwrap_or("");
            host.contains('.') || host.eq_ignore_ascii_case("localhost")
        })
}

fn plain(s: &str) -> String {
    let mut rest = s;
    let mut out = String::new();
    while let Some((before, after)) = rest.split_once('<') {
        out.push_str(before);
        if after.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            if let Some((_, tail)) = after.split_once('>') {
                rest = tail;
                continue;
            }
        }
        out.push('<');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub(crate) fn clean(value: &Value, max: usize) -> Validation<String> {
    let s = plain(text(value, max)?);
    if s.trim().is_empty() || url_like(&s) {
        return Err("El texto de la propuesta está vacío o contiene una URL.");
    }
    Ok(s.trim().to_owned())
}

fn literal(value: &Value, max: usize) -> Validation<&str> {
    let s = text(value, max)?;
    if url_like(s) || plain(s) != s {
        return Err("La propuesta contiene HTML o una URL.");
    }
    Ok(s)
}
