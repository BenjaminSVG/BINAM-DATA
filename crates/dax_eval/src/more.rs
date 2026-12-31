//! More table functions (CROSSJOIN, GENERATE, EXCEPT, INTERSECT, DATATABLE, SUMMARIZE, SUMMARIZECOLUMNS, GROUPBY, FIRST/LASTNONBLANK)
//! and scalar functions that need tables (statistics, CONCATENATEX, CONTAINS, ISEMPTY, EARLIER...). Engine-verified through oracle/model_cases2.py.

use super::*;
use crate::scalar::{dax_err, OLE_EPOCH};
use crate::context::{RowHit, RowSet};
use crate::tables::{Lineage, Tbl};
use std::rc::Rc;

pub(crate) const MORE_TABLE_FNS: &[&str] = &[
    "ADDMISSINGITEMS", "FILTERS", "CALENDARAUTO", "SAMPLE", "CROSSJOIN", "GENERATE", "GENERATEALL", "EXCEPT", "INTERSECT", "DATATABLE", "SUMMARIZE", "SUMMARIZECOLUMNS", "GROUPBY", "CURRENTGROUP", "FIRSTNONBLANK", "LASTNONBLANK", "ALLNOBLANKROW", "ALLEXCEPT",
];

fn is_col(e: &Expr) -> bool {
    matches!(e, Expr::Column { .. })
}

