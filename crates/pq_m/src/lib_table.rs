//! Table.* functions.

use crate::eval::apply;
use crate::lib_list::sort_list;
use crate::lib_text::to_text;
use crate::ty::{self, Ty};
use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "Table.RowCount", "Table.ColumnCount", "Table.ColumnNames", "Table.SelectRows", "Table.AddColumn", "Table.RemoveColumns", "Table.SelectColumns", "Table.RenameColumns", "Table.ReorderColumns", "Table.TransformColumns",
    "Table.TransformColumnTypes", "Table.Sort", "Table.Distinct", "Table.FirstN", "Table.LastN", "Table.Skip", "Table.Range", "Table.RemoveFirstN", "Table.RemoveLastN", "Table.RemoveRows", "Table.PromoteHeaders", "Table.DemoteHeaders",
    "Table.Combine", "Table.ToRows", "Table.ToColumns", "Table.FromRows", "Table.FromColumns", "Table.FromRecords", "Table.Column", "Table.Group", "Table.ExpandTableColumn", "Table.ExpandRecordColumn",
    "Table.Pivot", "Table.Unpivot", "Table.UnpivotOtherColumns", "Table.Transpose", "Table.FillDown", "Table.FillUp", "Table.ReplaceValue", "Table.AddIndexColumn", "Table.Buffer", "Table.TransformRows", "Table.IsEmpty", "Table.HasColumns",
    "Table.Max", "Table.Min", "Table.SplitColumn", "Table.CombineColumns", "Table.DuplicateColumn", "Table.ToList", "Table.RemoveMatchingRows", "Table.SelectRowsWithErrors", "Table.Contains", "Table.PositionOf", "Table.InsertRows", "Table.ReplaceErrorValues",
    "Replacer.ReplaceValue", "Replacer.ReplaceText",
];

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn mk(cols: Vec<String>, rows: Vec<Vec<Value>>) -> Value {
    Value::Table(Rc::new(Table::new(cols, rows)))
}

fn row_rec(t: &Table, r: &[Value]) -> Value {
    Value::record(t.cols.iter().cloned().zip(r.iter().cloned()).collect())
}

fn col_idx(t: &Table, name: &str) -> R<usize> {
    t.cols.iter().position(|c| c == name).ok_or_else(|| MError::new("Expression.Error", format!("The column '{name}' of the table wasn't found.")))
}

fn names(v: &Value) -> R<Vec<String>> {
    match v {
        Value::Text(t) => Ok(vec![t.clone()]),
        Value::List(l) => l.iter().map(|x| x.as_text().map(str::to_string)).collect(),
        o => err("Expression.Error", format!("We cannot convert a value of type {} to type List.", o.type_name())),
    }
}

pub fn append(x: &Table, y: &Table) -> R<Value> {
    combine(&[x.clone(), y.clone()])
}

fn combine(ts: &[Table]) -> R<Value> {
    let mut cols: Vec<String> = vec![];
    for t in ts {
        for c in &t.cols {
            if !cols.contains(c) {
                cols.push(c.clone());
            }
        }
    }
    let mut rows = vec![];
    for t in ts {
        let map: Vec<Option<usize>> = cols.iter().map(|c| t.cols.iter().position(|x| x == c)).collect();
        for r in &t.rows {
            rows.push(map.iter().map(|m| m.map(|i| r[i].clone()).unwrap_or(Value::Null)).collect());
        }
    }
    let types = if ts.iter().any(|t| !t.types.is_empty()) {
        cols.iter().map(|c| ts.iter().find_map(|t| t.cols.iter().position(|x| x == c).map(|i| t.col_ty(i))).unwrap_or_else(ty::any)).collect()
    } else {
        vec![]
    };
    Ok(mkt(cols, rows, types))
}

fn ty_of(v: &Value) -> Option<Ty> {
    match v.strip() {
        Value::Type(t) => Some((**t).clone()),
        _ => None,
    }
}

/// Convert a cell to a column type; a failed conversion is kept as an error cell.
fn conv(v: &Value, t: &Ty) -> Value {
    if matches!(ty::non_nullable(t), Ty::P("any" | "anynonnull")) {
        return v.clone();
    }
    crate::lib_type::convert(v, t, None).unwrap_or_else(|e| Value::Err(Rc::new(e)))
}

fn mkt(cols: Vec<String>, rows: Vec<Vec<Value>>, types: Vec<Ty>) -> Value {
    Value::Table(Rc::new(Table { cols, rows, types, keys: vec![], pending: None }))
}

