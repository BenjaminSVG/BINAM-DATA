use crate::parser::FnDef;
use std::cmp::Ordering;
use std::rc::Rc;

use crate::eval::Env;

#[derive(Debug, Clone)]
pub struct MError {
    pub reason: String,
    pub message: String,
    pub detail: Value,
    /// (Message.Format, Message.Parameters, ErrorCode) when the error was raised from an error record
    pub extra: Option<Rc<(Value, Value, Value)>>,
}

impl MError {
    pub fn new(reason: &str, message: impl Into<String>) -> Self {
        MError { reason: reason.into(), message: message.into(), detail: Value::Null, extra: None }
    }
}

impl std::fmt::Display for MError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}: {}", self.reason, self.message)
    }
}

pub type R<T> = Result<T, MError>;

pub fn err<T>(reason: &str, msg: impl Into<String>) -> R<T> {
    Err(MError::new(reason, msg))
}

pub trait PendingRows: std::fmt::Debug {
    fn load(&self) -> R<Rc<Table>>;

    fn can_load(&self) -> bool {
        true
    }
}

impl PendingRows for MError {
    fn load(&self) -> R<Rc<Table>> {
        Err(self.clone())
    }

    fn can_load(&self) -> bool {
        false
    }
}

pub(crate) struct DeferredRows {
    load: Box<dyn Fn() -> R<Rc<Table>>>,
    cached: std::cell::OnceCell<Rc<Table>>,
}

impl DeferredRows {
    pub(crate) fn new(load: impl Fn() -> R<Rc<Table>> + 'static) -> Rc<Self> {
        Rc::new(Self { load: Box::new(load), cached: std::cell::OnceCell::new() })
    }
}

impl std::fmt::Debug for DeferredRows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DeferredRows")
    }
}

impl PendingRows for DeferredRows {
    fn load(&self) -> R<Rc<Table>> {
        if let Some(table) = self.cached.get() {
            return Ok(table.clone());
        }
        let table = (self.load)()?;
        let _ = self.cached.set(table.clone());
        Ok(table)
    }
}

#[derive(Debug, Clone)]
pub struct Table {
    pub cols: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    /// column types (empty = untyped, every column `any`)
    pub types: Vec<Ty>,
    pub keys: Vec<Key>,
    /// The schema is known before the rows are requested.
    pub pending: Option<Rc<dyn PendingRows>>,
}

impl Table {
    pub fn new(cols: Vec<String>, rows: Vec<Vec<Value>>) -> Table {
        Table { cols, rows, types: vec![], keys: vec![], pending: None }
    }
    pub fn col_ty(&self, i: usize) -> Ty {
        self.types.get(i).cloned().unwrap_or_else(crate::ty::any)
    }
    /// Same data with the column types of `src` carried over by column name.
    pub fn with_types_from(mut self, src: &Table) -> Table {
        if !src.types.is_empty() && self.types.is_empty() {
            self.types = self.cols.iter().map(|c| src.cols.iter().position(|x| x == c).map_or_else(crate::ty::any, |i| src.col_ty(i))).collect();
        }
        self
    }
}

impl PartialEq for Table {
    fn eq(&self, o: &Table) -> bool {
        self.cols == o.cols && self.rows == o.rows
    }
}
use crate::ty::{Key, Ty};

#[derive(Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Text(String),
    /// days since 1970-01-01
    Date(i64),
    /// seconds since 1970-01-01T00:00:00
    DateTime(i64), // 100 ns ticks since 1970-01-01
    /// seconds since the epoch (local) and the zone offset in minutes
    DateTimeZone(i64, i32),
    /// seconds since midnight
    Time(f64),
    Duration(f64),
    Binary(Rc<Vec<u8>>),
    List(Rc<Vec<Value>>),
    Record(Rc<Vec<(String, Value)>>),
    Table(Rc<Table>),
    Func(Func),
    Type(Rc<Ty>),
    /// an action value (Action.*, TableAction.*, ...): never run, not comparable, not serializable (lib_measured.rs)
    Action(Rc<String>),
    /// a value with metadata (`v meta [..]`); operators and library functions see through it
    Meta(Rc<Value>, Rc<Vec<(String, Value)>>),
    /// an error stored in a container (record field, list item, table cell); raised when the item is used
    Err(Rc<MError>),
}

#[derive(Clone)]
pub enum Func {
    Closure(Rc<FnDef>, Rc<Env>),
    Builtin(String, Rc<dyn Fn(&[Value]) -> R<Value>>),
    /// a binary format (parser from bytes to a value), see lib_binfmt
    Format(crate::lib_binfmt::Fmt),
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", self.show())
    }
}

