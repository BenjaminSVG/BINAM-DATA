//! Table.* functions with the full set of options (Group, Join family, Sort, Partition, Rank, ...), checked against the engine.

use crate::eval::apply;
use crate::lib_more::eq_fn;
use crate::ty::{self, Ty};
use crate::value::*;
use std::cmp::Ordering;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "Table.Group", "Table.Join", "Table.NestedJoin", "Table.AddJoinColumn", "Table.Partition", "Table.PartitionValues", "Table.FromPartitions", "Table.AddRankColumn", "Table.ClearDown", "Table.CombineColumnsToRecord",
    "Table.AggregateTableColumn", "Table.Profile", "Table.ReorderColumns", "Table.TransformColumnNames", "Table.Sort", "Table.Combine", "Table.FromValue", "Table.SplitColumn", "Table.RemoveMatchingRows", "Table.ExpandListColumn",
    "RankKind.Competition", "RankKind.Dense", "RankKind.Ordinal", "ExtraValues.List", "ExtraValues.Error", "ExtraValues.Ignore", "JoinAlgorithm.Dynamic", "JoinAlgorithm.PairwiseHash", "JoinAlgorithm.SortMerge", "JoinAlgorithm.LeftHash", "JoinAlgorithm.RightHash", "JoinAlgorithm.LeftIndex", "JoinAlgorithm.RightIndex", "BinaryOccurrence.Optional", "BinaryOccurrence.Required", "BinaryOccurrence.Repeating", "PercentileMode.ExcelInc", "PercentileMode.ExcelExc", "PercentileMode.SqlDisc", "PercentileMode.SqlCont", "Compression.None", "Compression.GZip", "Compression.Deflate", "ByteOrder.BigEndian", "ByteOrder.LittleEndian", "JoinSide.Left", "JoinSide.Right", "CsvStyle.QuoteAlways", "CsvStyle.QuoteAfterDelimiter", "Precision.Double", "Precision.Decimal", "TraceLevel.Information", "LimitClauseKind.None",
    "Table.RemoveRowsWithErrors", "Table.SelectRowsWithErrors", "Table.ReplaceErrorValues", "Table.ApproximateRowCount", "Table.StopFolding", "Table.WithErrorContext", "Table.FromList",
];

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).map(|v| v.strip()).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn names(v: &Value) -> R<Vec<String>> {
    match v.strip() {
        Value::Text(t) => Ok(vec![t.clone()]),
        Value::List(l) => l.iter().map(|x| x.as_text().map(str::to_string)).collect(),
        o => err("Expression.Error", format!("We cannot convert a value of type {} to type List.", o.type_name())),
    }
}

fn col_idx(t: &Table, name: &str) -> R<usize> {
    t.cols.iter().position(|c| c == name).ok_or_else(|| MError::new("Expression.Error", format!("The column '{name}' of the table wasn't found.")))
}

fn row_rec(t: &Table, r: &[Value]) -> Value {
    Value::record(t.cols.iter().cloned().zip(r.iter().cloned()).collect())
}

fn mkt(cols: Vec<String>, rows: Vec<Vec<Value>>, types: Vec<Ty>) -> Value {
    Value::Table(Rc::new(Table { cols, rows, types, keys: vec![], pending: None }))
}

fn num(v: Option<&Value>, default: f64) -> f64 {
    match v.map(|x| x.strip()) {
        Some(Value::Num(n)) => *n,
        _ => default,
    }
}

fn opt_field<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    match v.map(|x| x.strip()) {
        Some(Value::Record(r)) => r.iter().find(|(k, _)| k == key).map(|x| &x.1),
        _ => None,
    }
}

pub fn opt_field_pub<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    opt_field(v, key)
}

fn keep_types(t: &Table, idx: &[usize]) -> Vec<Ty> {
    if t.types.is_empty() {
        vec![]
    } else {
        idx.iter().map(|&i| t.col_ty(i)).collect()
    }
}

// ---------------------------------------------------------------- sorting

enum Key {
    Col(usize),
    Fn(Value),
}

struct Crit {
    key: Key,
    desc: bool,
}

fn is_order(v: Option<&Value>) -> bool {
    matches!(v.map(|x| x.strip()), Some(Value::Num(n)) if *n == 0.0 || *n == 1.0)
}

fn one_crit(t: &Table, k: &Value, order: Option<&Value>) -> R<Crit> {
    let desc = matches!(order.map(|x| x.strip()), Some(Value::Num(n)) if *n == 1.0);
    match k.strip() {
        Value::Text(c) => Ok(Crit { key: Key::Col(col_idx(t, c)?), desc }),
        f @ Value::Func(_) => Ok(Crit { key: Key::Fn(f.clone()), desc }),
        _ => err("Expression.Error", "The specified sort criteria are not valid."),
    }
}

fn parse_crit(t: &Table, c: &Value) -> R<Vec<Crit>> {
    match c.strip() {
        Value::Text(_) | Value::Func(_) => Ok(vec![one_crit(t, c, None)?]),
        Value::List(l) => {
            if l.is_empty() {
                return err("Expression.Error", "'Table.Sort' requires at least one sort criterion.");
            }
            if l.len() == 2 && is_order(l.get(1)) && matches!(l[0].strip(), Value::Text(_) | Value::Func(_)) {
                return Ok(vec![one_crit(t, &l[0], l.get(1))?]);
            }
            l.iter()
                .map(|x| match x.strip() {
                    Value::Text(_) | Value::Func(_) => one_crit(t, x, None),
                    Value::List(p) if (1..=2).contains(&p.len()) && (p.len() == 1 || is_order(p.get(1))) => one_crit(t, &p[0], p.get(1)),
                    _ => err("Expression.Error", "The specified sort criteria are not valid."),
                })
                .collect()
        }
        _ => err("Expression.Error", "The specified sort criteria are not valid."),
    }
}

