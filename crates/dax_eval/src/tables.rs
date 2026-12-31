//! Table values, iterators (SUMX...), row context / context transition, RELATED, RANKX, TOPN, LOOKUPVALUE and CALCULATE filter arguments.
//! Verified against the live engine: oracle/model_cases.py -> corpus/eval/adventureworks_exprs.json (tests/model_exprs.rs).

use super::*;
use crate::context::{intersect, whole, RowCtx, RowHit, RowSet};
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cross {
    None,
    Both,
}

/// One row of a virtual table: columns as (lowercase name, lineage (table, column) lowercase) and their values.
#[derive(Debug)]
pub struct VRow {
    pub cols: Rc<Vec<(String, Lineage)>>,
    pub vals: Vec<Value>,
}

pub type Lineage = Option<(String, String)>;

pub(crate) enum Batch<'a> {
    Column(&'a [Value]),
    Fixed(Value),
    Op(&'static str, Arithmetic, Box<Batch<'a>>, Box<Batch<'a>>),
}

#[inline]
pub(crate) fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Num(x) | Value::Currency(x) => Some(*x),
        _ => None,
    }
}

/// La operación de `Batch::Op` entre dos números, elegida una sola vez y no por cada fila.
type Arithmetic = fn(f64, f64) -> f64;

/// A table value: rows of a model table (by index) or a computed table.
#[derive(Clone)]
pub enum Tbl {
    Phys { table: String, idx: Vec<usize> },
    Virt { cols: Vec<(String, Lineage)>, rows: Vec<Vec<Value>> },
}

impl Tbl {
    pub fn len(&self) -> usize {
        match self {
            Tbl::Phys { idx, .. } => idx.len(),
            Tbl::Virt { rows, .. } => rows.len(),
        }
    }
}

fn omitted(e: &Expr) -> bool {
    matches!(e, Expr::Ident(i) if i.is_empty())
}

impl Model {
    pub(crate) fn visible_idx(&self, t: &str, ctx: &Ctx) -> R<Vec<usize>> {
        let tab = self.table(t)?;
        Ok(match self.rows_in(t, ctx)? {
            None => (0..tab.rows()).collect(),
            Some(rows) => rows.iter().map(|r| *r as usize).collect(),
        })
    }

    /// Rows of any table value as a virtual table (all columns for model tables).
    pub(crate) fn to_virt(&self, t: Tbl) -> R<(Vec<(String, Lineage)>, Vec<Vec<Value>>)> {
        Ok(match t {
            Tbl::Virt { cols, rows } => (cols, rows),
            Tbl::Phys { table, idx } => {
                let tab = self.table(&table)?;
                let tl = table.to_lowercase();
                let cols = tab.cols.iter().map(|(n, _)| (n.clone(), Some((tl.clone(), n.to_lowercase())))).collect();
                let mut rows = Vec::new();
                for (n, i) in idx.into_iter().enumerate() {
                    if n % 1024 == 0 { eval_checkpoint()?; }
                    rows.push(tab.cols.iter().map(|(_, v)| v.get(i).cloned().unwrap_or(Value::Blank)).collect());
                }
                (cols, rows)
            }
        })
    }

    pub(crate) fn column_value(&self, table: &str, col: &str, ctx: &Ctx) -> R<Value> {
        let (tl, cl) = (table.to_lowercase(), col.to_lowercase());
        match ctx.rows_with(&tl, &cl).next() {
            Some(RowHit::Val(v)) => return Ok(v.clone()),
            Some(RowHit::Row(i)) => {
                if let Some(v) = self.table(table)?.col(col) {
                    return Ok(v.get(i).cloned().unwrap_or(Value::Blank));
                }
            }
            None => {}
        }
        // `Tabla[Medida]`: DAX acepta la medida calificada por su tabla (p. ej. BD[VENTA] dentro de CALCULATE)
        // cuando la tabla no tiene una columna con ese nombre.
        let Some(tab) = self.tables.iter().find(|t| t.name.eq_ignore_ascii_case(table)) else {
            return unsupported(format!("No existe la tabla {table}."));
        };
        if tab.col(col).is_some() {
            return unsupported(format!("{table}[{col}] necesita un contexto de fila o una agregación."));
        }
        if let Some((home, _)) = self.measures.get(&cl) {
            if home.is_empty() || home.eq_ignore_ascii_case(&tab.name) {
                return self.measure(col, ctx);
            }
        }
        unsupported(format!("No existe la columna o medida {table}[{col}]."))
    }

    /// `[name]` in the innermost row context that has it; model rows only count when no measure has that name.
    pub(crate) fn bracket_in_row(&self, name: &str, ctx: &Ctx, model_rows: bool) -> Option<Value> {
        let cl = name.to_lowercase();
        ctx.rows.iter().rev().find_map(|r| match r {
            RowCtx::Virt(v) => v.cols.iter().position(|(n, _)| *n == cl).map(|p| v.vals[p].clone()),
            RowCtx::Phys(t, i) if model_rows => self.table(t).ok()?.col(name).map(|c| c.get(*i).cloned().unwrap_or(Value::Blank)),
            RowCtx::Phys(..) => None,
        })
    }

    fn column_values_all(&self, e: &Expr, home: &str) -> R<(String, String, Vec<Value>)> {
        let (t, c) = self.resolve_col(e, home)?;
        let v = self.table(&t)?.col(&c).ok_or_else(|| Unsupported(format!("column {t}[{c}]")))?.clone();
        Ok((t, c, v))
    }

