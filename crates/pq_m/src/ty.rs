//! M type values (`type number`, `type table [a = text]`, `type function (x as number) as any`, ...).
//! Semantics checked against the engine: `Value.Is` is a shallow kind test, `Type.Is` only relates a type to a bare kind
//! (`list`, `record`, `table`, `function`, primitives, nullable, any/anynonnull); two ascribed compound types never compare equal.

use crate::value::*;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Fld {
    pub name: String,
    pub ty: Ty,
    pub opt: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub cols: Vec<String>,
    pub primary: bool,
}

#[derive(Clone, Debug)]
pub enum Ty {
    /// primitive kinds and numeric facet types: any anynonnull none null logical number Int8 Int16 Int32 Int64 Byte Single Double Decimal Currency Percentage
    /// text date datetime datetimezone time duration binary type action function list record table
    P(&'static str),
    Nullable(Rc<Ty>),
    ListOf(Rc<Ty>),
    Rec { fields: Vec<Fld>, open: bool },
    Tab { fields: Vec<Fld>, keys: Vec<Key> },
    Fun { params: Vec<Fld>, ret: Rc<Ty> },
}

const NUMERIC: &[&str] = &["number", "Int8", "Int16", "Int32", "Int64", "Byte", "Single", "Double", "Decimal", "Currency", "Percentage"];
const PRIMS: &[&str] = &["any", "anynonnull", "none", "null", "logical", "text", "date", "datetime", "datetimezone", "time", "duration", "binary", "type", "action", "function", "list", "record", "table"];

impl PartialEq for Ty {
    /// Primitive and nullable-primitive types compare by name; ascribed compound types are never equal (as in the engine).
    fn eq(&self, o: &Ty) -> bool {
        match (self, o) {
            (Ty::P(a), Ty::P(b)) => a == b,
            (Ty::Nullable(a), Ty::Nullable(b)) => a == b,
            _ => false,
        }
    }
}

pub fn any() -> Ty {
    Ty::P("any")
}

/// The primitive type for a source-level name (`number`, `Int64.Type`, ...).
pub fn prim(name: &str) -> Option<Ty> {
    if let Some(p) = PRIMS.iter().chain(NUMERIC.iter()).find(|p| **p == name) {
        return Some(Ty::P(p));
    }
    let b = name.strip_suffix(".Type")?;
    Some(Ty::P(match b {
        "Any" => "any",
        "None" => "none",
        "Null" => "null",
        "Logical" => "logical",
        "Number" => "number",
        "Text" | "Character" | "Guid" | "Uri" | "Password" => "text",
        "Date" => "date",
        "DateTime" => "datetime",
        "DateTimeZone" => "datetimezone",
        "Time" => "time",
        "Duration" => "duration",
        "Binary" => "binary",
        "Type" => "type",
        "Action" => "action",
        "Function" => "function",
        "List" => "list",
        "Record" => "record",
        "Table" => "table",
        n => NUMERIC.iter().find(|x| **x == n)?,
    }))
}

pub fn nullable(t: Ty) -> Ty {
    match t {
        Ty::Nullable(_) | Ty::P("any" | "null") => t,
        t => Ty::Nullable(Rc::new(t)),
    }
}

pub fn non_nullable(t: &Ty) -> Ty {
    match t {
        Ty::Nullable(x) => x.as_ref().clone(),
        t => t.clone(),
    }
}

pub fn is_nullable(t: &Ty) -> bool {
    matches!(t, Ty::Nullable(_) | Ty::P("any" | "null"))
}

pub fn kind(t: &Ty) -> &'static str {
    match t {
        Ty::P(n) if NUMERIC.contains(n) => "number",
        Ty::P("anynonnull") => "any",
        Ty::P(n) => n,
        Ty::Nullable(x) => kind(x),
        Ty::ListOf(_) => "list",
        Ty::Rec { .. } => "record",
        Ty::Tab { .. } => "table",
        Ty::Fun { .. } => "function",
    }
}

/// `TypeName` column of Table.Schema.
pub fn type_name(t: &Ty) -> String {
    match non_nullable(t) {
        Ty::P(n) if n != "number" && NUMERIC.contains(&n) => format!("{n}.Type"),
        t => match kind(&t) {
            "datetime" => "DateTime.Type".into(),
            "datetimezone" => "DateTimeZone.Type".into(),
            k => {
                let mut c = k.chars();
                format!("{}{}.Type", c.next().unwrap().to_uppercase(), c.as_str())
            }
        },
    }
}

fn fields_show(f: &[Fld], open: bool) -> String {
    let mut v: Vec<String> = f.iter().map(|x| format!("{}{} = {}", if x.opt { "optional " } else { "" }, x.name, x.ty.show())).collect();
    if open {
        v.push("...".into());
    }
    format!("[{}]", v.join(", "))
}

impl Ty {
    pub fn show(&self) -> String {
        match self {
            Ty::P(n) => n.to_string(),
            Ty::Nullable(t) => format!("nullable {}", t.show()),
            Ty::ListOf(t) => format!("{{{}}}", t.show()),
            Ty::Rec { fields, open } => fields_show(fields, *open),
            Ty::Tab { fields, .. } => format!("table {}", fields_show(fields, false)),
            Ty::Fun { params, ret } => format!("function ({}) as {}", params.iter().map(|p| format!("{}{} as {}", if p.opt { "optional " } else { "" }, p.name, p.ty.show())).collect::<Vec<_>>().join(", "), ret.show()),
        }
    }
}