fn crit_keys(t: &Table, crits: &[Crit]) -> R<Vec<Vec<Value>>> {
    t.rows
        .iter()
        .map(|r| {
            crits
                .iter()
                .map(|c| match &c.key {
                    Key::Col(i) => Ok(r[*i].clone()),
                    Key::Fn(f) => apply(f, &[row_rec(t, r)]),
                })
                .collect::<R<Vec<Value>>>()
        })
        .collect()
}

fn cmp_keys(crits: &[Crit], a: &[Value], b: &[Value]) -> Ordering {
    for (i, c) in crits.iter().enumerate() {
        let o = compare(&a[i], &b[i]);
        let o = if c.desc { o.reverse() } else { o };
        if o.is_ne() {
            return o;
        }
    }
    Ordering::Equal
}

/// Row order after sorting by the criteria (stable); a two-argument function compares whole rows.
fn sorted_order(t: &Table, c: &Value) -> R<(Vec<usize>, Vec<Crit>, Vec<Vec<Value>>)> {
    if let Value::Func(Func::Closure(d, _)) = c.strip() {
        if d.params.len() == 2 {
            let f = c.strip().clone();
            let mut idx: Vec<usize> = (0..t.rows.len()).collect();
            let mut e: Option<MError> = None;
            idx.sort_by(|&x, &y| match apply(&f, &[row_rec(t, &t.rows[x]), row_rec(t, &t.rows[y])]) {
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
            return Ok((idx, vec![], vec![]));
        }
    }
    let crits = parse_crit(t, c)?;
    let keys = crit_keys(t, &crits)?;
    let mut idx: Vec<usize> = (0..t.rows.len()).collect();
    idx.sort_by(|&x, &y| cmp_keys(&crits, &keys[x], &keys[y]));
    Ok((idx, crits, keys))
}

// ---------------------------------------------------------------- joins

fn kind_arg(v: Option<&Value>, default: f64) -> u8 {
    num(v.filter(|k| !matches!(k.strip(), Value::Null)), default) as u8
}

fn key_eqs(v: Option<&Value>, n: usize) -> Vec<Box<dyn Fn(&Value, &Value) -> R<bool>>> {
    let list: Vec<Option<Value>> = match v.map(|x| x.strip()) {
        Some(Value::List(l)) => l.iter().map(|c| Some(c.clone())).collect(),
        Some(f @ Value::Func(_)) => vec![Some(f.clone())],
        _ => vec![],
    };
    (0..n).map(|i| eq_fn(list.get(i).and_then(|x| x.as_ref()))).collect()
}

fn join(name: &str, a: &[Value]) -> R<Value> {
    let nested = name == "Table.NestedJoin";
    let add = name == "Table.AddJoinColumn";
    if add && a.len() != 5 {
        return err("Expression.Error", "Invalid number of arguments.");
    }
    let t = arg(a, 0)?.as_table()?;
    let t2 = arg(a, 2)?.as_table()?;
    let (k1, k2) = (names(arg(a, 1)?)?, names(arg(a, 3)?)?);
    if k1.len() != k2.len() {
        return err("Expression.Error", "The number of keys in both tables must match.");
    }
    let i1: Vec<usize> = k1.iter().map(|k| col_idx(&t, k)).collect::<R<_>>()?;
    let i2: Vec<usize> = k2.iter().map(|k| col_idx(&t2, k)).collect::<R<_>>()?;
    let (new_name, kind_i) = if nested || add { (Some(arg(a, 4)?.as_text()?.to_string()), 5) } else { (None, 4) };
    let kind = if add { 1 } else { kind_arg(a.get(kind_i), if nested { 1.0 } else { 0.0 }) };
    let eqs = key_eqs(a.get(kind_i + 2), i1.len());
    let ncols = t.cols.len();
    // sin comparador propio solo se comparan las filas con la misma huella de clave
    let propio = !matches!(a.get(kind_i + 2).map(|v| v.strip()), None | Some(Value::Null));
    let h_of = |r: &[Value], idx: &[usize]| if propio { 0 } else { huella(&idx.iter().map(|&i| r[i].clone()).collect::<Vec<_>>()) };
    let mut indice = Indice::default();
    for (j, r2) in t2.rows.iter().enumerate() {
        indice.anota(h_of(r2, &i2), j);
    }
    let matches_of = |r: &[Value]| -> R<Vec<usize>> {
        let mut hits = vec![];
        'rows: for &j in indice.candidatos(h_of(r, &i1)) {
            let r2 = &t2.rows[j];
            for (n, (&p, &q)) in i1.iter().zip(&i2).enumerate() {
                if !eqs[n](&r[p], &r2[q])? {
                    continue 'rows;
                }
            }
            hits.push(j);
        }
        Ok(hits)
    };
    let left_hash = !nested && !add && num(a.get(5), 0.0) as u8 == 3;
    let mut used2 = vec![false; t2.rows.len()];
    let mut all_hits = vec![];
    for r in &t.rows {
        let h = matches_of(r)?;
        for &j in &h {
            used2[j] = true;
        }
        all_hits.push(h);
    }
    let sub = |rows: Vec<Vec<Value>>| Value::Table(Rc::new(Table { cols: t2.cols.clone(), rows, types: t2.types.clone(), keys: vec![], pending: None }));
    if nested || add {
        let mut cols = t.cols.clone();
        cols.push(new_name.unwrap());
        let types: Vec<Ty> = if t.types.is_empty() { vec![] } else { t.types.iter().cloned().chain([Ty::P("table")]).collect() };
        let null_row = vec![Value::Null; t2.cols.len()];
        let null_left = vec![Value::Null; ncols];
        let (mut rows, mut left_only) = (vec![], vec![]);
        for (r, h) in t.rows.iter().zip(&all_hits) {
            if !h.is_empty() {
                if kind != 5 && kind != 4 {
                    rows.push(r.iter().cloned().chain([sub(h.iter().map(|&j| t2.rows[j].clone()).collect())]).collect::<Vec<_>>());
                }
            } else {
                match kind {
                    1 => rows.push(r.iter().cloned().chain([sub(vec![])]).collect()),
                    3 | 4 => left_only.push(r.iter().cloned().chain([sub(vec![null_row.clone()])]).collect::<Vec<_>>()),
                    _ => {}
                }
            }
        }
        if matches!(kind, 2 | 3 | 5) {
            for (j, r2) in t2.rows.iter().enumerate() {
                if !used2[j] {
                    rows.push(null_left.iter().cloned().chain([sub(vec![r2.clone()])]).collect());
                }
            }
        }
        rows.extend(left_only);
        return Ok(mkt(cols, rows, types));
    }
    // flat join: key columns with the same name on both sides merge in an inner join
    let keep2: Vec<usize> = (0..t2.cols.len()).filter(|&j| !(kind == 0 && i2.iter().zip(&i1).any(|(&b, &p)| b == j && t.cols[p] == t2.cols[j]))).collect();
    let mut cols = t.cols.clone();
    cols.extend(keep2.iter().map(|&j| t2.cols[j].clone()));
    for (i, c) in cols.iter().enumerate() {
        if cols[..i].contains(c) {
            return err("Expression.Error", format!("A join operation cannot result in a table with duplicate column names (\"{c}\")."));
        }
    }
    let pick2 = |r2: &[Value]| -> Vec<Value> { keep2.iter().map(|&j| r2[j].clone()).collect() };
    let nulls2 = vec![Value::Null; keep2.len()];
    let nulls1 = vec![Value::Null; ncols];
    let (mut rows, mut left_only) = (vec![], vec![]);
    for (r, h) in t.rows.iter().zip(&all_hits) {
        if h.is_empty() {
            if matches!(kind, 1 | 3 | 4) {
                left_only.push(r.iter().cloned().chain(nulls2.iter().cloned()).collect::<Vec<_>>());
            }
        } else if kind != 4 && kind != 5 && !left_hash {
            for &j in h {
                rows.push(r.iter().cloned().chain(pick2(&t2.rows[j])).collect());
            }
        }
    }
    if left_hash && matches!(kind, 0 | 1 | 2 | 3) {
        for j in 0..t2.rows.len() {
            for (r, h) in t.rows.iter().zip(&all_hits) {
                if h.contains(&j) {
                    rows.push(r.iter().cloned().chain(pick2(&t2.rows[j])).collect());
                }
            }
        }
    }
    if matches!(kind, 2 | 3 | 5) {
        for (j, r2) in t2.rows.iter().enumerate() {
            if !used2[j] {
                rows.push(nulls1.iter().cloned().chain(pick2(r2)).collect());
            }
        }
    }
    rows.extend(left_only);
    let types = if t.types.is_empty() && t2.types.is_empty() { vec![] } else { (0..ncols).map(|i| t.col_ty(i)).chain(keep2.iter().map(|&j| t2.col_ty(j))).collect() };
    Ok(mkt(cols, rows, types))
}

// ---------------------------------------------------------------- group

fn group(a: &[Value]) -> R<Value> {
    let t = arg(a, 0)?.as_table()?;
    let keys: Vec<usize> = names(arg(a, 1)?)?.iter().map(|k| col_idx(&t, k)).collect::<R<_>>()?;
    let aggs = arg(a, 2)?.as_list()?;
    let specs: Vec<Vec<Value>> = if matches!(aggs.first().map(|x| x.strip()), Some(Value::Text(_))) { vec![aggs.to_vec()] } else { aggs.iter().map(|s| s.as_list().map(|l| l.to_vec())).collect::<R<_>>()? };
    let local = num(a.get(3).filter(|v| !matches!(v.strip(), Value::Null)), 1.0) == 0.0;
    let eqs = key_eqs(a.get(4), keys.len());
    let mut cols: Vec<String> = keys.iter().map(|&i| t.cols[i].clone()).collect();
    let mut gtypes: Vec<Ty> = keys.iter().map(|&i| t.col_ty(i)).collect();
    for s in &specs {
        let n = s.first().ok_or_else(|| MError::new("Expression.Error", "Invalid aggregation."))?.as_text()?.to_string();
        if cols.contains(&n) {
            return err("Expression.Error", format!("The field '{n}' already exists in the record."));
        }
        cols.push(n);
        gtypes.push(s.get(2).and_then(|x| if let Value::Type(t) = x.strip() { Some((**t).clone()) } else { None }).unwrap_or_else(ty::any));
    }
    let same = |x: &[Value], y: &[Value]| -> R<bool> {
        for (n, (p, q)) in x.iter().zip(y).enumerate() {
            if !eqs[n](p, q)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let mut groups: Vec<(Vec<Value>, Vec<Vec<Value>>)> = vec![];
    let propio = !matches!(a.get(4).map(|v| v.strip()), None | Some(Value::Null));
    let mut indice = Indice::default();
    for r in &t.rows {
        let k: Vec<Value> = keys.iter().map(|&i| r[i].clone()).collect();
        let h = if propio { 0 } else { huella(&k) };
        let mut hit = None;
        if local {
            if let Some(g) = groups.last() {
                if same(&g.0, &k)? {
                    hit = Some(groups.len() - 1);
                }
            }
        } else {
            for &gi in indice.candidatos(h) {
                if same(&groups[gi].0, &k)? {
                    hit = Some(gi);
                    break;
                }
            }
        }
        match hit {
            Some(gi) => groups[gi].1.push(r.clone()),
            None => {
                indice.anota(h, groups.len());
                groups.push((k, vec![r.clone()]));
            }
        }
    }
    let mut rows = vec![];
    for (k, members) in groups {
        let sub = Value::Table(Rc::new(Table { cols: t.cols.clone(), rows: members, types: t.types.clone(), keys: vec![], pending: None }));
        let mut row = k;
        for s in &specs {
            row.push(apply(&s[1], &[sub.clone()])?);
        }
        rows.push(row);
    }
    let any_typed = !t.types.is_empty() || gtypes.iter().any(|x| !matches!(x, Ty::P("any")));
    Ok(mkt(cols, rows, if any_typed { gtypes } else { vec![] }))
}

// ---------------------------------------------------------------- the rest

fn csv_split(s: &str) -> Vec<String> {
    let mut out = vec![];
    let (mut cur, mut inq) = (String::new(), false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if inq {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    cur.push('"');
                    it.next();
                } else {
                    inq = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' && cur.is_empty() {
            inq = true;
        } else if c == ',' {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

fn table_of_cell(v: &Value) -> Option<Rc<Table>> {
    v.strip().as_table().ok()
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    match name {
        "RankKind.Competition" => return Ok(Value::Num(0.0f64)),
        "RankKind.Dense" => return Ok(Value::Num(1.0f64)),
        "RankKind.Ordinal" => return Ok(Value::Num(2.0f64)),
        "ExtraValues.List" => return Ok(Value::Num(0.0f64)),
        "ExtraValues.Error" => return Ok(Value::Num(1.0f64)),
        "ExtraValues.Ignore" => return Ok(Value::Num(2.0f64)),
        "JoinAlgorithm.Dynamic" => return Ok(Value::Num(0.0f64)),
        "JoinAlgorithm.PairwiseHash" => return Ok(Value::Num(1.0f64)),
        "JoinAlgorithm.SortMerge" => return Ok(Value::Num(2.0f64)),
        "JoinAlgorithm.LeftHash" => return Ok(Value::Num(3.0f64)),
        "JoinAlgorithm.RightHash" => return Ok(Value::Num(4.0f64)),
        "JoinAlgorithm.LeftIndex" => return Ok(Value::Num(5.0f64)),
        "JoinAlgorithm.RightIndex" => return Ok(Value::Num(6.0f64)),
        "BinaryOccurrence.Optional" => return Ok(Value::Num(0.0f64)),
        "BinaryOccurrence.Required" => return Ok(Value::Num(1.0f64)),
        "BinaryOccurrence.Repeating" => return Ok(Value::Num(2.0f64)),
        "PercentileMode.ExcelInc" => return Ok(Value::Num(1.0f64)),
        "PercentileMode.ExcelExc" => return Ok(Value::Num(2.0f64)),
        "PercentileMode.SqlDisc" => return Ok(Value::Num(3.0f64)),
        "PercentileMode.SqlCont" => return Ok(Value::Num(4.0f64)),
        "Compression.None" => return Ok(Value::Num(-1.0f64)),
        "Compression.GZip" => return Ok(Value::Num(0.0f64)),
        "Compression.Deflate" => return Ok(Value::Num(1.0f64)),
        "ByteOrder.BigEndian" => return Ok(Value::Num(1.0f64)),
        "ByteOrder.LittleEndian" => return Ok(Value::Num(0.0f64)),
        "JoinSide.Left" => return Ok(Value::Num(0.0f64)),
        "JoinSide.Right" => return Ok(Value::Num(1.0f64)),
        "CsvStyle.QuoteAlways" => return Ok(Value::Num(1.0f64)),
        "CsvStyle.QuoteAfterDelimiter" => return Ok(Value::Num(0.0f64)),
        "Precision.Double" => return Ok(Value::Num(0.0f64)),
        "Precision.Decimal" => return Ok(Value::Num(1.0f64)),
        "TraceLevel.Information" => return Ok(Value::Num(8.0f64)),
        "LimitClauseKind.None" => return Ok(Value::Num(0.0f64)),
        "Table.FromPartitions" => return from_partitions(a),
        "Table.Group" => return group(a),
        "Table.Join" | "Table.NestedJoin" | "Table.AddJoinColumn" => return join(name, a),
        "Table.Combine" => {
            let ts: Vec<Rc<Table>> = arg(a, 0)?.as_list()?.iter().map(|t| t.as_table()).collect::<R<_>>()?;
            let (cols, tys): (Vec<String>, Vec<Ty>) = match a.get(1).map(|v| v.strip()) {
                Some(Value::List(l)) => (l.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?, vec![]),
                Some(Value::Type(t)) => match ty::tab_fields(t) {
                    Some((f, _)) => (f.iter().map(|x| x.name.clone()).collect(), f.iter().map(|x| x.ty.clone()).collect()),
                    None => (vec![], vec![]),
                },
                _ => {
                    let mut cols: Vec<String> = vec![];
                    for t in &ts {
                        for c in &t.cols {
                            if !cols.contains(c) {
                                cols.push(c.clone());
                            }
                        }
                    }
                    let types = if ts.iter().any(|t| !t.types.is_empty()) { cols.iter().map(|c| ts.iter().find_map(|t| t.cols.iter().position(|x| x == c).map(|i| t.col_ty(i))).unwrap_or_else(ty::any)).collect() } else { vec![] };
                    (cols, types)
                }
            };
            let mut rows = vec![];
            for t in &ts {
                let map: Vec<Option<usize>> = cols.iter().map(|c| t.cols.iter().position(|x| x == c)).collect();
                for r in &t.rows {
                    rows.push(map.iter().map(|m| m.map(|i| r[i].clone()).unwrap_or(Value::Null)).collect());
                }
            }
            return Ok(mkt(cols, rows, tys));
        }
        "Table.FromList" => {
            let items = arg(a, 0)?.as_list()?;
            let splitter = a.get(1).filter(|s| !matches!(s.strip(), Value::Null));
            let mut rows = vec![];
            for x in items.iter() {
                rows.push(match splitter {
                    Some(sp) => apply(sp, &[x.clone()])?.as_list()?.to_vec(),
                    None => match x.strip() {
                        Value::Text(s) => csv_split(s).into_iter().map(Value::text).collect(),
                        Value::Null => vec![Value::Null],
                        o if a.get(2).is_some() => vec![o.clone()],
                        o => return err("Expression.Error", format!("We cannot convert the value {} to type Text.", o.show())),
                    },
                });
            }
            let width = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
            let (cols, types): (Vec<String>, Vec<Ty>) = match a.get(2).map(|v| v.strip()) {
                Some(Value::List(c)) => (c.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?, vec![]),
                Some(Value::Num(k)) => ((1..=*k as usize).map(|i| format!("Column{i}")).collect(), vec![]),
                Some(Value::Type(t)) => match ty::tab_fields(t) {
                    Some((f, _)) => (f.iter().map(|x| x.name.clone()).collect(), f.iter().map(|x| x.ty.clone()).collect()),
                    None => ((1..=width).map(|i| format!("Column{i}")).collect(), vec![]),
                },
                _ => ((1..=width).map(|i| format!("Column{i}")).collect(), vec![]),
            };
            for r in rows.iter_mut() {
                r.resize(cols.len(), Value::Null);
            }
            return Ok(mkt(cols, rows, types));
        }
        "Table.FromValue" => {
            let v = arg(a, 0)?;
            let col = opt_field(a.get(1), "DefaultColumnName").and_then(|c| c.as_text().ok()).unwrap_or("Value").to_string();
            let ct = ty::of_value(v);
            if let Value::Record(r) = v {
                return Ok(mkt(vec!["Name".into(), "Value".into()], r.iter().map(|(k, x)| vec![Value::text(k.clone()), x.clone()]).collect(), vec![]));
            }
            return Ok(match v {
                Value::List(l) => mkt(vec![col], l.iter().map(|x| vec![x.clone()]).collect(), vec![ty::any()]),
                o => mkt(vec![col], vec![vec![o.clone()]], vec![if matches!(ct, Ty::P("list")) { ty::any() } else { ct }]),
            });
        }
        "Table.StopFolding" | "Table.WithErrorContext" => return Ok(a[0].clone()),
        "Table.ApproximateRowCount" => return Ok(Value::Num(arg(a, 0)?.as_table()?.rows.len() as f64)),
        _ => {}
    }
    let t = arg(a, 0)?.as_table()?;
    let t = t.as_ref();
    let ncols = t.cols.len();
    match name {
        "Table.Sort" => {
            let (idx, _, _) = sorted_order(t, arg(a, 1)?)?;
            Ok(Value::Table(Rc::new(Table { cols: t.cols.clone(), rows: idx.into_iter().map(|i| t.rows[i].clone()).collect(), types: t.types.clone(), keys: t.keys.clone(), pending: None })))
        }
        "Table.AddRankColumn" => {
            let cn = arg(a, 1)?.as_text()?.to_string();
            if t.cols.contains(&cn) {
                return err("Expression.Error", format!("The field '{cn}' already exists in the record."));
            }
            let kind = num(opt_field(a.get(3), "RankKind"), 0.0) as u8;
            let (idx, crits, keys) = sorted_order(t, arg(a, 2)?)?;
            let mut rows = vec![];
            let (mut rank, mut dense) = (0usize, 0usize);
            for (pos, &i) in idx.iter().enumerate() {
                let tie = pos > 0 && !crits.is_empty() && cmp_keys(&crits, &keys[idx[pos - 1]], &keys[i]).is_eq();
                if !tie {
                    rank = pos + 1;
                    dense += 1;
                }
                let r = match kind {
                    1 => dense,
                    2 => pos + 1,
                    _ => rank,
                };
                let mut row = t.rows[i].clone();
                row.push(Value::Num(r as f64));
                rows.push(row);
            }
            let mut cols = t.cols.clone();
            cols.push(cn);
            let types = if t.types.is_empty() { vec![] } else { t.types.iter().cloned().chain([Ty::P("number")]).collect() };
            Ok(mkt(cols, rows, types))
        }
        "Table.Partition" => {
            let ci = col_idx(t, arg(a, 1)?.as_text()?)?;
            let n = arg(a, 2)?.as_num()? as usize;
            let hash = arg(a, 3)?;
            if n == 0 {
                return err("Expression.Error", "The number of partitions must be greater than zero.");
            }
            let mut parts: Vec<Vec<Vec<Value>>> = vec![vec![]; n];
            for r in &t.rows {
                let h = apply(hash, &[r[ci].clone()])?.as_num()?;
                parts[(h as i64).rem_euclid(n as i64) as usize].push(r.clone());
            }
            Ok(Value::list(parts.into_iter().map(|rows| Value::Table(Rc::new(Table { cols: t.cols.clone(), rows, types: t.types.clone(), keys: vec![], pending: None }))).collect()))
        }
        "Table.PartitionValues" => Ok(mkt(vec![], vec![vec![]], vec![])),
        "Table.FromPartitions" => err("Expression.Error", "Table.FromPartitions expects a column name first."),
        "Table.ClearDown" => {
            let idx: Vec<usize> = names(arg(a, 1)?)?.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?;
            let mut rows = t.rows.clone();
            let mut prev: Option<Vec<Value>> = None;
            for r in rows.iter_mut() {
                let cur: Vec<Value> = idx.iter().map(|&i| r[i].clone()).collect();
                if prev.as_ref() == Some(&cur) {
                    for &i in &idx {
                        r[i] = Value::Null;
                    }
                } else {
                    prev = Some(cur);
                }
            }
            Ok(Value::Table(Rc::new(Table { cols: t.cols.clone(), rows, types: t.types.clone(), keys: vec![], pending: None })))
        }
        "Table.CombineColumnsToRecord" => {
            let nn = arg(a, 1)?.as_text()?.to_string();
            let src = names(arg(a, 2)?)?;
            let idx: Vec<usize> = src.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?;
            for (o, _) in match a.get(3).map(|x| x.strip()) {
                Some(Value::Record(r)) => r.iter().cloned().collect::<Vec<_>>(),
                _ => vec![],
            } {
                if o != "DisplayNameColumn" && o != "TypeName" {
                    return err("Expression.Error", format!("\"{o}\" is not a valid option for Table.CombineColumnsToRecord."));
                }
            }
            let keep: Vec<usize> = (0..ncols).filter(|i| !idx.contains(i)).collect();
            let last = *idx.last().ok_or_else(|| MError::new("Expression.Error", "No columns to combine."))?;
            let at = keep.iter().filter(|&&i| i < last).count();
            let mut cols: Vec<String> = keep.iter().map(|&i| t.cols[i].clone()).collect();
            cols.insert(at, nn);
            let rows = t
                .rows
                .iter()
                .map(|r| {
                    let mut out: Vec<Value> = keep.iter().map(|&i| r[i].clone()).collect();
                    out.insert(at, Value::record(idx.iter().map(|&i| (t.cols[i].clone(), r[i].clone())).collect()));
                    out
                })
                .collect();
            let types = if t.types.is_empty() {
                vec![]
            } else {
                let mut v: Vec<Ty> = keep.iter().map(|&i| t.col_ty(i)).collect();
                v.insert(at, Ty::P("record"));
                v
            };
            Ok(mkt(cols, rows, types))
        }
        "Table.AggregateTableColumn" => {
            let ci = col_idx(t, arg(a, 1)?.as_text()?)?;
            let aggs: Vec<Vec<Value>> = arg(a, 2)?.as_list()?.iter().map(|s| s.as_list().map(|l| l.to_vec())).collect::<R<_>>()?;
            let mut new_names = vec![];
            for s in &aggs {
                let cn = s[0].as_text()?.to_string();
                new_names.push(match s.get(2) {
                    Some(n) if !matches!(n.strip(), Value::Null) => n.as_text()?.to_string(),
                    _ => format!("{}.{}", t.cols[ci], cn),
                });
            }
            let mut cols: Vec<String> = t.cols.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, c)| c.clone()).collect();
            cols.splice(ci..ci, new_names);
            let mut rows = vec![];
            for r in &t.rows {
                let sub = table_of_cell(&r[ci]);
                let mut vals = vec![];
                for s in &aggs {
                    let list = match &sub {
                        Some(st) => {
                            let i = col_idx(st, s[0].as_text()?)?;
                            Value::list(st.rows.iter().map(|x| x[i].clone()).collect())
                        }
                        None => Value::list(vec![]),
                    };
                    vals.push(apply(&s[1], &[list])?);
                }
                let mut out: Vec<Value> = r.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, v)| v.clone()).collect();
                out.splice(ci..ci, vals);
                rows.push(out);
            }
            Ok(mkt(cols, rows, vec![]))
        }
        "Table.Profile" => {
            let cols: Vec<String> = ["Column", "Min", "Max", "Average", "StandardDeviation", "Count", "NullCount", "DistinctCount"].iter().map(|s| s.to_string()).collect();
            let rows = (0..ncols)
                .map(|i| {
                    let nulls = t.rows.iter().filter(|r| matches!(r[i].strip(), Value::Null)).count();
                    vec![Value::text(t.cols[i].clone()), Value::Null, Value::Null, Value::Null, Value::Null, Value::Num(t.rows.len() as f64), Value::Num(nulls as f64), Value::Null]
                })
                .collect();
            Ok(mkt(cols, rows, vec![]))
        }
        "Table.ReorderColumns" => {
            let ks = names(arg(a, 1)?)?;
            let mode = num(a.get(2), 0.0) as u8;
            let mut existing = vec![];
            let mut missing = vec![];
            for k in &ks {
                match t.cols.iter().position(|c| c == k) {
                    Some(i) => existing.push(i),
                    None if mode == 0 => return err("Expression.Error", format!("The column '{k}' of the table wasn't found.")),
                    None if mode == 2 => missing.push(k.clone()),
                    None => {}
                }
            }
            // the listed columns keep their slots and are permuted among them
            let mut slots = existing.clone();
            slots.sort();
            let mut order: Vec<usize> = (0..ncols).collect();
            for (slot, &col) in slots.iter().zip(&existing) {
                order[*slot] = col;
            }
            let mut cols: Vec<String> = order.iter().map(|&i| t.cols[i].clone()).collect();
            cols.extend(missing.iter().cloned());
            let rows = t.rows.iter().map(|r| order.iter().map(|&i| r[i].clone()).chain(missing.iter().map(|_| Value::Null)).collect()).collect();
            let mut types = keep_types(t, &order);
            if !types.is_empty() {
                types.extend(missing.iter().map(|_| ty::any()));
            }
            Ok(mkt(cols, rows, types))
        }
        "Table.TransformColumnNames" => {
            let f = arg(a, 1)?;
            let maxlen = opt_field(a.get(2), "MaxLength").and_then(|m| m.as_num().ok()).map(|m| m as usize);
            let eq = eq_fn(opt_field(a.get(2), "Comparer"));
            let trunc = |s: &str, k: usize| -> String { s.chars().take(k).collect() };
            let mut news: Vec<Option<String>> = vec![None; ncols];
            let mut cands = vec![];
            for c in &t.cols {
                let r = apply(f, &[Value::text(c.clone())])?;
                let s = r.as_text()?.to_string();
                cands.push(match maxlen {
                    Some(m) => trunc(&s, m),
                    None => s,
                });
            }
            let taken = |news: &Vec<Option<String>>, s: &str| -> R<bool> {
                for n in news.iter().flatten() {
                    if eq(&Value::text(n.clone()), &Value::text(s.to_string()))? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            // unchanged names claim theirs first
            for i in 0..ncols {
                if cands[i] == t.cols[i] && !taken(&news, &cands[i])? {
                    news[i] = Some(cands[i].clone());
                }
            }
            for i in 0..ncols {
                if news[i].is_some() {
                    continue;
                }
                let mut k = 0;
                loop {
                    let suffix = if k == 0 { String::new() } else { k.to_string() };
                    let base = match maxlen {
                        Some(m) => trunc(&cands[i], m.saturating_sub(suffix.chars().count())),
                        None => cands[i].clone(),
                    };
                    let cand = format!("{base}{suffix}");
                    if !taken(&news, &cand)? {
                        news[i] = Some(cand);
                        break;
                    }
                    k += 1;
                }
            }
            Ok(Value::Table(Rc::new(Table { cols: news.into_iter().map(|x| x.unwrap()).collect(), rows: t.rows.clone(), types: t.types.clone(), keys: vec![], pending: None })))
        }
        "Table.SplitColumn" => {
            let ci = col_idx(t, arg(a, 1)?.as_text()?)?;
            let sp = arg(a, 2)?;
            let default = a.get(4).cloned().unwrap_or(Value::Null);
            let extra = num(a.get(5), 1.0) as u8; // List 0, Error 1, Ignore 2
            let parts: Vec<Option<Vec<Value>>> = t
                .rows
                .iter()
                .map(|r| match r[ci].strip() {
                    Value::Null => Ok(None),
                    v => apply(sp, &[v.clone()]).and_then(|l| l.as_list().map(|l| Some(l.to_vec()))),
                })
                .collect::<R<_>>()?;
            let (k, newn): (usize, Vec<String>) = match a.get(3).map(|x| x.strip()) {
                Some(Value::List(n)) => (n.len(), n.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?),
                Some(Value::Num(n)) => (*n as usize, (1..=*n as usize).map(|i| format!("{}.{}", t.cols[ci], i)).collect()),
                _ => {
                    let w = parts.iter().flatten().map(|p| p.len()).max().unwrap_or(1);
                    (w, (1..=w).map(|i| format!("{}.{}", t.cols[ci], i)).collect())
                }
            };
            let listing = matches!(a.get(3).map(|x| x.strip()), Some(Value::List(_))) && extra == 0 && a.get(5).is_some();
            let mut cols: Vec<String> = t.cols.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, c)| c.clone()).collect();
            cols.splice(ci..ci, newn);
            let mut rows = vec![];
            for (r, p) in t.rows.iter().zip(&parts) {
                let mut out: Vec<Value> = r.iter().enumerate().filter(|(i, _)| *i != ci).map(|(_, v)| v.clone()).collect();
                let cells: Vec<Value> = match p {
                    None => vec![Value::Null; k],
                    Some(p) => {
                        if p.len() > k && extra == 1 && a.get(5).is_some() {
                            return err("Expression.Error", "There are more columns in the result than expected.");
                        }
                        (0..k)
                            .map(|i| {
                                if listing && i == k - 1 {
                                    Value::list(p.iter().skip(i).cloned().collect())
                                } else {
                                    p.get(i).cloned().unwrap_or_else(|| default.clone())
                                }
                            })
                            .collect()
                    }
                };
                out.splice(ci..ci, cells);
                rows.push(out);
            }
            Ok(mkt(cols, rows, vec![]))
        }
        "Table.RemoveMatchingRows" => {
            let crit = a.get(2).map(|c| c.strip());
            let (cols_crit, cmp): (Option<Vec<usize>>, Option<&Value>) = match crit {
                Some(Value::Func(_)) => (None, crit),
                Some(Value::Null) | None => (None, None),
                Some(c) => (Some(names(c)?.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?), None),
            };
            let eq = eq_fn(cmp);
            let rows_in = arg(a, 1)?.as_list()?;
            let mut out = vec![];
            for r in &t.rows {
                let mut hit = false;
                for m in rows_in.iter() {
                    let Value::Record(rec) = m.strip() else { continue };
                    let idxs: Vec<usize> = match &cols_crit {
                        Some(c) => c.clone(),
                        None => {
                            if rec.len() != ncols || !t.cols.iter().all(|c| rec.iter().any(|(k, _)| k == c)) {
                                continue;
                            }
                            (0..ncols).collect()
                        }
                    };
                    let mut all = true;
                    for &i in &idxs {
                        match rec.iter().find(|(k, _)| *k == t.cols[i]) {
                            Some((_, v)) => {
                                if !eq(&r[i], v)? {
                                    all = false;
                                    break;
                                }
                            }
                            None => {
                                all = false;
                                break;
                            }
                        }
                    }
                    if all {
                        hit = true;
                        break;
                    }
                }
                if !hit {
                    out.push(r.clone());
                }
            }
            Ok(Value::Table(Rc::new(Table { cols: t.cols.clone(), rows: out, types: t.types.clone(), keys: t.keys.clone(), pending: None })))
        }
        "Table.ExpandListColumn" => {
            let ci = col_idx(t, arg(a, 1)?.as_text()?)?;
            let mut rows = vec![];
            for r in &t.rows {
                let items: Vec<Value> = match r[ci].strip() {
                    Value::Null => vec![Value::Null],
                    Value::List(l) if l.is_empty() => vec![Value::Null],
                    Value::List(l) => l.to_vec(),
                    Value::Table(st) => st.rows.iter().map(|x| row_rec(st, x)).collect(),
                    o => return err("Expression.Error", format!("We cannot convert the value {} to type Table.", o.show())),
                };
                for it in items {
                    let mut nr = r.clone();
                    nr[ci] = it;
                    rows.push(nr);
                }
            }
            Ok(Value::Table(Rc::new(Table { cols: t.cols.clone(), rows, types: vec![], keys: vec![], pending: None })))
        }
        "Table.RemoveRowsWithErrors" | "Table.SelectRowsWithErrors" => {
            let idx: Vec<usize> = match a.get(1).map(|c| c.strip()) {
                Some(Value::Null) | None => (0..ncols).collect(),
                Some(c) => names(c)?.iter().map(|k| col_idx(t, k)).collect::<R<_>>()?,
            };
            let keep_err = name == "Table.SelectRowsWithErrors";
            let rows = t.rows.iter().filter(|r| idx.iter().any(|&i| matches!(r[i], Value::Err(_))) == keep_err).cloned().collect();
            Ok(Value::Table(Rc::new(Table { cols: t.cols.clone(), rows, types: t.types.clone(), keys: t.keys.clone(), pending: None })))
        }
        "Table.ReplaceErrorValues" => {
            let specs = arg(a, 1)?.as_list()?;
            let specs: Vec<Vec<Value>> = if matches!(specs.first().map(|x| x.strip()), Some(Value::List(_))) { specs.iter().map(|p| p.as_list().map(|l| l.to_vec())).collect::<R<_>>()? } else { vec![specs.to_vec()] };
            let mut rows = t.rows.clone();
            for s in &specs {
                let i = col_idx(t, s[0].as_text()?)?;
                for r in rows.iter_mut() {
                    if matches!(r[i], Value::Err(_)) {
                        r[i] = s[1].clone();
                    }
                }
            }
            Ok(Value::Table(Rc::new(Table { cols: t.cols.clone(), rows, types: t.types.clone(), keys: t.keys.clone(), pending: None })))
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

/// Table.FromPartitions(column, partitions, type): the partition value is appended as the last column of every partition's rows.
pub fn from_partitions(a: &[Value]) -> R<Value> {
    let col = arg(a, 0)?.as_text()?.to_string();
    let parts = arg(a, 1)?.as_list()?;
    let mut cols: Vec<String> = vec![];
    let mut out: Vec<(Rc<Table>, Value)> = vec![];
    for p in parts.iter() {
        let pl = p.as_list()?;
        let t = pl.get(1).ok_or_else(|| MError::new("Expression.Error", "Invalid partition."))?.as_table()?;
        if cols.is_empty() {
            cols = t.cols.clone();
        }
        out.push((t, pl[0].clone()));
    }
    cols.push(col);
    let mut rows = vec![];
    for (t, v) in out {
        for r in &t.rows {
            let mut nr = r.clone();
            nr.push(v.clone());
            rows.push(nr);
        }
    }
    Ok(mkt(cols, rows, vec![]))
}