    pub(crate) fn table_expr(&self, e: &Expr, ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Tbl> {
        eval_checkpoint()?;
        match e {
            Expr::Ident(name) if ctx.tvars.contains_key(&name.to_lowercase()) => Ok((*ctx.tvars[&name.to_lowercase()]).clone()),
            Expr::Ident(name) => {
                let tab = self.table(name)?;
                Ok(Tbl::Phys { table: tab.name.clone(), idx: self.visible_idx(&tab.name, ctx)? })
            }
            Expr::Var { vars: vs, ret } => {
                let mut v2 = vars.clone();
                let mut cx = ctx.clone();
                for (n, x) in vs {
                    if self.is_table_expr(x, &cx) {
                        let tbl = self.table_expr(x, &cx, home, &v2)?;
                        cx.tvars.insert(n.to_lowercase(), Rc::new(tbl));
                    } else {
                        let val = self.eval(x, &cx, home, &v2)?;
                        v2.insert(n.to_lowercase(), val);
                    }
                }
                self.table_expr(ret, &cx, home, &v2)
            }
            Expr::Table(items) => {
                let mut rows = vec![];
                let mut width = 1;
                for it in items {
                    let row = match it {
                        Expr::Tuple(xs) => xs.iter().map(|x| self.eval(x, ctx, home, vars)).collect::<R<Vec<_>>>()?,
                        x => vec![self.eval(x, ctx, home, vars)?],
                    };
                    width = row.len();
                    rows.push(row);
                }
                let cols = (0..width).map(|i| (if width == 1 { "Value".to_string() } else { format!("Value{}", i + 1) }, None)).collect();
                Ok(Tbl::Virt { cols, rows })
            }
            Expr::Call { name, args } if Self::is_udf_table_arg(name) => {
                let [arg] = args.as_slice() else { return dax_err("Firma de parámetro de tabla inválida") };
                self.table_expr(arg, ctx, home, vars)
            }
            Expr::Call { name, args } => self.table_call(&name.to_uppercase(), args, ctx, home, vars),
            other => unsupported(format!("table expression {other}")),
        }
    }

    fn distinct_rows(rows: Vec<Vec<Value>>) -> Vec<Vec<Value>> {
        let mut seen = HashSet::new();
        rows.into_iter().filter(|r| seen.insert(r.iter().map(|v| v.key()).collect::<Vec<_>>())).collect()
    }

    fn table_call(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Tbl> {
        let ev = |i: usize| self.eval(&args[i], ctx, home, vars);
        crate::dx::reject(f, args)?;
        match f {
            "ALL" => {
                if let [Expr::Ident(t)] = args {
                    let tab = self.table(t)?;
                    let blank = self.has_blank_member(t) as usize;
                    return Ok(Tbl::Phys { table: tab.name.clone(), idx: (0..tab.rows() + blank).collect() });
                }
                if let [a] = args {
                    let (t, c) = self.resolve_col(a, home)?;
                    let mut rows: Vec<Vec<Value>> = self.distinct_visible(&t, &c, &Ctx::default())?.into_iter().map(|v| vec![v]).collect();
                    if self.has_blank_member(&t) && !rows.iter().any(|r| r[0] == Value::Blank) {
                        rows.push(vec![Value::Blank]);
                    }
                    return Ok(Tbl::Virt { cols: vec![(c.clone(), Some((t.to_lowercase(), c.to_lowercase())))], rows });
                }
                let mut cols = vec![];
                let mut data: Vec<Vec<Value>> = vec![];
                for a in args {
                    let (t, c, v) = self.column_values_all(a, home)?;
                    cols.push((c.clone(), Some((t.to_lowercase(), c.to_lowercase()))));
                    data.push(v);
                }
                let n = data.first().map_or(0, |d| d.len());
                let rows = (0..n).map(|i| data.iter().map(|d| d[i].clone()).collect()).collect();
                let mut rows = Self::distinct_rows(rows);
                // a dimension with unmatched foreign keys has a blank member (engine-verified, also for inactive relationships)
                let tl = cols.first().and_then(|c| c.1.as_ref()).map(|l| l.0.clone());
                if let Some(tl) = tl {
                    if self.has_blank_member(&tl) && !rows.iter().any(|r| r.iter().all(|v| *v == Value::Blank)) {
                        rows.push(vec![Value::Blank; cols.len()]);
                    }
                }
                Ok(Tbl::Virt { cols, rows })
            }
            "VALUES" | "DISTINCT" => match &args[0] {
                Expr::Column { .. } | Expr::Bracket(_) => {
                    let (t, c) = self.resolve_col(&args[0], home)?;
                    let mut rows: Vec<Vec<Value>> = self.distinct_visible(&t, &c, ctx)?.into_iter().map(|x| vec![x]).collect();
                    let tl = t.to_lowercase();
                    if f == "VALUES" && self.shows_blank(&t, ctx) && !rows.iter().any(|r| r[0] == Value::Blank) {
                        rows.push(vec![Value::Blank]);
                    }
                    Ok(Tbl::Virt { cols: vec![(c.clone(), Some((tl, c.to_lowercase())))], rows })
                }
                Expr::Ident(t) if f == "VALUES" && !ctx.tvars.contains_key(&t.to_lowercase()) => {
                    let mut tbl = self.table_expr(&args[0], ctx, home, vars)?;
                    if let Tbl::Phys { table, idx } = &mut tbl {
                        if self.shows_blank(table, ctx) {
                            idx.push(self.table(table)?.rows());
                        }
                    }
                    Ok(tbl)
                }
                other => {
                    let (cols, rows) = self.to_virt(self.table_expr(other, ctx, home, vars)?)?;
                    Ok(Tbl::Virt { cols, rows: Self::distinct_rows(rows) })
                }
            },
            "KEEPFILTERS" => self.table_expr(&args[0], ctx, home, vars),
            "FILTER" => {
                let src = self.table_expr(&args[0], ctx, home, vars)?;
                let mut keep = vec![false; src.len()];
                self.each_row(&src, ctx, |n, c| {
                    keep[n] = scalar::to_bool(&self.eval(&args[1], c, home, vars)?)?;
                    Ok(())
                })?;
                Ok(match src {
                    Tbl::Phys { table, idx } => Tbl::Phys { table, idx: idx.into_iter().zip(&keep).filter(|(_, k)| **k).map(|(i, _)| i).collect() },
                    Tbl::Virt { cols, rows } => Tbl::Virt { cols, rows: rows.into_iter().zip(&keep).filter(|(_, k)| **k).map(|(r, _)| r).collect() },
                })
            }
            "ADDCOLUMNS" | "SELECTCOLUMNS" => {
                let src = self.table_expr(&args[0], ctx, home, vars)?;
                // Materialize the output separately so RELATED can still follow physical row indices.
                let (cols, rows) = self.to_virt(src.clone())?;
                let mut specs: Vec<(String, &Expr)> = vec![];
                let mut i = 1;
                while i < args.len() {
                    match &args[i] {
                        Expr::Str(n) if i + 1 < args.len() => {
                            specs.push((n.clone(), &args[i + 1]));
                            i += 2;
                        }
                        e @ Expr::Column { col, .. } => {
                            specs.push((col.clone(), e));
                            i += 1;
                        }
                        e @ Expr::Bracket(n) => {
                            specs.push((n.clone(), e));
                            i += 1;
                        }
                        other => return unsupported(format!("{f} argument {other}")),
                    }
                }
                let mut out_rows: Vec<Vec<Value>> = vec![];
                self.each_row(&src, ctx, |n, c| {
                    let mut r = if f == "ADDCOLUMNS" { rows[n].clone() } else { vec![] };
                    for (_, e) in &specs {
                        r.push(self.eval(e, c, home, vars)?);
                    }
                    out_rows.push(r);
                    Ok(())
                })?;
                let mut out_cols: Vec<(String, Lineage)> = if f == "ADDCOLUMNS" { cols } else { vec![] };
                for (n, e) in &specs {
                    let lin = match e {
                        Expr::Column { table, col, .. } if f == "SELECTCOLUMNS" => Some((table.to_lowercase(), col.to_lowercase())),
                        _ => None,
                    };
                    out_cols.push((n.clone(), lin));
                }
                Ok(Tbl::Virt { cols: out_cols, rows: out_rows })
            }
            "CALENDAR" => {
                let (a, b) = (ev(0)?, ev(1)?);
                let (Value::Date(a), Value::Date(b)) = (a, b) else { return unsupported("CALENDAR bounds") };
                let (a, b) = (a.div_euclid(86400), b.div_euclid(86400));
                Ok(Tbl::Virt { cols: vec![("Date".into(), None)], rows: (a..=b).map(|d| {
                    if d % 1024 == 0 { eval_checkpoint()?; }
                    Ok(vec![Value::Date(d * 86400)])
                }).collect::<R<_>>()? })
            }
            "GENERATESERIES" => {
                let (from, to) = (ev(0)?, ev(1)?);
                let dates = matches!((&from, &to), (Value::Date(_), Value::Date(_)));
                let (a, b) = (scalar::num(&from)?, scalar::num(&to)?);
                let step = if args.len() > 2 { scalar::num(&ev(2)?)? } else { 1.0 };
                if step <= 0.0 {
                    return scalar::dax_err("GENERATESERIES: the increment must be positive.");
                }
                // Value = start + i*step rounded to the decimals of start/step, so 0.1 steps give 0.3 and not
                // 0.30000000000000004 (rounding: Desktop's own series values are "no medido").
                let dec = |v: f64| format!("{v}").split_once('.').map_or(0, |x| x.1.len()).min(12) as i32;
                let p = 10f64.powi(dec(a).max(dec(step)));
                let mut rows = vec![];
                let mut i = 0u64;
                loop {
                    if i % 1024 == 0 { eval_checkpoint()?; }
                    let x = ((a + i as f64 * step) * p).round() / p;
                    if x > b + 1e-12 { break; }
                    rows.push(vec![if dates { Value::Date(scalar::OLE_EPOCH + (x * 86400.0).round() as i64) } else { Value::Num(x) }]);
                    i += 1;
                }
                Ok(Tbl::Virt { cols: vec![("Value".into(), None)], rows })
            }
            "ROW" => {
                let mut cols = vec![];
                let mut row = vec![];
                for p in args.chunks(2) {
                    let Expr::Str(n) = &p[0] else { return unsupported("ROW name") };
                    cols.push((n.clone(), None));
                    row.push(self.eval(&p[1], ctx, home, vars)?);
                }
                Ok(Tbl::Virt { cols, rows: vec![row] })
            }
            "UNION" => {
                let mut cols = vec![];
                let mut rows = vec![];
                for (k, a) in args.iter().enumerate() {
                    let (c, r) = self.to_virt(self.table_expr(a, ctx, home, vars)?)?;
                    if k == 0 {
                        cols = c.into_iter().map(|(n, _)| (n, None)).collect();
                    }
                    rows.extend(r);
                }
                Ok(Tbl::Virt { cols, rows })
            }
            "TREATAS" => {
                let (_, mut rows) = self.to_virt(self.table_expr(&args[0], ctx, home, vars)?)?;
                let mut cols = vec![];
                for (k, a) in args[1..].iter().enumerate() {
                    let (t, c) = self.resolve_col(a, home)?;
                    // text against a number column (or the reverse): take the target column's own value
                    if let Some(target) = self.table(&t)?.col(&c) {
                        let source: Vec<Value> = rows.iter().filter_map(|r| r.get(k).cloned()).collect();
                        if text_number_pair(&source, target) {
                            let own: HashMap<Key, &Value> = target.iter().map(|v| (self.join_key(v.key(), true), v)).collect();
                            for r in rows.iter_mut().filter(|r| r.len() > k) {
                                if let Some(v) = own.get(&self.join_key(r[k].key(), true)) {
                                    r[k] = (*v).clone();
                                }
                            }
                        }
                    }
                    cols.push((c.clone(), Some((t.to_lowercase(), c.to_lowercase()))));
                }
                Ok(Tbl::Virt { cols, rows })
            }
            "TOPN" => {
                let n = match ev(0)? {
                    Value::Num(n) | Value::Currency(n) => n.round(),
                    Value::Int(n) => n as f64,
                    Value::Str(s) => s.trim().parse::<f64>().map_or(f64::NAN, f64::round),
                    _ => f64::NAN,
                };
                if n.is_nan() {
                    return unsupported("TOPN count");
                }
                if n <= 0.0 {
                    // engine-verified: no rows and no columns
                    return Ok(Tbl::Virt { cols: vec![], rows: vec![] });
                }
                let src = self.table_expr(&args[1], ctx, home, vars)?;
                // (expression, descending) pairs
                let mut orders: Vec<(&Expr, bool)> = vec![];
                let mut i = 2;
                while i < args.len() {
                    let desc = match args.get(i + 1) {
                        Some(Expr::Ident(o)) if o.eq_ignore_ascii_case("ASC") => false,
                        // engine-verified: 1 / TRUE = ascending, 0 / FALSE = descending
                        Some(Expr::Num(o)) => o.parse::<f64>().map_or(true, |x| x == 0.0),
                        Some(Expr::Bool(b)) => !*b,
                        _ => true,
                    };
                    orders.push((&args[i], desc));
                    i += if args.get(i + 1).is_some() { 2 } else { 1 };
                }
                if orders.is_empty() {
                    // no ordering expression: the first n rows
                    let take = (n.max(0.0) as usize).min(src.len());
                    return Ok(match src {
                        Tbl::Phys { table, idx } => Tbl::Phys { table, idx: idx[..take].to_vec() },
                        Tbl::Virt { cols, rows } => Tbl::Virt { cols, rows: rows[..take].to_vec() },
                    });
                }
                let mut keys: Vec<Vec<Value>> = vec![];
                self.each_row(&src, ctx, |_, c| {
                    keys.push(orders.iter().map(|(e, _)| self.eval(e, c, home, vars)).collect::<R<Vec<_>>>()?);
                    Ok(())
                })?;
                let cmp = |a: &Vec<Value>, b: &Vec<Value>| {
                    for (k, (_, desc)) in orders.iter().enumerate() {
                        let o = self.cmp_values(&a[k], &b[k]);
                        let o = if *desc { o.reverse() } else { o };
                        if o != std::cmp::Ordering::Equal {
                            return o;
                        }
                    }
                    std::cmp::Ordering::Equal
                };
                let mut ord: Vec<usize> = (0..keys.len()).collect();
                ord.sort_by(|&a, &b| cmp(&keys[a], &keys[b]));
                let take = (n.max(0.0) as usize).min(ord.len());
                let mut chosen: Vec<usize> = ord[..take].to_vec();
                if take > 0 {
                    // ties with the last selected row are kept (TOPN semantics)
                    let last = &keys[ord[take - 1]];
                    chosen.extend(ord[take..].iter().copied().take_while(|&j| cmp(&keys[j], last) == std::cmp::Ordering::Equal));
                }
                chosen.sort_unstable();
                Ok(match src {
                    Tbl::Phys { table, idx } => Tbl::Phys { table, idx: chosen.iter().map(|&j| idx[j]).collect() },
                    Tbl::Virt { cols, rows } => Tbl::Virt { cols, rows: chosen.iter().map(|&j| rows[j].clone()).collect() },
                })
            }
            "RELATEDTABLE" => {
                let Some(Expr::Ident(t)) = args.first() else { return unsupported("RELATEDTABLE arg") };
                let tab = self.table(t)?;
                let c2 = self.transition(ctx, false);
                Ok(Tbl::Phys { table: tab.name.clone(), idx: self.visible_idx(&tab.name, &c2)? })
            }
            "CALCULATETABLE" => {
                let c2 = self.calculate_ctx(&args[1..], ctx, home, vars)?;
                self.table_expr(&args[0], &c2, home, vars)
            }
            f if crate::time::TIME_FNS.contains(&f) => {
                let ds = self.date_set(&Expr::Call { name: f.to_string(), args: args.to_vec() }, ctx, home, vars)?;
                let lin = Some((ds.table.to_lowercase(), ds.col.to_lowercase()));
                Ok(Tbl::Virt { cols: vec![(ds.col.clone(), lin)], rows: ds.dates.into_iter().map(|d| vec![Value::Date(d)]).collect() })
            }
            "ALLSELECTED" => {
                // as a table function it reads the whole selection the visual started from
                if args.is_empty() {
                    return unsupported("ALLSELECTED() needs an argument here");
                }
                let mut c2 = ctx.clone();
                self.restore_selected(&mut c2, None);
                c2.touch();
                if let [_] = args {
                    return self.table_call("VALUES", args, &c2, home, vars);
                }
                let fields: Vec<(String, String)> = args.iter().map(|a| self.resolve_col(a, home)).collect::<R<_>>()?;
                let cols = fields.iter().map(|(t, c)| (c.clone(), Some((t.to_lowercase(), c.to_lowercase())))).collect();
                Ok(Tbl::Virt { cols, rows: self.group_combos(&fields, &c2)? })
            }
            other => match self.window_table(other, args, ctx, home, vars)? {
                Some(t) => Ok(t),
                None => match self.table_call_more(other, args, ctx, home, vars)? {
                    Some(t) => Ok(t),
                    None => {
                        if let Some(definition) = self.udf(other) {
                            return self.call_udf(other, definition, args, ctx, home, vars, |body, cx, home, locals| {
                                self.table_expr(body, cx, home, locals)
                            });
                        }
                        let hint = if other == "FILTRO" { " Para filtrar una tabla, usa FILTER." } else { "" };
                        unsupported(format!("Función de tabla DAX desconocida o no admitida: {other}.{hint}"))
                    }
                },
            },
        }
    }

    /// Relationships that lead from `from` to `target` (lowercase), many side to one side.
    fn related_path(&self, from: &str, target: &str, ctx: &Ctx) -> Option<std::sync::Arc<Vec<usize>>> {
        let plain = ctx.userel.is_empty() && ctx.cross.is_empty();
        let key = (from.to_string(), target.to_string());
        if plain {
            if let Some(p) = self.paths.borrow().get(&key) {
                return p.clone();
            }
        }
        // breadth-first search over relationships in force
        let mut prev: HashMap<String, (String, usize)> = HashMap::new();
        let mut queue = std::collections::VecDeque::from([from.to_string()]);
        while let Some(cur) = queue.pop_front() {
            if cur == target {
                break;
            }
            for (i, r) in self.rels.iter().enumerate() {
                let next = r.to.0.to_lowercase();
                if r.from.0.to_lowercase() == cur && self.in_force(i, ctx) && next != from && !prev.contains_key(&next) {
                    prev.insert(next.clone(), (cur.clone(), i));
                    queue.push_back(next);
                }
            }
        }
        let path = prev.contains_key(target).then(|| {
            let (mut path, mut at) = (vec![], target.to_string());
            while at != from {
                let (p, i) = prev[&at].clone();
                path.push(i);
                at = p;
            }
            path.reverse();
            std::sync::Arc::new(path)
        });
        if plain {
            self.paths.borrow_mut().insert(key, path.clone());
        }
        path
    }

    /// Value of `target[col]` for a row of `from`, through many-to-one relationships; `None` without a path.
    pub(crate) fn related_from(&self, from: &str, row: usize, target: &str, col: &str, ctx: &Ctx) -> R<Option<Value>> {
        let Some(path) = self.related_path(from, &target.to_lowercase(), ctx) else { return Ok(None) };
        let mut row = row;
        for i in path.iter() {
            match self.rel_index(*i)?.one_row(row) {
                Some(n) => row = n,
                None => return Ok(Some(Value::Blank)),
            }
        }
        self.row_value(target, col, row).map(Some)
    }

    /// RELATED: follow many-to-one relationships from the current row's table to `target`.
    pub(crate) fn related(&self, target: &str, col: &str, ctx: &Ctx) -> R<Value> {
        let mut from_any = false;
        for r in ctx.rows.iter().rev() {
            if let RowCtx::Phys(from, row) = r {
                from_any = true;
                if let Some(v) = self.related_from(from, *row, target, col, ctx)? {
                    return Ok(v);
                }
            }
        }
        if from_any { unsupported(format!("RELATED: no path to {target}")) } else { unsupported("RELATED outside a row context") }
    }

    /// Una expresión por fila hecha solo de columnas de `table`, números y `+ - * /`: se calcula leyendo las
    /// columnas, sin montar un contexto de fila. `None` si la expresión pide algo más.
    pub(crate) fn batch<'a>(&'a self, e: &Expr, table: &str, ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> Option<Batch<'a>> {
        Some(match e {
            Expr::Column { table: t, col, level: None } if t.eq_ignore_ascii_case(table) => Batch::Column(self.table(table).ok()?.col(col)?),
            Expr::Num(_) => Batch::Fixed(self.eval(e, ctx, home, vars).ok()?),
            Expr::Binary { op, l, r } if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
                let (op, arithmetic): (&'static str, Arithmetic) = match op.as_str() {
                    "+" => ("+", |x, y| x + y),
                    "-" => ("-", |x, y| x - y),
                    "*" => ("*", |x, y| x * y),
                    _ => ("/", |x, y| x / y),
                };
                Batch::Op(op, arithmetic, Box::new(self.batch(l, table, ctx, home, vars)?), Box::new(self.batch(r, table, ctx, home, vars)?))
            }
            _ => return None,
        })
    }

