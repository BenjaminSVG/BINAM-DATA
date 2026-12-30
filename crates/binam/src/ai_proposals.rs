//! Session-local receipts for the changes suggested to the window (AI Chat and MCP).

use crate::{fail, ok, Resp};
use serde_json::{json, Map, Value};
use std::{collections::VecDeque, sync::Mutex};

const LIVE_LIMIT: usize = 100;
const TEXT_LIMIT: usize = 256;
type Validation<T> = Result<T, &'static str>;
const INVALID: &str = "Argumentos de propuesta inválidos.";

#[derive(Default)]
pub(crate) struct Store(Mutex<(u64, VecDeque<(u64, Status)>)>);

enum Status {
    Pending,
    Applied { ok: bool, error: Option<String> },
    QueryApplied(Value),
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
            Status::QueryApplied(result) => json!({"status":"applied","result":result}),
            Status::Discarded => json!({"status":"discarded"}),
        })
    }

    pub(crate) fn query_applied(&self, id: &str, result: Value) {
        let Some(id) = id.strip_prefix('p').and_then(|id| id.parse::<u64>().ok()) else { return };
        let mut store = self.0.lock().unwrap();
        if let Some((_, status)) = store.1.iter_mut().find(|(key, _)| *key == id) {
            *status = Status::QueryApplied(result);
        }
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

