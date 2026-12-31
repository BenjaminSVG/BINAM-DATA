//! Data sources: binaries, CSV, JSON, lines and local files.

use crate::value::*;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

pub const NAMES: &[&str] = &[
    "Binary.FromText", "Binary.Length", "Binary.ToText", "Text.FromBinary", "Text.ToBinary", "Csv.Document", "Json.Document", "Json.FromValue", "File.Contents", "Lines.FromText", "Lines.ToText", "Lines.FromBinary",
    "TextEncoding.Utf8", "TextEncoding.Ascii", "TextEncoding.Windows", "TextEncoding.Utf16", "QuoteStyle.None", "QuoteStyle.Csv", "BinaryEncoding.Base64", "BinaryEncoding.Hex", "Binary.Buffer",
];

static FILES: AtomicBool = AtomicBool::new(false);

thread_local! {
    static LOCAL_ACCESS_BLOCKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn files_allowed() -> bool {
    FILES.load(Ordering::Relaxed) && !LOCAL_ACCESS_BLOCKED.with(std::cell::Cell::get)
}

pub fn without_local_access<T>(run: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            LOCAL_ACCESS_BLOCKED.with(|slot| slot.set(self.0));
        }
    }
    let _restore = Restore(LOCAL_ACCESS_BLOCKED.with(|slot| slot.replace(true)));
    run()
}

/// File.Contents reads local files only after the host application enables it (a server that is reachable from the network must not).
pub fn allow_files(on: bool) {
    FILES.store(on, Ordering::Relaxed);
}

/// Largest list/table a generator function may build (memory guard: a project must not abort the app with an allocation).
pub(crate) const MAX_ITEMS: u128 = 20_000_000;
/// Largest text (in chars) a text function may build.
pub(crate) const MAX_TEXT: u128 = 256 << 20;

/// Largest local file M may read into memory (512 MiB).
pub(crate) const MAX_FILE: u64 = 512 << 20;

/// Network and device paths (UNC, `//host/share`, `\?\`, `\.\`, `\??\`): opening them would reach the network
/// (and send the user's Windows credentials to the remote host).
pub(crate) fn is_network_path(p: &str) -> bool {
    let sep = |c: u8| c == b'\\' || c == b'/';
    matches!(p.trim_start().as_bytes(), [first, second, ..] if sep(*first) && (sep(*second) || matches!(*second, b'?' | b'.')))
}

/// Paths M may open: relative or `X:\...` on Windows, never network or device paths.
pub fn is_local_path(p: &str) -> bool {
    let b = p.trim_start().as_bytes();
    let sep = |c: u8| c == b'\\' || c == b'/';
    !is_network_path(p)
        && (!cfg!(windows) || match b {
            [drive, b':', slash, ..] => drive.is_ascii_alphabetic() && sep(*slash),
            [first, ..] => !sep(*first) && !b.contains(&b':'),
            [] => false,
        })
}

struct LocalRoot {
    /// As the user opened it: links above it are theirs, not the project's.
    opened: std::path::PathBuf,
    real: std::path::PathBuf,
}

thread_local! {
    static LOCAL_ROOT: std::cell::RefCell<Option<LocalRoot>> = const { std::cell::RefCell::new(None) };
}

/// Limits file and folder connectors during an automatic load from an unconfirmed project.
pub fn with_local_root<T>(root: &std::path::Path, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<LocalRoot>);
    impl Drop for Restore {
        fn drop(&mut self) {
            LOCAL_ROOT.with(|slot| slot.replace(self.0.take()));
        }
    }
    let (Ok(opened), Ok(real)) = (std::path::absolute(root), root.canonicalize()) else {
        return without_local_access(run);
    };
    let root = LocalRoot { opened, real };
    let _restore = Restore(LOCAL_ROOT.with(|slot| slot.replace(Some(root))));
    run()
}