/// `Value.Is` / `is`: a shallow kind test (the engine does not check fields, items or numeric facets).
pub fn value_is(v: &Value, t: &Ty) -> bool {
    let v = v.strip();
    match t {
        Ty::Nullable(x) => matches!(v, Value::Null) || value_is(v, x),
        Ty::P(n) => match (*n, v) {
            ("any", _) => true,
            ("anynonnull", v) => !matches!(v, Value::Null),
            ("action", Value::Action(_)) => true,
            ("none", _) | ("action", _) => false,
            ("null", Value::Null) => true,
            (n, Value::Num(_)) if NUMERIC.contains(&n) => true,
            ("logical", Value::Bool(_)) | ("text", Value::Text(_)) | ("date", Value::Date(_)) | ("datetime", Value::DateTime(_)) | ("datetimezone", Value::DateTimeZone(..)) | ("time", Value::Time(_)) | ("duration", Value::Duration(_)) | ("binary", Value::Binary(_)) => true,
            ("type", Value::Type(_)) | ("function", Value::Func(_)) | ("list", Value::List(_)) | ("record", Value::Record(_)) | ("table", Value::Table(_)) => true,
            _ => false,
        },
        Ty::ListOf(_) => matches!(v, Value::List(_)),
        Ty::Rec { .. } => matches!(v, Value::Record(_)),
        Ty::Tab { .. } => matches!(v, Value::Table(_)),
        Ty::Fun { .. } => matches!(v, Value::Func(_)),
    }
}

fn bare(t: &Ty) -> bool {
    match t {
        Ty::P(_) => true,
        Ty::ListOf(x) => matches!(x.as_ref(), Ty::P("any")),
        Ty::Rec { fields, open } => fields.is_empty() && *open,
        _ => false,
    }
}

/// `Type.Is(a, b)`.
pub fn type_is(a: &Ty, b: &Ty) -> bool {
    let accepts_null = is_nullable(b);
    let (a0, b0) = (non_nullable(a), non_nullable(b));
    if is_nullable(a) && !accepts_null {
        return false;
    }
    if matches!(a, Ty::P("null")) {
        return accepts_null;
    }
    if matches!(a0, Ty::P("any")) {
        return matches!(b0, Ty::P("any"));
    }
    match (&a0, &b0) {
        (_, Ty::P("any")) => true,
        (Ty::P("none"), _) => matches!(b0, Ty::P("none")),
        (Ty::P("anynonnull"), _) => matches!(b0, Ty::P("anynonnull")),
        (_, Ty::P("anynonnull")) => !matches!(a0, Ty::P("null")),
        (Ty::P(x), Ty::P(y)) => x == y || (NUMERIC.contains(x) && NUMERIC.contains(y)),
        _ => bare(&b0) && kind(&a0) == kind(&b0),
    }
}

/// The type `Value.Type` reports for a value.
pub fn of_value(v: &Value) -> Ty {
    match v.strip() {
        Value::Null => Ty::P("null"),
        Value::Bool(_) => Ty::P("logical"),
        Value::Num(_) => Ty::P("number"),
        Value::Text(_) => Ty::P("text"),
        Value::Date(_) => Ty::P("date"),
        Value::DateTime(_) => Ty::P("datetime"),
        Value::DateTimeZone(..) => Ty::P("datetimezone"),
        Value::Time(_) => Ty::P("time"),
        Value::Duration(_) => Ty::P("duration"),
        Value::Binary(_) => Ty::P("binary"),
        Value::List(_) => Ty::P("list"),
        Value::Record(r) => Ty::Rec { fields: r.iter().map(|(k, _)| Fld { name: k.clone(), ty: any(), opt: false }).collect(), open: false },
        Value::Table(t) => table_ty(t),
        Value::Func(f) => crate::eval::func_type(f),
        Value::Type(_) => Ty::P("type"),
        Value::Action(_) => Ty::P("action"),
        Value::Meta(..) | Value::Err(_) => any(),
    }
}

pub fn table_ty(t: &Table) -> Ty {
    Ty::Tab { fields: t.cols.iter().enumerate().map(|(i, c)| Fld { name: c.clone(), ty: t.types.get(i).cloned().unwrap_or_else(any), opt: false }).collect(), keys: t.keys.clone() }
}

/// Declared row type fields of a table type (a bare `table` has none).
pub fn tab_fields(t: &Ty) -> Option<(&[Fld], &[Key])> {
    match t {
        Ty::Tab { fields, keys } => Some((fields, keys)),
        Ty::Nullable(x) => tab_fields(x),
        _ => None,
    }
}

pub fn field_names(t: &Ty) -> Vec<String> {
    match t {
        Ty::Rec { fields, .. } | Ty::Tab { fields, .. } => fields.iter().map(|f| f.name.clone()).collect(),
        Ty::Nullable(x) => field_names(x),
        _ => vec![],
    }
}

pub fn field_types(t: &Ty) -> Vec<Ty> {
    match t {
        Ty::Rec { fields, .. } | Ty::Tab { fields, .. } => fields.iter().map(|f| f.ty.clone()).collect(),
        Ty::Nullable(x) => field_types(x),
        _ => vec![],
    }
}
