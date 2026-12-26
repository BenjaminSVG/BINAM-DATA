//! List.* functions and a few generic value helpers.

use crate::eval::apply;
use crate::value::*;
use std::cmp::Ordering;

pub const NAMES: &[&str] = &[
    "List.Count", "List.Sum", "List.Average", "List.Min", "List.Max", "List.Product", "List.First", "List.Last", "List.Select", "List.Transform", "List.Sort", "List.Distinct", "List.Reverse", "List.Range",
    "List.Contains", "List.ContainsAny", "List.ContainsAll", "List.Numbers", "List.Accumulate", "List.Combine", "List.Zip", "List.Skip", "List.FirstN", "List.LastN", "List.RemoveFirstN", "List.RemoveLastN",
    "List.Positions", "List.AnyTrue", "List.AllTrue", "List.NonNullCount", "List.RemoveNulls", "List.Repeat", "List.Median", "List.StandardDeviation", "List.Mode", "List.IsEmpty", "List.Union", "List.Intersect",
    "List.Difference", "List.PositionOf", "List.ReplaceValue", "List.Single", "List.SingleOrDefault", "List.Buffer", "List.InsertRange", "List.RemoveRange", "List.Generate", "List.MatchesAll", "List.MatchesAny",
    "List.RemoveItems", "List.Transform", "List.FindText", "List.IsDistinct", "List.MaxN", "List.MinN", "List.Alternate", "List.Percentile", "List.Covariance",
    "MissingField.Error", "MissingField.Ignore", "MissingField.UseNull", "Order.Ascending", "Order.Descending", "JoinKind.Inner", "JoinKind.LeftOuter", "JoinKind.RightOuter", "JoinKind.FullOuter", "JoinKind.LeftAnti", "JoinKind.RightAnti", "GroupKind.Local", "GroupKind.Global",
    "Value.Equals", "Value.Compare", "Value.Type", "Value.Is", "Value.As", "Value.NullableEquals", "Function.Invoke", "Function.From", "Value.Add", "Value.Subtract", "Value.Multiply", "Value.Divide",
    "Int64.Type", "Int32.Type", "Int16.Type", "Int8.Type", "Number.Type", "Text.Type", "Logical.Type", "Any.Type", "Percentage.Type", "Currency.Type", "Double.Type", "Decimal.Type", "Single.Type", "Date.Type", "DateTime.Type", "Time.Type", "Duration.Type", "Binary.Type", "List.Type", "Record.Type", "Table.Type", "None.Type", "Null.Type", "Function.Type",
];

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn truthy(v: &Value) -> R<bool> {
    v.as_bool()
}

fn nums(l: &[Value]) -> R<Vec<f64>> {
    l.iter().filter(|x| !matches!(x, Value::Null)).map(|x| x.as_num()).collect()
}

/// Sort criteria shared with Table.Sort: a function or `Order.*` constant (0 asc / 1 desc).
pub fn sort_list(mut v: Vec<Value>, crit: Option<&Value>) -> R<Vec<Value>> {
    let mut err = None;
    match crit {
        Some(f @ Value::Func(Func::Closure(d, _))) if d.params.len() == 2 => {
            let mut e: Option<MError> = None;
            v.sort_by(|x, y| match apply(f, &[x.clone(), y.clone()]) {
                Ok(Value::Num(c)) => c.partial_cmp(&0.0).unwrap_or(Ordering::Equal),
                Ok(_) => Ordering::Equal,
                Err(er) => {
                    e = Some(er);
                    Ordering::Equal
                }
            });
            if let Some(er) = e {
                return Err(er);
            }
        }
        Some(Value::Func(_)) => {
            let f = crit.unwrap().clone();
            let keys: Vec<Value> = v.iter().map(|x| apply(&f, &[x.clone()])).collect::<R<_>>()?;
            let mut idx: Vec<usize> = (0..v.len()).collect();
            idx.sort_by(|&a, &b| compare(&keys[a], &keys[b]));
            v = idx.into_iter().map(|i| v[i].clone()).collect();
        }
        Some(Value::Num(o)) => {
            v.sort_by(|a, b| compare(a, b));
            if *o == 1.0 {
                v.reverse();
                // keep it stable under descending order
                v.sort_by(|a, b| compare(b, a));
            }
        }
        Some(Value::List(l)) => {
            // {each key, Order.Descending}
            let key = l.first().cloned();
            let desc = matches!(l.get(1), Some(Value::Num(o)) if *o == 1.0);
            let keys: Vec<Value> = match &key {
                Some(f @ Value::Func(_)) => v.iter().map(|x| apply(f, &[x.clone()])).collect::<R<_>>()?,
                _ => v.clone(),
            };
            let mut idx: Vec<usize> = (0..v.len()).collect();
            idx.sort_by(|&a, &b| if desc { compare(&keys[b], &keys[a]) } else { compare(&keys[a], &keys[b]) });
            v = idx.into_iter().map(|i| v[i].clone()).collect();
        }
        None | Some(Value::Null) => v.sort_by(|a, b| compare(a, b)),
        Some(o) => err = Some(MError::new("Expression.Error", format!("Unsupported sort criteria {}.", o.show()))),
    }
    match err {
        Some(e) => Err(e),
        None => Ok(v),
    }
}