fn within_local_root(path: &std::path::Path, root: &LocalRoot) -> bool {
    use std::path::Component;
    // On Windows this resolves `..` as the system will when it opens the file.
    let Ok(path) = std::path::absolute(path) else { return false };
    if !path.to_str().is_some_and(is_local_path) || path.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    let inside = path.starts_with(&root.opened);
    let mut deepest = None;
    // Inspect the ancestors before opening the file or following a junction.
    let ancestors: Vec<_> = path.ancestors().collect();
    for ancestor in ancestors.into_iter().rev() {
        if !(inside && root.opened.starts_with(ancestor)) {
            match ancestor.symlink_metadata() {
                // Junctions count as links; OneDrive placeholders do not.
                Ok(metadata) if metadata.file_type().is_symlink() => return false,
                Ok(_) => {}
                // A missing file gets its own error when it is read.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(_) => return false,
            }
        }
        deepest = Some(ancestor);
    }
    deepest.and_then(|p| p.canonicalize().ok()).is_some_and(|p| p.starts_with(&root.real))
}

pub(crate) fn local_path(p: &str) -> R<()> {
    if !is_local_path(p) {
        return err("DataSource.Error", "Network and device paths (UNC) are not allowed: only local files.");
    }
    if !LOCAL_ROOT.with(|slot| slot.borrow().as_ref().map_or(true, |root| within_local_root(std::path::Path::new(p), root))) {
        return err("DataSource.Error", "This project has not been authorized to read outside its folder.");
    }
    Ok(())
}

/// `std::fs::read` after the path and size checks.
pub(crate) fn read_file(p: &str) -> R<Vec<u8>> {
    local_path(p)?;
    let fail = |e: String| MError::new("DataSource.Error", format!("Could not read '{p}': {e}"));
    let md = std::fs::metadata(p).map_err(|e| fail(e.to_string()))?;
    if md.is_file() && md.len() > MAX_FILE {
        return err("DataSource.Error", format!("'{p}' is larger than 512 MiB; it was not read."));
    }
    std::fs::read(p).map_err(|e| fail(e.to_string()))
}

pub(crate) fn cap_items(n: u128) -> R<()> {
    if n > MAX_ITEMS {
        return err("Expression.Error", "The operation would produce more than 20 million items; it was stopped to protect memory.");
    }
    Ok(())
}

/// Cap for a rectangle padded out from sparse input: dense data may be larger, mostly-empty padding may not.
/// Proposed thresholds (MAX_ITEMS and 4x the filled cells), not measured.
pub(crate) fn cap_padded(area: u128, filled: u128) -> R<()> {
    if area > filled.saturating_mul(4) {
        cap_items(area)?;
    }
    Ok(())
}

pub(crate) fn cap_text(n: u128) -> R<()> {
    if n > MAX_TEXT {
        return err("Expression.Error", "The operation would produce more than 256 MiB of text; it was stopped to protect memory.");
    }
    Ok(())
}

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn opt<'a>(a: &'a [Value], i: usize, key: &str) -> Option<&'a Value> {
    match a.get(i) {
        Some(Value::Record(r)) => r.iter().find(|(k, _)| k == key).map(|x| &x.1),
        _ => None,
    }
}

fn bytes_of(v: &Value) -> R<Vec<u8>> {
    match v {
        Value::Binary(b) => Ok(b.as_ref().clone()),
        Value::Text(s) => Ok(s.as_bytes().to_vec()),
        o => err("Expression.Error", format!("We cannot convert a value of type {} to type Binary.", o.type_name())),
    }
}

fn has_bom(b: &[u8]) -> bool {
    b.starts_with(&[0xEF, 0xBB, 0xBF]) || b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF])
}

/// A Unicode byte order mark wins over the encoding argument (which is still validated).
fn decode_bom(b: &[u8], enc: Option<&Value>) -> R<String> {
    if has_bom(b) {
        decode(&[], enc)?;
        return decode(b, None);
    }
    decode(b, enc)
}

/// Decode with the encoding code (see encoding.rs); no code: UTF-8 unless a Unicode BOM says otherwise.
fn decode(b: &[u8], enc: Option<&Value>) -> R<String> {
    crate::encoding::decode(b, crate::encoding::code_of(enc)?)
}

fn drop_trailing_commas(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let (mut out, mut in_s, mut i) = (String::new(), false, 0);
    while i < c.len() {
        let ch = c[i];
        if in_s {
            out.push(ch);
            if ch == '\\' && i + 1 < c.len() {
                i += 1;
                out.push(c[i]);
            } else if ch == '"' {
                in_s = false;
            }
        } else if ch == ',' && c[i + 1..].iter().find(|x| !x.is_whitespace()).is_some_and(|x| matches!(x, ']' | '}')) {
        } else {
            in_s = ch == '"';
            out.push(ch);
        }
        i += 1;
    }
    out
}

