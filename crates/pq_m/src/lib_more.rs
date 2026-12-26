//! Second tranche of the library, driven by the engine's own documentation examples (oracle/m_cases.py examples):
//! comparer-aware list functions, row-matching table functions, splitters/combiners, typed number conversions, ToRecord, Expression.*.

use crate::eval::apply;
use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    // list
    "List.Contains", "List.ContainsAny", "List.ContainsAll", "List.PositionOf", "List.PositionOfAny", "List.Distinct", "List.RemoveMatchingItems", "List.ReplaceMatchingItems", "List.ReplaceRange", "List.Split", "List.Modes", "List.Mode",
    "List.TransformMany", "List.Dates", "List.DateTimes", "List.DateTimeZones", "List.Times", "List.Durations", "List.LastN", "List.RemoveLastN", "List.MaxN", "List.MinN", "List.Alternate", "List.Average", "List.Union", "List.Intersect", "List.Difference",
    // table
    "Table.AlternateRows", "Table.InsertRows", "Table.Last", "Table.First", "Table.FirstValue", "Table.MatchesAllRows", "Table.MatchesAnyRows", "Table.Repeat", "Table.ReplaceRows", "Table.ReverseRows", "Table.PrefixColumns", "Table.ExpandListColumn",
    "Table.Contains", "Table.ContainsAll", "Table.ContainsAny", "Table.IsDistinct", "Table.PositionOf", "Table.PositionOfAny", "Table.RemoveMatchingRows", "Table.ReplaceMatchingRows", "Table.MaxN", "Table.MinN", "Table.FindText", "Table.FromList",
    "Table.FromValue", "Table.TransformColumnNames", "Table.Split", "Table.SplitAt", "Table.SingleRow", "Table.LastN", "Table.RemoveLastN", "Table.ToRecords", "Error.Record", "Function.From", "Table.ReplaceValue",
    // text and splitters
    "Text.PositionOfAny", "Text.SplitAny", "Text.Format", "Text.AfterDelimiter", "Text.BeforeDelimiter", "Text.BetweenDelimiters", "Character.FromNumber", "Character.ToNumber", "Splitter.SplitTextByLengths", "Splitter.SplitTextByRanges", "Splitter.SplitTextByWhitespace",
    "Splitter.SplitTextByDelimiter", "Splitter.SplitTextByAnyDelimiter", "Splitter.SplitTextByEachDelimiter", "Splitter.SplitTextByPositions", "Splitter.SplitTextByRepeatedLengths", "Splitter.SplitByNothing", "Splitter.SplitTextByCharacterTransition",
    "Combiner.CombineTextByEachDelimiter", "Combiner.CombineTextByRanges", "Combiner.CombineTextByPositions", "Combiner.CombineTextByLengths",
    "Comparer.Ordinal", "Comparer.OrdinalIgnoreCase", "Comparer.FromCulture", "Comparer.Equals", "RelativePosition.FromStart", "RelativePosition.FromEnd",
    "Text.Select", "Text.Remove",
    // numbers
    "Byte.From", "Int8.From", "Int16.From", "Int32.From", "Int64.From", "Single.From", "Double.From", "Decimal.From", "Currency.From", "Percentage.From", "Number.RoundAwayFromZero", "Number.From", "Value.FromText",
    // records, dates, expressions
    "Record.ToList", "Record.FromTable", "Date.ToRecord", "DateTime.ToRecord", "DateTimeZone.ToRecord", "Time.ToRecord", "Duration.ToRecord", "Expression.Evaluate", "Expression.Constant", "Expression.Identifier", "Binary.Range", "Binary.End", "Binary.From",
    "Binary.FromList", "Binary.ApproximateLength",
];

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn n(x: f64) -> Value {
    Value::Num(x)
}

fn builtin(name: &str, f: impl Fn(&[Value]) -> R<Value> + 'static) -> Value {
    Value::Func(Func::Builtin(name.to_string(), Rc::new(f)))
}

fn truthy(v: &Value) -> R<bool> {
    v.as_bool()
}

/// Equality given an optional comparer: a function `(x, y)` returning a number (0 = equal) or a logical, or the ignore-case comparer.
pub(crate) fn eq_fn(c: Option<&Value>) -> Box<dyn Fn(&Value, &Value) -> R<bool>> {
    match c.cloned() {
        Some(Value::Func(Func::Builtin(name, _))) if name == "Comparer.OrdinalIgnoreCase" || name == "Comparer.FromCulture.ic" => Box::new(|x, y| Ok(match (x, y) {
            (Value::Text(p), Value::Text(q)) => p.to_lowercase() == q.to_lowercase(),
            _ => x == y,
        })),
        Some(f @ Value::Func(_)) => Box::new(move |x, y| match apply(&f, &[x.clone(), y.clone()])? {
            Value::Bool(b) => Ok(b),
            Value::Num(c) => Ok(c == 0.0),
            o => err("Expression.Error", format!("The comparer returned {}.", o.type_name())),
        }),
        _ => Box::new(|x, y| Ok(x == y)),
    }
}

fn pos_all(l: &[Value], target: &[Value], eq: &dyn Fn(&Value, &Value) -> R<bool>) -> R<Vec<usize>> {
    let mut out = vec![];
    for (i, x) in l.iter().enumerate() {
        for t in target {
            if eq(x, t)? {
                out.push(i);
                break;
            }
        }
    }
    Ok(out)
}

fn occ(l: Vec<usize>, o: Option<&Value>, scalar: bool) -> Value {
    let mode = match o {
        Some(Value::Num(m)) => *m as i32,
        _ => 0,
    };
    match mode {
        2 => Value::list(l.into_iter().map(|i| n(i as f64)).collect()),
        1 => n(l.last().map(|i| *i as f64).unwrap_or(-1.0)),
        _ => {
            let _ = scalar;
            n(l.first().map(|i| *i as f64).unwrap_or(-1.0))
        }
    }
}

fn row_vec(t: &Table, v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::Record(r) => t.cols.iter().map(|c| r.iter().find(|(k, _)| k == c).map(|x| x.1.clone())).collect(),
        _ => None,
    }
}

fn rec(t: &Table, r: &[Value]) -> Value {
    Value::record(t.cols.iter().cloned().zip(r.iter().cloned()).collect())
}

fn mk(cols: Vec<String>, rows: Vec<Vec<Value>>) -> Value {
    Value::Table(Rc::new(Table::new(cols, rows)))
}

/// Columns used to compare rows: all, or those named by the equation criteria.
fn match_cols(t: &Table, crit: Option<&Value>) -> R<Vec<usize>> {
    match crit {
        None | Some(Value::Null) => Ok(vec![]), // empty: compare the fields the given record has
        Some(Value::Text(c)) => Ok(vec![t.cols.iter().position(|x| x == c).ok_or_else(|| MError::new("Expression.Error", format!("The column '{c}' of the table wasn't found.")))?]),
        Some(Value::List(l)) => l.iter().map(|c| t.cols.iter().position(|x| Some(x.as_str()) == c.as_text().ok()).ok_or_else(|| MError::new("Expression.Error", "A column of the table wasn't found."))).collect(),
        _ => err("Expression.Error", "Unsupported equation criteria."),
    }
}

fn row_eq(t: &Table, cols: &[usize], row: &[Value], rec: &Value) -> bool {
    if cols.is_empty() {
        return match rec {
            Value::Record(r) => r.iter().all(|(k, v)| t.cols.iter().position(|c| c == k).is_some_and(|i| row[i] == *v)),
            _ => false,
        };
    }
    match rec {
        Value::Record(r) => cols.iter().all(|&i| r.iter().find(|(k, _)| *k == t.cols[i]).is_some_and(|(_, v)| *v == row[i])),
        _ => false,
    }
}

