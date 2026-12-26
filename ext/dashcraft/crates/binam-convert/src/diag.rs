//! Diagnostics in the output: `{severity, code, message, origin}`.

use pbi_model::{Diagnostic, Severity};
use serde_json::{Value, json};

/// One diagnostic (ours, `OBC...`, or forwarded from DashCraft with its own code).
#[derive(Debug, Clone, PartialEq)]
pub struct Diag {
    /// `error`, `warning` or `info`.
    pub severity: &'static str,
    /// Stable code.
    pub code: String,
    /// Message.
    pub message: String,
    /// Source file (and line) when known.
    pub origin: Option<Value>,
}

impl Diag {
    fn new(severity: &'static str, code: &str, message: impl Into<String>) -> Self {
        Self {
            severity,
            code: code.to_string(),
            message: message.into(),
            origin: None,
        }
    }
    /// An `info` diagnostic.
    pub fn info(code: &str, m: impl Into<String>) -> Self {
        Self::new("info", code, m)
    }
    /// A `warning` diagnostic.
    pub fn warning(code: &str, m: impl Into<String>) -> Self {
        Self::new("warning", code, m)
    }
    /// Adds an origin path.
    pub fn at(mut self, path: &str) -> Self {
        self.origin = Some(json!({ "path": path }));
        self
    }
    /// From a DashCraft diagnostic (code and message untouched).
    pub fn from_dc(d: &Diagnostic) -> Self {
        let severity = match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        };
        let origin = d.origin.as_ref().map(|o| {
            let mut m = serde_json::Map::new();
            m.insert("path".into(), json!(o.path));
            if let Some(l) = o.line {
                m.insert("line".into(), json!(l));
            }
            if let Some(p) = &o.pointer {
                m.insert("pointer".into(), json!(p));
            }
            Value::Object(m)
        });
        Self {
            severity,
            code: d.code.clone(),
            message: d.message.clone(),
            origin,
        }
    }
    /// JSON form.
    pub fn to_json(&self) -> Value {
        json!({ "severity": self.severity, "code": self.code, "message": self.message, "origin": self.origin.clone().unwrap_or(Value::Null) })
    }
}

/// Diagnostics as a JSON array.
pub fn list_json(d: &[Diag]) -> Value {
    Value::Array(d.iter().map(Diag::to_json).collect())
}