    /// El mismo cálculo que `batch_value` cuando todo son números, sin montar un `Value` en cada paso. `None` pide el
    /// camino completo (blancos, fechas, textos, enteros).
    pub(crate) fn batch_number(batch: &Batch, row: usize) -> Option<f64> {
        match batch {
            Batch::Column(values) => number(values.get(row)?),
            Batch::Fixed(v) => number(v),
            Batch::Op(_, arithmetic, l, r) => Some(arithmetic(Self::batch_number(l, row)?, Self::batch_number(r, row)?)),
        }
    }

    pub(crate) fn batch_value(&self, batch: &Batch, row: usize) -> R<Value> {
        Ok(match batch {
            Batch::Column(values) => values.get(row).cloned().unwrap_or(Value::Blank),
            Batch::Fixed(v) => v.clone(),
            Batch::Op(op, arithmetic, l, r) => match (self.batch_value(l, row)?, self.batch_value(r, row)?) {
                // lo corriente, sin pasar por las reglas de blancos, fechas y enteros grandes de `binary`
                (Value::Num(x) | Value::Currency(x), Value::Num(y) | Value::Currency(y)) => Value::Num(arithmetic(x, y)),
                (a, b) => crate::binary(self, op, a, b)?,
            },
        })
    }

    /// Functions that need table values or a row context. Called from `call` for the names listed there.
    pub(crate) fn table_fn(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Value> {
        let ev = |i: usize| self.eval(&args[i], ctx, home, vars);
        match f {
            "COUNTROWS" => {
                // without arguments it counts the home table of the expression
                let own = Expr::Ident(home.to_string());
                let n = self.table_expr(args.first().unwrap_or(&own), ctx, home, vars)?.len();
                Ok(if n == 0 { Value::Blank } else { Value::Num(n as f64) })
            }
            "SUMX" | "AVERAGEX" | "MINX" | "MAXX" | "COUNTX" | "COUNTAX" => {
                let tbl = self.table_expr(&args[0], ctx, home, vars)?;
                let mut acc = Agg::for_function(f);
                // Desktop propagates this row conversion error past the outer IFERROR.
                let row_error = |e: Unsupported| {
                    if f == "SUMX" && e.0.strip_prefix('#') == Some(scalar::EMPTY_TEXT_TO_NUMBER) {
                        Unsupported(format!("#SUMX: {}", scalar::EMPTY_TEXT_TO_NUMBER))
                    } else {
                        e
                    }
                };
                match &tbl {
                    Tbl::Phys { table, idx } if let Some(batch) = self.batch(&args[1], table, ctx, home, vars) => {
                        for (n, &i) in idx.iter().enumerate() {
                            if n % 1024 == 0 {
                                eval_checkpoint()?;
                            }
                            let value = self.batch_value(&batch, i).map_err(row_error)?;
                            acc.add(self, &value);
                        }
                    }
                    _ => self.each_row(&tbl, ctx, |_, c| {
                        let value = self.eval(&args[1], c, home, vars).map_err(row_error)?;
                        acc.add(self, &value);
                        Ok(())
                    })?,
                }
                acc.finish(match f { "SUMX" => "SUM", "AVERAGEX" => "AVERAGE", "MINX" => "MIN", "MAXX" => "MAX", "COUNTX" => "COUNT", _ => "COUNTA" })
            }
            "RANKX" => {
                let tbl = self.table_expr(&args[0], ctx, home, vars)?;
                let mut keys = vec![];
                self.each_row(&tbl, ctx, |_, c| {
                    keys.push(self.eval(&args[1], c, home, vars)?);
                    Ok(())
                })?;
                let value = if args.len() > 2 && !omitted(&args[2]) { ev(2)? } else { ev(1)? };
                let asc = matches!(args.get(3), Some(Expr::Ident(o)) if o.eq_ignore_ascii_case("ASC")) || matches!(args.get(3), Some(Expr::Num(n)) if n != "0");
                // a blank ranks as 0 among numbers
                let zero = |v: &Value| if *v == Value::Blank && (value.is_number() || keys.iter().any(Value::is_number)) { Value::Num(0.0) } else { v.clone() };
                let mine = zero(&value);
                let before = if asc { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
                let better: Vec<Value> = keys.iter().map(zero).filter(|k| self.cmp_values(k, &mine) == before).collect();
                let dense = matches!(args.get(4), Some(Expr::Ident(o)) if o.eq_ignore_ascii_case("DENSE"));
                let n = if dense { better.iter().map(Value::key).collect::<HashSet<_>>().len() } else { better.len() };
                Ok(Value::Num((n + 1) as f64))
            }
            "RELATED" => match &args[0] {
                Expr::Column { table, col, .. } => self.related(&self.table(table)?.name.clone(), col, ctx),
                _ => unsupported("RELATED argument"),
            },
            "LOOKUPVALUE" => {
                let (rt, rc) = self.resolve_col(&args[0], home)?;
                let pairs = (args.len() - 1) / 2;
                let alt = if (args.len() - 1) % 2 == 1 { Some(ev(args.len() - 1)?) } else { None };
                let tab = self.table(&rt)?;
                let res = tab.col(&rc).ok_or_else(|| Unsupported("col".into()))?;
                let mut conds = vec![];
                for p in 0..pairs {
                    let (st, sc) = self.resolve_col(&args[1 + 2 * p], home)?;
                    if !st.eq_ignore_ascii_case(&rt) {
                        return unsupported("LOOKUPVALUE across tables");
                    }
                    let (col, v) = (tab.col(&sc).ok_or_else(|| Unsupported("col".into()))?, ev(2 + 2 * p)?);
                    if let Some(x) = col.iter().find(|x| **x != Value::Blank) {
                        scalar::check_comparable("LOOKUPVALUE", x, &v)?;
                    }
                    conds.push((col, v.key()));
                }
                let found: Vec<&Value> = (0..tab.rows()).filter(|&i| conds.iter().all(|(c, k)| c[i].key() == *k)).map(|i| &res[i]).collect();
                let distinct: HashSet<Key> = found.iter().map(|v| v.key()).collect();
                Ok(match (distinct.len(), alt) {
                    (1, _) => found[0].clone(),
                    (0, Some(a)) => a,
                    (0, None) => Value::Blank,
                    (_, Some(a)) => a,
                    _ => return Err(Unsupported("#LOOKUPVALUE found several different values".into())),
                })
            }
            "HASONEVALUE" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                Ok(Value::Bool(self.distinct_visible(&t, &c, ctx)?.len() == 1))
            }
            "ISFILTERED" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                Ok(Value::Bool(ctx.column_filtered(&(t.to_lowercase(), c.to_lowercase()))))
            }
            other => unsupported(format!("function {other}")),
        }
    }