fn next_char(s: &str, i: usize) -> usize {
    i + s[i..].chars().next().map_or(1, |c| c.len_utf8())
}

/// Occurrence index list per M: a number n (from start) or {n, RelativePosition}.
fn delim_index(v: Option<&Value>) -> (usize, bool) {
    match v {
        Some(Value::Num(k)) => (*k as usize, false),
        Some(Value::List(l)) => (l.first().and_then(|x| x.as_num().ok()).unwrap_or(0.0) as usize, matches!(l.get(1), Some(Value::Num(r)) if *r == 1.0)),
        _ => (0, false),
    }
}

fn find_nth(s: &str, d: &str, k: usize, from_end: bool) -> Option<usize> {
    let hits: Vec<usize> = s.match_indices(d).map(|(i, _)| i).collect();
    if from_end { hits.iter().rev().nth(k).copied() } else { hits.get(k).copied() }
}

fn num_from(v: &Value, ty: &str, round: Option<&Value>) -> R<Value> {
    if matches!(v, Value::Null) {
        return Ok(Value::Null);
    }
    let x = match v {
        Value::Num(x) => *x,
        Value::Bool(b) => *b as u8 as f64,
        Value::Text(s) => {
            let t = s.trim().trim_start_matches(['€', '$']);
            let (t, pct) = t.strip_suffix('%').map_or((t, false), |p| (p.trim(), true));
            let t = t.replace(',', if t.contains('.') { "" } else { "." });
            let x: f64 = t.parse().map_err(|_| MError::new("DataFormat.Error", format!("We couldn't convert to {ty}.")))?;
            if pct { x / 100.0 } else { x }
        }
        o => return err("Expression.Error", format!("We cannot convert a value of type {} to type Number.", o.type_name())),
    };
    let mode = match round {
        Some(Value::Num(m)) => *m as usize,
        _ => 4,
    };
    let r = |x: f64, digits: i32| -> f64 {
        let p = 10f64.powi(digits);
        let s = x * p;
        let v = match mode {
            0 => s.ceil(),
            1 => s.floor(),
            2 => s.signum() * s.abs().round(),
            3 => s.trunc(),
            _ => {
                let f = s.floor();
                if (s - f - 0.5).abs() < 1e-9 { if f % 2.0 == 0.0 { f } else { f + 1.0 } } else { s.round() }
            }
        };
        v / p
    };
    Ok(n(match ty {
        "Byte" | "Int8" | "Int16" | "Int32" | "Int64" => r(x, 0),
        "Currency" => r(x, 4),
        "Single" => x as f32 as f64,
        _ => x,
    }))
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    if let Some(r) = call_head(name, a) {
        return r;
    }
    if let Some((ty, "From")) = name.split_once('.') {
        if ["Byte", "Int8", "Int16", "Int32", "Int64", "Single", "Double", "Decimal", "Currency", "Percentage"].contains(&ty) {
            return num_from(arg(a, 0)?, ty, a.get(2));
        }
    }
    match name {
        "Number.RoundAwayFromZero" => {
            let x = arg(a, 0)?.as_num()?;
            let d = a.get(1).map(|v| v.as_num()).transpose()?.unwrap_or(0.0) as i32;
            let p = 10f64.powi(d);
            return Ok(n((x * p).signum() * ((x * p).abs() - 1e-9).ceil() / p));
        }
        "Number.From" => {
            if let Value::Text(s) = arg(a, 0)? {
                if s.trim().ends_with('%') {
                    return num_from(arg(a, 0)?, "Number", None);
                }
            }
            return crate::lib_text::call("Number.From", a).unwrap();
        }
        "Value.FromText" => {
            let v = arg(a, 0)?;
            let Value::Text(s) = v else { return Ok(v.clone()) };
            let t = s.trim();
            if t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("false") {
                return Ok(Value::Bool(t.eq_ignore_ascii_case("true")));
            }
            if t == "null" {
                return Ok(Value::Null);
            }
            if let Ok(x) = num_from(v, "Number", None) {
                return Ok(x);
            }
            let cargs: Vec<Value> = a.get(1).cloned().into_iter().collect();
            if let Some(Value::Text(_)) = a.get(1) {
                if let Ok(x) = crate::lib_text::call("Number.FromText", a).unwrap() {
                    return Ok(x);
                }
            }
            return crate::lib_date::call("DateTime.FromText", &[v.clone(), Value::record(vec![("Culture".to_string(), cargs.first().cloned().unwrap_or(Value::Null))])]).unwrap_or_else(|| Ok(v.clone())).or_else(|_| Ok(v.clone()));
        }
        "Comparer.Ordinal" => {
            return Ok(match a {
                [] => builtin("Comparer.Ordinal", |x| Ok(n(cmp3(&x[0], &x[1])))),
                _ => n(cmp3(arg(a, 0)?, arg(a, 1)?)),
            })
        }
        "Comparer.OrdinalIgnoreCase" => {
            return Ok(match a {
                [] => builtin("Comparer.OrdinalIgnoreCase", |x| Ok(n(cmp_ci(&x[0], &x[1])))),
                _ => n(cmp_ci(arg(a, 0)?, arg(a, 1)?)),
            })
        }
        "Comparer.FromCulture" => {
            let ic = matches!(a.get(1), Some(Value::Bool(true)));
            return Ok(if ic { builtin("Comparer.FromCulture.ic", |x| Ok(n(cmp_ci(&x[0], &x[1])))) } else { builtin("Comparer.FromCulture", |x| Ok(n(culture_cmp(&x[0], &x[1])))) });
        }
        "Comparer.Equals" => {
            let f = arg(a, 0)?;
            return Ok(Value::Bool(eq_fn(Some(f))(arg(a, 1)?, arg(a, 2)?)?));
        }
        "RelativePosition.FromStart" => return Ok(n(0.0)),
        "RelativePosition.FromEnd" => return Ok(n(1.0)),
        "Expression.Constant" => return Ok(Value::text(arg(a, 0)?.show())),
        "Expression.Identifier" => {
            let s = arg(a, 0)?.as_text()?;
            return Ok(Value::text(if !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') && !s.chars().next().unwrap().is_ascii_digit() { s.to_string() } else { format!("#\"{}\"", s.replace('"', "\"\"")) }));
        }
        "Expression.Evaluate" => {
            let env: Vec<(String, Value)> = match a.get(1) {
                Some(Value::Record(r)) => r.as_ref().clone(),
                _ => vec![],
            };
            return crate::eval::eval_with(arg(a, 0)?.as_text()?, env).map_err(|mut e| {
                if e.reason == "DataFormat.Error" {
                    e.reason = "Expression.Error".into();
                }
                e
            });
        }
        "Character.FromNumber" => {
            let c = char::from_u32(arg(a, 0)?.as_num()? as u32).ok_or_else(|| MError::new("Expression.Error", "Invalid code point."))?;
            return Ok(Value::text(c.to_string()));
        }
        "Character.ToNumber" => return Ok(n(arg(a, 0)?.as_text()?.chars().next().map_or(0, |c| c as u32) as f64)),
        "Text.Format" => {
            let (fmt, args) = (arg(a, 0)?.as_text()?, arg(a, 1)?);
            let mut out = String::new();
            let mut rest = fmt;
            while let Some(p) = rest.find('#') {
                out.push_str(&rest[..p]);
                let tail = &rest[p + 1..];
                let (open, close) = match tail.chars().next() {
                    Some('{') => ('{', '}'),
                    Some('[') => ('[', ']'),
                    _ => {
                        out.push('#');
                        rest = tail;
                        continue;
                    }
                };
                let end = tail.find(close).ok_or_else(|| MError::new("Expression.Error", "Unterminated Text.Format placeholder."))?;
                let key = &tail[1..end];
                let v = match (open, args) {
                    ('{', Value::List(l)) => l.get(key.parse::<usize>().map_err(|_| MError::new("Expression.Error", "Bad index."))?).cloned().ok_or_else(|| MError::new("Expression.Error", "Index out of range."))?,
                    ('[', Value::Record(r)) => r.iter().find(|(k, _)| k == key).map(|x| x.1.clone()).ok_or_else(|| MError::new("Expression.Error", format!("The field '{key}' wasn't found.")))?,
                    _ => return err("Expression.Error", "Invalid Text.Format arguments."),
                };
                out.push_str(&match crate::lib_text::to_text_c(&v, &match a.get(2).map(|c| c.strip()) { Some(Value::Text(c)) => c.clone(), _ => crate::culture::default_name() })? {
                    Value::Text(s) => s,
                    _ => "".into(),
                });
                rest = &tail[end + 1..];
            }
            out.push_str(rest);
            return Ok(Value::text(out));
        }
        "Text.PositionOfAny" => {
            let s = arg(a, 0)?.as_text()?;
            let set: Vec<char> = arg(a, 1)?.as_list()?.iter().filter_map(|x| x.as_text().ok().and_then(|t| t.chars().next())).collect();
            let idx: Vec<usize> = s.chars().enumerate().filter(|(_, c)| set.contains(c)).map(|(i, _)| i).collect();
            return Ok(occ(idx, a.get(2), true));
        }
        "Text.SplitAny" => {
            let (s, seps) = (arg(a, 0)?.as_text()?, arg(a, 1)?.as_text()?);
            return Ok(Value::list(s.split(|c| seps.contains(c)).map(Value::text).collect()));
        }
        "Text.AfterDelimiter" | "Text.BeforeDelimiter" => {
            let s = match arg(a, 0)? {
                Value::Null => return Ok(Value::Null),
                v => v.as_text()?,
            };
            let d = arg(a, 1)?.as_text()?;
            if d.is_empty() {
                return err("Expression.Error", "A delimiter must be text of at least one character in length.");
            }
            let (k, fe) = delim_index(a.get(2));
            return Ok(Value::text(match find_nth(s, d, k, fe) {
                Some(p) if name == "Text.AfterDelimiter" => &s[p + d.len()..],
                Some(p) => &s[..p],
                None => "",
            }));
        }
        "Text.BetweenDelimiters" => {
            let s = match arg(a, 0)? {
                Value::Null => return Ok(Value::Null),
                v => v.as_text()?,
            };
            let (d1, d2) = (arg(a, 1)?.as_text()?, arg(a, 2)?.as_text()?);
            let (k1, e1) = delim_index(a.get(3));
            let (k2, e2) = delim_index(a.get(4));
            let Some(p) = find_nth(s, d1, k1, e1) else { return Ok(Value::text("")) };
            let rest = &s[p + d1.len()..];
            // the second delimiter is searched after the first one (from the start) or from the end of the whole text
            return Ok(Value::text(match find_nth(rest, d2, k2, e2) {
                Some(q) => &rest[..q],
                None => "",
            }));
        }
        "Text.Select" | "Text.Remove" => {
            let s = match arg(a, 0)? {
                Value::Null => return Ok(Value::Null),
                v => v.as_text()?,
            };
            let mut set: Vec<char> = vec![];
            match arg(a, 1)? {
                Value::Text(t) if t.chars().count() == 1 => set.extend(t.chars()),
                Value::Text(_) => return err("Expression.Error", "The value is not a single-character string."),
                Value::List(l) => {
                    for x in l.iter() {
                        let t = x.as_text()?;
                        if t.chars().count() != 1 {
                            return err("Expression.Error", "The value is not a single-character string.");
                        }
                        set.push(t.chars().next().unwrap());
                    }
                }
                _ => return err("Expression.Error", "Invalid characters argument."),
            }
            return Ok(Value::text(s.chars().filter(|c| set.contains(c) == (name == "Text.Select")).collect::<String>()));
        }
        "Splitter.SplitByNothing" => return Ok(builtin(name, |x| Ok(Value::list(vec![x[0].clone()])))),
        "Splitter.SplitTextByWhitespace" => return Ok(builtin(name, |x| Ok(Value::list(x[0].as_text()?.split_whitespace().map(Value::text).collect())))),
        "Splitter.SplitTextByLengths" | "Splitter.SplitTextByRanges" | "Splitter.SplitTextByPositions" | "Splitter.SplitTextByRepeatedLengths" => {
            let spec = arg(a, 0)?.clone();
            let from_end = matches!(a.get(1), Some(Value::Bool(true)));
            let nm = name.to_string();
            return Ok(builtin(name, move |x| {
                let c: Vec<char> = match &x[0] {
                    Value::Null => return Ok(Value::Null),
                    v => v.as_text()?.chars().collect(),
                };
                let sub = |from: usize, len: Option<usize>| -> Value { Value::text(c[from.min(c.len())..len.map_or(c.len(), |l| (from + l).min(c.len()))].iter().collect::<String>()) };
                Ok(Value::list(match nm.as_str() {
                    "Splitter.SplitTextByLengths" => {
                        let lens: Vec<usize> = spec.as_list()?.iter().map(|v| v.as_num().map(|x| x as usize)).collect::<R<_>>()?;
                        let mut out = vec![];
                        if from_end {
                            let mut end = c.len();
                            for l in lens.iter().rev() {
                                let st = end.saturating_sub(*l);
                                out.push(sub(st, Some(end - st)));
                                end = st;
                            }
                            out.reverse();
                        } else {
                            let mut st = 0;
                            for l in &lens {
                                out.push(sub(st, Some(*l)));
                                st += l;
                            }
                        }
                        out
                    }
                    "Splitter.SplitTextByRanges" => spec
                        .as_list()?
                        .iter()
                        .map(|r| {
                            let r = r.as_list()?;
                            let (off, len) = (r[0].as_num()? as usize, match r.get(1) { Some(Value::Num(l)) => Some(*l as usize), _ => None });
                            Ok(if from_end { let st = c.len().saturating_sub(off + len.unwrap_or(0)); sub(st, len) } else { sub(off, len) })
                        })
                        .collect::<R<Vec<_>>>()?,
                    "Splitter.SplitTextByPositions" => {
                        let mut pos: Vec<usize> = spec.as_list()?.iter().map(|v| v.as_num().map(|x| x as usize)).collect::<R<_>>()?;
                        if from_end {
                            pos = pos.iter().map(|p| c.len().saturating_sub(*p)).collect();
                            pos.reverse();
                        }
                        (0..pos.len()).map(|i| sub(pos[i], pos.get(i + 1).map(|q| q - pos[i]))).collect()
                    }
                    _ => {
                        let k = spec.as_num()?.max(1.0) as usize;
                        let mut out = vec![];
                        if from_end {
                            let mut end = c.len();
                            while end > 0 {
                                let st = end.saturating_sub(k);
                                out.push(sub(st, Some(end - st)));
                                end = st;
                            }
                            out.reverse();
                        } else {
                            out = c.chunks(k).map(|ch| Value::text(ch.iter().collect::<String>())).collect();
                        }
                        out
                    }
                }))
            }));
        }
        "Splitter.SplitTextByCharacterTransition" => {
            let (b, a2) = (arg(a, 0)?.clone(), arg(a, 1)?.clone());
            let set = |v: &Value| -> R<Vec<char>> {
                Ok(match v {
                    Value::Text(t) => t.chars().collect(),
                    Value::List(l) => l.iter().filter_map(|x| x.as_text().ok().and_then(|t| t.chars().next())).collect(),
                    _ => vec![],
                })
            };
            let (bs, as_) = (set(&b)?, set(&a2)?);
            return Ok(builtin(name, move |x| {
                let s: Vec<char> = x[0].as_text()?.chars().collect();
                let mut out = vec![];
                let mut cur = String::new();
                for (i, ch) in s.iter().enumerate() {
                    if i > 0 && bs.contains(&s[i - 1]) && as_.contains(ch) {
                        out.push(Value::text(std::mem::take(&mut cur)));
                    }
                    cur.push(*ch);
                }
                out.push(Value::text(cur));
                Ok(Value::list(out))
            }));
        }
        "Splitter.SplitTextByDelimiter" | "Splitter.SplitTextByAnyDelimiter" | "Splitter.SplitTextByEachDelimiter" => {
            let ds: Vec<String> = match arg(a, 0)? {
                Value::Text(t) => vec![t.clone()],
                Value::List(l) => l.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?,
                _ => return err("Expression.Error", "Invalid delimiter."),
            };
            let csv = matches!(a.get(1), Some(Value::Num(q)) if *q == 1.0);
            let from_end = matches!(a.get(2), Some(Value::Bool(true)));
            let each = name.ends_with("EachDelimiter");
            let any = name.ends_with("AnyDelimiter");
            return Ok(builtin(name, move |x| {
                let s = match &x[0] {
                    Value::Null => return Ok(Value::Null),
                    v => v.as_text()?.to_string(),
                };
                // tokens: find delimiter positions respecting CSV quotes
                let mut cuts: Vec<(usize, usize)> = vec![]; // (start, len)
                let mut i = 0;
                let mut inq = false;
                let mut ei = 0;
                while i < s.len() {
                    if csv && s[i..].starts_with('"') {
                        inq = !inq;
                    }
                    if !inq {
                        let hit = if each { ds.get(ei).filter(|d| !d.is_empty() && s[i..].starts_with(d.as_str())) } else if any || ds.len() == 1 { ds.iter().find(|d| !d.is_empty() && s[i..].starts_with(d.as_str())) } else { None };
                        if let Some(d) = hit {
                            cuts.push((i, d.len()));
                            i += d.len();
                            ei += 1;
                            if each && ei >= ds.len() && !from_end {
                                break;
                            }
                            continue;
                        }
                    }
                    i = next_char(&s, i);
                }
                if each && from_end {
                    // delimiters are matched from the end, in reverse order
                    cuts.clear();
                    let mut end = s.len();
                    for d in ds.iter().rev() {
                        if let Some(p) = s[..end].rfind(d.as_str()) {
                            cuts.push((p, d.len()));
                            end = p;
                        }
                    }
                    cuts.reverse();
                }
                let mut out = vec![];
                let mut st = 0;
                for (p, l) in &cuts {
                    out.push(s[st..*p].to_string());
                    st = p + l;
                }
                out.push(s[st..].to_string());
                let unq = |t: String| -> String {
                    if csv && t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
                        t[1..t.len() - 1].replace("\"\"", "\"")
                    } else {
                        t
                    }
                };
                Ok(Value::list(out.into_iter().map(|t| Value::text(unq(t))).collect()))
            }));
        }
        "Combiner.CombineTextByEachDelimiter" => {
            let ds: Vec<String> = arg(a, 0)?.as_list()?.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?;
            return Ok(builtin(name, move |x| {
                let parts: Vec<String> = x[0].as_list()?.iter().map(|v| v.as_text().map(str::to_string)).collect::<R<_>>()?;
                let mut out = String::new();
                for (i, p) in parts.iter().enumerate() {
                    out.push_str(p);
                    if i + 1 < parts.len() {
                        out.push_str(ds.get(i).or(ds.last()).map_or("", |d| d.as_str()));
                    }
                }
                Ok(Value::text(out))
            }));
        }
        "Combiner.CombineTextByPositions" | "Combiner.CombineTextByRanges" | "Combiner.CombineTextByLengths" => {
            let spec = arg(a, 0)?.clone();
            let ranges = name.ends_with("Ranges");
            let lens = name.ends_with("Lengths");
            return Ok(builtin(name, move |x| {
                let parts: Vec<Vec<char>> = x[0].as_list()?.iter().map(|v| v.as_text().map(|s| s.chars().collect())).collect::<R<_>>()?;
                let mut canvas: Vec<char> = vec![];
                let mut put = |at: usize, text: &[char], width: Option<usize>| {
                    let w = width.unwrap_or(text.len());
                    if canvas.len() < at + w {
                        canvas.resize(at + w, ' ');
                    }
                    for i in 0..w {
                        canvas[at + i] = text.get(i).copied().unwrap_or(' ');
                    }
                };
                let specs = spec.as_list()?;
                let mut at = 0usize;
                for (i, p) in parts.iter().enumerate() {
                    if ranges {
                        let r = specs.get(i).ok_or_else(|| MError::new("Expression.Error", "Missing range."))?.as_list()?;
                        put(r[0].as_num()? as usize, p, match r.get(1) { Some(Value::Num(l)) => Some(*l as usize), _ => None });
                    } else if lens {
                        let l = specs.get(i).map(|v| v.as_num()).transpose()?.map(|v| v as usize);
                        put(at, p, l);
                        at += l.unwrap_or(p.len());
                    } else {
                        put(specs.get(i).map(|v| v.as_num()).transpose()?.unwrap_or(0.0) as usize, p, None);
                    }
                }
                Ok(Value::text(canvas.into_iter().collect::<String>()))
            }));
        }
        "Error.Record" => {
            let g = |i: usize| a.get(i).map(|v| v.strip().clone()).unwrap_or(Value::Null);
            let msg = match g(1) {
                Value::Null => Value::text(""),
                m => m,
            };
            let has_params = a.get(3).is_some_and(|p| !matches!(p.strip(), Value::Null));
            return Ok(Value::record(vec![
                ("Reason".into(), arg(a, 0)?.clone()),
                ("Message".into(), msg.clone()),
                ("Detail".into(), g(2)),
                ("Message.Format".into(), if has_params { msg } else { Value::Null }),
                ("Message.Parameters".into(), g(3)),
                ("ErrorCode".into(), g(4)),
            ]));
        }
        "Function.From" => {
            let f = arg(a, 1)?.clone();
            return Ok(builtin("Function.From", move |x| apply(&f, &[Value::list(x.to_vec())])));
        }
        "Record.ToList" => match arg(a, 0)? {
            Value::Record(r) => return Ok(Value::list(r.iter().map(|x| x.1.clone()).collect())),
            o => return err("Expression.Error", format!("We cannot convert a value of type {} to type Record.", o.type_name())),
        },
        "Record.FromTable" => {
            let t = arg(a, 0)?.as_table()?;
            let (ni, vi) = (t.cols.iter().position(|c| c == "Name"), t.cols.iter().position(|c| c == "Value"));
            let (Some(ni), Some(vi)) = (ni, vi) else { return err("Expression.Error", "The table needs Name and Value columns.") };
            return Ok(Value::record(t.rows.iter().map(|r| r[ni].as_text().map(|k| (k.to_string(), r[vi].clone()))).collect::<R<_>>()?));
        }
        "Date.ToRecord" | "DateTime.ToRecord" | "DateTimeZone.ToRecord" | "Time.ToRecord" | "Duration.ToRecord" => return to_record(name, arg(a, 0)?),
        "Binary.FromList" => return Ok(Value::Binary(Rc::new(arg(a, 0)?.as_list()?.iter().map(|x| x.as_num().map(|v| v as u8)).collect::<R<_>>()?))),
        "Binary.From" => return Ok(match arg(a, 0)? {
            Value::Text(_) => return crate::lib_data::call("Binary.FromText", a).unwrap(),
            Value::List(l) => Value::Binary(Rc::new(l.iter().map(|x| x.as_num().map(|v| v as u8)).collect::<R<_>>()?)),
            v => v.clone(),
        }),
        "Binary.Range" | "Binary.End" => {
            let Value::Binary(b) = arg(a, 0)? else { return err("Expression.Error", "Binary expected.") };
            let (off, cnt) = if name == "Binary.End" { (b.len().saturating_sub(a.get(1).map(|c| c.as_num()).transpose()?.unwrap_or(0.0) as usize), None) } else { (arg(a, 1)?.as_num()? as usize, a.get(2).map(|c| c.as_num()).transpose()?.map(|c| c as usize)) };
            if off > b.len() {
                return err("Expression.Error", "The offset is out of range.");
            }
            let end = cnt.map_or(b.len(), |c| (off + c).min(b.len()));
            return Ok(Value::Binary(Rc::new(b[off..end].to_vec())));
        }
        "Binary.ApproximateLength" => return Ok(n(match arg(a, 0)? { Value::Binary(b) => b.len() as f64, _ => 0.0 })),
        _ => {}
    }
    let v0 = arg(a, 0)?;
    // functions on a list first argument
    if name.starts_with("List.") {
        return list_fn(name, v0, a);
    }
    table_fn(name, v0, a)
}