fn truthy(v: &Value) -> R<bool> {
    v.as_bool()
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    Some(run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    match name {
        "Replacer.ReplaceValue" => return Ok(if arg(a, 0)? == arg(a, 1)? { a[2].clone() } else { a[0].clone() }),
        "Replacer.ReplaceText" => {
            return Ok(match arg(a, 0)? {
                Value::Text(s) => Value::text(s.replace(arg(a, 1)?.as_text()?, arg(a, 2)?.as_text()?)),
                v => v.clone(),
            })
        }
        "Table.FromRows" | "Table.FromColumns" => {
            let cols_in = if name == "Table.FromRows" {
                arg(a, 0)?.as_list()?.iter().map(|r| r.as_list().map(|l| l.to_vec())).collect::<R<Vec<_>>>()?
            } else {
                let cs: Vec<Vec<Value>> = arg(a, 0)?.as_list()?.iter().map(|c| c.as_list().map(|l| l.to_vec())).collect::<R<_>>()?;
                let h = cs.iter().map(|c| c.len()).max().unwrap_or(0);
                (0..h).map(|i| cs.iter().map(|c| c.get(i).cloned().unwrap_or(Value::Null)).collect()).collect()
            };
            let rows = cols_in;
            let (cols, types): (Vec<String>, Vec<Ty>) = match a.get(1).map(|v| v.strip()) {
                Some(Value::List(c)) => (c.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?, vec![]),
                Some(Value::Num(k)) => ((1..=*k as usize).map(|i| format!("Column{i}")).collect(), vec![]),
                Some(Value::Type(t)) => match ty::tab_fields(t) {
                    Some((f, _)) => (f.iter().map(|x| x.name.clone()).collect(), f.iter().map(|x| x.ty.clone()).collect()),
                    None => return err("Expression.Error", "The specified type is not a table type."),
                },
                _ => {
                    let n = if name == "Table.FromRows" { rows.first().map_or(0, |r| r.len()) } else { arg(a, 0)?.as_list()?.len() };
                    ((1..=n).map(|i| format!("Column{i}")).collect(), vec![])
                }
            };
            if rows.iter().any(|r| r.len() != cols.len()) {
                return err("Expression.Error", format!("{} keys were specified but a different number of values was provided.", cols.len()));
            }
            return Ok(mkt(cols, rows, types));
        }
        "Table.FromRecords" => {
            let recs = arg(a, 0)?.as_list()?;
            let tyc = a.get(1).and_then(ty_of);
            let (cols, types, optional): (Vec<String>, Vec<Ty>, Vec<bool>) = match tyc.as_ref().and_then(|t| ty::tab_fields(t)) {
                Some((f, _)) => (f.iter().map(|x| x.name.clone()).collect(), f.iter().map(|x| x.ty.clone()).collect(), f.iter().map(|x| x.opt).collect()),
                None => (
                    match (a.get(1), recs.first().map(|v| v.strip())) {
                        (Some(Value::List(names)), _) => names.iter().map(|n| n.as_text().map(String::from)).collect::<R<Vec<_>>>()?,
                        (_, Some(Value::Record(f))) => f.iter().map(|(k, _)| k.clone()).collect(),
                        _ => vec![],
                    },
                    vec![],
                    vec![],
                ),
            };
            let rows = recs
                .iter()
                .map(|r| match r.strip() {
                    Value::Record(f) => cols
                        .iter()
                        .enumerate()
                        .map(|(i, c)| match f.iter().find(|(k, _)| k == c) {
                            Some(x) => Ok(x.1.clone()),
                            // MissingField.UseNull = 2
                            None if matches!(a.get(2), Some(Value::Num(m)) if *m == 2.0) => Ok(Value::Null),
                            None if optional.get(i).copied().unwrap_or(false) || (tyc.is_some() && types.get(i).is_some_and(|t| ty::is_nullable(t))) => Ok(Value::Null),
                            None => err("Expression.Error", format!("The field '{c}' of the record wasn't found.")),
                        })
                        .collect::<R<Vec<Value>>>(),
                    o => err("Expression.Error", format!("We cannot convert a value of type {} to type Record.", o.type_name())),
                })
                .collect::<R<Vec<Vec<Value>>>>()?;
            return Ok(mkt(cols, rows, types));
        }
        "Table.Combine" => {
            let ts: Vec<Table> = arg(a, 0)?.as_list()?.iter().map(|t| t.as_table().map(|t| t.as_ref().clone())).collect::<R<_>>()?;
            return combine(&ts);
        }
        _ => {}
    }
    let t = arg(a, 0)?.as_table()?;
    let t = t.as_ref();
    let ncols = t.cols.len();
    match name {
        "Table.RowCount" => Ok(Value::Num(t.rows.len() as f64)),
        "Table.ColumnCount" => Ok(Value::Num(ncols as f64)),
        "Table.ColumnNames" => Ok(Value::list(t.cols.iter().map(|c| Value::text(c.clone())).collect())),
        "Table.IsEmpty" => Ok(Value::Bool(t.rows.is_empty())),
        "Table.HasColumns" => Ok(Value::Bool(names(arg(a, 1)?)?.iter().all(|c| t.cols.contains(c)))),
        "Table.Buffer" => Ok(arg(a, 0)?.clone()),
        "Table.Column" => {
            let i = col_idx(t, arg(a, 1)?.as_text()?)?;
            Ok(Value::list(t.rows.iter().map(|r| r[i].clone()).collect()))
        }
        "Table.ToRows" => Ok(Value::list(t.rows.iter().map(|r| Value::list(r.clone())).collect())),
        "Table.ToColumns" => Ok(Value::list((0..ncols).map(|i| Value::list(t.rows.iter().map(|r| r[i].clone()).collect())).collect())),
        "Table.ToList" => {
            let f = a.get(1);
            let mut out = vec![];
            for r in &t.rows {
                out.push(match f {
                    Some(f) => apply(f, &[Value::list(r.clone())])?,
                    None => Value::text(r.iter().map(|v| to_text(v).map(|t| t.as_text().map(str::to_string).unwrap_or_default())).collect::<R<Vec<_>>>()?.join(",")),
                });
            }
            Ok(Value::list(out))
        }
        "Table.TransformRows" => {
            let f = arg(a, 1)?;
            Ok(Value::list(t.rows.iter().map(|r| apply(f, &[row_rec(t, r)])).collect::<R<_>>()?))
        }
        "Table.SelectRows" => {
            let f = arg(a, 1)?;
            let mut rows = vec![];
            for r in &t.rows {
                // a null condition (a comparison with a null cell) leaves the row out
                let keep = apply(f, &[row_rec(t, r)])?;
                if !matches!(keep.strip(), Value::Null) && truthy(&keep)? {
                    rows.push(r.clone());
                }
            }
            Ok(mk(t.cols.clone(), rows))
        }
        "Table.RemoveMatchingRows" => {
            let drop: Vec<Vec<Value>> = arg(a, 1)?.as_list()?.iter().map(|r| match r {
                Value::Record(f) => Ok(t.cols.iter().map(|c| f.iter().find(|(k, _)| k == c).map(|x| x.1.clone()).unwrap_or(Value::Null)).collect()),
                o => o.as_list().map(|l| l.to_vec()),
            }).collect::<R<_>>()?;
            Ok(mk(t.cols.clone(), t.rows.iter().filter(|r| !drop.contains(r)).cloned().collect()))
        }
        "Table.AddColumn" => {
            let (cn, f) = (arg(a, 1)?.as_text()?.to_string(), arg(a, 2)?);
            if t.cols.contains(&cn) {
                return err("Expression.Error", format!("The field '{cn}' already exists in the record."));
            }
            let ty = a.get(3).and_then(ty_of);
            let mut rows = vec![];
            for r in &t.rows {
                let v = apply(f, &[row_rec(t, r)]).unwrap_or_else(|e| Value::Err(e.into()));
                let mut nr = r.clone();
                nr.push(v);
                rows.push(nr);
            }
            let mut cols = t.cols.clone();
            cols.push(cn);
            let mut types = t.types.clone();
            if !types.is_empty() || ty.is_some() {
                if types.is_empty() {
                    types = vec![ty::any(); t.cols.len()];
                }
                types.push(ty.unwrap_or_else(ty::any));
            }
            Ok(mkt(cols, rows, types))
        }
        "Table.AddIndexColumn" => {
            let cn = arg(a, 1)?.as_text()?.to_string();
            let start = a.get(2).map(|x| x.as_num()).transpose()?.unwrap_or(0.0);
            let inc = a.get(3).map(|x| x.as_num()).transpose()?.unwrap_or(1.0);
            let mut cols = t.cols.clone();
            cols.push(cn);
            let types = if t.types.is_empty() { vec![] } else { t.types.iter().cloned().chain(std::iter::once(Ty::P("number"))).collect() };
            Ok(mkt(cols, t.rows.iter().enumerate().map(|(i, r)| r.iter().cloned().chain(std::iter::once(Value::Num(start + inc * i as f64))).collect()).collect(), types))
        }
        "Table.DuplicateColumn" => {
            let (i, nn) = (col_idx(t, arg(a, 1)?.as_text()?)?, arg(a, 2)?.as_text()?.to_string());
            let mut cols = t.cols.clone();
            cols.push(nn);
            let types = if t.types.is_empty() { vec![] } else { t.types.iter().cloned().chain(std::iter::once(t.col_ty(i))).collect() };
            Ok(mkt(cols, t.rows.iter().map(|r| r.iter().cloned().chain(std::iter::once(r[i].clone())).collect()).collect(), types))
        }
        "Table.RemoveColumns" | "Table.SelectColumns" => {
            let ks = names(arg(a, 1)?)?;
            let mode = match a.get(2) {
                Some(Value::Num(m)) => *m as u8,
                _ => 0,
            };
            for k in &ks {
                if !t.cols.contains(k) && mode == 0 {
                    return err("Expression.Error", format!("The column '{k}' of the table wasn't found."));
                }
            }
            if mode == 2 && name == "Table.SelectColumns" {
                let nulls: Vec<usize> = ks.iter().enumerate().filter(|(_, k)| !t.cols.contains(k)).map(|(i, _)| i).collect();
                if !nulls.is_empty() {
                    let cols = ks.clone();
                    let rows = t.rows.iter().map(|r| ks.iter().map(|k| t.cols.iter().position(|c| c == k).map(|i| r[i].clone()).unwrap_or(Value::Null)).collect()).collect();
                    return Ok(mk(cols, rows));
                }
            }
            let idx: Vec<usize> = if name == "Table.RemoveColumns" {
                (0..ncols).filter(|i| !ks.contains(&t.cols[*i])).collect()
            } else {
                ks.iter().filter_map(|k| t.cols.iter().position(|c| c == k)).collect()
            };
            Ok(mk(idx.iter().map(|&i| t.cols[i].clone()).collect(), t.rows.iter().map(|r| idx.iter().map(|&i| r[i].clone()).collect()).collect()))
        }
        "Table.ReorderColumns" => {
            let ks = names(arg(a, 1)?)?;
            let mut idx: Vec<usize> = ks.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?;
            let rest: Vec<usize> = (0..ncols).filter(|i| !idx.contains(i)).collect();
            idx.extend(rest);
            Ok(mk(idx.iter().map(|&i| t.cols[i].clone()).collect(), t.rows.iter().map(|r| idx.iter().map(|&i| r[i].clone()).collect()).collect()))
        }
        "Table.RenameColumns" => {
            let pairs = arg(a, 1)?.as_list()?;
            let ps: Vec<Vec<Value>> = if matches!(pairs.first(), Some(Value::List(_))) { pairs.iter().map(|p| p.as_list().map(|l| l.to_vec())).collect::<R<_>>()? } else { vec![pairs.to_vec()] };
            let mut cols = t.cols.clone();
            let ignore = matches!(a.get(2), Some(Value::Num(m)) if *m == 1.0);
            for p in ps {
                let (o, nw) = (p[0].as_text()?, p[1].as_text()?);
                let i = match col_idx(t, o) {
                    Ok(i) => i,
                    Err(_) if ignore => continue,
                    Err(e) => return Err(e),
                };
                if o != nw && cols.iter().any(|c| c == nw) {
                    return err("Expression.Error", format!("The field '{nw}' already exists in the record."));
                }
                cols[i] = nw.to_string();
            }
            let mut out = Table { cols: cols.clone(), rows: t.rows.clone(), types: t.types.clone(), keys: t.keys.clone(), pending: None };
            for k in out.keys.iter_mut() {
                for c in k.cols.iter_mut() {
                    if let Some(i) = t.cols.iter().position(|x| x == c) {
                        *c = cols[i].clone();
                    }
                }
            }
            Ok(Value::Table(Rc::new(out)))
        }
        "Table.TransformColumns" => {
            let specs = arg(a, 1)?.as_list()?;
            let specs: Vec<Vec<Value>> = if matches!(specs.first().map(|x| x.strip()), Some(Value::List(_))) { specs.iter().map(|p| p.as_list().map(|l| l.to_vec())).collect::<R<_>>()? } else { vec![specs.to_vec()] };
            let default = a.get(2).filter(|d| !matches!(d.strip(), Value::Null));
            let missing = match a.get(3).map(|m| m.strip()) {
                Some(Value::Num(m)) => *m as u8,
                _ => 0,
            };
            let mut rows = t.rows.clone();
            let mut cols = t.cols.clone();
            let mut types = if t.types.is_empty() { vec![ty::any(); t.cols.len()] } else { t.types.clone() };
            let mut done = vec![false; cols.len()];
            for s in &specs {
                let cn = s.first().ok_or_else(|| MError::new("Expression.Error", "Invalid column specification."))?.as_text()?;
                let i = match t.cols.iter().position(|c| c == cn) {
                    Some(i) => i,
                    None if missing == 1 => continue,
                    None if missing == 2 => {
                        cols.push(cn.to_string());
                        types.push(ty::any());
                        done.push(true);
                        for r in rows.iter_mut() {
                            r.push(Value::Null);
                        }
                        cols.len() - 1
                    }
                    None => return err("Expression.Error", format!("The column '{cn}' of the table wasn't found.")),
                };
                done[i] = true;
                let ct = s.get(2).and_then(ty_of);
                for r in rows.iter_mut() {
                    r[i] = apply(&s[1], &[r[i].clone()])?;
                    if let Some(ct) = &ct {
                        r[i] = conv(&r[i], ct);
                    }
                }
                types[i] = ct.unwrap_or_else(ty::any);
            }
            if let Some(d) = default {
                for i in 0..t.cols.len() {
                    if !done[i] {
                        for r in rows.iter_mut() {
                            r[i] = apply(d, &[r[i].clone()])?;
                        }
                        types[i] = ty::any();
                    }
                }
            }
            Ok(mkt(cols, rows, if t.types.is_empty() && types.iter().all(|x| matches!(x, Ty::P("any"))) { vec![] } else { types }))
        }
        "Table.Sort" => {
            let crit = arg(a, 1)?;
            let keys: Vec<(usize, bool)> = match crit {
                Value::Text(c) => vec![(col_idx(t, c)?, false)],
                Value::List(l) => l
                    .iter()
                    .map(|k| match k {
                        Value::Text(c) => Ok((col_idx(t, c)?, false)),
                        Value::List(p) => Ok((col_idx(t, p[0].as_text()?)?, matches!(p.get(1), Some(Value::Num(o)) if *o == 1.0))),
                        _ => err("Expression.Error", "Invalid sort criteria."),
                    })
                    .collect::<R<_>>()?,
                _ => return err("Expression.Error", "Invalid sort criteria."),
            };
            let _ = sort_list;
            let mut rows = t.rows.clone();
            rows.sort_by(|x, y| {
                for (i, d) in &keys {
                    let o = compare(&x[*i], &y[*i]);
                    let o = if *d { o.reverse() } else { o };
                    if o.is_ne() {
                        return o;
                    }
                }
                std::cmp::Ordering::Equal
            });
            Ok(mk(t.cols.clone(), rows))
        }
        "Table.Distinct" => {
            let idx: Vec<usize> = match a.get(1) {
                Some(c) if !matches!(c, Value::Null) => names(c)?.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?,
                _ => (0..ncols).collect(),
            };
            let mut seen: Vec<Vec<Value>> = vec![];
            let mut indice = Indice::default();
            let mut rows = vec![];
            for r in &t.rows {
                let k: Vec<Value> = idx.iter().map(|&i| r[i].clone()).collect();
                if indice.busca_o_anota(&k, seen.len(), |j, k| seen[j] == k).is_none() {
                    seen.push(k);
                    rows.push(r.clone());
                }
            }
            Ok(mk(t.cols.clone(), rows))
        }
        "Table.FirstN" | "Table.LastN" | "Table.Skip" | "Table.RemoveFirstN" | "Table.RemoveLastN" => {
            let c = match arg(a, 1)? {
                Value::Num(c) => *c as usize,
                p => {
                    // predicate form: rows while the condition holds
                    let mut k = 0;
                    while k < t.rows.len() && truthy(&apply(p, &[row_rec(t, &t.rows[k])])?)? {
                        k += 1;
                    }
                    k
                }
            };
            let len = t.rows.len();
            let rows = match name {
                "Table.FirstN" => t.rows[..c.min(len)].to_vec(),
                "Table.LastN" => t.rows[len - c.min(len)..].to_vec(),
                "Table.RemoveLastN" => t.rows[..len - c.min(len)].to_vec(),
                _ => t.rows[c.min(len)..].to_vec(),
            };
            Ok(mk(t.cols.clone(), rows))
        }
        "Table.Range" => {
            let (off, c) = (arg(a, 1)?.as_num()? as usize, a.get(2).map(|x| x.as_num()).transpose()?.map(|x| x as usize));
            if off > t.rows.len() && c.is_none() {
                return Ok(mk(t.cols.clone(), vec![]));
            }
            if off > t.rows.len() {
                return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.");
            }
            let end = c.map_or(t.rows.len(), |c| off + c);
            if end > t.rows.len() {
                return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.");
            }
            Ok(mk(t.cols.clone(), t.rows[off..end].to_vec()))
        }
        "Table.RemoveRows" => {
            let (off, c) = (arg(a, 1)?.as_num()? as usize, a.get(2).map(|x| x.as_num()).transpose()?.unwrap_or(1.0) as usize);
            if off + c > t.rows.len() {
                return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.");
            }
            let mut rows = t.rows.clone();
            rows.drain(off..off + c);
            Ok(mk(t.cols.clone(), rows))
        }
        "Table.PromoteHeaders" => {
            if t.rows.is_empty() {
                return Ok(arg(a, 0)?.clone());
            }
            Ok(promote_headers((*t).clone(), a.get(1)))
        }
        "Table.DemoteHeaders" => {
            let mut rows = vec![t.cols.iter().map(|c| Value::text(c.clone())).collect()];
            rows.extend(t.rows.iter().cloned());
            Ok(mk((1..=ncols).map(|i| format!("Column{i}")).collect(), rows))
        }
        "Table.Transpose" => {
            let cols = (1..=t.rows.len()).map(|i| format!("Column{i}")).collect();
            if t.rows.is_empty() {
                return Ok(mk(vec![], vec![]));
            }
            Ok(mk(cols, (0..ncols).map(|j| t.rows.iter().map(|r| r[j].clone()).collect()).collect()))
        }
        "Table.FillDown" | "Table.FillUp" => {
            let idx: Vec<usize> = names(arg(a, 1)?)?.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?;
            let mut rows = t.rows.clone();
            let order: Vec<usize> = if name == "Table.FillDown" { (0..rows.len()).collect() } else { (0..rows.len()).rev().collect() };
            for &i in &idx {
                let mut last = Value::Null;
                for &r in &order {
                    if matches!(rows[r][i], Value::Null) {
                        rows[r][i] = last.clone();
                    } else {
                        last = rows[r][i].clone();
                    }
                }
            }
            Ok(mk(t.cols.clone(), rows))
        }
        "Table.ReplaceValue" => {
            let (old, new, rep) = (arg(a, 1)?, arg(a, 2)?, arg(a, 3)?);
            let idx: Vec<usize> = names(arg(a, 4)?)?.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?;
            let mut rows = t.rows.clone();
            for r in rows.iter_mut() {
                for &i in &idx {
                    r[i] = apply(rep, &[r[i].clone(), old.clone(), new.clone()])?;
                }
            }
            Ok(mk(t.cols.clone(), rows))
        }
        "Table.Max" | "Table.Min" => {
            let i = match arg(a, 1)? {
                Value::Text(c) => col_idx(t, c)?,
                _ => return err("Expression.Error", "Unsupported comparison criteria."),
            };
            let best = if name == "Table.Max" { t.rows.iter().max_by(|x, y| compare(&x[i], &y[i])) } else { t.rows.iter().min_by(|x, y| compare(&x[i], &y[i])) };
            Ok(best.map(|r| row_rec(t, r)).unwrap_or_else(|| a.get(2).cloned().unwrap_or(Value::Null)))
        }
        "Table.Group" => {
            let keys: Vec<usize> = names(arg(a, 1)?)?.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?;
            let aggs = arg(a, 2)?.as_list()?;
            let local = matches!(a.get(3), Some(Value::Num(k)) if *k == 0.0);
            let mut groups: Vec<(Vec<Value>, Vec<Vec<Value>>)> = vec![];
            for r in &t.rows {
                let k: Vec<Value> = keys.iter().map(|&i| r[i].clone()).collect();
                let hit = if local { groups.last_mut().filter(|g| g.0 == k) } else { groups.iter_mut().find(|g| g.0 == k) };
                match hit {
                    Some(g) => g.1.push(r.clone()),
                    None => groups.push((k, vec![r.clone()])),
                }
            }
            let mut cols: Vec<String> = keys.iter().map(|&i| t.cols[i].clone()).collect();
            let specs: Vec<Vec<Value>> = aggs.iter().map(|s| s.as_list().map(|l| l.to_vec())).collect::<R<_>>()?;
            let mut gtypes: Vec<Ty> = keys.iter().map(|&i| t.col_ty(i)).collect();
            for s in &specs {
                cols.push(s[0].as_text()?.to_string());
                gtypes.push(s.get(2).and_then(ty_of).unwrap_or_else(ty::any));
            }
            let mut rows = vec![];
            for (k, members) in groups {
                let sub = mk(t.cols.clone(), members);
                let mut row = k;
                for s in &specs {
                    row.push(apply(&s[1], &[sub.clone()])?);
                }
                rows.push(row);
            }
            Ok(mkt(cols, rows, if t.types.is_empty() && gtypes.iter().all(|x| matches!(x, Ty::P("any"))) { vec![] } else { gtypes }))
        }
        "Table.ExpandTableColumn" => {
            let ci = col_idx(t, arg(a, 1)?.as_text()?)?;
            let fields = names(arg(a, 2)?)?;
            let newn = match a.get(3) {
                Some(v) if !matches!(v, Value::Null) => names(v)?,
                _ => fields.clone(),
            };
            let mut cols: Vec<String> = t.cols.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, c)| c.clone()).collect();
            let pos = ci;
            let sub_ty: Vec<Ty> = match t.rows.iter().find_map(|r| r[ci].strip().as_table().ok()) {
                Some(s) if !s.types.is_empty() => fields.iter().map(|f| s.cols.iter().position(|c| c == f).map_or_else(ty::any, |i| s.col_ty(i))).collect(),
                _ => vec![ty::any(); fields.len()],
            };
            let etypes: Vec<Ty> = if t.types.is_empty() && sub_ty.iter().all(|x| matches!(x, Ty::P("any"))) {
                vec![]
            } else {
                let mut v: Vec<Ty> = (0..ncols).filter(|i| *i != ci).map(|i| t.col_ty(i)).collect();
                v.splice(pos..pos, sub_ty);
                v
            };
            cols.splice(pos..pos, newn);
            let mut rows = vec![];
            for r in &t.rows {
                let sub = r[ci].as_table()?;
                let idx: Vec<Option<usize>> = fields.iter().map(|f| sub.cols.iter().position(|c| c == f)).collect();
                let mk_row = |s: Option<&Vec<Value>>| -> Vec<Value> {
                    let mut out: Vec<Value> = r.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, v)| v.clone()).collect();
                    let ins: Vec<Value> = idx.iter().map(|ix| s.and_then(|s| ix.map(|i| s[i].clone())).unwrap_or(Value::Null)).collect();
                    out.splice(pos..pos, ins);
                    out
                };
                if sub.rows.is_empty() {
                    rows.push(mk_row(None));
                } else {
                    for s in &sub.rows {
                        rows.push(mk_row(Some(s)));
                    }
                }
            }
            Ok(mkt(cols, rows, etypes))
        }
        "Table.ExpandRecordColumn" => {
            let ci = col_idx(t, arg(a, 1)?.as_text()?)?;
            let fields = names(arg(a, 2)?)?;
            let newn = match a.get(3) {
                Some(v) if !matches!(v, Value::Null) => names(v)?,
                _ => fields.clone(),
            };
            let mut cols: Vec<String> = t.cols.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, c)| c.clone()).collect();
            cols.splice(ci..ci, newn);
            let mut rows = vec![];
            for r in &t.rows {
                let mut out: Vec<Value> = r.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, v)| v.clone()).collect();
                let ins: Vec<Value> = fields
                    .iter()
                    .map(|f| match &r[ci] {
                        Value::Record(rec) => rec.iter().find(|(k, _)| k == f).map(|x| x.1.clone()).unwrap_or(Value::Null),
                        _ => Value::Null,
                    })
                    .collect();
                out.splice(ci..ci, ins);
                rows.push(out);
            }
            Ok(mk(cols, rows))
        }
        "Table.Pivot" => {
            let pv = names(arg(a, 1)?)?;
            let (ai, vi) = (col_idx(t, arg(a, 2)?.as_text()?)?, col_idx(t, arg(a, 3)?.as_text()?)?);
            let agg = a.get(4);
            let keep: Vec<usize> = (0..ncols).filter(|&i| i != ai && i != vi).collect();
            let mut groups: Vec<(Vec<Value>, Vec<Vec<Value>>)> = vec![];
            let mut indice = Indice::default();
            for r in &t.rows {
                let k: Vec<Value> = keep.iter().map(|&i| r[i].clone()).collect();
                match indice.busca_o_anota(&k, groups.len(), |j, k| groups[j].0 == k) {
                    Some(g) => groups[g].1.push(r.clone()),
                    None => groups.push((k, vec![r.clone()])),
                }
            }
            let mut cols: Vec<String> = keep.iter().map(|&i| t.cols[i].clone()).collect();
            cols.extend(pv.iter().cloned());
            let ptypes: Vec<Ty> = if t.types.is_empty() { vec![] } else { keep.iter().map(|&i| t.col_ty(i)).chain(pv.iter().map(|_| ty::nullable(ty::non_nullable(&t.col_ty(vi))))).collect() };
            let mut rows = vec![];
            for (k, members) in groups {
                let mut row = k;
                for p in &pv {
                    let vals: Vec<Value> = members.iter().filter(|m| matches!(&m[ai], Value::Text(s) if s == p)).map(|m| m[vi].clone()).collect();
                    row.push(match (vals.len(), agg) {
                        (0, _) => Value::Null,
                        (_, Some(f)) => apply(f, &[Value::list(vals)])?,
                        (1, None) => vals[0].clone(),
                        _ => return err("Expression.Error", "There were too many elements in the enumeration to complete the operation."),
                    });
                }
                rows.push(row);
            }
            Ok(mkt(cols, rows, ptypes))
        }
        "Table.Unpivot" | "Table.UnpivotOtherColumns" => {
            let given = names(arg(a, 1)?)?;
            let (attr, val) = (arg(a, 2)?.as_text()?.to_string(), arg(a, 3)?.as_text()?.to_string());
            let given_idx: Vec<usize> = given.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?;
            let (piv, keep): (Vec<usize>, Vec<usize>) = if name == "Table.Unpivot" { (given_idx.clone(), (0..ncols).filter(|i| !given_idx.contains(i)).collect()) } else { ((0..ncols).filter(|i| !given_idx.contains(i)).collect(), given_idx.clone()) };
            let mut cols: Vec<String> = keep.iter().map(|&i| t.cols[i].clone()).collect();
            cols.push(attr);
            cols.push(val);
            let utypes = if t.types.is_empty() { vec![] } else { keep.iter().map(|&i| t.col_ty(i)).chain([Ty::P("text"), piv.first().map_or_else(ty::any, |&p| t.col_ty(p))]).collect() };
            let mut rows = vec![];
            for r in &t.rows {
                for &p in &piv {
                    if matches!(r[p], Value::Null) {
                        continue;
                    }
                    let mut nr: Vec<Value> = keep.iter().map(|&i| r[i].clone()).collect();
                    nr.push(Value::text(t.cols[p].clone()));
                    nr.push(r[p].clone());
                    rows.push(nr);
                }
            }
            Ok(mkt(cols, rows, utypes))
        }
        "Table.SplitColumn" => {
            let ci = col_idx(t, arg(a, 1)?.as_text()?)?;
            let sp = arg(a, 2)?;
            let parts: Vec<Vec<Value>> = t.rows.iter().map(|r| match &r[ci] {
                Value::Null => Ok(vec![]),
                v => apply(sp, &[v.clone()]).and_then(|l| l.as_list().map(|l| l.to_vec())),
            }).collect::<R<_>>()?;
            let k = match a.get(3) {
                Some(Value::List(n)) => n.len(),
                _ => parts.iter().map(|p| p.len()).max().unwrap_or(1),
            };
            let newn: Vec<String> = match a.get(3) {
                Some(Value::List(n)) => n.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?,
                _ => (1..=k).map(|i| format!("{}.{}", t.cols[ci], i)).collect(),
            };
            let mut cols: Vec<String> = t.cols.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, c)| c.clone()).collect();
            cols.splice(ci..ci, newn);
            let rows = t.rows.iter().zip(&parts).map(|(r, p)| {
                let mut out: Vec<Value> = r.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, v)| v.clone()).collect();
                out.splice(ci..ci, (0..k).map(|i| p.get(i).cloned().unwrap_or(Value::Null)));
                out
            }).collect();
            Ok(mk(cols, rows))
        }
        "Table.CombineColumns" => {
            let ks = names(arg(a, 1)?)?;
            let idx: Vec<usize> = ks.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?;
            let (comb, nn) = (arg(a, 2)?, arg(a, 3)?.as_text()?.to_string());
            // the combined column takes the place of the last column named (in the order given)
            let first = *idx.last().unwrap_or(&0);
            let mut cols: Vec<String> = t.cols.iter().enumerate().filter(|(i, _)| !idx.contains(i)).map(|(_, c)| c.clone()).collect();
            if cols.contains(&nn) {
                return err("Expression.Error", format!("The field '{nn}' already exists in the record."));
            }
            let at = (0..first).filter(|i| !idx.contains(i)).count();
            cols.insert(at, nn);
            let mut rows = vec![];
            for r in &t.rows {
                let v = apply(comb, &[Value::list(idx.iter().map(|&i| r[i].clone()).collect())])?;
                let mut out: Vec<Value> = r.iter().enumerate().filter(|(i, _)| !idx.contains(i)).map(|(_, v)| v.clone()).collect();
                out.insert(at, v);
                rows.push(out);
            }
            Ok(mk(cols, rows))
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

/// `Table.PromoteHeaders` sobre una tabla propia: las filas cambian de dueño, no se copian.
pub(crate) fn promote_headers(mut t: Table, opts: Option<&Value>) -> Value {
    if t.rows.is_empty() {
        return Value::Table(Rc::new(t));
    }
    let first = t.rows.remove(0);
    let mut cols: Vec<String> = vec![];
    // nombres ya puestos y siguiente sufijo por nombre: miles de cabeceras iguales no pueden costar al cubo
    let mut used = std::collections::HashSet::new();
    let mut next: std::collections::HashMap<String, usize> = Default::default();
    let all = matches!(crate::lib_extra::opt_field_pub(opts, "PromoteAllScalars"), Some(Value::Bool(true)));
    for (i, v) in first.iter().enumerate() {
        let scalar = matches!(v.strip(), Value::Text(_) | Value::Num(_)) || (all && !matches!(v.strip(), Value::Null | Value::List(_) | Value::Record(_) | Value::Table(_) | Value::Func(_) | Value::Type(_) | Value::Err(_)));
        let cult = match crate::lib_extra::opt_field_pub(opts, "Culture") {
            Some(Value::Text(c)) => c.clone(),
            _ => crate::culture::default_name(),
        };
        let base = match (scalar, crate::lib_text::to_text_c(v, &cult)) {
            (true, Ok(Value::Text(s))) => s,
            _ => format!("Column{}", i + 1),
        };
        let mut name = base.clone();
        if !used.insert(name.clone()) {
            let k = next.entry(base.clone()).or_insert(1);
            loop {
                name = format!("{base}_{k}");
                *k += 1;
                if used.insert(name.clone()) {
                    break;
                }
            }
        }
        cols.push(name);
    }
    mk(cols, t.rows)
}
