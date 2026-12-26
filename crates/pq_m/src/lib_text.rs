//! Text.*, Number.*, Logical.*, Record.*, Splitter.*, Combiner.* and Comparer.* functions.

use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "Text.Upper", "Text.Lower", "Text.Length", "Text.Start", "Text.End", "Text.Middle", "Text.Range", "Text.Contains", "Text.StartsWith", "Text.EndsWith", "Text.Replace", "Text.Trim", "Text.TrimStart", "Text.TrimEnd",
    "Text.Split", "Text.Combine", "Text.PadStart", "Text.PadEnd", "Text.Reverse", "Text.Remove", "Text.RemoveRange", "Text.Select", "Text.PositionOf", "Text.AfterDelimiter", "Text.BeforeDelimiter", "Text.BetweenDelimiters",
    "Text.From", "Text.Proper", "Text.Clean", "Text.Repeat", "Text.Insert", "Text.ToList", "Text.ReplaceRange", "Text.At", "Text.Format", "Text.FromBinary",
    "Number.Round", "Number.RoundUp", "Number.RoundDown", "Number.RoundTowardZero", "Number.RoundAwayFromZero", "Number.Abs", "Number.Sqrt", "Number.Power", "Number.Mod", "Number.IntegerDivide", "Number.From", "Number.FromText", "Number.ToText",
    "Number.Sign", "Number.Exp", "Number.Ln", "Number.Log", "Number.Log10", "Number.Sin", "Number.Cos", "Number.Tan", "Number.Asin", "Number.Acos", "Number.Atan", "Number.Atan2", "Number.IsEven", "Number.IsOdd", "Number.IsNaN",
    "Number.Factorial", "Number.Combinations", "Number.Permutations", "Number.BitwiseAnd", "Number.BitwiseOr", "Number.BitwiseXor", "Number.BitwiseNot", "Number.BitwiseShiftLeft", "Number.BitwiseShiftRight", "Number.E", "Number.PI", "Number.NaN",
    "Number.PositiveInfinity", "Number.NegativeInfinity", "Number.Epsilon", "Number.Sinh", "Number.Cosh", "Number.Tanh",
    "RoundingMode.Up", "RoundingMode.Down", "RoundingMode.AwayFromZero", "RoundingMode.TowardZero", "RoundingMode.ToEven",
    "Logical.From", "Logical.FromText", "Logical.ToText", "Logical.Not",
    "Record.Field", "Record.FieldNames", "Record.FieldValues", "Record.HasFields", "Record.RemoveFields", "Record.SelectFields", "Record.AddField", "Record.FromList", "Record.Combine", "Record.FieldCount", "Record.FieldOrDefault", "Record.ToTable", "Record.RenameFields", "Record.ReorderFields", "Record.TransformFields", "Record.FromTable",
    "Splitter.SplitTextByDelimiter", "Splitter.SplitTextByAnyDelimiter", "Splitter.SplitTextByPositions", "Splitter.SplitTextByRepeatedLengths", "Splitter.SplitTextByEachDelimiter", "Combiner.CombineTextByDelimiter", "Combiner.CombineTextByPositions",
    "Comparer.Ordinal", "Comparer.OrdinalIgnoreCase",
    "Occurrence.First", "Occurrence.Last", "Occurrence.All",
];

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn builtin(name: &str, f: impl Fn(&[Value]) -> R<Value> + 'static) -> Value {
    Value::Func(Func::Builtin(name.to_string(), Rc::new(f)))
}

/// Number rendering used by Text.From / Number.ToText without a format.
pub fn num_text(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "∞".into() } else { "-∞".into() };
    }
    if x == 0.0 {
        return "0".into();
    }
    // 15 significant digits when they round-trip, otherwise 17 (the engine's behavior)
    let s15 = format!("{:.14e}", x);
    let s = if s15.parse::<f64>().ok() == Some(x) { s15 } else { format!("{:.16e}", x) };
    let (m, e) = s.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap();
    let neg = m.starts_with('-');
    let digits: String = m.chars().filter(|c| c.is_ascii_digit()).collect::<String>().trim_end_matches('0').to_string();
    let digits = if digits.is_empty() { "0".to_string() } else { digits };
    let sign = if neg { "-" } else { "" };
    if e < -4 || e >= 100 {
        let mant = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits };
        return format!("{sign}{mant}E{}{:02}", if e < 0 { "-" } else { "+" }, e.abs());
    }
    if e < 0 {
        return format!("{sign}0.{}{}", "0".repeat((-e - 1) as usize), digits);
    }
    let int_len = e as usize + 1;
    if digits.len() <= int_len {
        format!("{sign}{digits}{}", "0".repeat(int_len - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..int_len], &digits[int_len..])
    }
}

pub fn to_text(v: &Value) -> R<Value> {
    to_text_c(v, &crate::culture::default_name())
}