fn cmp3(x: &Value, y: &Value) -> f64 {
    match compare(x, y) {
        std::cmp::Ordering::Less => -1.0,
        std::cmp::Ordering::Equal => 0.0,
        std::cmp::Ordering::Greater => 1.0,
    }
}

fn cmp_ci(x: &Value, y: &Value) -> f64 {
    match (x, y) {
        (Value::Text(p), Value::Text(q)) => cmp3(&Value::text(p.to_lowercase()), &Value::text(q.to_lowercase())),
        _ => cmp3(x, y),
    }
}

/// Culture-aware order of the invariant/en-US kind: letters compare ignoring case first, lowercase before uppercase on ties.
fn culture_cmp(x: &Value, y: &Value) -> f64 {
    match (x, y) {
        (Value::Text(p), Value::Text(q)) => {
            let c = cmp_ci(x, y);
            if c != 0.0 {
                return c;
            }
            let (pc, qc): (Vec<char>, Vec<char>) = (p.chars().collect(), q.chars().collect());
            for (a, b) in pc.iter().zip(&qc) {
                if a != b {
                    return if a.is_lowercase() { -1.0 } else { 1.0 };
                }
            }
            0.0
        }
        _ => cmp3(x, y),
    }
}

fn to_record(name: &str, v: &Value) -> R<Value> {
    if matches!(v, Value::Null) {
        return Ok(Value::Null);
    }
    let nm = |k: &str, x: f64| (k.to_string(), n(x));
    let date_parts = |v: &Value| -> Vec<(String, Value)> {
        let (days, _) = match v {
            Value::Date(d) => (*d, 0.0),
            Value::DateTime(s) | Value::DateTimeZone(s, _) => (s.div_euclid(crate::lib_date::TDAY), 0.0),
            _ => (0, 0.0),
        };
        let (y, m, d) = crate::lib_date::civil_from_days(days);
        vec![nm("Year", y as f64), nm("Month", m as f64), nm("Day", d as f64)]
    };
    let time_secs = |s: f64| -> Vec<(String, Value)> { vec![nm("Hour", (s / 3600.0).floor()), nm("Minute", ((s % 3600.0) / 60.0).floor()), nm("Second", s % 60.0)] };
    Ok(Value::record(match (name, v) {
        ("Date.ToRecord", Value::Date(_)) => date_parts(v),
        ("DateTime.ToRecord", Value::DateTime(s)) => date_parts(v).into_iter().chain(time_secs(s.rem_euclid(crate::lib_date::TDAY) as f64 / 1e7)).collect(),
        ("DateTimeZone.ToRecord", Value::DateTimeZone(s, z)) => date_parts(v).into_iter().chain(time_secs(s.rem_euclid(crate::lib_date::TDAY) as f64 / 1e7)).chain([nm("ZoneHours", (*z / 60) as f64), nm("ZoneMinutes", (*z % 60) as f64)]).collect(),
        ("Time.ToRecord", Value::Time(s)) => time_secs(*s),
        ("Duration.ToRecord", Value::Duration(s)) => {
            let sign = if *s < 0.0 { -1.0 } else { 1.0 };
            let a = s.abs();
            vec![nm("Days", sign * (a / 86400.0).floor()), nm("Hours", sign * ((a % 86400.0) / 3600.0).floor()), nm("Minutes", sign * ((a % 3600.0) / 60.0).floor()), nm("Seconds", sign * (a % 60.0))]
        }
        _ => return err("Expression.Error", format!("{name} cannot be applied to a {}.", v.type_name())),
    }))
}

