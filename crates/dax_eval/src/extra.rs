//! Remaining scalar and table functions: NETWORKDAYS, balances, ISAFTER, TOCSV/TOJSON, CALENDARAUTO, FILTERS, SAMPLE,
//! ROLLUP / ROLLUPADDISSUBTOTAL subtotals and a few engine-level helpers. Verified through oracle/model_cases3.py.

use super::*;
use crate::scalar::{dax_err, text, OLE_EPOCH};
use crate::tables::{Lineage, Tbl};

fn is_col(e: &Expr) -> bool {
    matches!(e, Expr::Column { .. })
}

/// `IGNORE(e)` as a SUMMARIZECOLUMNS extension: (e, true); anything else: (expr, false).
pub(crate) fn unignore(e: &Expr) -> (&Expr, bool) {
    match e {
        Expr::Call { name, args } if name.eq_ignore_ascii_case("IGNORE") && args.len() == 1 => (&args[0], true),
        _ => (e, false),
    }
}

fn key_of(r: &[Value]) -> Vec<Key> {
    r.iter().map(|v| v.key()).collect()
}

impl Model {
    pub(crate) fn scalar_extra(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Value>> {
        let ev = |i: usize| self.eval(&args[i], ctx, home, vars);
        Ok(Some(match f {
            "IF.EAGER" => return self.call("IF", args, ctx, home, vars).map(Some),
            "EVALUATEANDLOG" => ev(0)?,
            "IGNORE" => return dax_err("IGNORE is only valid inside SUMMARIZECOLUMNS"),
            "ERROR" => return dax_err(&text(&ev(0)?)),
            "SELECTEDMEASURENAME" => match &ctx.selected {
                Some(n) => Value::Str(self.measure_names.get(&n.to_lowercase()).cloned().unwrap_or_else(|| n.clone()).into()),
                None => return dax_err("There is no measure reference in the current context that can be used by SELECTEDMEASURENAME."),
            },
            "SELECTEDMEASUREFORMATSTRING" => match &ctx.selected {
                Some(n) => {
                    let mut c2 = ctx.clone();
                    c2.selected = None;
                    c2.touch();
                    match self.dynamic_format(n, &c2)?.or_else(|| self.measure_fmts.borrow().get(&n.to_lowercase()).cloned()) {
                        Some(s) => Value::Str(s.into()),
                        None => Value::Blank,
                    }
                }
                None => return dax_err("SELECTEDMEASUREFORMATSTRING misused. There is no measure reference in the current context."),
            },
            "ISSELECTEDMEASURE" if args.is_empty() => return dax_err("Too few arguments were passed to the ISSELECTEDMEASURE function. The minimum argument count for the function is 1."),
            "ISSELECTEDMEASURE" => match &ctx.selected {
                Some(sel) => Value::Bool(args.iter().any(|a| matches!(a, Expr::Bracket(n) if n.eq_ignore_ascii_case(sel)))),
                None => return dax_err("There is no measure reference in the current context that can be used by ISSELECTEDMEASURE."),
            },
            "ISSUBTOTAL" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                Value::Bool(ctx.subtotal.contains(&(t.to_lowercase(), c.to_lowercase())))
            }
            "ISAFTER" | "ISONORAFTER" => {
                // ISAFTER(a, b [, ASC|DESC] [, a2, b2 [, dir]]...): lexicographic comparison of the tuples
                // all pairs are validated before comparing (the engine rejects a malformed list even if the first pair decides)
                let (mut i, mut pairs) = (0, vec![]);
                while i < args.len() {
                    if i + 1 >= args.len() {
                        return dax_err("ISAFTER needs pairs of values");
                    }
                    let (a, b) = (ev(i)?, ev(i + 1)?);
                    let dir = matches!(args.get(i + 2), Some(Expr::Ident(d)) if ["ASC", "DESC"].contains(&d.to_uppercase().as_str()));
                    let desc = matches!(args.get(i + 2), Some(Expr::Ident(d)) if d.eq_ignore_ascii_case("DESC"));
                    pairs.push((a, b, desc));
                    i += if dir { 3 } else { 2 };
                }
                for (a, b, desc) in pairs {
                    let o = self.cmp_values(&a, &b);
                    let o = if desc { o.reverse() } else { o };
                    if o != std::cmp::Ordering::Equal {
                        return Ok(Some(Value::Bool(o == std::cmp::Ordering::Greater)));
                    }
                }
                Value::Bool(f == "ISONORAFTER")
            }
            "NETWORKDAYS" => {
                let (Value::Date(a), Value::Date(b)) = (ev(0)?, ev(1)?) else { return dax_err("NETWORKDAYS needs dates") };
                let (a, b) = (a.div_euclid(86400), b.div_euclid(86400));
                // weekend: code 1..7 (two days), 11..17 (one day) or a 7 character 0/1 string starting on Monday
                let weekend: [bool; 7] = match if args.len() > 2 { ev(2)? } else { Value::Num(1.0) } {
                    Value::Num(c) | Value::Currency(c) => {
                        let mut w = [false; 7];
                        let c = c as i64;
                        match c {
                            1..=7 => {
                                let first = (c - 1 + 5) % 7; // Monday = 0: code 1 = Sat+Sun, 2 = Sun+Mon ...
                                w[first as usize] = true;
                                w[((first + 1) % 7) as usize] = true;
                            }
                            11..=17 => w[((c - 11 + 6) % 7) as usize] = true,
                            _ => return dax_err("NETWORKDAYS weekend code"),
                        }
                        w
                    }
                    Value::Str(s) if s.len() == 7 => {
                        let mut w = [false; 7];
                        for (i, ch) in s.chars().enumerate() {
                            w[i] = ch == '1';
                        }
                        w
                    }
                    _ => return dax_err("NETWORKDAYS weekend"),
                };
                let mut holidays = HashSet::new();
                if args.len() > 3 {
                    let (_, rows) = self.to_virt(self.table_expr(&args[3], ctx, home, vars)?)?;
                    for r in rows {
                        if let Some(Value::Date(d)) = r.first() {
                            holidays.insert(d.div_euclid(86400));
                        }
                    }
                }
                let (lo, hi, sign) = if a <= b { (a, b, 1.0) } else { (b, a, -1.0) };
                let n = (lo..=hi).filter(|d| !weekend[((d + 3).rem_euclid(7)) as usize] && !holidays.contains(d)).count();
                Value::Num(sign * n as f64)
            }
            "CONTAINSROW" => {
                let tbl = self.table_expr(&args[0], ctx, home, vars)?;
                let (_, rows) = self.to_virt(tbl)?;
                let want: Vec<Key> = (1..args.len()).map(|i| ev(i).map(|v| v.key())).collect::<R<_>>()?;
                Value::Bool(rows.iter().any(|r| r.len() >= want.len() && r.iter().zip(&want).all(|(v, k)| v.key() == *k)))
            }
            "FIRSTNONBLANKVALUE" | "LASTNONBLANKVALUE" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                let moved = (ctx.rows.len() > ctx.done).then(|| self.transition(ctx, true));
                let ctx = moved.as_ref().unwrap_or(ctx);
                let mut vals = self.distinct_visible(&t, &c, ctx)?;
                vals.retain(|v| *v != Value::Blank);
                vals.sort_by(|a, b| self.cmp_values(a, b));
                if f == "LASTNONBLANKVALUE" {
                    vals.reverse();
                }
                let src = Tbl::Virt { cols: vec![(c.clone(), Some((t.to_lowercase(), c.to_lowercase())))], rows: vals.into_iter().map(|v| vec![v]).collect() };
                let mut out = None;
                self.each_row(&src, ctx, |_, cx| {
                    if out.is_none() {
                        let v = self.eval(&args[1], cx, home, vars)?;
                        if v != Value::Blank {
                            out = Some(v);
                        }
                    }
                    Ok(())
                })?;
                out.unwrap_or(Value::Blank)
            }
            "OPENINGBALANCEMONTH" | "OPENINGBALANCEQUARTER" | "OPENINGBALANCEYEAR" | "CLOSINGBALANCEMONTH" | "CLOSINGBALANCEQUARTER" | "CLOSINGBALANCEYEAR" => {
                // OPENINGBALANCEx = value on the day before the period starts; CLOSINGBALANCEx = value on the period's last date
                let unit = if f.ends_with("MONTH") { "MONTH" } else if f.ends_with("QUARTER") { "QUARTER" } else { "YEAR" };
                let period = |kind: &str| Expr::Call { name: format!("{kind}OF{unit}"), args: vec![args[1].clone()] };
                let filter = if f.starts_with("OPENING") { Expr::Call { name: "PREVIOUSDAY".into(), args: vec![period("START")] } } else { period("END") };
                let filters: Vec<Expr> = std::iter::once(filter).chain(args.get(2).cloned()).collect();
                let c2 = self.calculate_ctx(&filters, ctx, home, vars)?;
                self.eval(&args[0], &c2, home, vars)?
            }
            "TOCSV" | "TOJSON" => {
                let (cols, rows) = self.to_virt(self.table_expr(&args[0], ctx, home, vars)?)?;
                let names: Vec<String> = cols.iter().map(|c| format!("[{}]", c.0)).collect();
                let cell = |v: &Value, quote: bool| match v {
                    Value::Blank => String::new(),
                    Value::Str(s) if quote => serde_json::to_string(s.as_ref()).unwrap_or_default(),
                    Value::Num(_) | Value::Currency(_) | Value::Int(_) => crate::scalar::text(v),
                    other => crate::api::value_json(other).to_string().trim_matches('"').to_string(),
                };
                if f == "TOCSV" {
                    let mut lines = vec![names.join(",")];
                    lines.extend(rows.iter().map(|r| r.iter().map(|v| cell(v, false)).collect::<Vec<_>>().join(",")));
                    Value::Str(lines.join("\n").into())
                } else {
                    let data: Vec<String> = rows.iter().map(|r| format!("\t\t[{}]", r.iter().map(|v| if *v == Value::Blank { "null".to_string() } else { match v { Value::Str(_) => cell(v, true), Value::Num(_) | Value::Currency(_) | Value::Int(_) => crate::scalar::text(v), _ => crate::api::value_json(v).to_string() } }).collect::<Vec<_>>().join(", "))).collect();
                    Value::Str(format!("{{\n\t\"header\": [{}],\n\t\"rowCount\": {},\n\t\"data\": [\n{}\n\t]\n}}", names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", "), rows.len(), data.join(",\n")).into())
                }
            }
            _ => return self.scalar_m10(f, args, ctx, home, vars),
        }))
    }

    pub(crate) fn table_extra(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Tbl>> {
        Ok(Some(match f {
            // group-by combinations that exist but have no row in the table are added with blank values elsewhere
            "ADDMISSINGITEMS" => {
                let n_cols = args.iter().take_while(|a| is_col(a)).count();
                // ROLLUPISSUBTOTAL(cols, [flag]) after the table: the flag column of an added row is FALSE (notes/44)
                let is_rollup_flag = |a: &Expr| matches!(a, Expr::Call { name, .. } if name.eq_ignore_ascii_case("ROLLUPISSUBTOTAL"));
                let flags: Vec<&Expr> = args.iter().skip(n_cols + 1).filter(|a| is_rollup_flag(a)).collect();
                if n_cols == 0 && !args.is_empty() {
                    return dax_err("The ADDMISSINGITEMS function only accepts fully qualified column reference as group by columns.");
                }
                if n_cols < 2 && flags.is_empty() {
                    return dax_err("ADDMISSINGITEMS needs at least two group-by columns here");
                }
                let Some(t) = args.get(n_cols) else { return unsupported("ADDMISSINGITEMS needs a table") };
                let mut flag_names: Vec<String> = vec![];
                for fl in &flags {
                    let Expr::Call { args: fa, .. } = fl else { continue };
                    match fa.last() {
                        Some(Expr::Bracket(n)) if fa.len() >= 2 && fa[..fa.len() - 1].iter().all(is_col) => flag_names.push(n.clone()),
                        _ => return dax_err("Function ROLLUPISSUBTOTAL expects a column reference as argument number 2."),
                    }
                }
                let (cols, mut rows) = self.to_virt(self.table_expr(t, ctx, home, vars)?)?;
                let groups: Vec<(String, String)> = args[..n_cols].iter().map(|g| self.resolve_col(g, home)).collect::<R<_>>()?;
                let pos: Vec<usize> = groups.iter().map(|(_, c)| cols.iter().position(|(n, _)| n.eq_ignore_ascii_case(c)).ok_or_else(|| Unsupported(format!("column {c} is not in the table")))).collect::<R<_>>()?;
                let flag_pos: Vec<usize> = flag_names.iter().filter_map(|f| cols.iter().position(|(n, _)| n.eq_ignore_ascii_case(f))).collect();
                let have: HashSet<Vec<Key>> = rows.iter().map(|r| pos.iter().map(|&p| r[p].key()).collect()).collect();
                for combo in self.group_combos(&groups, ctx)? {
                    if !have.contains(&key_of(&combo)) {
                        let mut row = vec![Value::Blank; cols.len()];
                        for (&p, v) in pos.iter().zip(combo) {
                            row[p] = v;
                        }
                        for &p in &flag_pos {
                            row[p] = Value::Bool(false);
                        }
                        rows.push(row);
                    }
                }
                Tbl::Virt { cols, rows }
            }
            "FILTERS" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                let key = (t.to_lowercase(), c.to_lowercase());
                let all = self.table(&t)?.col(&c).ok_or_else(|| Unsupported(format!("column {c}")))?;
                let rows: Vec<Vec<Value>> = {
                    let mut seen = HashSet::new();
                    all.iter().filter(|v| ctx.filters.get(&key).is_none_or(|a| a.contains(&v.key()))).filter(|v| seen.insert(v.key())).map(|v| vec![v.clone()]).collect()
                };
                Tbl::Virt { cols: vec![(c, Some(key))], rows }
            }
            "CALENDARAUTO" => {
                let fy = if args.is_empty() { 12 } else { match self.eval(&args[0], ctx, home, vars)? { Value::Num(n) | Value::Currency(n) => n as i64, Value::Int(n) => n, _ => 12 } };
                let (mut lo, mut hi) = (i64::MAX, i64::MIN);
                for t in &self.tables {
                    for (_, vals) in &t.cols {
                        for v in vals {
                            if let Value::Date(d) = v {
                                lo = lo.min(*d);
                                hi = hi.max(*d);
                            }
                        }
                    }
                }
                if lo > hi {
                    return dax_err("CALENDARAUTO found no dates in the model");
                }
                let (y1, y2) = (civil_from_days(lo.div_euclid(86400)).0, civil_from_days(hi.div_euclid(86400)).0);
                let (start, end) = if fy == 12 { (days_from_civil(y1, 1, 1), days_from_civil(y2, 12, 31)) } else { (days_from_civil(y1 - 1, fy + 1, 1), days_from_civil(y2, fy + 1, 1) - 1) };
                Tbl::Virt { cols: vec![("Date".into(), None)], rows: (start..=end).map(|d| {
                    if d % 1024 == 0 { eval_checkpoint()?; }
                    Ok(vec![Value::Date(d * 86400)])
                }).collect::<R<_>>()? }
            }
            "SAMPLE" => {
                // n rows spread evenly through the sorted table
                let count = self.eval(&args[0], ctx, home, vars)?;
                if !count.is_number() { return unsupported("SAMPLE count"); }
                let n = scalar::num(&count)?;
                let src = self.table_expr(&args[1], ctx, home, vars)?;
                let (cols, mut rows) = self.to_virt(src)?;
                let mut keyed: Vec<(Vec<Value>, Vec<Value>)> = vec![];
                let mut tmp = Tbl::Virt { cols: cols.clone(), rows: rows.clone() };
                let mut orders: Vec<(&Expr, bool)> = vec![];
                let mut i = 2;
                while i < args.len() {
                    let dir = matches!(args.get(i + 1), Some(Expr::Ident(o)) if ["ASC", "DESC"].contains(&o.to_uppercase().as_str()));
                    let desc = matches!(args.get(i + 1), Some(Expr::Ident(o)) if o.eq_ignore_ascii_case("DESC"));
                    orders.push((&args[i], desc));
                    i += if dir { 2 } else { 1 };
                }
                self.each_row(&tmp, ctx, |k, c| {
                    keyed.push((orders.iter().map(|(e, _)| self.eval(e, c, home, vars)).collect::<R<Vec<_>>>()?, rows[k].clone()));
                    Ok(())
                })?;
                keyed.sort_by(|a, b| {
                    for (k, (_, d)) in orders.iter().enumerate() {
                        let o = self.cmp_values(&a.0[k], &b.0[k]);
                        let o = if *d { o.reverse() } else { o };
                        if o != std::cmp::Ordering::Equal {
                            return o;
                        }
                    }
                    std::cmp::Ordering::Equal
                });
                rows = keyed.into_iter().map(|k| k.1).collect();
                let (n, len) = (n.max(0.0) as usize, rows.len());
                let picked: Vec<Vec<Value>> = if n >= len { rows } else if n <= 1 { rows.into_iter().take(n).collect() } else { (0..n).map(|i| rows[i * (len - 1) / (n - 1)].clone()).collect() };
                tmp = Tbl::Virt { cols, rows: picked };
                tmp
            }
            _ => return self.table_m10(f, args, ctx, home, vars),
        }))
    }

    /// SUMMARIZE / SUMMARIZECOLUMNS with ROLLUP, ROLLUPGROUP or ROLLUPADDISSUBTOTAL: detail rows plus subtotal rows.
    pub(crate) fn rollup_table(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Tbl>> {
        let is_roll = |e: &Expr| matches!(e, Expr::Call { name, .. } if ["ROLLUP", "ROLLUPGROUP", "ROLLUPADDISSUBTOTAL"].contains(&name.to_uppercase().as_str()));
        if !args.iter().any(is_roll) {
            return Ok(None);
        }
        let summarize = f == "SUMMARIZE";
        let first = if summarize { 1 } else { 0 };
        let n_groups = args[first..].iter().take_while(|a| is_col(a) || is_roll(a)).count();
        let group_args = &args[first..first + n_groups];
        let up_name = |e: &Expr| if let Expr::Call { name, .. } = e { name.to_uppercase() } else { String::new() };
        if summarize {
            if let Some(i) = args[first..].iter().take_while(|a| is_col(a) || is_roll(a)).position(|a| up_name(a) == "ROLLUPADDISSUBTOTAL") {
                return dax_err(&format!("Function SUMMARIZE expects a column name as argument number {}.", first + i + 1));
            }
        } else if args[first..first + n_groups].iter().any(|a| up_name(a) == "ROLLUPGROUP") {
            return dax_err("ROLLUPGROUP function can only be used in the ROLLUP function.");
        }
        let mut plain: Vec<(String, String)> = vec![];
        let mut rolled: Vec<(String, String)> = vec![];
        let mut units: Vec<(usize, usize)> = vec![]; // ROLLUPADDISSUBTOTAL items: independent roll-up dimensions
        let mut prefix_levels = vec![];
        let mut flags: Vec<(usize, String)> = vec![]; // (index into rolled, flag column name)
        for g in group_args {
            match g {
                Expr::Column { .. } => plain.push(self.resolve_col(g, home)?),
                Expr::Call { name, args: inner } => {
                    let up = name.to_uppercase();
                    let mut k = 0;
                    let mut last_start = rolled.len();
                    while k < inner.len() {
                        match &inner[k] {
                            e if is_col(e) || matches!(e, Expr::Call { .. }) && is_roll(e) => {
                                let cols: Vec<&Expr> = if let Expr::Call { args: a2, .. } = e { a2.iter().collect() } else { vec![e] };
                                last_start = rolled.len();
                                for c in cols {
                                    rolled.push(self.resolve_col(c, home)?);
                                }
                                if up == "ROLLUPADDISSUBTOTAL" {
                                    units.push((last_start, rolled.len()));
                                }
                                prefix_levels.push(last_start);
                            }
                            // one flag per ROLLUPADDISSUBTOTAL item (a ROLLUPGROUP gets a single flag)
                            Expr::Str(n) => {
                                if up == "ROLLUPADDISSUBTOTAL" {
                                    flags.push((last_start, n.clone()));
                                }
                            }
                            other => return unsupported(format!("rollup argument {other}")),
                        }
                        k += 1;
                    }
                }
                _ => {}
            }
        }
        let rest = &args[first + n_groups..];
        let n_filters = if summarize { 0 } else { rest.iter().take_while(|a| !matches!(a, Expr::Str(_))).count() };
        let ext: Vec<(&String, &Expr)> = rest[n_filters..].chunks(2).filter_map(|p| if let (Expr::Str(n), Some(e)) = (&p[0], p.get(1)) { Some((n, e)) } else { None }).collect();
        if !summarize {
            // engine-verified: ISSUBTOTAL of a rolled-up column in an extension column cannot be resolved to a single value
            for (_, e) in &ext {
                if e.to_string().to_uppercase().contains("ISSUBTOTAL(") {
                    if let Some((t, c)) = rolled.first() {
                        return dax_err(&format!("A single value for column '{c}' in table '{t}' cannot be determined."));
                    }
                }
            }
        }
        let mut base = ctx.clone();
        let mut replaced = HashSet::new();
        for fl in &rest[..n_filters] {
            self.apply_filter(fl, ctx, &mut base, home, vars, &mut replaced, false)?;
        }
        // source rows
        let src_rows: Option<(String, Vec<usize>)> = if summarize {
            match self.table_expr(&args[0], ctx, home, vars)? {
                Tbl::Phys { table, idx } => Some((table, idx)),
                _ => return unsupported("SUMMARIZE over a computed table"),
            }
        } else {
            None
        };
        let all_cols: Vec<(String, String)> = plain.iter().chain(rolled.iter()).cloned().collect();
        let mut cols: Vec<(String, Lineage)> = all_cols.iter().map(|(t, c)| (c.clone(), Some((t.to_lowercase(), c.to_lowercase())))).collect();
        // engine-verified: the flag columns follow all the group columns
        for (_, name) in &flags {
            cols.push((name.clone(), None));
        }
        cols.extend(ext.iter().map(|(n, _)| ((*n).clone(), None)));
        let mut out: Vec<Vec<Value>> = vec![];
        // which rolled columns are aggregated away in each output level: a prefix chain (ROLLUP) or, for several
        // ROLLUPADDISSUBTOTAL items in SUMMARIZECOLUMNS, every subset of the items (engine-verified)
        let levels: Vec<Vec<bool>> = if !summarize && !units.is_empty() {
            (0..1usize << units.len()).map(|m| (0..rolled.len()).map(|j| units.iter().enumerate().any(|(u, &(a, b))| m >> u & 1 == 1 && (a..b).contains(&j))).collect()).collect()
        } else {
            std::iter::once(rolled.len()).chain(prefix_levels.into_iter().rev())
                .map(|keep| (0..rolled.len()).map(|j| j >= keep).collect()).collect()
        };
        for away in levels {
            let kept_idx: Vec<usize> = (0..rolled.len()).filter(|&j| !away[j]).collect();
            let kept: Vec<(String, String)> = plain.iter().cloned().chain(kept_idx.iter().map(|&j| rolled[j].clone())).collect();
            let combos: Vec<Vec<Value>> = if let Some((table, idx)) = &src_rows {
                let mut seen = HashSet::new();
                let mut v = vec![];
                for &i in idx {
                    let row = kept.iter().map(|(t, c)| self.group_value(table, i, &Expr::Column { table: t.clone(), col: c.clone(), level: None }, ctx)).collect::<R<Vec<_>>>()?;
                    if seen.insert(key_of(&row)) {
                        v.push(row);
                    }
                }
                v
            } else if kept.is_empty() {
                vec![vec![]]
            } else {
                self.group_combos(&kept, &base)?
            };
            for combo in combos {
                let mut c2 = if let Some((table, idx)) = &src_rows {
                    let mut b = base.clone();
                    let mut own: Vec<u32> = idx.iter().map(|&i| i as u32).collect();
                    own.sort_unstable();
                    b.rowsets.insert(table.to_lowercase(), crate::context::RowSet { rows: std::sync::Arc::new(own), cols: Some(Rc::new(HashSet::new())) });
                    b.touch();
                    self.with_group_filters(&b, &kept, &combo)?
                } else {
                    self.with_group_filters(&base, &kept, &combo)?
                };
                for (j, (t, c)) in rolled.iter().enumerate().filter(|(j, _)| away[*j]) {
                    let _ = j;
                    c2.subtotal.insert((t.to_lowercase(), c.to_lowercase()));
                }
                let mut vals: Vec<Value> = combo.clone();
                vals.truncate(plain.len());
                vals.resize(all_cols.len(), Value::Blank);
                for (n, &j) in kept_idx.iter().enumerate() {
                    vals[plain.len() + j] = combo[plain.len() + n].clone();
                }
                let mut row: Vec<Value> = vals;
                for (ri, _) in &flags {
                    row.push(Value::Bool(away[*ri]));
                }
                let mut ext_vals = vec![];
                let mut counted = vec![];
                for (_, e) in &ext {
                    let (e, ign) = if summarize { (*e, false) } else { unignore(e) };
                    counted.push(!ign);
                    ext_vals.push(self.eval(e, &c2, home, vars)?);
                }
                if !summarize && counted.contains(&true) && ext_vals.iter().zip(&counted).all(|(v, c)| !*c || *v == Value::Blank) {
                    continue;
                }
                row.extend(ext_vals);
                out.push(row);
            }
        }
        Ok(Some(Tbl::Virt { cols, rows: out }))
    }
}

#[allow(dead_code)]
fn _unused() -> i64 {
    OLE_EPOCH
}