/// `always`: a quote opens a quoted section anywhere in a field (CsvStyle.QuoteAlways, the engine default); otherwise only at the start of a field.
fn csv_rows(text: &str, delim: &str, always: bool, no_quotes: bool) -> R<Vec<Vec<String>>> {
    let mut rows = vec![];
    csv_each(text, delim, always, no_quotes, |row| {
        rows.push(row);
        Ok(true)
    })?;
    Ok(rows)
}

/// `csv_rows` entregando cada fila en cuanto se lee; `each` devuelve `false` para dejarlo (y entonces el resultado es `false`).
fn csv_each(text: &str, delim: &str, always: bool, no_quotes: bool, mut each: impl FnMut(Vec<String>) -> R<bool>) -> R<bool> {
    let mut row: Vec<String> = vec![];
    let mut cur = String::new();
    let mut in_q = false;
    let mut chars = text.chars().peekable();
    let mut started = false;
    let mut at_start = true;
    let dchars: Vec<char> = delim.chars().collect();
    while let Some(c) = chars.next() {
        started = true;
        // a delimiter of several characters: look ahead on a clone of the iterator
        let is_delim = !in_q && c == dchars[0] && {
            let mut look = chars.clone();
            dchars[1..].iter().all(|d| look.next() == Some(*d))
        };
        if is_delim {
            for _ in 1..dchars.len() {
                chars.next();
            }
            row.push(std::mem::take(&mut cur));
            at_start = true;
            continue;
        }
        // QuoteStyle.None (measured): quotes open a field only at its start, and a line break ends the row even inside quotes
        if in_q && no_quotes && (c == '\n' || c == '\r') {
            in_q = false;
        }
        if in_q {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_q = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' && (always || at_start) {
            in_q = true;
            at_start = false;
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            crate::eval::check_deadline()?;
            row.push(std::mem::take(&mut cur));
            if !each(std::mem::take(&mut row))? {
                return Ok(false);
            }
            started = false;
            at_start = true;
        } else {
            cur.push(c);
            at_start = false;
        }
    }
    if started || !cur.is_empty() || !row.is_empty() {
        row.push(cur);
        return each(row);
    }
    Ok(true)
}

/// El texto de un `Csv.Document` en forma de registro, listo para leerlo fila a fila (`stream.rs`).
pub(crate) struct CsvText {
    text: String,
    delim: String,
    always: bool,
    no_quotes: bool,
}

impl CsvText {
    /// `None` si alguna opción no es de las corrientes: la evaluación normal dirá qué pasa.
    pub(crate) fn open(bytes: &[u8], options: &[(String, Value)]) -> R<Option<CsvText>> {
        let mut delim = ",".to_string();
        let (mut encoding, mut always, mut no_quotes) = (None, true, false);
        for (name, value) in options {
            match (name.as_str(), value.strip()) {
                ("Delimiter", Value::Text(d)) if d.chars().count() == 1 => delim = d.clone(),
                ("Encoding", _) => encoding = Some(value),
                ("CsvStyle", Value::Num(n)) if *n == 0.0 || *n == 1.0 => always = *n != 0.0,
                ("QuoteStyle", Value::Num(n)) if *n == 0.0 || *n == 1.0 => no_quotes = *n == 0.0,
                _ => return Ok(None),
            }
        }
        Ok(Some(CsvText { text: decode_bom(bytes, encoding)?, delim, always: always && !no_quotes, no_quotes }))
    }

    pub(crate) fn each_row(&self, text: &str, each: impl FnMut(Vec<String>) -> R<bool>) -> R<bool> {
        csv_each(text, &self.delim, self.always, self.no_quotes, each)
    }

    pub(crate) fn whole(&self) -> &str {
        &self.text
    }