/// Swap the invariant separators of a rendered number for the culture's.
fn localize(s: String, cult: &str) -> String {
    let c = crate::culture::get(cult);
    if c.dec == "." && c.grp == "," {
        return s;
    }
    s.chars().map(|ch| match ch { '.' => c.dec.to_string(), ',' => c.grp.to_string(), o => o.to_string() }).collect()
}

fn cult_arg(a: &[Value], i: usize) -> String {
    match a.get(i).map(|c| c.strip()) {
        Some(Value::Text(c)) if !c.is_empty() => c.clone(),
        _ => crate::culture::default_name(),
    }
}

pub fn to_text_c(v: &Value, cult: &str) -> R<Value> {
    Ok(match v {
        Value::Null => Value::Null,
        Value::Num(x) => Value::Text(localize(num_text(*x), cult)),
        Value::Bool(b) => Value::Text(if *b { "true" } else { "false" }.into()),
        Value::Text(_) => v.clone(),
        Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_) => Value::Text(crate::lib_date::default_text(v, cult)?),
        Value::Duration(s) => Value::Text(crate::lib_date::duration_text(*s)),
        Value::Binary(b) => Value::Text(crate::lib_data::base64(b)),
        other => return err("Expression.Error", format!("We cannot convert a value of type {} to type Text.", other.type_name())),
    })
}

fn round_to(x: f64, digits: i32, mode: &str) -> f64 {
    let p = 10f64.powi(digits.abs());
    let scaled = if digits >= 0 { x * p } else { x / p };
    let r = match mode {
        "up" => scaled.ceil(),
        "down" => scaled.floor(),
        "away" => scaled.signum() * scaled.abs().round(),
        "zero" => scaled.trunc(),
        _ => {
            let f = scaled.floor();
            let d = scaled - f;
            if (d - 0.5).abs() < 1e-9 {
                if f % 2.0 == 0.0 { f } else { f + 1.0 }
            } else {
                scaled.round()
            }
        }
    };
    if digits >= 0 { r / p } else { r * p }
}

fn parse_num(s: &str, cult: &str) -> R<f64> {
    let t = s.trim();
    let c = crate::culture::get(cult);
    crate::culture::parse_number(t, c).ok_or_else(|| MError::new("DataFormat.Error", "We couldn't convert to Number."))
}

fn case_ins(a: &[Value], i: usize) -> bool {
    matches!(a.get(i), Some(Value::Func(Func::Builtin(n, _))) if n == "Comparer.OrdinalIgnoreCase" || n == "Comparer.FromCulture.ic")
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    Some(run(name, a))
}