    // ---------------------------------------------------------------- CALCULATE filter arguments

    /// Filter context of `CALCULATE(..., filters)`: the row contexts become filters, then the modifiers act (relationships first,
    /// ALL and family next) and the explicit filters, all of them evaluated in the original context, are applied together.
    pub(crate) fn calculate_ctx(&self, filters: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Ctx> {
        let mut c = self.transition(ctx, true);
        let mut replaced = HashSet::new();
        let stage = |e: &Expr| match e {
            Expr::Call { name, args } => match name.to_uppercase().as_str() {
                "USERELATIONSHIP" | "CROSSFILTER" => 0,
                "ALL" | "REMOVEFILTERS" | "ALLEXCEPT" | "ALLNOBLANKROW" | "ALLCROSSFILTERED" => 1,
                "ALLSELECTED" if args.iter().all(|a| matches!(a, Expr::Ident(_) | Expr::Column { .. })) => 1,
                _ => 2,
            },
            _ => 2,
        };
        for k in 0..3 {
            for a in filters.iter().filter(|a| stage(a) == k) {
                self.apply_filter(a, ctx, &mut c, home, vars, &mut replaced, false)?;
            }
        }
        Ok(c)
    }

    fn set_col_filter(&self, ctx: &mut Ctx, key: (String, String), allowed: HashSet<Key>, replaced: &mut HashSet<(String, String)>, keep: bool) {
        // arguments of one CALCULATE intersect with each other; KEEPFILTERS also intersects with the outer filter
        let again = replaced.contains(&key);
        if !keep && !again {
            if self.is_date_key(&key) {
                ctx.clear_table(&key.0, replaced);
            } else if !replaced.contains(&whole(&key.0)) {
                self.release(ctx, &key);
            }
        }
        let new = match ctx.filters.get(&key) {
            Some(old) if keep || again => old.intersection(&allowed).cloned().collect(),
            _ => allowed,
        };
        replaced.insert(key.clone());
        ctx.filters.insert(key, Rc::new(new));
    }

    /// Columns a predicate reads from the row it tests, i.e. outside aggregations, table functions and measures.
    fn predicate_cols(&self, e: &Expr, home: &str, out: &mut Vec<(String, String)>) {
        let mut add = |e: &Expr| {
            if let Ok((t, c)) = self.resolve_col(e, home) {
                if self.table(&t).is_ok_and(|x| x.col(&c).is_some()) && !out.iter().any(|(a, b)| a.eq_ignore_ascii_case(&t) && b.eq_ignore_ascii_case(&c)) {
                    out.push((t, c));
                }
            }
        };
        match e {
            Expr::Column { .. } => add(e),
            Expr::Bracket(n) if !self.measures.contains_key(&n.to_lowercase()) => add(e),
            Expr::Unary { e, .. } => self.predicate_cols(e, home, out),
            Expr::Binary { l, r, .. } | Expr::In { l, r } => {
                self.predicate_cols(l, home, out);
                self.predicate_cols(r, home, out);
            }
            Expr::Table(xs) | Expr::Tuple(xs) => xs.iter().for_each(|x| self.predicate_cols(x, home, out)),
            Expr::Call { name, args } => {
                let f = name.to_uppercase();
                const OWN_CONTEXT: &[&str] = &["SUM", "AVERAGE", "COUNT", "COUNTA", "COUNTBLANK", "DISTINCTCOUNT", "DISTINCTCOUNTNOBLANK", "APPROXIMATEDISTINCTCOUNT", "AVERAGEA", "MINA", "MAXA", "MEDIAN", "COUNTROWS", "CALCULATE", "SELECTEDVALUE", "HASONEVALUE", "HASONEFILTER", "ISFILTERED", "ISCROSSFILTERED", "ISINSCOPE", "ISEMPTY", "EARLIER", "EARLIEST", "LOOKUPVALUE", "RANKX", "CONCATENATEX", "TOTALYTD", "TOTALQTD", "TOTALMTD", "CONTAINS"];
                let aggregate = OWN_CONTEXT.contains(&f.as_str())
                    || (matches!(f.as_str(), "MIN" | "MAX") && args.len() == 1)
                    || (f.ends_with('X') && matches!(args.first(), Some(a) if self.is_table_expr(a, &Ctx::default())))
                    || self.is_table_fn(&f);
                if !aggregate {
                    args.iter().for_each(|x| self.predicate_cols(x, home, out));
                }
            }
            _ => {}
        }
    }

    /// Any TRUE/FALSE expression as a filter: the values (or combinations of values) of the columns it reads that make it true.
    fn apply_predicate(&self, e: &Expr, outer: &Ctx, ctx: &mut Ctx, home: &str, vars: &HashMap<String, Value>, replaced: &mut HashSet<(String, String)>, keep: bool) -> R<()> {
        let mut cols = vec![];
        self.predicate_cols(e, home, &mut cols);
        let Some((t0, c0)) = cols.first().cloned() else { return scalar::dax_err("A TRUE/FALSE filter expression must refer to a column.") };
        if cols.iter().any(|(t, _)| !t.eq_ignore_ascii_case(&t0)) {
            return scalar::dax_err("The True/False expression has columns of several tables; only columns of one table can be used in it.");
        }
        let column_first = |l: &Expr| matches!(l, Expr::Column { .. } | Expr::Bracket(_)) && self.resolve_col(l, home).is_ok_and(|(t, c)| t.eq_ignore_ascii_case(&t0) && c.eq_ignore_ascii_case(&c0));
        let reads_row = |r: &Expr| {
            let mut own = vec![];
            self.predicate_cols(r, home, &mut own);
            !own.is_empty()
        };
        let key = (t0.to_lowercase(), c0.to_lowercase());
        let allowed: Option<HashSet<Key>> = match e {
            // the usual shapes: the other side is evaluated once
            Expr::Binary { op, l, r } if COMPARISONS.contains(&op.as_str()) && column_first(l) && !reads_row(r) => {
                let lit = self.eval(r, outer, home, vars)?;
                let mut values = self.distinct_visible(&t0, &c0, &Ctx::default())?;
                if let Some(v) = values.iter().find(|v| **v != Value::Blank) {
                    scalar::check_comparable("", v, &lit)?;
                }
                if self.has_blank_member(&t0) {
                    values.push(Value::Blank);
                }
                Some(values.iter().filter(|v| compare(self, v, op, &lit)).map(Value::key).collect())
            }
            Expr::In { l, r } if column_first(l) && !reads_row(r) => {
                let (_, rows) = self.to_virt(self.table_expr(r, outer, home, vars)?)?;
                if let Some(v) = self.table(&t0)?.col(&c0).and_then(|c| c.iter().find(|v| **v != Value::Blank)) {
                    for x in rows.iter().filter_map(|r| r.first()) {
                        scalar::check_comparable("CONTAINSROW", x, v)?;
                    }
                }
                Some(rows.iter().filter_map(|r| r.first()).map(|v| v.key()).collect())
            }
            _ => None,
        };
        if let Some(allowed) = allowed {
            self.set_col_filter(ctx, key, allowed, replaced, keep);
            return Ok(());
        }
        let refs: Vec<Expr> = cols.iter().map(|(t, c)| Expr::Column { table: t.clone(), col: c.clone(), level: None }).collect();
        let all = self.table_call("ALL", &refs, outer, home, vars)?;
        let mut keep_row = vec![false; all.len()];
        self.each_row(&all, outer, |n, c| {
            keep_row[n] = scalar::to_bool(&self.eval(e, c, home, vars)?)?;
            Ok(())
        })?;
        let Tbl::Virt { cols, rows } = all else { return unsupported("predicate table") };
        let rows = rows.into_iter().zip(keep_row).filter(|(_, k)| *k).map(|(r, _)| r).collect();
        self.apply_table_filter(Tbl::Virt { cols, rows }, ctx, replaced, keep)
    }

    /// Apply one CALCULATE filter argument, evaluated in `outer`, to `ctx`. The context changes, so its cache identity is renewed.
    pub(crate) fn apply_filter(&self, a: &Expr, outer: &Ctx, ctx: &mut Ctx, home: &str, vars: &HashMap<String, Value>, replaced: &mut HashSet<(String, String)>, keep: bool) -> R<()> {
        let r = self.apply_filter_inner(a, outer, ctx, home, vars, replaced, keep);
        ctx.touch();
        r
    }

    fn apply_filter_inner(&self, a: &Expr, outer: &Ctx, ctx: &mut Ctx, home: &str, vars: &HashMap<String, Value>, replaced: &mut HashSet<(String, String)>, keep: bool) -> R<()> {
        let table = |e: &Expr| self.table_expr(e, outer, home, vars);
        let Expr::Call { name, args } = a else {
            // a bare table (or table variable) as a filter argument: its rows become a table filter
            return if self.is_table_expr(a, outer) || matches!(a, Expr::Var { .. }) || matches!(a, Expr::Ident(i) if !vars.contains_key(&i.to_lowercase())) {
                self.apply_table_filter(table(a)?, ctx, replaced, keep)
            } else {
                self.apply_predicate(a, outer, ctx, home, vars, replaced, keep)
            };
        };
        let up = name.to_uppercase();
        crate::dx::reject(&up, args)?;
        match up.as_str() {
            "KEEPFILTERS" if args.len() == 1 => self.apply_filter_inner(&args[0], outer, ctx, home, vars, replaced, true),
            "NONVISUAL" if args.len() == 1 => self.apply_filter_inner(&args[0], outer, ctx, home, vars, replaced, keep),
            "ALLCROSSFILTERED" => match args.first() {
                Some(Expr::Ident(t)) => self.all_cross_filtered(t, ctx),
                _ => crate::scalar::dax_err("ALLCROSSFILTERED needs a table"),
            },
            "ALL" | "REMOVEFILTERS" | "ALLNOBLANKROW" => {
                if args.is_empty() {
                    ctx.filters.clear();
                    ctx.rowsets.clear();
                    ctx.pins.clear();
                }
                for x in args {
                    match x {
                        Expr::Ident(t) => {
                            let tl = self.table(t)?.name.to_lowercase();
                            self.clear_expanded(ctx, &tl, &HashSet::new());
                        }
                        other => {
                            let (t, c) = self.resolve_col(other, home)?;
                            let key = (t.to_lowercase(), c.to_lowercase());
                            ctx.filters.remove(&key);
                            self.release(ctx, &key);
                        }
                    }
                }
                Ok(())
            }
            "ALLEXCEPT" => {
                let Some(Expr::Ident(t)) = args.first() else { return unsupported("ALLEXCEPT table") };
                let tl = self.table(t)?.name.to_lowercase();
                let except = args[1..].iter().map(|x| self.resolve_col(x, home).map(|(t, c)| (t.to_lowercase(), c.to_lowercase()))).collect::<R<HashSet<_>>>()?;
                self.clear_except(ctx, &tl, &except);
                Ok(())
            }
            // ALLSELECTED drops what the visual itself introduced (its group-by columns); the user's selection stays
            "ALLSELECTED" if args.iter().all(|a| matches!(a, Expr::Ident(_) | Expr::Column { .. })) => {
                let mut only = HashSet::new();
                for x in args {
                    match x {
                        Expr::Ident(t) => only.extend(self.expanded(&self.table(t)?.name.to_lowercase(), ctx).iter().map(|t| whole(t))),
                        other => {
                            let (t, c) = self.resolve_col(other, home)?;
                            only.insert((t.to_lowercase(), c.to_lowercase()));
                        }
                    }
                }
                self.restore_selected(ctx, (!args.is_empty()).then_some(&only));
                Ok(())
            }
            f if crate::time::TIME_FNS.contains(&f) => {
                let ds = self.date_set(a, outer, home, vars)?;
                let key = (ds.table.to_lowercase(), ds.col.to_lowercase());
                if self.is_date_table(&ds.table, &ds.col)? && !keep && !replaced.contains(&key) {
                    ctx.clear_table(&key.0, replaced);
                }
                self.set_col_filter(ctx, key, ds.dates.into_iter().map(Key::Date).collect(), replaced, keep);
                Ok(())
            }
            "USERELATIONSHIP" | "CROSSFILTER" if args.len() >= 2 => {
                let (a1, b1) = (self.resolve_col(&args[0], home)?, self.resolve_col(&args[1], home)?);
                let eq = |x: &(String, String), y: &(String, String)| x.0.eq_ignore_ascii_case(&y.0) && x.1.eq_ignore_ascii_case(&y.1);
                let Some(i) = self.rels.iter().position(|r| (eq(&r.from, &a1) && eq(&r.to, &b1)) || (eq(&r.from, &b1) && eq(&r.to, &a1))) else {
                    return unsupported(format!("{up}: no such relationship"));
                };
                if up == "USERELATIONSHIP" {
                    ctx.userel.push(i);
                } else {
                    let mode = match args.get(2) {
                        Some(Expr::Ident(m)) if m.eq_ignore_ascii_case("NONE") => Cross::None,
                        Some(Expr::Ident(m)) if m.eq_ignore_ascii_case("BOTH") => Cross::Both,
                        other => return unsupported(format!("CROSSFILTER mode {other:?}")),
                    };
                    ctx.cross.push((i, mode));
                }
                Ok(())
            }
            _ if self.is_table_expr(a, outer) => self.apply_table_filter(table(a)?, ctx, replaced, keep),
            _ => self.apply_predicate(a, outer, ctx, home, vars, replaced, keep),
        }
    }

    /// Put a set of rows in the context; a set already placed by the same CALCULATE (or kept by KEEPFILTERS) is intersected.
    fn add_rowset(&self, ctx: &mut Ctx, tl: &str, rows: Vec<u32>, cols: Option<Rc<HashSet<String>>>) {
        let set = match ctx.rowsets.get(tl) {
            Some(old) => {
                let cols = match (&old.cols, cols) {
                    (Some(a), Some(b)) => Some(Rc::new(a.union(&b).cloned().collect())),
                    _ => None,
                };
                RowSet { rows: std::sync::Arc::new(intersect(&old.rows, &rows)), cols }
            }
            None => RowSet { rows: std::sync::Arc::new(rows), cols },
        };
        ctx.rowsets.insert(tl.to_string(), set);
    }

    /// A table used as a filter: model-table rows replace the filters of the (expanded) table; a computed table filters its lineage columns.
    pub(crate) fn apply_table_filter(&self, tbl: Tbl, ctx: &mut Ctx, replaced: &mut HashSet<(String, String)>, keep: bool) -> R<()> {
        match tbl {
            Tbl::Phys { table, idx } => {
                let tab = self.table(&table)?;
                let tl = table.to_lowercase();
                if !keep {
                    self.clear_expanded(ctx, &tl, replaced);
                }
                let mut rows: Vec<u32> = idx.iter().map(|&i| i as u32).collect();
                rows.sort_unstable();
                rows.dedup();
                self.filter_expanded_rows(tab, &rows, ctx, replaced, &mut vec![tl.clone()])?;
                self.add_rowset(ctx, &tl, rows, None);
                replaced.insert(whole(&tl));
            }
            Tbl::Virt { cols, rows } => {
                for (k, (_, lin)) in cols.iter().enumerate() {
                    if let Some(key) = lin {
                        let allowed: HashSet<Key> = rows.iter().map(|r| r[k].key()).collect();
                        self.set_col_filter(ctx, key.clone(), allowed, replaced, keep);
                    }
                }
                // several columns of one model table: the tuples are correlated (engine-verified), so also restrict the table rows
                let lins: Vec<(usize, &(String, String))> = cols.iter().enumerate().filter_map(|(k, (_, l))| l.as_ref().map(|l| (k, l))).collect();
                let mut tables: Vec<&str> = lins.iter().map(|(_, l)| l.0.as_str()).collect();
                tables.dedup();
                for tl in tables {
                    let own: Vec<&(usize, &(String, String))> = lins.iter().filter(|(_, l)| l.0 == tl).collect();
                    let Ok(tab) = self.table(tl) else { continue };
                    if own.len() < 2 {
                        continue;
                    }
                    let Some(data) = own.iter().map(|(_, l)| tab.col(&l.1)).collect::<Option<Vec<_>>>() else { continue };
                    let tuples: HashSet<Vec<Key>> = rows.iter().map(|r| own.iter().map(|(k, _)| r[*k].key()).collect()).collect();
                    let n = tab.rows() as u32;
                    let blank = tuples.contains(&vec![Key::Blank; own.len()]) && self.has_blank_member(tl);
                    let kept: Vec<u32> = (0..n).filter(|i| tuples.contains(&data.iter().map(|c| c[*i as usize].key()).collect::<Vec<_>>())).chain(blank.then_some(n)).collect();
                    let names = own.iter().map(|(_, l)| l.1.clone()).collect();
                    self.add_rowset(ctx, tl, kept, Some(Rc::new(names)));
                }
                self.correlate_tables(&lins, &rows, ctx)?;
                ctx.touch();
            }
        }
        Ok(())
    }

    /// Combinations of columns of several tables (`FILTER(SUMMARIZE(Sales, Product[c], Customer[p]), ...)`) also restrict,
    /// row by row, the tables related to all of them.
    fn correlate_tables(&self, lins: &[(usize, &(String, String))], rows: &[Vec<Value>], ctx: &mut Ctx) -> R<()> {
        let mut sources: Vec<&str> = lins.iter().map(|(_, l)| l.0.as_str()).collect();
        sources.sort_unstable();
        sources.dedup();
        if sources.len() < 2 {
            return Ok(());
        }
        let tuples: HashSet<Vec<Key>> = rows.iter().map(|r| lins.iter().map(|(k, _)| r[*k].key()).collect()).collect();
        let distinct = |p: usize| tuples.iter().map(|t| &t[p]).collect::<HashSet<_>>().len();
        if tuples.len() == (0..lins.len()).map(distinct).product::<usize>() {
            return Ok(()); // every combination is there: the column filters say it all
        }
        for tab in &self.tables {
            let tl = tab.name.to_lowercase();
            if !sources.iter().all(|s| *s == tl || self.related_path(&tl, s, ctx).is_some()) {
                continue;
            }
            let mut kept = vec![];
            for i in 0..tab.rows() {
                if i % 1024 == 0 { eval_checkpoint()?; }
                let mut t = Vec::with_capacity(lins.len());
                for (_, (st, sc)) in lins {
                    t.push(if *st == tl { self.row_value(st, sc, i)?.key() } else { self.related_from(&tl, i, st, sc, ctx)?.unwrap_or(Value::Blank).key() });
                }
                if tuples.contains(&t) {
                    kept.push(i as u32);
                }
            }
            self.add_rowset(ctx, &tl, kept, Some(Rc::new(HashSet::new())));
        }
        Ok(())
    }

    /// Rows of a physical table also carry the rows they reference on the one side.
    fn filter_expanded_rows(&self, table: &Table, rows: &[u32], ctx: &mut Ctx, replaced: &mut HashSet<(String, String)>, path: &mut Vec<String>) -> R<()> {
        for (i, rel) in self.rels.iter().enumerate() {
            let target = rel.to.0.to_lowercase();
            if !rel.from.0.eq_ignore_ascii_case(&table.name) || path.contains(&target) || !self.in_force(i, ctx) {
                continue;
            }
            let (one, index) = (self.table(&target)?, self.rel_index(i)?);
            // the last slot is the blank row of unmatched keys
            let mut related = vec![false; one.rows() + 1];
            for (n, &row) in rows.iter().enumerate() {
                if n % 1024 == 0 { eval_checkpoint()?; }
                related[index.one_row(row as usize).unwrap_or(one.rows())] = true;
            }
            let kept: Vec<u32> = related.iter().enumerate().filter(|(_, k)| **k).map(|(r, _)| r as u32).collect();
            path.push(target.clone());
            self.filter_expanded_rows(one, &kept, ctx, replaced, path)?;
            path.pop();
            self.add_rowset(ctx, &target, kept, None);
            replaced.insert(whole(&target));
        }
        Ok(())
    }
}

/// Running aggregation of one column or iterator expression.
#[derive(Default)]
pub(crate) struct Agg {
    rows: usize,
    count: usize,
    counta: usize,
    numbers: usize,
    sum: f64,
    integer_sum: i128,
    has_int: bool,
    has_fraction: bool,
    dates: bool,
    text: bool,
    bools: bool,
    min: Option<Value>,
    max: Option<Value>,
    /// Quien solo va a sumar o contar no paga la comparación de mínimo y máximo en cada fila.
    no_extremes: bool,
}

impl Agg {
    /// La agregación que va a terminar en `finish(f)` o en la función iteradora `f`.
    pub fn for_function(f: &str) -> Self {
        Agg { no_extremes: !matches!(f, "MIN" | "MAX" | "MINX" | "MAXX"), ..Agg::default() }
    }