fn contains(l: &[Value], x: &Value) -> bool {
    l.iter().any(|y| y == x)
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    Some(run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    match name {
        "Order.Ascending" | "JoinKind.Inner" | "GroupKind.Local" | "MissingField.Error" => return Ok(n(0.0)),
        "MissingField.UseNull" => return Ok(n(2.0)),
        "MissingField.Ignore" => return Ok(n(1.0)),
        "Order.Descending" | "JoinKind.LeftOuter" | "GroupKind.Global" => return Ok(n(1.0)),
        "JoinKind.RightOuter" => return Ok(n(2.0)),
        "JoinKind.FullOuter" => return Ok(n(3.0)),
        "JoinKind.LeftAnti" => return Ok(n(4.0)),
        "JoinKind.RightAnti" => return Ok(n(5.0)),
        _ => {}
    }
    match name {
        "Value.Equals" => return Ok(Value::Bool(arg(a, 0)? == arg(a, 1)?)),
        "Value.NullableEquals" => return Ok(Value::Bool(arg(a, 0)? == arg(a, 1)?)),
        "Value.Compare" => return Ok(n(match compare(arg(a, 0)?, arg(a, 1)?) { Ordering::Less => -1.0, Ordering::Equal => 0.0, Ordering::Greater => 1.0 })),
        "Value.Add" | "Value.Subtract" | "Value.Multiply" | "Value.Divide" => {
            let (x, y) = (arg(a, 0)?, arg(a, 1)?);
            if matches!(x, Value::Null) || matches!(y, Value::Null) {
                return Ok(Value::Null);
            }
            let (x, y) = (x.as_num()?, y.as_num()?);
            return Ok(n(match name {
                "Value.Add" => x + y,
                "Value.Subtract" => x - y,
                "Value.Multiply" => x * y,
                _ => x / y,
            }));
        }
        "Function.Invoke" => return apply(arg(a, 0)?, &arg(a, 1)?.as_list()?),
        _ => {}
    }
    if let Some(r) = call_head(name, a) {
        return r;
    }
    let list = arg(a, 0)?.as_list()?;
    let l: &[Value] = &list;
    let f = |i: usize| a.get(i).cloned();
    match name {
        "List.Count" => Ok(n(l.len() as f64)),
        "List.IsEmpty" => Ok(Value::Bool(l.is_empty())),
        "List.Sum" if l.iter().any(|x| matches!(x, Value::Duration(_))) => Ok(Value::Duration(l.iter().filter_map(|x| if let Value::Duration(s) = x { Some(*s) } else { None }).sum())),
        "List.Sum" => {
            let v = nums(l)?;
            Ok(if v.is_empty() { Value::Null } else { n(v.iter().sum()) })
        }
        "List.Product" => {
            let v = nums(l)?;
            Ok(if v.is_empty() { Value::Null } else { n(v.iter().product()) })
        }
        "List.Average" => {
            let v = nums(l)?;
            Ok(if v.is_empty() { Value::Null } else { n(v.iter().sum::<f64>() / v.len() as f64) })
        }
        "List.Median" => {
            let mut v = nums(l)?;
            v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
            Ok(match v.len() {
                0 => Value::Null,
                k if k % 2 == 1 => n(v[k / 2]),
                k => n((v[k / 2 - 1] + v[k / 2]) / 2.0),
            })
        }
        "List.StandardDeviation" => {
            let v = nums(l)?;
            if v.len() < 2 {
                return Ok(if v.is_empty() { Value::Null } else { n(0.0) });
            }
            let m = v.iter().sum::<f64>() / v.len() as f64;
            Ok(n((v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt()))
        }
        "List.Min" | "List.Max" => {
            let key = f(2).filter(|k| matches!(k, Value::Func(_)));
            let mut items: Vec<(Value, &Value)> = vec![];
            for x in l.iter().filter(|x| !matches!(x, Value::Null)) {
                items.push((match &key { Some(k) => apply(k, &[x.clone()])?, None => x.clone() }, x));
            }
            let best = if name == "List.Min" { items.iter().min_by(|x, y| compare(&x.0, &y.0)) } else { items.iter().max_by(|x, y| compare(&x.0, &y.0)) };
            Ok(best.map(|b| b.1.clone()).unwrap_or_else(|| f(1).unwrap_or(Value::Null)))
        }
        "List.MaxN" | "List.MinN" => {
            let k = arg(a, 1)?.as_num()? as usize;
            let mut v: Vec<Value> = l.iter().filter(|x| !matches!(x, Value::Null)).cloned().collect();
            v.sort_by(|x, y| compare(x, y));
            if name == "List.MaxN" {
                v.reverse();
            }
            v.truncate(k);
            Ok(Value::list(v))
        }
        "List.First" => Ok(l.first().cloned().unwrap_or_else(|| f(1).unwrap_or(Value::Null))),
        "List.Last" => Ok(l.last().cloned().unwrap_or_else(|| f(1).unwrap_or(Value::Null))),
        "List.Single" => match l.len() {
            1 => Ok(l[0].clone()),
            0 => err("Expression.Error", "Expected a list with one item, but the list was empty."),
            _ => err("Expression.Error", "Expected a list with one item, but the list had more than one item."),
        },
        "List.SingleOrDefault" => match l.len() {
            0 => Ok(f(1).unwrap_or(Value::Null)),
            1 => Ok(l[0].clone()),
            _ => err("Expression.Error", "Expected a list with one item, but the list had more than one item."),
        },
        "List.Select" => {
            let p = arg(a, 1)?;
            let mut out = vec![];
            for x in l {
                if truthy(&apply(p, &[x.clone()])?)? {
                    out.push(x.clone());
                }
            }
            Ok(Value::list(out))
        }
        "List.Transform" => {
            let p = arg(a, 1)?;
            Ok(Value::list(l.iter().map(|x| apply(p, &[x.clone()])).collect::<R<_>>()?))
        }
        "List.Sort" => Ok(Value::list(sort_list(l.to_vec(), a.get(1))?)),
        "List.Distinct" => {
            let mut out: Vec<Value> = vec![];
            for x in l {
                if !contains(&out, x) {
                    out.push(x.clone());
                }
            }
            Ok(Value::list(out))
        }
        "List.IsDistinct" => {
            let mut out: Vec<&Value> = vec![];
            for x in l {
                if out.contains(&x) {
                    return Ok(Value::Bool(false));
                }
                out.push(x);
            }
            Ok(Value::Bool(true))
        }
        "List.Reverse" => Ok(Value::list(l.iter().rev().cloned().collect())),
        "List.Range" => {
            let off = (arg(a, 1)?.as_num()? as usize).min(l.len());
            let cnt = match f(2) {
                Some(c) => c.as_num()? as usize,
                None => l.len() - off,
            };
            Ok(Value::list(l[off..(off + cnt).min(l.len())].to_vec()))
        }
        "List.Contains" => Ok(Value::Bool(contains(l, arg(a, 1)?))),
        "List.ContainsAny" => Ok(Value::Bool(arg(a, 1)?.as_list()?.iter().any(|x| contains(l, x)))),
        "List.ContainsAll" => Ok(Value::Bool(arg(a, 1)?.as_list()?.iter().all(|x| contains(l, x)))),
        "List.Accumulate" => {
            let mut s = arg(a, 1)?.clone();
            let fnv = arg(a, 2)?;
            for x in l {
                s = apply(fnv, &[s, x.clone()])?;
            }
            Ok(s)
        }
        "List.Combine" => {
            let mut out = vec![];
            for x in l {
                out.extend(x.as_list()?.iter().cloned());
            }
            Ok(Value::list(out))
        }
        "List.Zip" => {
            let ls: Vec<_> = l.iter().map(|x| x.as_list()).collect::<R<_>>()?;
            let k = ls.iter().map(|x| x.len()).max().unwrap_or(0);
            Ok(Value::list((0..k).map(|i| Value::list(ls.iter().map(|x| x.get(i).cloned().unwrap_or(Value::Null)).collect())).collect()))
        }
        "List.Skip" | "List.RemoveFirstN" => match arg(a, 1)? {
            Value::Num(c) => Ok(Value::list(l.iter().skip(*c as usize).cloned().collect())),
            p => {
                let mut i = 0;
                while i < l.len() && truthy(&apply(p, &[l[i].clone()])?)? {
                    i += 1;
                }
                Ok(Value::list(l[i..].to_vec()))
            }
        },
        "List.RemoveLastN" => {
            let c = arg(a, 1)?.as_num()? as usize;
            Ok(Value::list(l[..l.len().saturating_sub(c)].to_vec()))
        }
        "List.FirstN" => match arg(a, 1)? {
            Value::Num(c) => Ok(Value::list(l.iter().take(*c as usize).cloned().collect())),
            p => {
                let mut out = vec![];
                for x in l {
                    if !truthy(&apply(p, &[x.clone()])?)? {
                        break;
                    }
                    out.push(x.clone());
                }
                Ok(Value::list(out))
            }
        },
        "List.LastN" => {
            let c = arg(a, 1)?.as_num()? as usize;
            Ok(Value::list(l[l.len().saturating_sub(c)..].to_vec()))
        }
        "List.Positions" => Ok(Value::list((0..l.len()).map(|i| n(i as f64)).collect())),
        "List.AnyTrue" => Ok(Value::Bool(l.iter().any(|x| matches!(x, Value::Bool(true))))),
        "List.AllTrue" => Ok(Value::Bool(l.iter().all(|x| matches!(x, Value::Bool(true))))),
        "List.NonNullCount" => Ok(n(l.iter().filter(|x| !matches!(x, Value::Null)).count() as f64)),
        "List.RemoveNulls" => Ok(Value::list(l.iter().filter(|x| !matches!(x, Value::Null)).cloned().collect())),
        "List.Repeat" => {
            let c = arg(a, 1)?.as_num()? as usize;
            crate::lib_data::cap_items(l.len() as u128 * c as u128)?;
            Ok(Value::list(l.iter().cycle().take(l.len() * c).cloned().collect()))
        }
        "List.Mode" => {
            let mut best: Option<(usize, &Value)> = None;
            for x in l {
                let c = l.iter().filter(|y| *y == x).count();
                if best.is_none_or(|(bc, _)| c > bc) {
                    best = Some((c, x));
                }
            }
            Ok(best.map(|b| b.1.clone()).unwrap_or(Value::Null))
        }
        "List.Union" => {
            let mut out: Vec<Value> = vec![];
            for lst in l {
                for x in lst.as_list()?.iter() {
                    if !contains(&out, x) {
                        out.push(x.clone());
                    }
                }
            }
            Ok(Value::list(out))
        }
        "List.Intersect" => {
            let mut it = l.iter();
            let Some(first) = it.next() else { return Ok(Value::list(vec![])) };
            let mut out: Vec<Value> = vec![];
            for x in first.as_list()?.iter() {
                if !contains(&out, x) && l.iter().all(|o| o.as_list().map(|o| contains(&o, x)).unwrap_or(false)) {
                    out.push(x.clone());
                }
            }
            Ok(Value::list(out))
        }
        "List.Difference" => {
            let other = arg(a, 1)?.as_list()?;
            let mut out = vec![];
            let mut rest: Vec<Value> = other.to_vec();
            for x in l {
                if let Some(p) = rest.iter().position(|y| y == x) {
                    rest.remove(p);
                } else {
                    out.push(x.clone());
                }
            }
            Ok(Value::list(out))
        }
        "List.RemoveItems" => {
            let other = arg(a, 1)?.as_list()?;
            Ok(Value::list(l.iter().filter(|x| !contains(&other, x)).cloned().collect()))
        }
        "List.PositionOf" => {
            let x = arg(a, 1)?;
            Ok(n(l.iter().position(|y| y == x).map(|p| p as f64).unwrap_or(-1.0)))
        }
        "List.ReplaceValue" => {
            let (old, new) = (arg(a, 1)?, arg(a, 2)?);
            Ok(Value::list(l.iter().map(|x| if x == old { new.clone() } else { x.clone() }).collect()))
        }
        "List.InsertRange" => {
            let (off, ins) = (arg(a, 1)?.as_num()? as usize, arg(a, 2)?.as_list()?);
            let mut out = l.to_vec();
            if off > out.len() {
                return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.");
            }
            out.splice(off..off, ins.iter().cloned());
            Ok(Value::list(out))
        }
        "List.RemoveRange" => {
            let (off, cnt) = (arg(a, 1)?.as_num()? as usize, f(2).map(|c| c.as_num()).transpose()?.unwrap_or(1.0) as usize);
            if off + cnt > l.len() {
                return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.");
            }
            let mut out = l.to_vec();
            out.drain(off..off + cnt);
            Ok(Value::list(out))
        }
        "List.Buffer" => Ok(Value::List(list)),
        "List.MatchesAll" | "List.MatchesAny" => {
            let p = arg(a, 1)?;
            let mut hits = vec![];
            for x in l {
                hits.push(truthy(&apply(p, &[x.clone()])?)?);
            }
            Ok(Value::Bool(if name == "List.MatchesAll" { hits.iter().all(|h| *h) } else { hits.iter().any(|h| *h) }))
        }
        "List.FindText" => {
            let t = arg(a, 1)?.as_text()?;
            Ok(Value::list(l.iter().filter(|x| matches!(x, Value::Text(s) if s.contains(t))).cloned().collect()))
        }
        "List.Percentile" => {
            let mut v = nums(l)?;
            v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
            if v.is_empty() {
                return Ok(Value::Null);
            }
            // PercentileMode: 1 ExcelInc, 2 ExcelExc, 3 SqlDisc, 4 SqlCont (default)
            let mode = match crate::lib_extra::opt_field_pub(a.get(2), "PercentileMode") {
                Some(Value::Num(m)) => *m as i32,
                _ => 4,
            };
            let one = |p: f64| -> R<Value> {
                let len = v.len() as f64;
                let pos = match mode {
                    2 => (len + 1.0) * p - 1.0,
                    3 => (len * p).ceil() - 1.0,
                    _ => p * (len - 1.0),
                };
                if pos < -1e-12 || pos > len - 1.0 + 1e-12 {
                    return err("Expression.Error", "The percentile is out of range for the list.");
                }
                let pos = pos.clamp(0.0, len - 1.0);
                let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
                Ok(n(v[lo] + (v[hi] - v[lo]) * (pos - lo as f64)))
            };
            match arg(a, 1)? {
                Value::List(ps) => Ok(Value::list(ps.iter().map(|p| p.as_num().and_then(&one)).collect::<R<_>>()?)),
                p => one(p.as_num()?),
            }
        }
        "List.Alternate" => {
            let (c, rep) = (arg(a, 1)?.as_num()? as usize, f(2).map(|c| c.as_num()).transpose()?.unwrap_or(1.0) as usize);
            let off = f(3).map(|c| c.as_num()).transpose()?.unwrap_or(0.0) as usize;
            let mut out: Vec<Value> = l.iter().take(off).cloned().collect();
            let mut i = off;
            while i < l.len() {
                i += c;
                let end = (i + rep).min(l.len());
                if i < l.len() {
                    out.extend_from_slice(&l[i..end]);
                }
                i = end;
            }
            Ok(Value::list(out))
        }
        "List.Covariance" => {
            let (x, y) = (nums(l)?, nums(&arg(a, 1)?.as_list()?)?);
            let k = x.len() as f64;
            let (mx, my) = (x.iter().sum::<f64>() / k, y.iter().sum::<f64>() / k);
            Ok(n(x.iter().zip(&y).map(|(p, q)| (p - mx) * (q - my)).sum::<f64>() / k))
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

/// Functions whose first argument is not a list.
pub fn call_head(name: &str, a: &[Value]) -> Option<R<Value>> {
    match name {
        "List.Numbers" | "List.Generate" | "List.Dates" => {}
        _ => return None,
    }
    Some((|| match name {
        "List.Numbers" => {
            let (s, c) = (arg(a, 0)?.as_num()?, arg(a, 1)?.as_num()? as usize);
            let inc = a.get(2).map(|x| x.as_num()).transpose()?.unwrap_or(1.0);
            crate::lib_data::cap_items(c as u128)?;
            Ok(Value::list((0..c).map(|i| n(s + inc * i as f64)).collect()))
        }
        _ => {
            // List.Generate(initial, condition, next, selector?)
            let (init, cond, next) = (arg(a, 0)?, arg(a, 1)?, arg(a, 2)?);
            let mut cur = apply(init, &[])?;
            let mut out = vec![];
            while truthy(&apply(cond, &[cur.clone()])?)? {
                out.push(match a.get(3) {
                    Some(sel) => apply(sel, &[cur.clone()])?,
                    None => cur.clone(),
                });
                cur = apply(next, &[cur])?;
                if out.len() > 10_000_000 {
                    return err("Expression.Error", "List.Generate did not terminate.");
                }
            }
            Ok(Value::list(out))
        }
    })())
}