fn text_of(a: &[Value]) -> R<Option<String>> {
    match arg(a, 0)? {
        Value::Null => Ok(None),
        Value::Text(s) => Ok(Some(s.clone())),
        v => err("Expression.Error", format!("We cannot convert a value of type {} to type Text.", v.type_name())),
    }
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    if let Some(r) = name.strip_prefix("Text.") {
        return text_fn(r, a);
    }
    if let Some(r) = name.strip_prefix("Number.") {
        return number_fn(r, a);
    }
    if let Some(r) = name.strip_prefix("Record.") {
        return record_fn(r, a);
    }
    match name {
        "RoundingMode.Up" => Ok(n(0.0)),
        "RoundingMode.Down" => Ok(n(1.0)),
        "RoundingMode.AwayFromZero" => Ok(n(2.0)),
        "RoundingMode.TowardZero" => Ok(n(3.0)),
        "RoundingMode.ToEven" => Ok(n(4.0)),
        "Comparer.Ordinal" => Ok(n(0.0)),
        "Comparer.OrdinalIgnoreCase" => Ok(n(1.0)),
        "Occurrence.First" => Ok(n(0.0)),
        "Occurrence.Last" => Ok(n(1.0)),
        "Occurrence.All" => Ok(n(2.0)),
        "Logical.From" => Ok(match arg(a, 0)? {
            Value::Null => Value::Null,
            Value::Bool(b) => Value::Bool(*b),
            Value::Num(x) => Value::Bool(*x != 0.0),
            Value::Text(s) => match s.trim().to_lowercase().as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => return err("Expression.Error", "We couldn't convert to Logical."),
            },
            v => return err("Expression.Error", format!("We cannot convert a value of type {} to type Logical.", v.type_name())),
        }),
        "Logical.FromText" => match arg(a, 0)? {
            Value::Null => Ok(Value::Null),
            Value::Text(s) if s.eq_ignore_ascii_case("true") => Ok(Value::Bool(true)),
            Value::Text(s) if s.eq_ignore_ascii_case("false") => Ok(Value::Bool(false)),
            _ => err("Expression.Error", "We couldn't convert to Logical."),
        },
        "Logical.ToText" => to_text(arg(a, 0)?),
        "Logical.Not" => Ok(Value::Bool(!arg(a, 0)?.as_bool()?)),
        "Splitter.SplitTextByDelimiter" => {
            let d = arg(a, 0)?.as_text()?.to_string();
            Ok(builtin(name, move |x| Ok(Value::list(x[0].as_text()?.split(d.as_str()).map(Value::text).collect()))))
        }
        "Splitter.SplitTextByAnyDelimiter" => {
            let ds: Vec<String> = arg(a, 0)?.as_list()?.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?;
            Ok(builtin(name, move |x| {
                let mut out = vec![];
                let mut cur = String::new();
                let s = x[0].as_text()?;
                let mut i = 0;
                while i < s.len() {
                    if let Some(d) = ds.iter().find(|d| !d.is_empty() && s[i..].starts_with(d.as_str())) {
                        out.push(Value::text(std::mem::take(&mut cur)));
                        i += d.len();
                    } else {
                        let ch = s[i..].chars().next().unwrap();
                        cur.push(ch);
                        i += ch.len_utf8();
                    }
                }
                out.push(Value::text(cur));
                Ok(Value::list(out))
            }))
        }
        "Splitter.SplitTextByPositions" => {
            let pos: Vec<usize> = arg(a, 0)?.as_list()?.iter().map(|x| x.as_num().map(|v| v as usize)).collect::<R<_>>()?;
            Ok(builtin(name, move |x| {
                let c: Vec<char> = x[0].as_text()?.chars().collect();
                let mut out = vec![];
                for (i, p) in pos.iter().enumerate() {
                    let end = pos.get(i + 1).copied().unwrap_or(c.len()).min(c.len());
                    out.push(Value::text(c[(*p).min(c.len())..end].iter().collect::<String>()));
                }
                Ok(Value::list(out))
            }))
        }
        "Splitter.SplitTextByRepeatedLengths" => {
            let k = arg(a, 0)?.as_num()? as usize;
            Ok(builtin(name, move |x| Ok(Value::list(x[0].as_text()?.chars().collect::<Vec<_>>().chunks(k.max(1)).map(|c| Value::text(c.iter().collect::<String>())).collect()))))
        }
        "Splitter.SplitTextByEachDelimiter" => {
            let ds: Vec<String> = arg(a, 0)?.as_list()?.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?;
            Ok(builtin(name, move |x| {
                let mut rest = x[0].as_text()?;
                let mut out = vec![];
                for d in &ds {
                    match rest.find(d.as_str()) {
                        Some(p) => {
                            out.push(Value::text(&rest[..p]));
                            rest = &rest[p + d.len()..];
                        }
                        None => break,
                    }
                }
                out.push(Value::text(rest));
                Ok(Value::list(out))
            }))
        }
        "Combiner.CombineTextByDelimiter" => {
            let d = arg(a, 0)?.as_text()?.to_string();
            Ok(builtin(name, move |x| Ok(Value::text(x[0].as_list()?.iter().filter(|v| !matches!(v, Value::Null)).map(|v| v.as_text().map(str::to_string)).collect::<R<Vec<_>>>()?.join(&d)))))
        }
        "Combiner.CombineTextByPositions" => err("Expression.Error", "Combiner.CombineTextByPositions is not implemented"),
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

fn text_fn(f: &str, a: &[Value]) -> R<Value> {
    if f == "Combine" {
        let sep = match a.get(1) {
            Some(Value::Null) | None => "".to_string(),
            Some(s) => s.as_text()?.to_string(),
        };
        let parts: Vec<String> = arg(a, 0)?.as_list()?.iter().filter(|x| !matches!(x, Value::Null)).map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?;
        return Ok(Value::text(parts.join(&sep)));
    }
    if f == "From" {
        return to_text_c(arg(a, 0)?, &cult_arg(a, 1));
    }
    if f == "Format" {
        return err("Expression.Error", "Text.Format is not implemented");
    }
    let Some(s) = text_of(a)? else { return Ok(Value::Null) };
    let chars: Vec<char> = s.chars().collect();
    let cnt = |i: usize| -> R<usize> {
        let v = arg(a, i)?.as_num()?;
        if v < 0.0 {
            return err("Expression.Error", "The 'count' argument is out of range.");
        }
        Ok(v as usize)
    };
    let sub = |v: &[char]| Value::text(v.iter().collect::<String>());
    match f {
        // ordinal case mapping: a character that would expand (ß -> SS) stays as it is
        "Upper" => Ok(Value::text(s.chars().map(|c| { let mut u = c.to_uppercase(); if u.len() == 1 { u.next().unwrap() } else { c } }).collect::<String>())),
        "Lower" => Ok(Value::text(s.chars().map(|c| { let mut u = c.to_lowercase(); if u.len() == 1 { u.next().unwrap() } else { c } }).collect::<String>())),
        "Length" => Ok(n(chars.len() as f64)),
        "Start" => Ok(sub(&chars[..cnt(1)?.min(chars.len())])),
        "End" => Ok(sub(&chars[chars.len() - cnt(1)?.min(chars.len())..])),
        "At" => chars.get(cnt(1)?).map(|c| Value::text(c.to_string())).ok_or_else(|| MError::new("Expression.Error", "The 'offset' argument is out of range.")),
        "Middle" | "Range" => {
            let off = cnt(1)?;
            if off > chars.len() && f == "Range" || off > chars.len() {
                return if f == "Range" { err("Expression.Error", "The 'offset' argument is out of range.") } else { Ok(Value::text("")) };
            }
            let c = match a.get(2) {
                Some(Value::Null) | None => chars.len() - off,
                Some(_) => cnt(2)?,
            };
            if f == "Range" && off + c > chars.len() {
                return err("Expression.Error", "The 'count' argument is out of range.");
            }
            Ok(sub(&chars[off..(off + c).min(chars.len())]))
        }
        "Contains" | "StartsWith" | "EndsWith" => {
            let sub_t = arg(a, 1)?.as_text()?;
            let ci = case_ins(a, 2);
            let (h, nd) = if ci { (s.to_lowercase(), sub_t.to_lowercase()) } else { (s.clone(), sub_t.to_string()) };
            Ok(Value::Bool(match f {
                "Contains" => h.contains(&nd),
                "StartsWith" => h.starts_with(&nd),
                _ => h.ends_with(&nd),
            }))
        }
        "Replace" => {
            let (o, nw) = (arg(a, 1)?.as_text()?, arg(a, 2)?.as_text()?);
            if o.is_empty() {
                return Ok(Value::text(s));
            }
            Ok(Value::text(s.replace(o, nw)))
        }
        "Trim" | "TrimStart" | "TrimEnd" => {
            let set: Vec<char> = match a.get(1) {
                None | Some(Value::Null) => vec![],
                Some(Value::Text(t)) => t.chars().collect(),
                Some(Value::List(l)) => l.iter().filter_map(|x| x.as_text().ok().and_then(|t| t.chars().next())).collect(),
                Some(_) => vec![],
            };
            let test = |c: char| if set.is_empty() { c.is_whitespace() } else { set.contains(&c) };
            Ok(Value::text(match f {
                "Trim" => s.trim_matches(test),
                "TrimStart" => s.trim_start_matches(test),
                _ => s.trim_end_matches(test),
            }))
        }
        "Split" => {
            let d = arg(a, 1)?.as_text()?;
            if d.is_empty() {
                return Ok(Value::list(vec![Value::text(s)]));
            }
            Ok(Value::list(s.split(d).map(Value::text).collect()))
        }
        "PadStart" | "PadEnd" => {
            let w = cnt(1)?;
            let pad = match a.get(2) {
                Some(Value::Text(p)) if p.chars().count() == 1 => p.chars().next().unwrap(),
                None | Some(Value::Null) => ' ',
                _ => return err("Expression.Error", "The 'padding' argument must be a single character."),
            };
            crate::lib_data::cap_text(w as u128)?;
            let fill: String = std::iter::repeat_n(pad, w.saturating_sub(chars.len())).collect();
            Ok(Value::text(if f == "PadStart" { format!("{fill}{s}") } else { format!("{s}{fill}") }))
        }
        "Reverse" => Ok(Value::text(chars.iter().rev().collect::<String>())),
        "Remove" | "Select" => {
            let set: Vec<char> = match arg(a, 1)? {
                Value::Text(t) if t.chars().count() == 1 => t.chars().collect(),
                Value::Text(_) => return err("Expression.Error", "The value is not a single-character string."),
                Value::List(l) => l.iter().filter_map(|x| x.as_text().ok().and_then(|t| t.chars().next())).collect(),
                _ => return err("Expression.Error", "Invalid characters argument."),
            };
            Ok(Value::text(chars.iter().filter(|c| set.contains(c) == (f == "Select")).collect::<String>()))
        }
        "RemoveRange" => {
            let (off, c) = (cnt(1)?, a.get(2).map(|_| cnt(2)).transpose()?.unwrap_or(1));
            if off + c > chars.len() {
                return err("Expression.Error", "The 'offset' argument is out of range.");
            }
            Ok(Value::text(chars[..off].iter().chain(&chars[off + c..]).collect::<String>()))
        }
        "ReplaceRange" => {
            let (off, c, ins) = (cnt(1)?, cnt(2)?, arg(a, 3)?.as_text()?);
            if off + c > chars.len() {
                return err("Expression.Error", "The 'offset' argument is out of range.");
            }
            Ok(Value::text(format!("{}{}{}", chars[..off].iter().collect::<String>(), ins, chars[off + c..].iter().collect::<String>())))
        }
        "Insert" => {
            let off = cnt(1)?;
            if off > chars.len() {
                return err("Expression.Error", "The 'offset' argument is out of range.");
            }
            Ok(Value::text(format!("{}{}{}", chars[..off].iter().collect::<String>(), arg(a, 2)?.as_text()?, chars[off..].iter().collect::<String>())))
        }
        "PositionOf" => {
            let nd = arg(a, 1)?.as_text()?;
            let occ = match a.get(2) {
                Some(Value::Num(o)) => *o as i32,
                _ => 0,
            };
            let ci = case_ins(a, 3);
            let (h, nd) = if ci { (s.to_lowercase(), nd.to_lowercase()) } else { (s.clone(), nd.to_string()) };
            let idx = |b: usize| h[..b].chars().count() as f64;
            let all: Vec<usize> = if nd.is_empty() { vec![0] } else { h.match_indices(&nd).map(|(i, _)| i).collect() };
            Ok(match (f, occ) {
                (_, 2) if f == "PositionOf" => Value::list(all.iter().map(|&i| n(idx(i))).collect()),
                (_, 1) => all.last().map(|&i| n(idx(i))).unwrap_or(n(-1.0)),
                _ => all.first().map(|&i| n(idx(i))).unwrap_or(n(-1.0)),
            })
        }
        "AfterDelimiter" | "BeforeDelimiter" => {
            let d = arg(a, 1)?.as_text()?;
            if d.is_empty() {
                return err("Expression.Error", "A delimiter must be text of at least one character in length.");
            }
            let k = match a.get(2) {
                Some(Value::Num(k)) => *k as usize,
                _ => 0,
            };
            let hits: Vec<usize> = s.match_indices(d).map(|(i, _)| i).collect();
            Ok(match hits.get(k) {
                Some(&p) if f == "AfterDelimiter" => Value::text(&s[p + d.len()..]),
                Some(&p) => Value::text(&s[..p]),
                None => Value::text(""),
            })
        }
        "BetweenDelimiters" => {
            let (d1, d2) = (arg(a, 1)?.as_text()?, arg(a, 2)?.as_text()?);
            let k = match a.get(3) {
                Some(Value::Num(k)) => *k as usize,
                _ => 0,
            };
            Ok(match s.match_indices(d1).nth(k).map(|(i, _)| i) {
                Some(p) => {
                    let rest = &s[p + d1.len()..];
                    match rest.find(d2) {
                        Some(q) => Value::text(&rest[..q]),
                        None => Value::Null,
                    }
                }
                None => Value::Null,
            })
        }
        "Proper" => {
            let mut out = String::new();
            let mut up = true;
            for c in s.chars() {
                if c.is_alphabetic() {
                    out.extend(if up { c.to_uppercase().collect::<Vec<_>>() } else { c.to_lowercase().collect::<Vec<_>>() });
                    up = false;
                } else {
                    out.push(c);
                    up = true;
                }
            }
            Ok(Value::text(out))
        }
        "Clean" => Ok(Value::text(s.chars().filter(|c| !c.is_control()).collect::<String>())),
        "Repeat" => {
            let k = cnt(1)?;
            crate::lib_data::cap_text(s.len() as u128 * k as u128)?;
            Ok(Value::text(s.repeat(k)))
        }
        "ToList" => Ok(Value::list(chars.iter().map(|c| Value::text(c.to_string())).collect())),
        _ => err("Expression.Error", format!("Text.{f} is not implemented")),
    }
}

fn number_fn(f: &str, a: &[Value]) -> R<Value> {
    match f {
        "E" => return Ok(n(std::f64::consts::E)),
        "PI" => return Ok(n(std::f64::consts::PI)),
        "NaN" => return Ok(n(f64::NAN)),
        "PositiveInfinity" => return Ok(n(f64::INFINITY)),
        "NegativeInfinity" => return Ok(n(f64::NEG_INFINITY)),
        "Epsilon" => return Ok(n(f64::from_bits(1))),
        "From" => {
            return Ok(match arg(a, 0)? {
                Value::Null => Value::Null,
                Value::Num(x) => n(*x),
                Value::Bool(b) => n(*b as u8 as f64),
                Value::Text(s) => n(parse_num(s, &cult_arg(a, 1))?),
                Value::Date(d) => n(*d as f64 + 25569.0),
                Value::DateTime(s) | Value::DateTimeZone(s, _) => n(*s as f64 / 1e7 / 86400.0 + 25569.0),
                Value::Time(t) => n(t / 86400.0),
                Value::Duration(s) => n(s / 86400.0),
                v => return err("Expression.Error", format!("We cannot convert a value of type {} to type Number.", v.type_name())),
            })
        }
        "FromText" => return Ok(match arg(a, 0)? {
            Value::Null => Value::Null,
            v => n(parse_num(v.as_text()?, &cult_arg(a, 1))?),
        }),
        "ToText" => {
            return Ok(match arg(a, 0)? {
                Value::Null => Value::Null,
                v => {
                    let x = v.as_num()?;
                    match a.get(1) {
                        Some(Value::Text(fmt)) if fmt.eq_ignore_ascii_case("x") => Value::text(if fmt == "x" { format!("{:x}", x as i64) } else { format!("{:X}", x as i64) }),
                        Some(Value::Text(fmt)) => Value::text(localize(format_number(x, fmt, &cult_arg(a, 2))?, &cult_arg(a, 2))),
                        _ => Value::text(localize(num_text(x), &cult_arg(a, 2))),
                    }
                }
            })
        }
        _ => {}
    }
    let x = match arg(a, 0)? {
        Value::Null => return Ok(Value::Null),
        v => v.as_num()?,
    };
    let y = || -> R<f64> { arg(a, 1)?.as_num() };
    Ok(match f {
        "Abs" => n(x.abs()),
        "Sqrt" => n(x.sqrt()),
        "Sign" => n(if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }),
        "Exp" => n(x.exp()),
        "Ln" => n(x.ln()),
        "Log10" => n(x.log10()),
        "Log" => n(match a.get(1) {
            Some(b) => x.ln() / b.as_num()?.ln(),
            None => x.ln(),
        }),
        "Sin" => n(x.sin()),
        "Cos" => n(x.cos()),
        "Tan" => n(x.tan()),
        "Asin" => n(x.asin()),
        "Acos" => n(x.acos()),
        "Atan" => n(x.atan()),
        "Sinh" => n(x.sinh()),
        "Cosh" => n(x.cosh()),
        "Tanh" => n(x.tanh()),
        "Atan2" => n(x.atan2(y()?)),
        "Power" => match arg(a, 1)? {
            Value::Null => Value::Null,
            p if x == 0.0 && p.as_num()? == 0.0 => Value::Null,
            p => n(x.powf(p.as_num()?)),
        },
        "Mod" => match arg(a, 1)? {
            Value::Null => Value::Null,
            d => n(x - d.as_num()? * (x / d.as_num()?).trunc()),
        },
        "IntegerDivide" => match arg(a, 1)? {
            Value::Null => Value::Null,
            d => n((x / d.as_num()?).trunc()),
        },
        "IsEven" => Value::Bool(x % 2.0 == 0.0),
        "IsOdd" => Value::Bool(x.abs() % 2.0 == 1.0),
        "IsNaN" => Value::Bool(x.is_nan()),
        "Factorial" => n((1..=x as u64).map(|v| v as f64).product()),
        "Combinations" => {
            let k = y()?;
            n((0..k as u64).fold(1.0, |acc, i| acc * (x - i as f64) / (i as f64 + 1.0)).round())
        }
        "Permutations" => n((0..y()? as u64).fold(1.0, |acc, i| acc * (x - i as f64))),
        "BitwiseAnd" => n(((x as i64) & (y()? as i64)) as f64),
        "BitwiseOr" => n(((x as i64) | (y()? as i64)) as f64),
        "BitwiseXor" => n(((x as i64) ^ (y()? as i64)) as f64),
        "BitwiseNot" => n(!(x as i64) as f64),
        "BitwiseShiftLeft" => n(((x as i64) << (y()? as i64)) as f64),
        "BitwiseShiftRight" => n(((x as i64) >> (y()? as i64)) as f64),
        "Round" | "RoundUp" | "RoundDown" | "RoundTowardZero" => {
            let digits = match a.get(1) {
                Some(Value::Num(d)) => *d as i32,
                _ => 0,
            };
            let mode = match f {
                "RoundUp" => "up",
                "RoundDown" => "down",
                "RoundTowardZero" => "zero",
                "RoundAwayFromZero" => "away",
                _ => match a.get(2) {
                    Some(Value::Num(m)) => ["up", "down", "away", "zero", "even"][(*m as usize).min(4)],
                    _ => "even",
                },
            };
            n(round_to(x, digits, mode))
        }
        _ => return err("Expression.Error", format!("Number.{f} is not implemented")),
    })
}