    /// `add` de un número que no es entero de tipo, para sumas (sin mínimo ni máximo).
    #[inline]
    pub(crate) fn add_number(&mut self, n: f64) {
        debug_assert!(self.no_extremes);
        self.rows += 1;
        self.counta += 1;
        self.count += 1;
        self.numbers += 1;
        self.sum += n;
        // la suma entera solo se usa si ningún valor tiene decimales
        if !self.has_fraction {
            match Value::Num(n).as_integer() {
                Some(n) => self.integer_sum += i128::from(n),
                None => self.has_fraction = true,
            }
        }
    }

    pub fn add(&mut self, model: &Model, v: &Value) {
        self.rows += 1;
        if *v == Value::Blank {
            return;
        }
        self.counta += 1;
        match v {
            Value::Int(n) => {
                self.sum += *n as f64;
                self.integer_sum += i128::from(*n);
                self.has_int = true;
                self.numbers += 1;
            }
            Value::Num(n) | Value::Currency(n) => {
                if let Some(n) = v.as_integer() {
                    self.integer_sum += i128::from(n);
                } else {
                    self.has_fraction = true;
                }
                self.sum += n;
                self.numbers += 1;
            }
            Value::Date(d) => {
                self.sum += more::date_serial(*d);
                self.numbers += 1;
                self.dates = true;
            }
            Value::Str(_) => self.text = true,
            Value::Bool(_) => self.bools = true,
            _ => {}
        }
        self.count += !matches!(v, Value::Bool(_)) as usize;
        if self.no_extremes {
            return;
        }
        if self.min.as_ref().is_none_or(|m| model.cmp_values(v, m) == std::cmp::Ordering::Less) {
            self.min = Some(v.clone());
        }
        if self.max.as_ref().is_none_or(|m| model.cmp_values(v, m) == std::cmp::Ordering::Greater) {
            self.max = Some(v.clone());
        }
    }