fn key_of(r: &[Value]) -> Vec<Key> {
    r.iter().map(|v| v.key()).collect()
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Proposed cap, not measured against Desktop. High enough that two-dimension visuals of normal reports fit.
pub(crate) const MAX_COMBOS: usize = 2_000_000;

pub(crate) fn too_many_group_combos<T>() -> R<T> {
    unsupported("Demasiadas combinaciones de grupos (más de 2 000 000). Agrupa por menos columnas o filtra antes.")
}

impl Model {
    fn name_of(&self, args: &[Expr], home: &str) -> R<Value> {
        if args.len() > 3 {
            return unsupported("NAMEOF admite hasta tres argumentos");
        }
        let option = |i, default: &str| match args.get(i) {
            None => Ok(default.to_owned()),
            Some(Expr::Ident(n)) if n.is_empty() => Ok(default.to_owned()),
            Some(Expr::Ident(n)) => Ok(n.to_ascii_uppercase()),
            _ => unsupported("NAMEOF requiere una opción literal"),
        };
        let component = option(1, "FULL")?;
        let escape = option(2, "ESCAPED")?;
        let render = |name: &str, table: bool| {
            if escape == "UNESCAPED" || (escape == "MINIMALLYESCAPED"
                && !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'))
            {
                name.to_owned()
            } else if table {
                format!("'{}'", name.replace('\'', "''"))
            } else {
                format!("[{}]", name.replace(']', "]]"))
            }
        };
        if !matches!(escape.as_str(), "ESCAPED" | "UNESCAPED" | "MINIMALLYESCAPED") {
            return unsupported("NAMEOF recibió una opción de escapado desconocida");
        }
        let (table, field, level) = match &args[0] {
            Expr::Ident(n) => (self.table(n)?, None, None),
            Expr::Column { table, col, level } => (self.table(table)?, Some(col), level.as_deref()),
            Expr::Bracket(n) => {
                let key = n.to_lowercase();
                let table = self.measures.get(&key).map_or(home, |(t, _)| t.as_str());
                (self.table(table)?, Some(n), None)
            }
            _ => return unsupported("NAMEOF requiere una referencia del modelo"),
        };
        let field = field.map(|n| {
            let key = n.to_lowercase();
            let measure = self.measures.get(&key).is_some_and(|(t, _)| t.to_lowercase() == table.name.to_lowercase());
            let column = table.cols.iter().find(|(c, _)| c.to_lowercase() == key);
            if (matches!(&args[0], Expr::Bracket(_)) && measure) || (column.is_none() && measure) {
                Ok(("MEASURE", self.measure_names.get(&key).unwrap_or(n).as_str()))
            } else {
                column.map(|(c, _)| ("COLUMN", c.as_str()))
                    .ok_or_else(|| Unsupported(format!("NAMEOF no encuentra el campo [{n}]")))
            }
        }).transpose()?;
        let result = match (component.as_str(), field) {
            ("FULL" | "SELF" | "TABLE", None) | ("TABLE" | "PARENT", Some(_)) => render(&table.name, true),
            ("FULL", Some(_)) if escape == "UNESCAPED" => {
                return unsupported("NAMEOF no admite UNESCAPED para un nombre con tabla y campo");
            }
            ("FULL", Some((_, name))) => {
                let mut full = format!("{}[{}]", render(&table.name, true), name.replace(']', "]]"));
                if let Some(level) = level {
                    full.push('.');
                    full.push_str(&format!("[{}]", level.replace(']', "]]")));
                }
                full
            }
            ("SELF", Some((_, name))) => render(name, false),
            (kind, Some((field_kind, name))) if kind == field_kind => render(name, false),
            _ => return unsupported("El componente solicitado no corresponde al objeto de NAMEOF"),
        };
        Ok(Value::Str(result.into()))
    }

    /// Value of a group-by column for a row of a model table: own column, or a related column through relationships.
    pub(crate) fn group_value(&self, table: &str, row: usize, e: &Expr, ctx: &Ctx) -> R<Value> {
        let Expr::Column { table: t2, col, .. } = e else { return unsupported("group column expected") };
        let tl = table.to_lowercase();
        if t2.eq_ignore_ascii_case(table) {
            return self.row_value(table, col, row);
        }
        match self.related_from(&tl, row, t2, col, ctx)? {
            Some(v) => Ok(v),
            None => unsupported(format!("RELATED: no path to {t2}")),
        }
    }

    /// Rows of `groups` (columns) that exist: tuples per source table, crossed across tables (auto-exists), under `ctx`.
    /// Fails above MAX_COMBOS: a partial result would look complete.
    pub(crate) fn group_combos(&self, groups: &[(String, String)], ctx: &Ctx) -> R<Vec<Vec<Value>>> {
        self.group_combos_or(groups, ctx, || Ok(None))
    }

    pub(crate) fn group_combos_or(
        &self,
        groups: &[(String, String)],
        ctx: &Ctx,
        on_limit: impl FnOnce() -> R<Option<Vec<Vec<Value>>>>,
    ) -> R<Vec<Vec<Value>>> {
        let mut per_table: Vec<(Vec<usize>, Vec<Vec<Value>>)> = vec![];
        let mut order: Vec<String> = vec![];
        for (i, (t, _)) in groups.iter().enumerate() {
            let tl = t.to_lowercase();
            if !order.contains(&tl) {
                order.push(tl.clone());
                per_table.push((vec![], vec![]));
            }
            per_table[order.iter().position(|x| *x == tl).unwrap()].0.push(i);
        }
        for (k, tl) in order.iter().enumerate() {
            let idxs = per_table[k].0.clone();
            let tab = self.table(tl)?;
            let cols: Vec<&Vec<Value>> = idxs.iter().map(|&i| tab.col(&groups[i].1).ok_or_else(|| Unsupported(format!("column {}", groups[i].1)))).collect::<R<_>>()?;
            let rows = if let [i] = idxs[..] {
                self.distinct_visible(&tab.name, &groups[i].1, ctx)?.into_iter().map(|v| vec![v]).collect()
            } else {
                let dicts: Vec<_> = idxs.iter().zip(&cols).map(|(&i, c)| self.dict(tl, &groups[i].1.to_lowercase(), c)).collect();
                let visible = self.rows_in(&tab.name, ctx)?;
                let mut seen: HashSet<Vec<u32>> = HashSet::new();
                let mut rows: Vec<Vec<Value>> = vec![];
                let mut take = |r: usize| -> R<()> {
                    if r % 1024 == 0 { eval_checkpoint()?; }
                    if seen.insert(dicts.iter().map(|d| d.codes[r]).collect()) {
                        rows.push(cols.iter().map(|c| c[r].clone()).collect());
                    }
                    Ok(())
                };
                match visible {
                    None => (0..tab.rows()).try_for_each(&mut take)?,
                    Some(v) => v.iter().try_for_each(|r| take(*r as usize))?,
                }
                rows
            };
            let mut rows: Vec<Vec<Value>> = rows;
            // rows with unmatched keys group under the blank member
            if self.shows_blank(&tab.name, ctx) && !rows.iter().any(|r| r.iter().all(|v| *v == Value::Blank)) {
                rows.push(vec![Value::Blank; idxs.len()]);
            }
            per_table[k].1 = rows;
        }
        let count = per_table.iter().fold(1usize, |count, (_, rows)| count.saturating_mul(rows.len()));
        if count > MAX_COMBOS {
            return match on_limit()? {
                Some(rows) => Ok(rows),
                None => too_many_group_combos(),
            };
        }
        if count == 0 {
            return Ok(vec![]);
        }
        // cross product of the per-table tuples, back in the order the columns were written
        let mut acc: Vec<Vec<(usize, Value)>> = vec![vec![]];
        for (idxs, rows) in &per_table {
            acc = acc.into_iter().flat_map(|p| rows.iter().map(move |r| p.iter().cloned().chain(idxs.iter().copied().zip(r.iter().cloned())).collect::<Vec<_>>()))
                .enumerate().map(|(i, p)| {
                    if i % 1024 == 0 { eval_checkpoint()?; }
                    Ok(p)
                }).collect::<R<_>>()?;
        }
        Ok(acc
            .into_iter()
            .map(|mut p| {
                p.sort_by_key(|x| x.0);
                p.into_iter().map(|x| x.1).collect()
            })
            .collect())
    }

    pub(crate) fn with_group_filters(&self, ctx: &Ctx, groups: &[(String, String)], vals: &[Value]) -> R<Ctx> {
        let mut c = ctx.clone();
        for ((t, col), v) in groups.iter().zip(vals) {
            c = c.grouped(&self.table(t)?.name, col, v);
        }
        Ok(c)
    }

    pub(crate) fn table_call_more(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Tbl>> {
        if matches!(f, "SUMMARIZE" | "SUMMARIZECOLUMNS") {
            if let Some(t) = self.rollup_table(f, args, ctx, home, vars)? {
                return Ok(Some(t));
            }
        }
        Ok(Some(match f {
            "ALLNOBLANKROW" => match self.table_expr(&Expr::Call { name: "ALL".into(), args: args.to_vec() }, ctx, home, vars)? {
                Tbl::Phys { table, mut idx } => {
                    let n = self.table(&table)?.rows();
                    idx.retain(|&i| i < n);
                    Tbl::Phys { table, idx }
                }
                other => other,
            },
            "ALLEXCEPT" => {
                let Some(Expr::Ident(t)) = args.first() else { return unsupported("ALLEXCEPT table") };
                let tab = self.table(t)?;
                let tl = tab.name.to_lowercase();
                let except = args[1..].iter().map(|x| self.resolve_col(x, home).map(|(t, c)| (t.to_lowercase(), c.to_lowercase()))).collect::<R<HashSet<_>>>()?;
                let mut c2 = ctx.clone();
                self.clear_except(&mut c2, &tl, &except);
                c2.touch();
                Tbl::Phys { table: tab.name.clone(), idx: self.visible_idx(&tab.name, &c2)? }
            }
            "CROSSJOIN" => {
                let mut cols = vec![];
                let mut rows: Vec<Vec<Value>> = vec![vec![]];
                for a in args {
                    let (c, r) = self.to_virt(self.table_expr(a, ctx, home, vars)?)?;
                    cols.extend(c);
                    rows = rows.into_iter().flat_map(|p| r.iter().map(move |x| p.iter().cloned().chain(x.iter().cloned()).collect::<Vec<_>>())).enumerate().map(|(i, row)| {
                        if i % 1024 == 0 { eval_checkpoint()?; }
                        Ok(row)
                    }).collect::<R<_>>()?;
                }
                Tbl::Virt { cols, rows }
            }
            "GENERATE" | "GENERATEALL" => {
                let (c1, r1) = self.to_virt(self.table_expr(&args[0], ctx, home, vars)?)?;
                let src = Tbl::Virt { cols: c1.clone(), rows: r1.clone() };
                let mut c2: Option<Vec<(String, Lineage)>> = None;
                let mut out: Vec<Vec<Value>> = vec![];
                let mut pending_blank: Vec<usize> = vec![];
                self.each_row(&src, ctx, |n, c| {
                    let (cc, rr) = self.to_virt(self.table_expr(&args[1], c, home, vars)?)?;
                    if c2.is_none() {
                        c2 = Some(cc);
                    }
                    if rr.is_empty() {
                        pending_blank.push(out.len());
                        if f == "GENERATEALL" {
                            out.push(r1[n].clone());
                        }
                    }
                    for x in rr {
                        if out.len() % 1024 == 0 { eval_checkpoint()?; }
                        out.push(r1[n].iter().cloned().chain(x).collect());
                    }
                    Ok(())
                })?;
                let c2 = c2.unwrap_or_default();
                let width = c1.len() + c2.len();
                for r in &mut out {
                    r.resize(width, Value::Blank);
                }
                Tbl::Virt { cols: c1.into_iter().chain(c2).collect(), rows: out }
            }
            "EXCEPT" | "INTERSECT" => {
                let (c, r1) = self.to_virt(self.table_expr(&args[0], ctx, home, vars)?)?;
                let (_, r2) = self.to_virt(self.table_expr(&args[1], ctx, home, vars)?)?;
                let set: HashSet<Vec<Key>> = r2.iter().map(|r| key_of(r)).collect();
                let want = f == "INTERSECT";
                Tbl::Virt { cols: c, rows: r1.into_iter().filter(|r| set.contains(&key_of(r)) == want).collect() }
            }
            "DATATABLE" => {
                let Some(Expr::Table(items)) = args.last() else { return unsupported("DATATABLE data") };
                if items.is_empty() {
                    return dax_err("The tuple at index '1' from the table definition of the DATATABLE function appears to be incorrect; the tuples must be a list of values, enclosed within '{' and '}'.");
                }
                let mut cols = vec![];
                let mut types = vec![];
                for p in args[..args.len() - 1].chunks(2) {
                    let (Expr::Str(n), Some(Expr::Ident(t))) = (&p[0], p.get(1)) else { return unsupported("DATATABLE columns") };
                    cols.push((n.clone(), None));
                    types.push(t.to_uppercase());
                }
                let mut rows = vec![];
                for it in items {
                    let cells: &[Expr] = match it {
                        Expr::Table(c) | Expr::Tuple(c) => c,
                        other => std::slice::from_ref(other),
                    };
                    let mut row = vec![];
                    for (c, t) in cells.iter().zip(&types) {
                        let v = self.eval(c, ctx, home, vars)?;
                        row.push(match (t.as_str(), v) {
                            ("DATETIME", Value::Str(s)) => match parse_iso(&s).or_else(|| scalar::parse_fecha(&s, scalar::loc())) {
                                Some(d) => Value::Date(d),
                                None => return scalar::dax_err(&format!("Cannot convert value '{s}' of type Text to type Date.")),
                            },
                            ("INTEGER", Value::Num(n) | Value::Currency(n)) => Value::Num(n.trunc()),
                            (_, v) => v,
                        });
                    }
                    rows.push(row);
                }
                Tbl::Virt { cols, rows }
            }
            "FIRSTNONBLANK" | "LASTNONBLANK" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                // como en las funciones de fecha, la columna se lee con la fila actual como filtro (medido, tests/tienda)
                let moved = (ctx.rows.len() > ctx.done).then(|| self.transition(ctx, true));
                let ctx = moved.as_ref().unwrap_or(ctx);
                let mut vals = self.distinct_visible(&t, &c, ctx)?;
                vals.retain(|v| *v != Value::Blank);
                vals.sort_by(|a, b| self.cmp_values(a, b));
                if f == "LASTNONBLANK" {
                    vals.reverse();
                }
                let lin = Some((t.to_lowercase(), c.to_lowercase()));
                let src = Tbl::Virt { cols: vec![(c.clone(), lin.clone())], rows: vals.iter().map(|v| vec![v.clone()]).collect() };
                let mut pick = None;
                let mut n_seen = 0;
                self.each_row(&src, ctx, |n, cx| {
                    n_seen = n + 1;
                    if pick.is_none() && self.eval(&args[1], cx, home, vars)? != Value::Blank {
                        pick = Some(n);
                    }
                    Ok(())
                })?;
                Tbl::Virt { cols: vec![(c, lin)], rows: pick.into_iter().map(|n| vec![vals[n].clone()]).collect() }
            }
            "CURRENTGROUP" => match &ctx.group {
                Some(g) => (**g).clone(),
                None => return unsupported("CURRENTGROUP outside GROUPBY"),
            },
            "SUMMARIZE" => {
                let src = self.table_expr(&args[0], ctx, home, vars)?;
                let Tbl::Phys { table, idx } = &src else {
                    // computed source: distinct combinations of the named columns (no extension columns)
                    let Tbl::Virt { cols: vc, rows: vr } = &src else { unreachable!() };
                    let n_g = args[1..].iter().take_while(|a| matches!(a, Expr::Column { .. } | Expr::Bracket(_))).count();
                    if n_g + 1 != args.len() {
                        return unsupported("SUMMARIZE over a computed table");
                    }
                    let mut pos = vec![];
                    for g in &args[1..] {
                        let want = self.resolve_col(g, home).ok().map(|(t, c)| (t.to_lowercase(), c.to_lowercase()));
                        let name = match g { Expr::Column { col, .. } => col.clone(), Expr::Bracket(b) => b.clone(), _ => unreachable!() };
                        let p = vc.iter().position(|(n, l)| l.is_some() && *l == want && n.eq_ignore_ascii_case(&name)).or_else(|| vc.iter().position(|(n, _)| n.eq_ignore_ascii_case(&name)));
                        pos.push(p.ok_or_else(|| Unsupported(format!("column {name}")))?);
                    }
                    let mut seen = HashSet::new();
                    let rows: Vec<Vec<Value>> = vr.iter().map(|r| pos.iter().map(|&p| r[p].clone()).collect::<Vec<_>>()).filter(|r| seen.insert(key_of(r))).collect();
                    return Ok(Some(Tbl::Virt { cols: pos.iter().map(|&p| vc[p].clone()).collect(), rows }));
                };
                let n_groups = args[1..].iter().take_while(|a| is_col(a)).count();
                let gexprs = &args[1..1 + n_groups];
                let mut seen = HashSet::new();
                let mut combos: Vec<Vec<Value>> = vec![];
                let mut members: HashMap<Vec<Key>, Vec<usize>> = HashMap::new();
                for (n, &i) in idx.iter().enumerate() {
                    if n % 1024 == 0 { eval_checkpoint()?; }
                    let row = gexprs.iter().map(|g| self.group_value(table, i, g, ctx)).collect::<R<Vec<_>>>()?;
                    members.entry(key_of(&row)).or_default().push(i);
                    if seen.insert(key_of(&row)) {
                        combos.push(row);
                    }
                }
                let groups: Vec<(String, String)> = gexprs.iter().map(|g| self.resolve_col(g, home)).collect::<R<_>>()?;
                let mut cols: Vec<(String, Lineage)> = groups.iter().map(|(t, c)| (c.clone(), Some((t.to_lowercase(), c.to_lowercase())))).collect();
                let ext: Vec<(&String, &Expr)> = args[1 + n_groups..].chunks(2).filter_map(|p| if let (Expr::Str(n), Some(e)) = (&p[0], p.get(1)) { Some((n, e)) } else { None }).collect();
                for (n, _) in &ext {
                    cols.push(((*n).clone(), None));
                }
                let mut rows = vec![];
                let tl = table.to_lowercase();
                for combo in combos {
                    eval_checkpoint()?;
                    let mut c2 = self.with_group_filters(ctx, &groups, &combo)?;
                    // engine-verified: the extension columns aggregate the group's own source rows, so ALL(group column) inside them cannot widen the group
                    let mut own: Vec<u32> = members.get(&key_of(&combo)).map_or(vec![], |v| v.iter().map(|&i| i as u32).collect());
                    own.sort_unstable();
                    c2.rowsets.insert(tl.clone(), RowSet { rows: std::sync::Arc::new(own), cols: Some(Rc::new(HashSet::new())) });
                    c2.touch();
                    let mut row = combo;
                    for (_, e) in &ext {
                        row.push(self.eval(e, &c2, home, vars)?);
                    }
                    rows.push(row);
                }
                Tbl::Virt { cols, rows }
            }
            "SUMMARIZECOLUMNS" => {
                let n_groups = args.iter().take_while(|a| is_col(a)).count();
                let groups: Vec<(String, String)> = args[..n_groups].iter().map(|g| self.resolve_col(g, home)).collect::<R<_>>()?;
                let rest = &args[n_groups..];
                let n_filters = rest.iter().take_while(|a| !matches!(a, Expr::Str(_))).count();
                let mut c2 = ctx.clone();
                let mut replaced = HashSet::new();
                for (fi, fl) in rest[..n_filters].iter().enumerate() {
                    if matches!(fl, Expr::Binary { .. } | Expr::In { .. }) {
                        return dax_err(&format!("The SUMMARIZECOLUMNS function expects a table expression for argument '{}', but a string or numeric expression was used.", n_groups + fi + 1));
                    }
                    if let Expr::Call { name, args: nv } = fl {
                        if name.eq_ignore_ascii_case("NONVISUAL") && nv.len() == 1 {
                            self.check_nonvisual(&nv[0], &groups, home)?;
                        }
                    }
                    self.apply_filter(fl, ctx, &mut c2, home, vars, &mut replaced, false)?;
                }
                let ext: Vec<(&String, &Expr)> = rest[n_filters..].chunks(2).filter_map(|p| if let (Expr::Str(n), Some(e)) = (&p[0], p.get(1)) { Some((n, e)) } else { None }).collect();
                let combos = if groups.is_empty() { vec![vec![]] } else { self.group_combos(&groups, &c2)? };
                let mut cols: Vec<(String, Lineage)> = groups.iter().map(|(t, c)| (c.clone(), Some((t.to_lowercase(), c.to_lowercase())))).collect();
                cols.extend(ext.iter().map(|(n, _)| ((*n).clone(), None)));
                let mut rows = vec![];
                for combo in combos {
                    eval_checkpoint()?;
                    let c3 = self.with_group_filters(&c2, &groups, &combo)?;
                    let mut row = combo;
                    let mut counted = vec![];
                    for (_, e) in &ext {
                        let (e, ign) = crate::extra::unignore(e);
                        counted.push(!ign);
                        row.push(self.eval(e, &c3, home, vars)?);
                    }
                    // IGNORE'd extensions do not keep an otherwise empty row alive
                    if !counted.contains(&true) || row[groups.len()..].iter().zip(&counted).any(|(v, c)| *c && *v != Value::Blank) {
                        rows.push(row);
                    }
                }
                Tbl::Virt { cols, rows }
            }
            "GROUPBY" => {
                let src = self.table_expr(&args[0], ctx, home, vars)?;
                let (mut src_cols, mut src_rows) = self.to_virt(src.clone())?;
                if let Tbl::Phys { table, idx } = &src {
                    // group columns of related tables travel with each row
                    for g in args[1..].iter().take_while(|a| is_col(a)) {
                        let (t, c) = self.resolve_col(g, home)?;
                        if !t.eq_ignore_ascii_case(table) {
                            for (row, &i) in src_rows.iter_mut().zip(idx) {
                                row.push(self.group_value(table, i, g, ctx)?);
                            }
                            src_cols.push((c.clone(), Some((t.to_lowercase(), c.to_lowercase()))));
                        }
                    }
                }
                let n_groups = args[1..].iter().take_while(|a| is_col(a)).count();
                let pos = |e: &Expr| -> R<usize> {
                    let Expr::Column { table, col, .. } = e else { return unsupported("group column") };
                    let lineage = Some((table.to_lowercase(), col.to_lowercase()));
                    src_cols.iter().position(|(_, l)| *l == lineage).or_else(|| src_cols.iter().position(|(n, _)| n.eq_ignore_ascii_case(col))).ok_or_else(|| Unsupported(format!("column {col}")))
                };
                let gpos: Vec<usize> = args[1..1 + n_groups].iter().map(pos).collect::<R<_>>()?;
                let mut groups: Vec<(Vec<Value>, Vec<Vec<Value>>)> = vec![];
                let mut index: HashMap<Vec<Key>, usize> = HashMap::new();
                for (n, r) in src_rows.iter().enumerate() {
                    if n % 1024 == 0 { eval_checkpoint()?; }
                    let g: Vec<Value> = gpos.iter().map(|&p| r[p].clone()).collect();
                    let k = key_of(&g);
                    let i = *index.entry(k).or_insert_with(|| {
                        groups.push((g, vec![]));
                        groups.len() - 1
                    });
                    groups[i].1.push(r.clone());
                }
                let ext: Vec<(&String, &Expr)> = args[1 + n_groups..].chunks(2).filter_map(|p| if let (Expr::Str(n), Some(e)) = (&p[0], p.get(1)) { Some((n, e)) } else { None }).collect();
                if ext.iter().any(|(_, e)| matches!(e, Expr::Call { name, .. } if name.eq_ignore_ascii_case("CONCATENATEX"))) {
                    return dax_err("Function 'GROUPBY' scalar expressions have to be Aggregation functions over CurrentGroup(). The expression of each Aggregation has to be either a constant or directly reference the column in CurrentGroup().");
                }
                let mut cols: Vec<(String, Lineage)> = gpos.iter().map(|&p| src_cols[p].clone()).collect();
                cols.extend(ext.iter().map(|(n, _)| ((*n).clone(), None)));
                let mut rows = vec![];
                for (g, members) in groups {
                    eval_checkpoint()?;
                    let mut c3 = ctx.clone();
                    c3.group = Some(Rc::new(Tbl::Virt { cols: src_cols.clone(), rows: members }));
                    let mut row = g;
                    for (_, e) in &ext {
                        row.push(self.eval(e, &c3, home, vars)?);
                    }
                    rows.push(row);
                }
                Tbl::Virt { cols, rows }
            }
            _ => return self.table_extra(f, args, ctx, home, vars),
        }))
    }

    /// Value of an outer row context column (EARLIER / EARLIEST).
    fn earlier_value(&self, e: &Expr, n: usize, outermost: bool, ctx: &Ctx) -> R<Value> {
        let Expr::Column { table, col, .. } = e else { return unsupported("EARLIER needs a column") };
        let (tl, cl) = (table.to_lowercase(), col.to_lowercase());
        let mut levels: Vec<RowHit> = ctx.rows_with(&tl, &cl).collect(); // innermost first
        let level = if outermost { levels.len().checked_sub(1) } else { Some(n) };
        match level.filter(|l| *l < levels.len()).map(|l| levels.swap_remove(l)) {
            Some(RowHit::Row(i)) => self.row_value(table, col, i),
            Some(RowHit::Val(v)) => Ok(v.clone()),
            None => unsupported("#EARLIER: no earlier row context"),
        }
    }

    /// Scalar functions that need tables, statistics or outer row contexts.
    pub(crate) fn scalar_more(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Value>> {
        let ev = |i: usize| self.eval(&args[i], ctx, home, vars);
        Ok(Some(match f {
            "TODAY" | "UTCTODAY" => Value::Date(now_secs().div_euclid(86400) * 86400),
            "NOW" | "UTCNOW" => Value::Date(now_secs()),
            "EARLIER" | "EARLIEST" => {
                let n = if args.len() > 1 { match ev(1)? { Value::Num(n) | Value::Currency(n) => n as usize, Value::Int(n) => usize::try_from(n).unwrap_or(0), _ => 1 } } else { 1 };
                self.earlier_value(&args[0], n.max(1), f == "EARLIEST", ctx)?
            }
            "RANK" | "ROWNUMBER" => match self.rank_value(f, args, ctx, home, vars)? {
                Some(v) => v,
                None => return Ok(None),
            },
            "XNPV" | "XIRR" => {
                let tbl = self.table_expr(&args[0], ctx, home, vars)?;
                let mut flows: Vec<(f64, f64)> = vec![];
                self.each_row(&tbl, ctx, |_, c| {
                    let v = self.eval(&args[1], c, home, vars)?;
                    let d = self.eval(&args[2], c, home, vars)?;
                    if let Value::Date(d) = d {
                        if v.is_number() { flows.push((scalar::num(&v)?, d.div_euclid(86400) as f64)); }
                    }
                    Ok(())
                })?;
                if flows.len() < 2 {
                    return Err(Unsupported("#XNPV/XIRR need at least two cash flows".into()));
                }
                let d0 = flows[0].1;
                let npv = |r: f64| flows.iter().map(|(v, d)| v / (1.0 + r).powf((d - d0) / 365.0)).sum::<f64>();
                if f == "XNPV" {
                    let rate = ev(3)?;
                    if !rate.is_number() { return unsupported("XNPV rate"); }
                    Value::Num(npv(scalar::num(&rate)?))
                } else {
                    if !(flows.iter().any(|f| f.0 > 0.0) && flows.iter().any(|f| f.0 < 0.0)) {
                        return Err(Unsupported("#XIRR needs positive and negative cash flows".into()));
                    }
                    let guess = if args.len() > 3 { match ev(3)? { Value::Num(g) | Value::Currency(g) => g, Value::Int(g) => g as f64, _ => 0.1 } } else { 0.1 };
                    let mut r = guess;
                    for _ in 0..200 {
                        let h = 1e-7;
                        let (v, d) = (npv(r), (npv(r + h) - npv(r - h)) / (2.0 * h));
                        if d == 0.0 || !d.is_finite() { break; }
                        let nr = (r - v / d).max(-0.999999999);
                        if (nr - r).abs() < 1e-15 { r = nr; break; }
                        r = nr;
                    }
                    if npv(r).abs() > 1e-6 { return Err(Unsupported("#XIRR did not converge".into())); }
                    Value::Num(r)
                }
            }
            "NAMEOF" => self.name_of(args, home)?,
            "AVERAGEA" | "MAXA" | "MINA" => {
                // text counts as 0, TRUE as 1, blanks are ignored
                let (t, c) = self.resolve_col(&args[0], home)?;
                let v: Vec<f64> = self.visible(&t, &c, ctx)?.iter().filter_map(|x| match x { Value::Num(n) | Value::Currency(n) => Some(*n), Value::Int(n) => Some(*n as f64), Value::Bool(b) => Some(*b as u8 as f64), Value::Str(_) => Some(0.0), _ => None }).collect();
                if v.is_empty() { Value::Blank } else {
                    Value::Num(match f { "AVERAGEA" => v.iter().sum::<f64>() / v.len() as f64, "MAXA" => v.iter().cloned().fold(f64::MIN, f64::max), _ => v.iter().cloned().fold(f64::MAX, f64::min) })
                }
            }
            "DISTINCTCOUNTNOBLANK" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                let d: HashSet<Key> = self.visible(&t, &c, ctx)?.iter().filter(|v| **v != Value::Blank).map(|v| v.key()).collect();
                if d.is_empty() { Value::Blank } else { Value::Num(d.len() as f64) }
            }
            "COUNTBLANK" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                let n = self.visible(&t, &c, ctx)?.iter().filter(|v| **v == Value::Blank || matches!(v, Value::Str(s) if s.is_empty())).count();
                if n == 0 { Value::Blank } else { Value::Num(n as f64) }
            }
            "ISEMPTY" => Value::Bool(self.table_expr(&args[0], ctx, home, vars)?.len() == 0),
            "CONTAINS" => {
                let tbl = self.table_expr(&args[0], ctx, home, vars)?;
                let mut conds = vec![];
                for p in args[1..].chunks(2) {
                    let (_, c) = self.resolve_col(&p[0], home)?;
                    conds.push((c, self.eval(&p[1], ctx, home, vars)?));
                }
                if let Tbl::Phys { table, .. } = &tbl {
                    for (c, v) in &conds {
                        if let Some(x) = self.table(table)?.col(c).and_then(|c| c.iter().find(|x| **x != Value::Blank)) {
                            scalar::check_comparable("CONTAINS", x, v)?;
                        }
                    }
                }
                let conds: Vec<(String, Key)> = conds.into_iter().map(|(c, v)| (c, v.key())).collect();
                let mut hit = false;
                match &tbl {
                    Tbl::Phys { table, idx } => {
                        for (n, &i) in idx.iter().enumerate() {
                            if n % 1024 == 0 { eval_checkpoint()?; }
                            if conds.iter().all(|(c, k)| self.row_value(table, c, i).is_ok_and(|v| v.key() == *k)) {
                                hit = true;
                                break;
                            }
                        }
                    }
                    Tbl::Virt { cols, rows } => {
                        let pos: Vec<Option<usize>> = conds.iter().map(|(c, _)| cols.iter().position(|(n, _)| n.eq_ignore_ascii_case(c))).collect();
                        hit = rows.iter().any(|r| conds.iter().zip(&pos).all(|((_, k), p)| p.is_some_and(|p| r[p].key() == *k)));
                    }
                }
                Value::Bool(hit)
            }
            "HASONEFILTER" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                Value::Bool(ctx.filters.get(&(t.to_lowercase(), c.to_lowercase())).is_some_and(|s| s.len() == 1))
            }
            "ISCROSSFILTERED" => {
                let t = match &args[0] {
                    Expr::Ident(t) => self.table(t)?.name.clone(),
                    other => self.resolve_col(other, home)?.0,
                };
                Value::Bool(self.rows_in(&t, ctx)?.is_some())
            }
            "ISFILTERED" => match &args[0] {
                Expr::Ident(t) => {
                    let tl = self.table(t)?.name.to_lowercase();
                    Value::Bool(ctx.table_filtered(&tl))
                }
                other => {
                    let (t, c) = self.resolve_col(other, home)?;
                    Value::Bool(ctx.column_filtered(&(t.to_lowercase(), c.to_lowercase())))
                }
            },
            s if stats::COLUMN_STATS.contains(&s) => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                if s == "MEDIAN" && self.table(&t)?.col(&c).is_some_and(|v| v.iter().any(|v| !matches!(v, Value::Num(_) | Value::Currency(_) | Value::Int(_) | Value::Blank))) {
                    return scalar::dax_err("MEDIAN does not support expressions of type string/Boolean/date.");
                }
                let nums: Vec<f64> = self.visible(&t, &c, ctx)?.iter().filter_map(|v| if matches!(v, Value::Num(_) | Value::Currency(_) | Value::Int(_) | Value::Date(_)) { scalar::num(v).ok() } else { None }).collect();
                let k = if args.len() > 1 { match ev(1)? { Value::Num(n) | Value::Currency(n) => Some(n), Value::Int(n) => Some(n as f64), _ => None } } else { None };
                stats::aggregate(s, &nums, k)?
            }
            s if stats::x_to_plain(s).is_some() => {
                let tbl = self.table_expr(&args[0], ctx, home, vars)?;
                let mut nums = vec![];
                self.each_row(&tbl, ctx, |_, c| {
                    match self.eval(&args[1], c, home, vars)? {
                        Value::Num(n) | Value::Currency(n) => nums.push(n),
                        Value::Int(n) => nums.push(n as f64),
                        // la mediana y los percentiles cuentan los vacios como 0; las demas los saltan (medido, tests/tienda)
                        Value::Blank if s == "MEDIANX" || s.starts_with("PERCENTILEX") => nums.push(0.0),
                        Value::Blank => {}
                        Value::Date(_) if !s.starts_with("MEDIANX") => {}
                        _ => return scalar::dax_err(&format!("{s} does not support expressions of type string/Boolean/date.")),
                    }
                    Ok(())
                })?;
                let k = if args.len() > 2 { match ev(2)? { Value::Num(n) | Value::Currency(n) => Some(n), Value::Int(n) => Some(n as f64), _ => None } } else { None };
                stats::aggregate(stats::x_to_plain(s).unwrap(), &nums, k)?
            }
            "CONCATENATEX" => {
                let tbl = self.table_expr(&args[0], ctx, home, vars)?;
                let delim = if args.len() > 2 { crate::scalar::text(&ev(2)?) } else { String::new() };
                let mut orders: Vec<(&Expr, bool)> = vec![];
                let mut i = 3;
                while i < args.len() {
                    let desc = matches!(args.get(i + 1), Some(Expr::Ident(o)) if o.eq_ignore_ascii_case("DESC")) || matches!(args.get(i + 1), Some(Expr::Num(n)) if n == "0");
                    orders.push((&args[i], desc));
                    i += if args.get(i + 1).is_some() { 2 } else { 1 };
                }
                let mut items: Vec<(String, Vec<Value>)> = vec![];
                self.each_row(&tbl, ctx, |_, c| {
                    let text = crate::scalar::text(&self.eval(&args[1], c, home, vars)?);
                    let keys = orders.iter().map(|(e, _)| self.eval(e, c, home, vars)).collect::<R<Vec<_>>>()?;
                    items.push((text, keys));
                    Ok(())
                })?;
                if items.is_empty() {
                    return Ok(Some(Value::Blank));
                }
                items.sort_by(|a, b| {
                    for (k, (_, desc)) in orders.iter().enumerate() {
                        let o = self.cmp_values(&a.1[k], &b.1[k]);
                        let o = if *desc { o.reverse() } else { o };
                        if o != std::cmp::Ordering::Equal {
                            return o;
                        }
                    }
                    std::cmp::Ordering::Equal
                });
                Value::Str(items.into_iter().map(|i| i.0).collect::<Vec<_>>().join(&delim).into())
            }
            _ => return self.scalar_extra(f, args, ctx, home, vars),
        }))
    }

    /// A table function used where a scalar is expected: a one-column, one-row table is its value.
    pub(crate) fn table_as_scalar(&self, e: &Expr, ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Value> {
        let (cols, rows) = self.to_virt(self.table_expr(e, ctx, home, vars)?)?;
        match (cols.len(), rows.len()) {
            (1, 1) => Ok(rows[0][0].clone()),
            (_, 0) => Ok(Value::Blank),
            _ => Err(Unsupported("#a table of several values was supplied where a single value is expected".into())),
        }
    }
}

/// Date vs number comparison uses the OLE day serial (a date is a day count from 1899-12-30).
pub(crate) fn date_serial(secs: i64) -> f64 {
    (secs - OLE_EPOCH) as f64 / 86400.0
}