/// Subset of .NET-style numeric format strings: F/N/P/E/D with precision and custom 0/#/, patterns.
fn format_number(x: f64, fmt: &str, cult: &str) -> R<String> {
    let cu = crate::culture::get(cult);
    let (head, rest) = fmt.split_at(fmt.chars().next().map_or(0, |c| c.len_utf8()));
    let prec = rest.parse::<usize>().ok();
    let group = |s: String| -> String {
        let (neg, s) = s.strip_prefix('-').map_or((false, s.as_str()), |t| (true, t));
        let (int, frac) = s.split_once('.').map_or((s, None), |(i, f)| (i, Some(f)));
        let mut out = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        format!("{}{}{}", if neg { "-" } else { "" }, out, frac.map(|f| format!(".{f}")).unwrap_or_default())
    };
    match (head, prec) {
        ("F" | "f", p) => Ok(format!("{:.*}", p.unwrap_or(2), round_to(x, p.unwrap_or(2) as i32, "away"))),
        ("N" | "n", p) => Ok(group(format!("{:.*}", p.unwrap_or(2), round_to(x, p.unwrap_or(2) as i32, "away")))),
        ("P" | "p", p) => Ok(format!("{}{}", group(format!("{:.*}", p.unwrap_or(2), round_to(x * 100.0, p.unwrap_or(2) as i32, "away"))), cu.pct())),
        ("C" | "c", p) => {
            let body = group(format!("{:.*}", p.unwrap_or(2), round_to(x.abs(), p.unwrap_or(2) as i32, "away")));
            let (sym, after) = cu.cur();
            let s = if after { format!("{body}{sym}") } else { format!("{sym}{body}") };
            Ok(if x < 0.0 { if cult.starts_with("en-US") { format!("({s})") } else { format!("-{s}") } } else { s })
        }
        ("D" | "d", p) => {
            if x.fract() != 0.0 {
                return err("Expression.Error", "An integer value was expected.");
            }
            let digits = format!("{:0>w$}", (x.abs() as i64), w = p.unwrap_or(1));
            Ok(if x < 0.0 { format!("-{digits}") } else { digits })
        }
        ("E" | "e", p) => {
            let s = format!("{:.*e}", p.unwrap_or(6), x);
            let (m, e) = s.split_once('e').unwrap();
            let e: i32 = e.parse().unwrap();
            Ok(format!("{m}{}{}{:03}", head, if e < 0 { "-" } else { "+" }, e.abs()))
        }
        _ => {
            // custom pattern: count digits after '.'
            let dec = fmt.split_once('.').map_or(0, |(_, f)| f.chars().filter(|c| *c == '0' || *c == '#').count());
            let min_dec = fmt.split_once('.').map_or(0, |(_, f)| f.chars().filter(|c| *c == '0').count());
            let min_int = fmt.split('.').next().unwrap_or("").chars().filter(|c| *c == '0').count();
            let mut s = format!("{:.*}", dec, round_to(x, dec as i32, "away"));
            if dec > min_dec {
                while s.ends_with('0') && s.split_once('.').is_some_and(|(_, f)| f.len() > min_dec) {
                    s.pop();
                }
                if s.ends_with('.') {
                    s.pop();
                }
            }
            let (ip, fp) = s.split_once('.').map_or((s.clone(), String::new()), |(i, f)| (i.to_string(), f.to_string()));
            let (neg, ip) = ip.strip_prefix('-').map_or((false, ip.clone()), |t| (true, t.to_string()));
            let ip = format!("{:0>w$}", if ip == "0" && min_int == 0 { String::new() } else { ip }, w = min_int);
            let ip = if fmt.contains(',') { group(ip) } else { ip };
            Ok(format!("{}{}{}", if neg { "-" } else { "" }, ip, if fp.is_empty() { String::new() } else { format!(".{fp}") }))
        }
    }
}