    pub fn finish(self, f: &str) -> R<Value> {
        let count = |n: usize| if n == 0 { Value::Blank } else { Value::Num(n as f64) };
        if self.bools && f != "COUNTA" {
            return scalar::dax_err(&format!("The function {f} cannot work with values of type Boolean."));
        }
        Ok(match f {
            "SUM" | "AVERAGE" if self.text => return scalar::dax_err(&format!("The function {f} cannot work with values of type String.")),
            "SUM" | "AVERAGE" if self.numbers == 0 => Value::Blank,
            // la suma de fechas es una fecha (como mucho, 31/12/9999); su media, un numero
            "SUM" if self.dates => Value::Date((scalar::OLE_EPOCH + (self.sum * 86400.0).round() as i64).min(253_402_300_799)),
            "SUM" if self.has_int && !self.has_fraction => i64::try_from(self.integer_sum).map_or(Value::Num(self.integer_sum as f64), Value::int),
            "SUM" => Value::Num(self.sum),
            "AVERAGE" => Value::Num(self.sum / self.numbers as f64),
            "MIN" => self.min.unwrap_or(Value::Blank),
            "MAX" => self.max.unwrap_or(Value::Blank),
            "COUNT" => count(self.count),
            "COUNTA" => count(self.counta),
            _ => return unsupported(f),
        })
    }
}

/// Compare base letters first (R100). Use lowercase text as a deterministic
/// tiebreaker for strings that differ only by accents, whose order in Desktop is unverified.
fn cmp_text(a: &str, b: &str) -> std::cmp::Ordering {
    use icu_normalizer::DecomposingNormalizer;
    use icu_properties::props::{GeneralCategory, GeneralCategoryGroup};
    use icu_properties::CodePointMapData;

    let a = a.to_lowercase();
    let b = b.to_lowercase();
    let normalizer = DecomposingNormalizer::new_nfd();
    let categories = CodePointMapData::<GeneralCategory>::new();
    let primary = |c: char| {
        if GeneralCategoryGroup::Mark.contains(categories.get(c)) {
            return None;
        }
        let group = if c.is_alphabetic() {
            2
        } else if c.is_numeric() {
            1
        } else {
            0
        };
        Some((group, c))
    };
    normalizer
        .normalize_iter(a.chars())
        .filter_map(primary)
        .cmp(normalizer.normalize_iter(b.chars()).filter_map(primary))
        .then_with(|| a.cmp(&b))
}

#[cfg(windows)]
fn cmp_spanish_text(culture: &str, a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering::{Equal, Greater, Less};
    use std::ptr::null;
    use windows_sys::Win32::Globalization::{
        CompareStringEx, CSTR_EQUAL, CSTR_GREATER_THAN, CSTR_LESS_THAN, NORM_IGNORECASE,
    };

    let culture: Vec<u16> = culture.encode_utf16().chain([0]).collect();
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    let a_len = i32::try_from(a.len()).ok()?;
    let b_len = i32::try_from(b.len()).ok()?;
    // The locale is NUL-terminated and both text buffers have explicit lengths.
    let result = unsafe {
        CompareStringEx(
            culture.as_ptr(), NORM_IGNORECASE, a.as_ptr(), a_len, b.as_ptr(), b_len,
            null(), null(), 0,
        )
    };
    match result {
        CSTR_LESS_THAN => Some(Less),
        CSTR_GREATER_THAN => Some(Greater),
        CSTR_EQUAL => Some(Equal),
        _ => None,
    }
}

impl Model {
    pub(crate) fn cmp_values(&self, a: &Value, b: &Value) -> std::cmp::Ordering {
        #[cfg(windows)]
        if let (Value::Str(x), Value::Str(y)) = (a, b) {
            if let Some(culture) = self.info_meta["_culture"].as_str() {
                // R112 measured a Spanish model. Other cultures still use R100.
                let language = culture.split(['-', '_']).next().unwrap_or_default();
                if language.eq_ignore_ascii_case("es") {
                    if let Some(ordering) = cmp_spanish_text(culture, x, y) {
                        return ordering;
                    }
                }
            }
        }
        cmp_values(a, b)
    }
}

pub fn cmp_values(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (a, b) if a.is_number() && b.is_number() => a.numeric_cmp(b).unwrap_or(Equal),
        (Value::Str(x), Value::Str(y)) => cmp_text(x, y),
        (Value::Date(x), Value::Date(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Blank, Value::Blank) => Equal,
        (Value::Blank, _) => Less,
        (_, Value::Blank) => Greater,
        _ => Equal,
    }
}

#[test]
fn errores_de_columna_y_funcion_de_tabla() {
    let model = Model::from_case(&serde_json::json!({
        "tables": {"Ventas": {"columns": [{"name": "Cantidad", "values": [1]}]}}, "relationships": [], "measures": {}
    })).unwrap();
    let missing = dax_parser::parse("Ventas[NoExiste]").unwrap();
    let column = dax_parser::parse("Ventas[Cantidad]").unwrap();
    let filter = dax_parser::parse("FILTRO(Ventas, TRUE())").unwrap();
    let ctx = Ctx::default();
    assert_eq!(model.eval_scalar(&missing, &ctx).unwrap_err().0, "No existe la columna o medida Ventas[NoExiste].");
    assert_eq!(model.eval_scalar(&column, &ctx).unwrap_err().0, "Ventas[Cantidad] necesita un contexto de fila o una agregación.");
    assert_eq!(model.eval_table(&filter, &ctx).unwrap_err().0, "Función de tabla DAX desconocida o no admitida: FILTRO. Para filtrar una tabla, usa FILTER.");
}