    /// El texto en la cabecera y hasta `parts` trozos de filas completas, que se pueden leer por separado.
    /// Solo se parte donde un salto de línea queda fuera de comillas; si no se puede saber, un solo trozo.
    pub(crate) fn split(&self, parts: usize) -> Vec<&str> {
        let whole = vec![self.text.as_str()];
        if !self.always || matches!(self.delim.as_str(), "\"" | "\n" | "\r") {
            return whole;
        }
        // con comillas que abren en cualquier sitio, se está fuera si van en número par
        let (mut cuts, mut quoted, mut wanted) = (vec![0], false, 1);
        for (i, b) in self.text.bytes().enumerate() {
            if b == b'"' {
                quoted = !quoted;
            } else if b == b'\n' && !quoted && i >= wanted {
                cuts.push(i + 1);
                if cuts.len() > parts {
                    break;
                }
                let start = cuts[1];
                wanted = start + (self.text.len() - start) / parts * (cuts.len() - 1);
            }
        }
        if cuts.len() < 2 {
            return whole;
        }
        cuts.push(self.text.len());
        cuts.dedup();
        cuts.windows(2).map(|w| &self.text[w[0]..w[1]]).collect()
    }
}

pub fn base64(b: &[u8]) -> String {
    let tbl = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for ch in b.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= ch.len() { tbl[((n >> (18 - 6 * k)) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

/// JSON -> M keeping the object keys in document order (a record is ordered; `serde_json::Value` sorts them).
struct Ordered(Value);

impl<'de> serde::Deserialize<'de> for Ordered {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(OrderedVisitor).map(Ordered)
    }
}

struct OrderedVisitor;

impl<'de> serde::de::Visitor<'de> for OrderedVisitor {
    type Value = Value;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, b: bool) -> Result<Value, E> {
        Ok(Value::Bool(b))
    }
    fn visit_i64<E>(self, n: i64) -> Result<Value, E> {
        Ok(Value::Num(n as f64))
    }
    fn visit_u64<E>(self, n: u64) -> Result<Value, E> {
        Ok(Value::Num(n as f64))
    }
    fn visit_f64<E>(self, n: f64) -> Result<Value, E> {
        Ok(Value::Num(n))
    }
    fn visit_str<E>(self, s: &str) -> Result<Value, E> {
        Ok(Value::text(s))
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
        let mut out = vec![];
        while let Some(Ordered(v)) = a.next_element()? {
            out.push(v);
        }
        Ok(Value::list(out))
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
        let mut out: Vec<(String, Value)> = vec![];
        let mut at = std::collections::HashMap::<String, usize>::new();
        while let Some((k, Ordered(v))) = a.next_entry::<String, Ordered>()? {
            // a repeated key keeps its first position and its last value
            match at.get(&k) {
                Some(&i) => out[i].1 = v,
                None => {
                    at.insert(k.clone(), out.len());
                    out.push((k, v));
                }
            }
        }
        Ok(Value::record(out))
    }
}

pub fn from_json(j: &serde_json::Value) -> Value {
    match j {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => Value::Num(n.as_f64().unwrap_or(f64::NAN)),
        serde_json::Value::String(s) => Value::text(s.clone()),
        serde_json::Value::Array(a) => Value::list(a.iter().map(from_json).collect()),
        serde_json::Value::Object(o) => Value::record(o.iter().map(|(k, v)| (k.clone(), from_json(v))).collect()),
    }
}

pub fn to_json(v: &Value) -> R<serde_json::Value> {
    use serde_json::Value as J;
    Ok(match v {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Num(n) if n.is_finite() && n.fract() == 0.0 && n.abs() < 9e15 => serde_json::json!(*n as i64),
        Value::Num(n) if n.is_finite() => serde_json::json!(n),
        Value::Num(_) => J::Null,
        Value::Meta(v, _) => return to_json(v),
        Value::Err(e) => return Err((**e).clone()),
        Value::Text(s) => J::String(s.clone()),
        Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_) => J::String(crate::lib_date::iso(v)),
        Value::Duration(s) => J::String(crate::lib_date::iso_duration(*s)),
        Value::List(l) => J::Array(l.iter().map(to_json).collect::<R<_>>()?),
        Value::Record(r) => J::Object(r.iter().map(|(k, v)| to_json(v).map(|x| (k.clone(), x))).collect::<R<_>>()?),
        Value::Table(t) => J::Array(t.rows.iter().map(|r| to_json(&Value::record(t.cols.iter().cloned().zip(r.iter().cloned()).collect()))).collect::<R<_>>()?),
        o => return err("Expression.Error", format!("We cannot serialize a value of type {}.", o.type_name())),
    })
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    match name {
        "TextEncoding.Utf8" => return Ok(Value::Num(65001.0)),
        "TextEncoding.Ascii" => return Ok(Value::Num(20127.0)),
        "TextEncoding.Windows" => return Ok(Value::Num(1252.0)),
        "TextEncoding.Utf16" => return Ok(Value::Num(1200.0)),
        "QuoteStyle.None" => return Ok(Value::Num(0.0)),
        "QuoteStyle.Csv" => return Ok(Value::Num(1.0)),
        "BinaryEncoding.Base64" => return Ok(Value::Num(0.0)),
        "BinaryEncoding.Hex" => return Ok(Value::Num(1.0)),
        _ => {}
    }
    let v = arg(a, 0)?;
    if matches!(v, Value::Null) && name != "Json.FromValue" {
        return Ok(Value::Null);
    }
    match name {
        "Binary.FromText" => {
            let s = v.as_text()?;
            match a.get(1) {
                Some(Value::Num(e)) if *e == 1.0 => {
                    let cs: Vec<char> = s.chars().collect();
                    if cs.len() % 2 == 1 {
                        return err("DataFormat.Error", "The hexadecimal string must have an even number of characters.");
                    }
                    let d = |c: char| c.to_digit(16).filter(|_| c.is_ascii());
                    let b: Option<Vec<u8>> = cs.chunks(2).map(|p| Some((d(p[0])? * 16 + d(p[1])?) as u8)).collect();
                    Ok(Value::Binary(Rc::new(b.ok_or_else(|| MError::new("DataFormat.Error", "Invalid hexadecimal digit."))?)))
                }
                Some(Value::Num(_)) | None if matches!(a.get(1), Some(Value::Num(e)) if *e == 0.0) || a.get(1).is_none() => {
                    if s.len() % 4 != 0 {
                        return err("Expression.Error", "Invalid binary encoding.");
                    }
                    let tbl = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                    let mut out = vec![];
                    let (mut acc, mut bits) = (0u32, 0);
                    for c in s.bytes().filter(|c| *c != b'=') {
                        let Some(p) = tbl.iter().position(|t| *t == c) else { return err("Expression.Error", "Invalid base64 text.") };
                        acc = (acc << 6) | p as u32;
                        bits += 6;
                        if bits >= 8 {
                            bits -= 8;
                            out.push((acc >> bits) as u8);
                            acc &= (1 << bits) - 1;
                        }
                    }
                    Ok(Value::Binary(Rc::new(out)))
                }
                _ => err("Expression.Error", "Unsupported binary encoding."),
            }
        }
        "Text.ToBinary" => {
            let s = v.as_text()?;
            let bom = match a.get(2).map(|x| x.strip()) {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(o) => return err("Expression.Error", format!("We cannot convert the value {} to type Logical.", o.show())),
            };
            Ok(Value::Binary(Rc::new(crate::encoding::encode(s, crate::encoding::code_of(a.get(1))?, bom)?)))
        }
        "Binary.Length" => Ok(Value::Num(bytes_of(v)?.len() as f64)),
        "Binary.Buffer" => Ok(v.clone()),
        "Binary.ToText" => {
            let b = bytes_of(v)?;
            Ok(Value::text(match a.get(1) {
                Some(Value::Num(e)) if *e == 1.0 => b.iter().map(|x| format!("{x:02x}")).collect::<String>(),
                _ => {
                    let tbl = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                    let mut s = String::new();
                    for ch in b.chunks(3) {
                        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
                        for k in 0..4 {
                            if k <= ch.len() {
                                s.push(tbl[((n >> (18 - 6 * k)) & 63) as usize] as char);
                            } else {
                                s.push('=');
                            }
                        }
                    }
                    s
                }
            }))
        }
        "Text.FromBinary" => Ok(Value::text(decode(&bytes_of(v)?, a.get(1))?)),
        "File.Contents" => {
            let p = v.as_text()?;
            if !files_allowed() {
                return err("Expression.Error", "Local file access is disabled in this session.");
            }
            let bytes = read_file(p)?;
            Ok(Value::Binary(Rc::new(bytes)))
        }
        "Lines.FromText" => {
            let s = v.as_text()?;
            if s.is_empty() {
                return Ok(Value::list(vec![]));
            }
            Ok(Value::list(s.split('\n').map(|l| Value::text(l.trim_end_matches('\r'))).collect::<Vec<_>>().into_iter().collect::<Vec<_>>()).trim_trailing_empty())
        }
        "Lines.FromBinary" => {
            let b = bytes_of(v)?;
            let s = decode_bom(&b, a.get(3))?;
            Ok(Value::list(s.split('\n').map(|l| Value::text(l.trim_end_matches('\r'))).collect()).trim_trailing_empty())
        }
        "Lines.ToText" => {
            let sep = match a.get(1) {
                Some(Value::Text(s)) => s.clone(),
                _ => "\r\n".into(),
            };
            let lines = v.as_list()?.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<Vec<_>>>()?;
            Ok(Value::text(lines.iter().map(|l| format!("{l}{sep}")).collect::<String>()))
        }
        "Json.Document" => {
            let text = match v {
                Value::Text(s) => s.clone(),
                o => decode(&bytes_of(o)?, a.get(1))?,
            };
            // the engine's reader tolerates trailing commas
            serde_json::from_str::<Ordered>(&text)
                .or_else(|e| serde_json::from_str::<Ordered>(&drop_trailing_commas(&text)).map_err(|_| e))
                .map(|j| j.0)
                .map_err(|e| MError::new("DataFormat.Error", format!("We found extra characters at the end of JSON input. ({e})")))
        }
        "Json.FromValue" => Ok(Value::Binary(Rc::new(to_json(v)?.to_string().into_bytes()))),
        "Csv.Document" => {
            // Csv.Document(source, columns?, delimiter?, extraValues?, encoding?) or (source, [Delimiter, Columns, Encoding, CsvStyle, QuoteStyle]).
            // Measured (oracle/m_formats.txt): the record form silently drops values beyond the column count (an ExtraValues field is accepted and ignored);
            // the positional form takes ExtraValues (List=0 adds a trailing list column, Error=1 (default) raises, Ignore=2 drops).
            let rec = matches!(a.get(1), Some(Value::Record(_)));
            if let Some(Value::Record(r)) = a.get(1) {
                for (k, v) in r.iter() {
                    match k.as_str() {
                        "Delimiter" | "Columns" | "Encoding" | "ExtraValues" => {}
                        "CsvStyle" if matches!(v.strip(), Value::Num(n) if *n == 0.0 || *n == 1.0) => {}
                        "CsvStyle" => return err("Expression.Error", "The specified CsvStyle is not valid."),
                        "QuoteStyle" if matches!(v.strip(), Value::Num(n) if *n == 0.0 || *n == 1.0) => {}
                        "QuoteStyle" => return err("Expression.Error", "The specified QuoteStyle value is not valid."),
                        other => return err("Expression.Error", format!("The Csv.Document parameter '{other}' is not valid.")),
                    }
                }
            }
            let o = |k: &str| opt(a, 1, k);
            let enc = o("Encoding").or(a.get(4));
            let text = match v {
                Value::Text(s) => s.clone(),
                src => {
                    let b = bytes_of(src)?;
                    // a Unicode byte order mark wins over the Encoding argument
                    decode_bom(&b, enc)?
                }
            };
            let delim: String = match o("Delimiter").or(a.get(2)) {
                // the record form takes one character; the positional form also accepts a longer delimiter (the engine rejects one repeated character)
                Some(Value::Text(d)) if d.chars().count() == 1 || (!rec && !d.is_empty() && !d.chars().all(|c| Some(c) == d.chars().next())) => d.clone(),
                Some(Value::Text(_)) => return err("Expression.Error", "The value is not a single-character string."),
                Some(Value::Null) | None => ",".into(),
                Some(other) => return err("Expression.Error", format!("We cannot convert a value of type {} to type Text.", other.type_name())),
            };
            let always = !matches!(o("CsvStyle"), Some(Value::Num(q)) if *q == 0.0);
            let no_quotes = matches!(o("QuoteStyle"), Some(Value::Num(q)) if *q == 0.0);
            let rows = csv_rows(&text, &delim, always && !no_quotes, no_quotes)?;
            drop(text); // las celdas ya tienen su propio texto
            let colspec = match a.get(1) {
                Some(Value::Record(_)) => o("Columns"),
                other => other,
            };
            let names: Option<Vec<String>> = match colspec {
                Some(Value::List(l)) => Some(l.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?),
                Some(Value::Type(t)) => Some(crate::ty::field_names(t)),
                Some(Value::Null) | None | Some(Value::Num(_)) => None,
                Some(_) => return err("Expression.Error", "The columns parameter must be null, specify the number of columns, a list of column names or a table type."),
            };
            let col_tys: Option<Vec<crate::ty::Ty>> = match colspec {
                Some(Value::Type(t)) => Some(crate::ty::field_types(t)),
                _ => None,
            };
            let extra_mode = if rec { 2 } else { a.get(3).and_then(|v| if let Value::Num(n) = v.strip() { Some(*n as i64) } else { None }).unwrap_or(1) };
            let fixed = names.is_some() || matches!(colspec, Some(Value::Num(_)));
            let width = match (&names, colspec) {
                (Some(n), _) => n.len(),
                (None, Some(Value::Num(n))) => *n as usize,
                _ => rows.first().map_or(0, |r| r.len()),
            };
            cap_padded((rows.len().max(1) as u128).saturating_mul(width as u128), rows.iter().map(|r| r.len() as u128).sum())?;
            if extra_mode == 1 && !(rec && fixed) && rows.iter().any(|r| r.len() > width) {
                return err("Expression.Error", "There are more columns in the CSV row than expected.");
            }
            let mut cols = names.unwrap_or_else(|| (1..=width).map(|i| format!("Column{i}")).collect());
            let list_extra = extra_mode == 0 && !rec;
            let rows: Vec<Vec<Value>> = rows
                .into_iter()
                .map(|mut r| {
                    let extra: Vec<Value> = if r.len() > width { r.split_off(width).into_iter().map(Value::text).collect() } else { vec![] };
                    r.resize(width, String::new());
                    let mut out: Vec<Value> = r.into_iter().map(Value::text).collect();
                    if list_extra {
                        out.push(Value::list(extra));
                    }
                    out
                })
                .collect();
            let mut tys = col_tys.unwrap_or_else(|| vec![crate::ty::prim("text").unwrap(); width]);
            tys.resize(width, crate::ty::prim("text").unwrap());
            if list_extra {
                cols.push(format!("Column{}", width + 1));
                tys.push(crate::ty::prim("list").unwrap());
            }
            let mut t = Table::new(cols, rows);
            t.types = tys;
            Ok(Value::Table(Rc::new(t)))
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

trait TrimEnd {
    fn trim_trailing_empty(self) -> Value;
}

impl TrimEnd for Value {
    /// Lines.FromText yields no trailing empty line for text ending in a line break.
    fn trim_trailing_empty(self) -> Value {
        match self {
            Value::List(l) => {
                let mut v = l.as_ref().clone();
                if matches!(v.last(), Some(Value::Text(s)) if s.is_empty()) && v.len() > 1 {
                    v.pop();
                }
                Value::list(v)
            }
            o => o,
        }
    }
}

#[cfg(test)]
mod cancel_tests {
    #[test]
    fn an_active_cancellation_stops_the_csv_reader() {
        let cancel = crate::OutboundCancel::default();
        cancel.cancel();
        crate::with_cancel(&cancel, || assert!(super::csv_rows("a\n", ",", true, false).is_err()));
        assert_eq!(super::csv_rows("a\n", ",", true, false).unwrap().len(), 1);
    }
}

#[test]
fn automatic_project_reads_stay_under_the_local_root() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    with_local_root(root, || {
        assert!(local_path(root.join("Cargo.toml").to_str().unwrap()).is_ok());
        assert_eq!(local_path(root.join("src/../Cargo.toml").to_str().unwrap()).is_ok(), cfg!(windows));
        assert!(local_path(root.join("falta/datos.csv").to_str().unwrap()).is_ok());
        assert!(local_path(root.join("../otro.csv").to_str().unwrap()).is_err());
        let outside = root.parent().unwrap();
        assert!(local_path(outside.to_str().unwrap()).is_err());
    });
}


#[test]
fn fill_down_replaces_null_but_keeps_an_empty_csv_field() {
    let (value, _) = crate::eval_queries(
        r#"let
            Csv = Csv.Document(Text.ToBinary("City,Id#(lf)Quito,1#(lf),2")),
            WithNull = Table.InsertRows(Table.PromoteHeaders(Csv), 1, {[City = null, Id = "3"]})
        in Table.FillDown(WithNull, {"City"})"#,
        &[], None,
    ).unwrap();
    let table = value.as_table().unwrap();
    assert_eq!(table.rows.iter().map(|row| row[0].as_text().unwrap()).collect::<Vec<_>>(),
        vec!["Quito", "Quito", ""]);
}