fn make_dates(name: &str, a: &[Value]) -> R<Value> {
    let (start, count, step) = (arg(a, 0)?, arg(a, 1)?.as_num()? as usize, arg(a, 2)?);
    let Value::Duration(st) = step else { return err("Expression.Error", "The step must be a duration.") };
    crate::lib_data::cap_items(count as u128)?;
    let mut out = vec![];
    for i in 0..count {
        let d = *st * i as f64;
        out.push(match start {
            Value::Date(x) => Value::Date(*x + (d / 86400.0).trunc() as i64),
            Value::DateTime(s) => Value::DateTime(s + crate::lib_date::ticks(d)),
            Value::DateTimeZone(s, z) => Value::DateTimeZone(s + crate::lib_date::ticks(d), *z),
            Value::Time(t) => Value::Time((t + d).rem_euclid(86400.0)),
            Value::Duration(t) => Value::Duration(t + d),
            o => return err("Expression.Error", format!("{name} cannot start at a {}.", o.type_name())),
        });
    }
    Ok(Value::list(out))
}

fn list_fn(name: &str, v0: &Value, a: &[Value]) -> R<Value> {
    if matches!(name, "List.Dates" | "List.DateTimes" | "List.DateTimeZones" | "List.Times" | "List.Durations") {
        return make_dates(name, a);
    }
    let list = v0.as_list()?;
    let l: &[Value] = &list;
    let f = |i: usize| a.get(i).cloned();
    match name {
        "List.Contains" => {
            let eq = eq_fn(a.get(2));
            for x in l {
                if eq(x, arg(a, 1)?)? {
                    return Ok(Value::Bool(true));
                }
            }
            Ok(Value::Bool(false))
        }
        "List.ContainsAny" | "List.ContainsAll" => {
            let eq = eq_fn(a.get(2));
            let targets = arg(a, 1)?.as_list()?;
            let mut hits = vec![];
            for t in targets.iter() {
                let mut found = false;
                for x in l {
                    if eq(x, t)? {
                        found = true;
                        break;
                    }
                }
                hits.push(found);
            }
            Ok(Value::Bool(if name == "List.ContainsAny" { hits.iter().any(|h| *h) } else { hits.iter().all(|h| *h) }))
        }
        "List.PositionOf" => {
            let eq = eq_fn(a.get(3));
            Ok(occ(pos_all(l, &[arg(a, 1)?.clone()], &*eq)?, a.get(2), true))
        }
        "List.PositionOfAny" => {
            let eq = eq_fn(a.get(3));
            Ok(occ(pos_all(l, &arg(a, 1)?.as_list()?, &*eq)?, a.get(2), true))
        }
        "List.Distinct" => {
            let mut out: Vec<Value> = vec![];
            match a.get(1) {
                Some(Value::Func(Func::Closure(d, _))) if d.params.len() == 1 => {
                    let key = a[1].clone();
                    let mut seen: Vec<Value> = vec![];
                    for x in l {
                        let k = apply(&key, &[x.clone()])?;
                        if !seen.contains(&k) {
                            seen.push(k);
                            out.push(x.clone());
                        }
                    }
                }
                Some(Value::List(crit)) if matches!(crit.first(), Some(Value::Func(Func::Closure(d, _))) if d.params.len() == 1) => {
                    let (key, eq) = (crit[0].clone(), eq_fn(crit.get(1)));
                    let mut seen: Vec<Value> = vec![];
                    for x in l {
                        let k = apply(&key, &[x.clone()])?;
                        let mut dup = false;
                        for y in &seen {
                            if eq(&k, y)? {
                                dup = true;
                                break;
                            }
                        }
                        if !dup {
                            seen.push(k);
                            out.push(x.clone());
                        }
                    }
                }
                None | Some(Value::Null) => {
                    let mut indice = Indice::default();
                    for x in l {
                        if indice.busca_o_anota(std::slice::from_ref(x), out.len(), |j, k| out[j] == k[0]).is_none() {
                            out.push(x.clone());
                        }
                    }
                }
                c => {
                    let eq = eq_fn(c);
                    for x in l {
                        let mut dup = false;
                        for y in &out {
                            if eq(x, y)? {
                                dup = true;
                                break;
                            }
                        }
                        if !dup {
                            out.push(x.clone());
                        }
                    }
                }
            }
            Ok(Value::list(out))
        }
        "List.RemoveMatchingItems" => {
            let eq = eq_fn(a.get(2));
            let rm = arg(a, 1)?.as_list()?;
            let mut out = vec![];
            for x in l {
                let mut hit = false;
                for r in rm.iter() {
                    if eq(x, r)? {
                        hit = true;
                        break;
                    }
                }
                if !hit {
                    out.push(x.clone());
                }
            }
            Ok(Value::list(out))
        }
        "List.ReplaceMatchingItems" => {
            let eq = eq_fn(a.get(2));
            let reps = arg(a, 1)?.as_list()?;
            let mut out = vec![];
            'x: for x in l {
                for r in reps.iter() {
                    let r = r.as_list()?;
                    if eq(x, &r[0])? {
                        out.push(r[1].clone());
                        continue 'x;
                    }
                }
                out.push(x.clone());
            }
            Ok(Value::list(out))
        }
        "List.ReplaceRange" => {
            let (off, cnt, ins) = (arg(a, 1)?.as_num()? as usize, arg(a, 2)?.as_num()? as usize, arg(a, 3)?.as_list()?);
            if off + cnt > l.len() {
                return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.");
            }
            let mut out = l[..off].to_vec();
            out.extend(ins.iter().cloned());
            out.extend_from_slice(&l[off + cnt..]);
            Ok(Value::list(out))
        }
        "List.Split" => {
            let k = arg(a, 1)?.as_num()?.max(1.0) as usize;
            Ok(Value::list(l.chunks(k).map(|c| Value::list(c.to_vec())).collect()))
        }
        "List.Mode" | "List.Modes" => {
            let eq = eq_fn(a.get(1));
            let mut counts: Vec<(Value, usize)> = vec![];
            for x in l {
                let mut done = false;
                for c in counts.iter_mut() {
                    if eq(&c.0, x)? {
                        c.1 += 1;
                        done = true;
                        break;
                    }
                }
                if !done {
                    counts.push((x.clone(), 1));
                }
            }
            let best = counts.iter().map(|c| c.1).max().unwrap_or(0);
            let modes: Vec<Value> = counts.into_iter().filter(|c| c.1 == best).map(|c| c.0).collect();
            if name == "List.Modes" {
                return Ok(Value::list(modes));
            }
            if l.is_empty() {
                return Ok(Value::Null);
            }
            Ok(modes.last().cloned().unwrap_or(Value::Null))
        }
        "List.TransformMany" => {
            let (coll, res) = (arg(a, 1)?, arg(a, 2)?);
            let mut out = vec![];
            for x in l {
                for y in apply(coll, &[x.clone()])?.as_list()?.iter() {
                    out.push(apply(res, &[x.clone(), y.clone()])?);
                }
            }
            Ok(Value::list(out))
        }
        "List.LastN" | "List.RemoveLastN" => match arg(a, 1)? {
            Value::Func(_) => {
                let p = arg(a, 1)?;
                let mut k = l.len();
                while k > 0 && truthy(&apply(p, &[l[k - 1].clone()])?)? {
                    k -= 1;
                }
                Ok(Value::list(if name == "List.LastN" { l[k..].to_vec() } else { l[..k].to_vec() }))
            }
            c => {
                let c = c.as_num()? as usize;
                Ok(Value::list(if name == "List.LastN" { l[l.len().saturating_sub(c)..].to_vec() } else { l[..l.len().saturating_sub(c)].to_vec() }))
            }
        },
        "List.MaxN" | "List.MinN" => {
            let max = name == "List.MaxN";
            // MaxN(list, countOrCondition, comparisonCriteria?)
            let key = f(2);
            let keys: Vec<Value> = match &key {
                Some(k @ Value::Func(_)) => l.iter().map(|x| apply(k, &[x.clone()])).collect::<R<_>>()?,
                _ => l.to_vec(),
            };
            let mut idx: Vec<usize> = (0..l.len()).filter(|&i| !matches!(keys[i], Value::Null)).collect();
            idx.sort_by(|&p, &q| if max { compare(&keys[q], &keys[p]) } else { compare(&keys[p], &keys[q]) });
            let sorted: Vec<Value> = idx.iter().map(|&i| l[i].clone()).collect();
            match arg(a, 1)? {
                Value::Func(_) => {
                    let p = arg(a, 1)?;
                    let mut out = vec![];
                    for x in sorted {
                        if !truthy(&apply(p, &[x.clone()])?)? {
                            break;
                        }
                        out.push(x);
                    }
                    Ok(Value::list(out))
                }
                c => Ok(Value::list(sorted.into_iter().take(c.as_num()? as usize).collect())),
            }
        }
        "List.Alternate" => {
            let (cnt, rep) = (arg(a, 1)?.as_num()? as usize, f(2).map(|c| c.as_num()).transpose()?.map(|c| c as usize));
            let off = f(3).map(|c| c.as_num()).transpose()?.unwrap_or(0.0) as usize;
            Ok(Value::list(alternate(l, off, cnt, rep)))
        }
        "List.Average" => {
            if l.iter().any(|x| matches!(x, Value::Date(_) | Value::DateTime(_) | Value::Duration(_) | Value::Time(_))) {
                let secs: Vec<f64> = l
                    .iter()
                    .filter_map(|x| match x {
                        Value::Date(d) => Some(*d as f64 * 86400.0),
                        Value::DateTime(s) => Some(*s as f64 / 1e7),
                        Value::Duration(s) | Value::Time(s) => Some(*s),
                        _ => None,
                    })
                    .collect();
                let m = secs.iter().sum::<f64>() / secs.len() as f64;
                return Ok(match &l[0] {
                    Value::Date(_) => Value::Date((m / 86400.0).round() as i64),
                    Value::DateTime(_) => Value::DateTime(crate::lib_date::ticks(m)),
                    Value::Time(_) => Value::Time(m),
                    _ => Value::Duration(m),
                });
            }
            let v: Vec<f64> = l.iter().filter(|x| !matches!(x, Value::Null)).map(|x| x.as_num()).collect::<R<_>>()?;
            Ok(if v.is_empty() { Value::Null } else { n(v.iter().sum::<f64>() / v.len() as f64) })
        }
        "List.Union" | "List.Intersect" | "List.Difference" => {
            let eq = eq_fn(a.get(if name == "List.Difference" { 2 } else { 1 }));
            let has = |out: &[Value], x: &Value| -> R<bool> {
                for y in out {
                    if eq(x, y)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            match name {
                "List.Union" => {
                    let mut out: Vec<Value> = vec![];
                    for lst in l {
                        for x in lst.as_list()?.iter() {
                            if !has(&out, x)? {
                                out.push(x.clone());
                            }
                        }
                    }
                    Ok(Value::list(out))
                }
                "List.Intersect" => {
                    let Some(first) = l.first() else { return Ok(Value::list(vec![])) };
                    let mut out: Vec<Value> = vec![];
                    for x in first.as_list()?.iter() {
                        let mut all = true;
                        for o in l {
                            if !has(&o.as_list()?, x)? {
                                all = false;
                                break;
                            }
                        }
                        if all && !has(&out, x)? {
                            out.push(x.clone());
                        }
                    }
                    Ok(Value::list(out))
                }
                _ => {
                    let mut rest: Vec<Value> = arg(a, 1)?.as_list()?.to_vec();
                    let mut out = vec![];
                    for x in l {
                        let mut hit = None;
                        for (i, y) in rest.iter().enumerate() {
                            if eq(x, y)? {
                                hit = Some(i);
                                break;
                            }
                        }
                        match hit {
                            Some(i) => {
                                rest.remove(i);
                            }
                            None => out.push(x.clone()),
                        }
                    }
                    Ok(Value::list(out))
                }
            }
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

fn alternate(l: &[Value], off: usize, skip: usize, take: Option<usize>) -> Vec<Value> {
    let mut out: Vec<Value> = l.iter().take(off).cloned().collect();
    let mut i = off;
    while i < l.len() {
        i += skip;
        if i >= l.len() {
            break;
        }
        let end = take.map_or(l.len(), |t| (i + t).min(l.len()));
        out.extend_from_slice(&l[i..end]);
        i = end;
    }
    out
}

fn table_fn(name: &str, v0: &Value, a: &[Value]) -> R<Value> {
    let t = v0.as_table()?;
    let t = t.as_ref();
    let nrows = t.rows.len();
    let cols = t.cols.clone();
    match name {
        "Table.AlternateRows" => {
            let (off, skip, take) = (arg(a, 1)?.as_num()? as usize, arg(a, 2)?.as_num()? as usize, arg(a, 3)?.as_num()? as usize);
            let idx: Vec<Value> = (0..nrows).map(|i| n(i as f64)).collect();
            let keep = alternate(&idx, off, skip, Some(take));
            Ok(mk(cols, keep.iter().map(|i| t.rows[i.as_num().unwrap() as usize].clone()).collect()))
        }
        "Table.InsertRows" => {
            let off = arg(a, 1)?.as_num()? as usize;
            if off > nrows {
                return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.");
            }
            let mut rows = t.rows.clone();
            let ins: Vec<Vec<Value>> = arg(a, 2)?.as_list()?.iter().map(|r| row_vec(t, r).ok_or_else(|| MError::new("Expression.Error", "A row record is missing a field."))).collect::<R<_>>()?;
            rows.splice(off..off, ins);
            Ok(mk(cols, rows))
        }
        "Table.First" | "Table.Last" | "Table.FirstValue" | "Table.SingleRow" => {
            let r = if name == "Table.Last" { t.rows.last() } else { t.rows.first() };
            if name == "Table.SingleRow" && nrows != 1 {
                return err("Expression.Error", "The table must contain exactly one row.");
            }
            match (name, r) {
                ("Table.FirstValue", Some(r)) => Ok(r.first().cloned().unwrap_or(Value::Null)),
                ("Table.FirstValue", None) => Ok(a.get(1).cloned().unwrap_or(Value::Null)),
                (_, Some(r)) => Ok(rec(t, r)),
                (_, None) => Ok(a.get(1).cloned().unwrap_or(Value::Null)),
            }
        }
        "Table.MatchesAllRows" | "Table.MatchesAnyRows" => {
            let p = arg(a, 1)?;
            let mut hits = vec![];
            for r in &t.rows {
                hits.push(truthy(&apply(p, &[rec(t, r)])?)?);
            }
            Ok(Value::Bool(if name == "Table.MatchesAllRows" { hits.iter().all(|h| *h) } else { hits.iter().any(|h| *h) }))
        }
        "Table.Repeat" => {
            let k = arg(a, 1)?.as_num()? as usize;
            crate::lib_data::cap_items(k as u128 * t.rows.len() as u128)?;
            Ok(mk(cols, (0..k).flat_map(|_| t.rows.clone()).collect()))
        }
        "Table.ReplaceRows" => {
            let (off, cnt) = (arg(a, 1)?.as_num()? as usize, arg(a, 2)?.as_num()? as usize);
            if off + cnt > nrows {
                return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.");
            }
            let ins: Vec<Vec<Value>> = arg(a, 3)?.as_list()?.iter().map(|r| row_vec(t, r).ok_or_else(|| MError::new("Expression.Error", "A row record is missing a field."))).collect::<R<_>>()?;
            let mut rows = t.rows.clone();
            rows.splice(off..off + cnt, ins);
            Ok(mk(cols, rows))
        }
        "Table.ReverseRows" => Ok(mk(cols, t.rows.iter().rev().cloned().collect())),
        "Table.PrefixColumns" => {
            let p = arg(a, 1)?.as_text()?;
            Ok(mk(cols.iter().map(|c| format!("{p}.{c}")).collect(), t.rows.clone()))
        }
        "Table.ExpandListColumn" => {
            let name_c = arg(a, 1)?.as_text()?;
            let ci = t.cols.iter().position(|c| c == name_c).ok_or_else(|| MError::new("Expression.Error", format!("The column '{name_c}' of the table wasn't found.")))?;
            let mut rows = vec![];
            for r in &t.rows {
                match &r[ci] {
                    Value::List(l) if l.is_empty() => {
                        let mut nr = r.clone();
                        nr[ci] = Value::Null;
                        rows.push(nr);
                    }
                    Value::List(l) => {
                        for x in l.iter() {
                            let mut nr = r.clone();
                            nr[ci] = x.clone();
                            rows.push(nr);
                        }
                    }
                    _ => rows.push(r.clone()),
                }
            }
            Ok(mk(cols, rows))
        }
        "Table.Contains" | "Table.ContainsAll" | "Table.ContainsAny" | "Table.PositionOf" | "Table.PositionOfAny" | "Table.RemoveMatchingRows" | "Table.IsDistinct" => {
            let crit_idx = match name {
                "Table.Contains" | "Table.ContainsAll" | "Table.ContainsAny" | "Table.RemoveMatchingRows" => 2,
                "Table.IsDistinct" => 1,
                _ => 3,
            };
            let mc = match match_cols(t, a.get(crit_idx)) {
                Ok(c) => c,
                Err(e) => return Err(e),
            };
            if name == "Table.IsDistinct" {
                let mc: Vec<usize> = if mc.is_empty() { (0..t.cols.len()).collect() } else { mc };
                let keys: Vec<Vec<Value>> = t.rows.iter().map(|r| mc.iter().map(|&i| r[i].clone()).collect()).collect();
                return Ok(Value::Bool(keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k))));
            }
            let targets: Vec<Value> = match name {
                "Table.Contains" | "Table.PositionOf" => vec![arg(a, 1)?.clone()],
                _ => arg(a, 1)?.as_list()?.to_vec(),
            };
            let matches_row = |r: &Vec<Value>| targets.iter().map(|tg| row_eq(t, &mc, r, tg)).collect::<Vec<bool>>();
            match name {
                "Table.Contains" => Ok(Value::Bool(t.rows.iter().any(|r| matches_row(r)[0]))),
                "Table.ContainsAny" => Ok(Value::Bool(t.rows.iter().any(|r| matches_row(r).iter().any(|b| *b)))),
                "Table.ContainsAll" => Ok(Value::Bool(targets.iter().enumerate().all(|(k, _)| t.rows.iter().any(|r| matches_row(r)[k])))),
                "Table.PositionOf" | "Table.PositionOfAny" => {
                    let idx: Vec<usize> = t.rows.iter().enumerate().filter(|(_, r)| matches_row(r).iter().any(|b| *b)).map(|(i, _)| i).collect();
                    Ok(occ(idx, a.get(2), true))
                }
                _ => Ok(mk(cols, t.rows.iter().filter(|r| !matches_row(r).iter().any(|b| *b)).cloned().collect())),
            }
        }
        "Table.ReplaceMatchingRows" => {
            let mc = match_cols(t, a.get(2))?;
            let reps: Vec<(Value, Vec<Value>)> = arg(a, 1)?
                .as_list()?
                .iter()
                .map(|p| {
                    let p = p.as_list()?;
                    Ok((p[0].clone(), row_vec(t, &p[1]).ok_or_else(|| MError::new("Expression.Error", "A row record is missing a field."))?))
                })
                .collect::<R<_>>()?;
            Ok(mk(cols, t.rows.iter().map(|r| reps.iter().find(|(old, _)| row_eq(t, &mc, r, old)).map_or(r.clone(), |(_, new)| new.clone())).collect()))
        }
        "Table.MaxN" | "Table.MinN" => {
            let max = name == "Table.MaxN";
            let ci = match arg(a, 1)? {
                Value::Text(c) => t.cols.iter().position(|x| x == c).ok_or_else(|| MError::new("Expression.Error", format!("The column '{c}' of the table wasn't found.")))?,
                Value::List(l) => t.cols.iter().position(|x| Some(x.as_str()) == l.first().and_then(|v| v.as_text().ok())).ok_or_else(|| MError::new("Expression.Error", "Column not found."))?,
                _ => return err("Expression.Error", "Unsupported comparison criteria."),
            };
            let mut rows: Vec<Vec<Value>> = t.rows.clone();
            rows.sort_by(|p, q| if max { compare(&q[ci], &p[ci]) } else { compare(&p[ci], &q[ci]) });
            match arg(a, 2)? {
                Value::Func(_) => {
                    let p = arg(a, 2)?;
                    let mut out = vec![];
                    for r in rows {
                        if !truthy(&apply(p, &[rec(t, &r)])?)? {
                            break;
                        }
                        out.push(r);
                    }
                    Ok(mk(cols, out))
                }
                c => Ok(mk(cols, rows.into_iter().take(c.as_num()? as usize).collect())),
            }
        }
        "Table.LastN" | "Table.RemoveLastN" => match arg(a, 1)? {
            Value::Func(_) => {
                let p = arg(a, 1)?;
                let mut k = nrows;
                while k > 0 && truthy(&apply(p, &[rec(t, &t.rows[k - 1])])?)? {
                    k -= 1;
                }
                Ok(mk(cols, if name == "Table.LastN" { t.rows[k..].to_vec() } else { t.rows[..k].to_vec() }))
            }
            c => {
                let c = c.as_num()? as usize;
                Ok(mk(cols, if name == "Table.LastN" { t.rows[nrows.saturating_sub(c)..].to_vec() } else { t.rows[..nrows.saturating_sub(c)].to_vec() }))
            }
        },
        "Table.FindText" => {
            let s = arg(a, 1)?.as_text()?;
            Ok(mk(cols, t.rows.iter().filter(|r| r.iter().any(|v| matches!(v, Value::Text(x) if x.contains(s)) || matches!(v, Value::Num(_)) && crate::lib_text::to_text(v).ok().and_then(|x| x.as_text().ok().map(|y| y.contains(s))).unwrap_or(false))).cloned().collect()))
        }
        "Table.TransformColumnNames" => {
            let f = arg(a, 1)?;
            Ok(mk(cols.iter().map(|c| apply(f, &[Value::text(c.clone())]).and_then(|v| v.as_text().map(str::to_string))).collect::<R<_>>()?, t.rows.clone()))
        }
        "Table.Split" => {
            let k = arg(a, 1)?.as_num()?.max(1.0) as usize;
            Ok(Value::list(t.rows.chunks(k).map(|c| mk(cols.clone(), c.to_vec())).collect()))
        }
        "Table.SplitAt" => {
            let k = (arg(a, 1)?.as_num()? as usize).min(nrows);
            Ok(Value::list(vec![mk(cols.clone(), t.rows[..k].to_vec()), mk(cols, t.rows[k..].to_vec())]))
        }
        "Table.ToRecords" => Ok(Value::list(t.rows.iter().map(|r| rec(t, r)).collect())),
        "Table.ReplaceValue" => {
            let (old, new, rep) = (arg(a, 1)?, arg(a, 2)?, arg(a, 3)?);
            let idx: Vec<usize> = match arg(a, 4)? {
                Value::Text(c) => vec![t.cols.iter().position(|x| x == c).ok_or_else(|| MError::new("Expression.Error", format!("The column '{c}' of the table wasn't found.")))?],
                Value::List(l) => l.iter().map(|c| t.cols.iter().position(|x| Some(x.as_str()) == c.as_text().ok()).ok_or_else(|| MError::new("Expression.Error", "A column of the table wasn't found."))).collect::<R<_>>()?,
                _ => return err("Expression.Error", "Invalid columnsToSearch."),
            };
            let mut rows = t.rows.clone();
            for r in rows.iter_mut() {
                let row = rec(t, r);
                let o = if matches!(old, Value::Func(_)) { apply(old, &[row.clone()])? } else { old.clone() };
                let nw = if matches!(new, Value::Func(_)) { apply(new, &[row.clone()])? } else { new.clone() };
                for &i in &idx {
                    r[i] = apply(rep, &[r[i].clone(), o.clone(), nw.clone()])?;
                }
            }
            Ok(mk(cols, rows))
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

/// Table.FromList / Table.FromValue need a non-table first argument.
pub fn call_head(name: &str, a: &[Value]) -> Option<R<Value>> {
    match name {
        "Table.FromList" => Some((|| {
            let items = arg(a, 0)?.as_list()?;
            let splitter = a.get(1).filter(|s| !matches!(s, Value::Null));
            let mut rows = vec![];
            for x in items.iter() {
                rows.push(match splitter {
                    Some(sp) => apply(sp, &[x.clone()])?.as_list()?.to_vec(),
                    None => {
                        if a.get(1).is_none() && !matches!(x, Value::Text(_)) {
                            return err("Expression.Error", format!("We cannot convert the value {} to type Text.", x.show()));
                        }
                        vec![x.clone()]
                    }
                });
            }
            let width = rows.iter().map(|r| r.len()).max().unwrap_or(1);
            let cols: Vec<String> = match a.get(2) {
                Some(Value::List(c)) => c.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?,
                Some(Value::Num(k)) => (1..=*k as usize).map(|i| format!("Column{i}")).collect(),
                _ => (1..=width).map(|i| format!("Column{i}")).collect(),
            };
            for r in rows.iter_mut() {
                r.resize(cols.len(), Value::Null);
            }
            Ok(mk(cols, rows))
        })()),
        "Table.FromValue" => Some((|| {
            let v = arg(a, 0)?;
            let col = "Value".to_string();
            let tyc = crate::ty::of_value(v);
            Ok(match v {
                Value::List(l) => Value::Table(Rc::new(Table { cols: vec![col], rows: l.iter().map(|x| vec![x.clone()]).collect(), types: vec![crate::ty::any()], keys: vec![], pending: None })),
                o => Value::Table(Rc::new(Table { cols: vec![col], rows: vec![vec![o.clone()]], types: vec![if matches!(tyc, crate::ty::Ty::P("list")) { crate::ty::any() } else { tyc }], keys: vec![], pending: None })),
            })
        })()),
        _ => None,
    }
}