/// Huella de una clave, coherente con `PartialEq`: dos claves iguales dan la misma. Los tipos compuestos comparten huella.
pub(crate) fn huella(k: &[Value]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in k {
        match v.strip() {
            Value::Null => 0u8.hash(&mut h),
            Value::Bool(b) => (1u8, b).hash(&mut h),
            Value::Num(n) => (2u8, (n + 0.0).to_bits()).hash(&mut h),
            Value::Text(s) => (3u8, s).hash(&mut h),
            Value::Date(d) => (4u8, d).hash(&mut h),
            Value::DateTime(d) => (5u8, d).hash(&mut h),
            _ => 6u8.hash(&mut h),
        }
    }
    h.finish()
}

/// Posiciones ya vistas por huella de su clave: evita comparar cada fila con todas las demas.
#[derive(Default)]
pub(crate) struct Indice(std::collections::HashMap<u64, Vec<usize>>);

impl Indice {
    pub(crate) fn candidatos(&self, h: u64) -> &[usize] {
        self.0.get(&h).map_or(&[], |v| v)
    }
    pub(crate) fn anota(&mut self, h: u64, i: usize) {
        self.0.entry(h).or_default().push(i);
    }
    /// Primera posicion con esta clave; si no la hay, anota `i`.
    pub(crate) fn busca_o_anota(&mut self, k: &[Value], i: usize, clave: impl Fn(usize, &[Value]) -> bool) -> Option<usize> {
        let h = huella(k);
        let ya = self.candidatos(h).iter().copied().find(|&j| clave(j, k));
        if ya.is_none() {
            self.anota(h, i);
        }
        ya
    }
}

impl PartialEq for Value {
    fn eq(&self, o: &Value) -> bool {
        use Value::*;
        match (self, o) {
            (Null, Null) => true,
            (Bool(a), Bool(b)) => a == b,
            (Num(a), Num(b)) => a == b,
            (Text(a), Text(b)) => a == b,
            (Date(a), Date(b)) => a == b,
            (Binary(a), Binary(b)) => a == b,
            (DateTime(a), DateTime(b)) => a == b,
            (Time(a), Time(b)) | (Duration(a), Duration(b)) => a == b,
            (DateTimeZone(a, x), DateTimeZone(b, y)) => a - *x as i64 * 600_000_000 == b - *y as i64 * 600_000_000,
            (List(a), List(b)) => a == b,
            (Record(a), Record(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.iter().any(|(k2, v2)| k == k2 && v == v2)),
            (Table(a), Table(b)) => a == b,
            (Type(a), Type(b)) => Rc::ptr_eq(a, b) || **a == **b,
            // the constant function of an expression record (RowExpression.*): two such records of the same shape are equal
            (Value::Func(crate::value::Func::Builtin(a, _)), Value::Func(crate::value::Func::Builtin(b, _))) => a.starts_with("RowExpression.") && a == b,
            (Meta(a, _), b) => **a == *b,
            (a, Meta(b, _)) => *a == **b,
            _ => false,
        }
    }
}

pub fn fmt_num(n: f64) -> String {
    if n.is_nan() {
        "#nan".into()
    } else if n.is_infinite() {
        if n > 0.0 { "#infinity".into() } else { "-#infinity".into() }
    } else if n == n.trunc() && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        // shortest round-trip form, 15 significant digits like M
        let s = format!("{:.15e}", n);
        let v: f64 = s.parse().unwrap_or(n);
        let _ = v;
        let t = format!("{}", n);
        t
    }
}

