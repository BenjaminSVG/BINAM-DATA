//! Exit codes and the error type shared by all subcommands.

use serde_json::{Value, json};
use std::fmt;

/// Wrong command line.
pub const EXIT_USAGE: u8 = 2;
/// Unrecognised or not-yet-supported format.
pub const EXIT_FORMAT: u8 = 3;
/// Invalid TMDL syntax or JSON.
pub const EXIT_SYNTAX: u8 = 4;
/// A security limit was exceeded (size, depth, symbolic link, path escape).
pub const EXIT_LIMIT: u8 = 5;
/// I/O error.
pub const EXIT_IO: u8 = 6;
/// The model is remote (`byConnection`).
pub const EXIT_REMOTE: u8 = 7;

/// A failure with the process exit code it maps to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvError {
    /// Process exit code (2..=7).
    pub code: u8,
    /// Stable machine-readable kind (`usage`, `format`, `syntax`, `limit`, `io`, `remote`).
    pub kind: &'static str,
    /// Human-readable message.
    pub message: String,
}

impl ConvError {
    fn make(code: u8, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            kind,
            message: message.into(),
        }
    }
    /// Exit code 2.
    pub fn usage(m: impl Into<String>) -> Self {
        Self::make(EXIT_USAGE, "usage", m)
    }
    /// Exit code 3.
    pub fn format(m: impl Into<String>) -> Self {
        Self::make(EXIT_FORMAT, "format", m)
    }
    /// Exit code 4.
    pub fn syntax(m: impl Into<String>) -> Self {
        Self::make(EXIT_SYNTAX, "syntax", m)
    }
    /// Exit code 5.
    pub fn limit(m: impl Into<String>) -> Self {
        Self::make(EXIT_LIMIT, "limit", m)
    }
    /// Exit code 6.
    pub fn io(m: impl Into<String>) -> Self {
        Self::make(EXIT_IO, "io", m)
    }
    /// Exit code 7.
    pub fn remote(m: impl Into<String>) -> Self {
        Self::make(EXIT_REMOTE, "remote", m)
    }
    /// The one-line JSON written to stdout for a failure.
    pub fn to_json(&self) -> Value {
        json!({ "ok": false, "error": { "code": self.code, "kind": self.kind, "message": self.message } })
    }
}

impl fmt::Display for ConvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (code {}): {}", self.kind, self.code, self.message)
    }
}

impl std::error::Error for ConvError {}

/// Result alias.
pub type Res<T> = Result<T, ConvError>;