fn record_fn(f: &str, a: &[Value]) -> R<Value> {
    let fields = |v: &Value| -> R<Vec<(String, Value)>> {
        match v {
            Value::Record(r) => Ok(r.as_ref().clone()),
            o => err("Expression.Error", format!("We cannot convert a value of type {} to type Record.", o.type_name())),
        }
    };
    match f {
        "FromList" => {
            let vals = arg(a, 0)?.as_list()?;
            let names: std::rc::Rc<Vec<Value>> = match arg(a, 1)? {
                Value::Type(t) => std::rc::Rc::new(crate::ty::field_names(t).into_iter().map(Value::text).collect()),
                o => o.as_list()?,
            };
            return Ok(Value::record(names.iter().zip(vals.iter()).map(|(k, v)| k.as_text().map(|k| (k.to_string(), v.clone()))).collect::<R<_>>()?));
        }
        "Combine" => {
            let mut out: Vec<(String, Value)> = vec![];
            for r in arg(a, 0)?.as_list()?.iter() {
                for (k, v) in fields(r)? {
                    match out.iter_mut().find(|(n, _)| *n == k) {
                        Some(slot) => slot.1 = v,
                        None => out.push((k, v)),
                    }
                }
            }
            return Ok(Value::record(out));
        }
        _ => {}
    }
    let r = fields(arg(a, 0)?)?;
    let names = |i: usize| -> R<Vec<String>> {
        match arg(a, i)? {
            Value::Text(t) => Ok(vec![t.clone()]),
            Value::List(l) => l.iter().map(|x| x.as_text().map(str::to_string)).collect(),
            o => err("Expression.Error", format!("We cannot convert a value of type {} to type List.", o.type_name())),
        }
    };
    let missing = |k: &str| MError { reason: "Expression.Error".into(), message: format!("The field '{k}' of the record wasn't found."), detail: arg(a, 0).cloned().unwrap_or(Value::Null), extra: None };
    match f {
        "Field" => {
            let k = arg(a, 1)?.as_text()?;
            r.iter().find(|(n, _)| n == k).map(|x| x.1.clone()).ok_or_else(|| missing(k))
        }
        "FieldOrDefault" => {
            let k = arg(a, 1)?.as_text()?;
            Ok(r.iter().find(|(n, _)| n == k).map(|x| x.1.clone()).unwrap_or_else(|| a.get(2).cloned().unwrap_or(Value::Null)))
        }
        "FieldNames" => Ok(Value::list(r.iter().map(|x| Value::text(x.0.clone())).collect())),
        "FieldValues" => Ok(Value::list(r.iter().map(|x| x.1.clone()).collect())),
        "FieldCount" => Ok(n(r.len() as f64)),
        "HasFields" => Ok(Value::Bool(names(1)?.iter().all(|k| r.iter().any(|(n, _)| n == k)))),
        "RemoveFields" => {
            let ks = names(1)?;
            let miss_ok = matches!(a.get(2), Some(Value::Num(m)) if *m == 1.0);
            for k in &ks {
                if !miss_ok && !r.iter().any(|(n, _)| n == k) {
                    return Err(missing(k));
                }
            }
            Ok(Value::record(r.into_iter().filter(|(n, _)| !ks.contains(n)).collect()))
        }
        "SelectFields" => {
            let ks = names(1)?;
            let mut out = vec![];
            for k in &ks {
                match r.iter().find(|(n, _)| n == k) {
                    Some(x) => out.push(x.clone()),
                    None if matches!(a.get(2), Some(Value::Num(m)) if *m == 1.0) => {}
                    None if matches!(a.get(2), Some(Value::Num(m)) if *m == 2.0) => out.push((k.clone(), Value::Null)),
                    None => return Err(missing(k)),
                }
            }
            Ok(Value::record(out))
        }
        "AddField" => {
            let (k, v) = (arg(a, 1)?.as_text()?.to_string(), arg(a, 2)?.clone());
            if r.iter().any(|(n, _)| *n == k) {
                return err("Expression.Error", format!("The field '{k}' already exists in the record."));
            }
            let mut out = r;
            out.push((k, v));
            Ok(Value::record(out))
        }
        "RenameFields" => {
            let pairs = arg(a, 1)?.as_list()?;
            let mut out = r;
            let ps: Vec<Vec<Value>> = if matches!(pairs.first(), Some(Value::List(_))) { pairs.iter().map(|p| p.as_list().map(|l| l.to_vec())).collect::<R<_>>()? } else { vec![pairs.to_vec()] };
            for p in ps {
                let (o, nw) = (p[0].as_text()?, p[1].as_text()?);
                match out.iter_mut().find(|(n, _)| n == o) {
                    Some(s) => s.0 = nw.to_string(),
                    None => return Err(missing(o)),
                }
            }
            Ok(Value::record(out))
        }
        "ReorderFields" => {
            let ks = names(1)?;
            let mode = match a.get(2) {
                Some(Value::Num(m)) => *m as u8,
                _ => 0,
            };
            let mut existing = vec![];
            let mut extra: Vec<(String, Value)> = vec![];
            for k in &ks {
                match r.iter().position(|(n, _)| n == k) {
                    Some(i) => existing.push(i),
                    None if mode == 0 => return Err(missing(k)),
                    None if mode == 2 => extra.push((k.clone(), Value::Null)),
                    None => {}
                }
            }
            let mut slots = existing.clone();
            slots.sort();
            let mut order: Vec<usize> = (0..r.len()).collect();
            for (slot, &col) in slots.iter().zip(&existing) {
                order[*slot] = col;
            }
            let mut out: Vec<(String, Value)> = order.iter().map(|&i| r[i].clone()).collect();
            out.extend(extra);
            Ok(Value::record(out))
        }
        "TransformFields" => {
            let pairs = arg(a, 1)?.as_list()?;
            let ps: Vec<Vec<Value>> = if matches!(pairs.first(), Some(Value::List(_))) { pairs.iter().map(|p| p.as_list().map(|l| l.to_vec())).collect::<R<_>>()? } else { vec![pairs.to_vec()] };
            let mut out = r;
            for p in ps {
                let k = p[0].as_text()?;
                match out.iter_mut().find(|(n, _)| n == k) {
                    Some(s) => s.1 = crate::eval::apply(&p[1], &[s.1.clone()])?,
                    None => return Err(missing(k)),
                }
            }
            Ok(Value::record(out))
        }
        "ToTable" => Ok(Value::Table(Rc::new(Table::new(vec!["Name".into(), "Value".into()], r.into_iter().map(|(k, v)| vec![Value::text(k), v]).collect())))),
        _ => err("Expression.Error", format!("Record.{f} is not implemented")),
    }
}