impl Value {
    pub fn list(v: Vec<Value>) -> Value {
        Value::List(Rc::new(v))
    }
    pub fn record(v: Vec<(String, Value)>) -> Value {
        Value::Record(Rc::new(v))
    }
    pub fn text(s: impl Into<String>) -> Value {
        Value::Text(s.into())
    }
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "logical",
            Value::Num(_) => "number",
            Value::Text(_) => "text",
            Value::Date(_) => "date",
            Value::DateTime(_) => "datetime",
            Value::DateTimeZone(..) => "datetimezone",
            Value::Time(_) => "time",
            Value::Duration(_) => "duration",
            Value::Binary(_) => "binary",
            Value::List(_) => "list",
            Value::Record(_) => "record",
            Value::Table(_) => "table",
            Value::Func(_) => "function",
            Value::Type(_) => "type",
            Value::Action(_) => "action",
            Value::Meta(v, _) => v.type_name(),
            Value::Err(_) => "error",
        }
    }

    /// Owned value without its metadata.
    pub fn unmeta(self) -> Value {
        match self {
            Value::Meta(v, _) => v.as_ref().clone().unmeta(),
            v => v,
        }
    }

    /// The value without its metadata.
    pub fn strip(&self) -> &Value {
        match self {
            Value::Meta(v, _) => v.strip(),
            v => v,
        }
    }

    /// Editor-style rendering of a value (what `Text.From` does not give for structured values).
    pub fn show(&self) -> String {
        match self {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Num(n) => fmt_num(*n),
            Value::Text(s) => format!("\"{}\"", s.replace('"', "\"\"")),
            Value::Date(d) => {
                let (y, m, dd) = crate::lib_date::civil_from_days(*d);
                format!("#date({y}, {m}, {dd})")
            }
            Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_) => format!("#{}(\"{}\")", self.type_name(), crate::lib_date::iso(self)),
            Value::Duration(s) => format!("#duration({})", crate::lib_date::duration_text(*s)),
            Value::Binary(b) => format!("#binary({} bytes)", b.len()),
            Value::List(v) => format!("{{{}}}", v.iter().map(|x| x.show()).collect::<Vec<_>>().join(", ")),
            Value::Record(r) => format!("[{}]", r.iter().map(|(k, v)| format!("{} = {}", k, v.show())).collect::<Vec<_>>().join(", ")),
            Value::Table(t) => format!("#table({{{}}}, {{{}}})", t.cols.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", "), t.rows.iter().map(|r| Value::list(r.clone()).show()).collect::<Vec<_>>().join(", ")),
            Value::Func(_) => "function".into(),
            Value::Type(t) => format!("type {}", t.show()),
            Value::Action(n) => format!("action {n}"),
            Value::Meta(v, _) => v.show(),
            Value::Err(e) => format!("error {}", e.message),
        }
    }

    pub fn as_num(&self) -> R<f64> {
        match self.strip() {
            Value::Err(e) => Err((**e).clone()),
            Value::Num(n) => Ok(*n),
            v => err("Expression.Error", format!("We cannot convert {} to type Number.", v.type_name())),
        }
    }
    pub fn as_text(&self) -> R<&str> {
        match self.strip() {
            Value::Err(e) => Err((**e).clone()),
            Value::Text(s) => Ok(s),
            v => err("Expression.Error", format!("We cannot convert {} to type Text.", v.type_name())),
        }
    }
    pub fn as_list(&self) -> R<Rc<Vec<Value>>> {
        match self.strip() {
            Value::Err(e) => Err((**e).clone()),
            Value::List(v) => Ok(v.clone()),
            v => err("Expression.Error", format!("We cannot convert {} to type List.", v.type_name())),
        }
    }
    pub fn as_bool(&self) -> R<bool> {
        match self.strip() {
            Value::Err(e) => Err((**e).clone()),
            Value::Bool(b) => Ok(*b),
            v => err("Expression.Error", format!("We cannot convert {} to type Logical.", v.type_name())),
        }
    }
    pub fn as_table(&self) -> R<Rc<Table>> {
        match self.strip() {
            Value::Err(e) => Err((**e).clone()),
            Value::Table(t) => Ok(t.clone()),
            v => err("Expression.Error", format!("We cannot convert {} to type Table.", v.type_name())),
        }
    }
}

/// Total order used by sorting and comparison operators: null < logical < number < text.
pub fn compare(a: &Value, b: &Value) -> Ordering {
    use Value::*;
    let (a, b) = (a.strip(), b.strip());
    fn rank(v: &Value) -> u8 {
        match v {
            Null => 0,
            Bool(_) => 1,
            Num(_) => 2,
            Text(_) => 3,
            _ => 4,
        }
    }
    match (a, b) {
        (Bool(x), Bool(y)) => x.cmp(y),
        (Num(x), Num(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Text(x), Text(y)) => x.cmp(y),
        (Date(x), Date(y)) => x.cmp(y),
        (DateTime(x), DateTime(y)) => x.cmp(y),
        (Time(x), Time(y)) | (Duration(x), Duration(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (DateTimeZone(x, p), DateTimeZone(y, q)) => (x - *p as i64 * 600_000_000).cmp(&(y - *q as i64 * 600_000_000)),
        (List(x), List(y)) => {
            for (p, q) in x.iter().zip(y.iter()) {
                let o = compare(p, q);
                if o != Ordering::Equal {
                    return o;
                }
            }
            x.len().cmp(&y.len())
        }
        _ => rank(a).cmp(&rank(b)),
    }
}
