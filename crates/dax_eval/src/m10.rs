//! Milestone M10 functions: natural joins, SUBSTITUTEWITHINDEX, LINEST/LINESTX, TABLEOF/DETAILROWS/COLUMNSTATISTICS, PATH*, RANK.EQ,
//! ALLCROSSFILTERED, and the functions the engine only accepts outside a plain query (they must fail the same way).
//! Verified against the live engine: oracle/model_cases4.py -> corpus/eval/adventureworks_{exprs4,queries4}.json (tests/m10.rs).

use super::*;
use crate::context::{RowCtx, RowHit};
use crate::scalar::{dax_err, text};
use crate::tables::{Lineage, Tbl};

/// Visual-calculation functions: the engine rejects them in a query (they only exist inside a visual).
const VISUAL_CALC: &[&str] = &["RUNNINGSUM", "MOVINGAVERAGE", "FIRST", "LAST", "NEXT", "PREVIOUS", "COLLAPSE", "EXPAND", "COLLAPSEALL", "EXPANDALL", "LOOKUP", "LOOKUPWITHTOTALS", "RANGE", "ISATLEVEL"];
/// Week functions need a calendar reference (a model calendar object); `'Date'[Date]` is rejected.
const WEEK_FNS: &[&str] = &["STARTOFWEEK", "ENDOFWEEK", "PREVIOUSWEEK", "NEXTWEEK", "DATESWTD", "TOTALWTD", "OPENINGBALANCEWEEK", "CLOSINGBALANCEWEEK"];

pub(crate) const M10_TABLE_FNS: &[&str] = &["NATURALINNERJOIN", "NATURALLEFTOUTERJOIN", "SUBSTITUTEWITHINDEX", "LINEST", "LINESTX", "TABLEOF", "DETAILROWS", "COLUMNSTATISTICS", "TOPNSKIP", "SAMPLEAXISWITHLOCALMINMAX", "SAMPLECARTESIANPOINTSBYCOVER", "ALLCROSSFILTERED", "ROLLUP", "ROLLUPGROUP", "NONVISUAL"];

fn desc_flag(e: Option<&Expr>) -> (bool, bool) {
    match e {
        Some(Expr::Ident(o)) if o.eq_ignore_ascii_case("DESC") => (true, true),
        Some(Expr::Ident(o)) if o.eq_ignore_ascii_case("ASC") => (false, true),
        Some(Expr::Num(n)) => (n == "0", true),
        _ => (false, false),
    }
}

fn str_key(v: &Value) -> Vec<Key> {
    vec![v.key()]
}

fn collect_cols(e: &Expr, out: &mut Vec<(String, String)>) {
    match e {
        Expr::Column { table, col, .. } => out.push((table.to_lowercase(), col.to_lowercase())),
        Expr::Call { args, .. } | Expr::Table(args) | Expr::Tuple(args) => args.iter().for_each(|a| collect_cols(a, out)),
        Expr::Unary { e, .. } => collect_cols(e, out),
        Expr::Binary { l, r, .. } | Expr::In { l, r } => {
            collect_cols(l, out);
            collect_cols(r, out);
        }
        _ => {}
    }
}

struct Fit {
    slopes: Vec<f64>,
    se_slopes: Vec<f64>,
    intercept: f64,
    se_intercept: f64,
    r2: f64,
    se: f64,
    f: f64,
    df: f64,
    ss_reg: f64,
    ss_res: f64,
}

/// Ordinary least squares on centered, scaled columns (collinear columns get slope 0 like the engine does).
fn ols(y: &[f64], xs: &[Vec<f64>], constant: bool) -> Fit {
    let (n, k) = (y.len(), xs.len());
    let nf = n as f64;
    let ybar = if constant { y.iter().sum::<f64>() / nf } else { 0.0 };
    let xbar: Vec<f64> = xs.iter().map(|x| if constant { x.iter().sum::<f64>() / nf } else { 0.0 }).collect();
    let zc: Vec<Vec<f64>> = xs.iter().zip(&xbar).map(|(x, m)| x.iter().map(|v| v - m).collect()).collect();
    let yc: Vec<f64> = y.iter().map(|v| v - ybar).collect();
    let scale: Vec<f64> = zc.iter().zip(xs).map(|(z, x)| {
        let raw = x.iter().map(|v| v * v).sum::<f64>().sqrt();
        let s = z.iter().map(|v| v * v).sum::<f64>().sqrt();
        if s <= 1e-10 * raw.max(1e-300) { 0.0 } else { s }
    }).collect();
    // greedy selection of independent columns via Gram-Schmidt on the scaled columns
    let mut kept: Vec<usize> = vec![];
    let mut basis: Vec<Vec<f64>> = vec![];
    // engine-verified: of two collinear columns the earlier one gets slope 0, so select from the last column backwards
    for j in (0..k).rev() {
        if scale[j] == 0.0 {
            continue;
        }
        let mut v: Vec<f64> = zc[j].iter().map(|a| a / scale[j]).collect();
        for _ in 0..2 {
            for b in &basis {
                let dot: f64 = v.iter().zip(b).map(|(a, c)| a * c).sum();
                v.iter_mut().zip(b).for_each(|(a, c)| *a -= dot * c);
            }
        }
        let nv = v.iter().map(|a| a * a).sum::<f64>().sqrt();
        if nv > 1e-8 {
            basis.push(v.iter().map(|a| a / nv).collect());
            kept.push(j);
        }
    }
    kept.sort_unstable();
    let m = kept.len();
    // normal equations on the scaled kept columns
    let zs: Vec<Vec<f64>> = kept.iter().map(|&j| zc[j].iter().map(|a| a / scale[j]).collect()).collect();
    let mut g = vec![vec![0.0; 2 * m]; m];
    for a in 0..m {
        for b in 0..m {
            g[a][b] = zs[a].iter().zip(&zs[b]).map(|(p, q)| p * q).sum();
        }
        g[a][m + a] = 1.0;
    }
    // Gauss-Jordan with partial pivoting -> inverse in the right half
    for c in 0..m {
        let p = (c..m).max_by(|&a, &b| g[a][c].abs().partial_cmp(&g[b][c].abs()).unwrap()).unwrap();
        g.swap(c, p);
        let d = g[c][c];
        g[c].iter_mut().for_each(|v| *v /= d);
        for r in 0..m {
            if r != c {
                let f = g[r][c];
                if f != 0.0 {
                    let row = g[c].clone();
                    g[r].iter_mut().zip(row).for_each(|(a, b)| *a -= f * b);
                }
            }
        }
    }
    let inv: Vec<Vec<f64>> = (0..m).map(|a| g[a][m..].to_vec()).collect();
    let rhs: Vec<f64> = zs.iter().map(|z| z.iter().zip(&yc).map(|(p, q)| p * q).sum()).collect();
    let bz: Vec<f64> = (0..m).map(|a| (0..m).map(|b| inv[a][b] * rhs[b]).sum()).collect();
    let mut slopes = vec![0.0; k];
    for (a, &j) in kept.iter().enumerate() {
        slopes[j] = bz[a] / scale[j];
    }
    let intercept = if constant { ybar - slopes.iter().zip(&xbar).map(|(b, m)| b * m).sum::<f64>() } else { 0.0 };
    let ss_res: f64 = (0..n).map(|i| {
        let fit = intercept + (0..k).map(|j| slopes[j] * xs[j][i]).sum::<f64>();
        (y[i] - fit).powi(2)
    }).sum();
    let ss_tot: f64 = if constant { yc.iter().map(|v| v * v).sum() } else { y.iter().map(|v| v * v).sum() };
    let ss_reg = ss_tot - ss_res;
    let df = nf - m as f64 - if constant { 1.0 } else { 0.0 };
    let df = df.max(0.0);
    let s2 = if df > 0.0 { ss_res / df } else { 0.0 };
    let mut se_slopes = vec![0.0; k];
    for (a, &j) in kept.iter().enumerate() {
        se_slopes[j] = (s2 * inv[a][a]).max(0.0).sqrt() / scale[j];
    }
    let se_intercept = if constant {
        // var(b0) = s2/n + xbar' Cov xbar, Cov = s2 * D^-1 G^-1 D^-1
        let mut q = 0.0;
        for (a, &ja) in kept.iter().enumerate() {
            for (b, &jb) in kept.iter().enumerate() {
                q += xbar[ja] * xbar[jb] * inv[a][b] / (scale[ja] * scale[jb]);
            }
        }
        (s2 * (1.0 / nf + q)).max(0.0).sqrt()
    } else {
        0.0
    };
    let r2 = if ss_tot > 0.0 { ss_reg / ss_tot } else { 1.0 };
    let f = if ss_res <= 1e-300 || df == 0.0 { f64::INFINITY } else if m == 0 { 0.0 } else { (ss_reg / m as f64) / s2 };
    Fit { slopes, se_slopes, intercept, se_intercept, r2, se: s2.sqrt(), f, df, ss_reg, ss_res }
}

fn linest_table(fit: &Fit, constant: bool) -> Tbl {
    let k = fit.slopes.len();
    let mut cols: Vec<(String, Lineage)> = vec![];
    let mut row = vec![];
    for j in 0..k {
        cols.push((format!("Slope{}", j + 1), None));
        row.push(Value::Num(fit.slopes[j]));
    }
    if constant {
        cols.push(("Intercept".into(), None));
        row.push(Value::Num(fit.intercept));
    }
    for j in 0..k {
        cols.push((format!("StandardErrorSlope{}", j + 1), None));
        row.push(Value::Num(fit.se_slopes[j]));
    }
    if constant {
        cols.push(("StandardErrorIntercept".into(), None));
        row.push(Value::Num(fit.se_intercept));
    }
    for (n, v) in [("CoefficientOfDetermination", fit.r2), ("StandardError", fit.se), ("FStatistic", fit.f), ("DegreesOfFreedom", fit.df), ("RegressionSumOfSquares", fit.ss_reg), ("ResidualSumOfSquares", fit.ss_res)] {
        cols.push((n.into(), None));
        row.push(Value::Num(v));
    }
    Tbl::Virt { cols, rows: vec![row] }
}

fn as_const(e: &Expr) -> Option<bool> {
    match e {
        Expr::Bool(b) => Some(*b),
        Expr::Call { name, args } if args.is_empty() && name.eq_ignore_ascii_case("TRUE") => Some(true),
        Expr::Call { name, args } if args.is_empty() && name.eq_ignore_ascii_case("FALSE") => Some(false),
        _ => None,
    }
}

fn num_or_err(v: &Value) -> R<f64> {
    match v {
        Value::Num(n) | Value::Currency(n) => Ok(*n),
        Value::Int(n) => Ok(*n as f64),
        Value::Blank => Ok(0.0),
        Value::Bool(b) => Ok(*b as u8 as f64),
        _ => dax_err("LINEST needs numeric values"),
    }
}

fn path_items(p: &str) -> Vec<&str> {
    if p.is_empty() { vec![] } else { p.split('|').collect() }
}

impl Model {
    fn related_cols(&self, a: &(String, String), b: &(String, String)) -> bool {
        self.rels.iter().any(|r| {
            let (f, t) = ((r.from.0.to_lowercase(), r.from.1.to_lowercase()), (r.to.0.to_lowercase(), r.to.1.to_lowercase()));
            (f == *a && t == *b) || (f == *b && t == *a)
        })
    }

    fn natural_join(&self, outer: bool, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Tbl> {
        let (lc, lr) = self.to_virt(self.table_expr(&args[0], ctx, home, vars)?)?;
        let (rc, rr) = self.to_virt(self.table_expr(&args[1], ctx, home, vars)?)?;
        // (left col, right col, same column -> merged)
        let mut pairs = vec![];
        let projected = args.iter().any(selectcolumns_root);
        for (i, (left_name, ll)) in lc.iter().enumerate() {
            for (j, (right_name, rl)) in rc.iter().enumerate() {
                let same_name = left_name.eq_ignore_ascii_case(right_name);
                match (ll, rl) {
                    (Some(a), Some(b)) if a == b && same_name => pairs.push((i, j, true)),
                    (Some(a), Some(b)) if !projected && a != b && self.related_cols(a, b) => pairs.push((i, j, false)),
                    (None, None) if same_name => pairs.push((i, j, true)),
                    _ => {}
                }
            }
        }
        if pairs.is_empty() {
            return dax_err("No common join columns detected");
        }
        let mut index: HashMap<Vec<Key>, Vec<usize>> = HashMap::new();
        for (n, r) in rr.iter().enumerate() {
            index.entry(pairs.iter().map(|p| r[p.1].key()).collect()).or_default().push(n);
        }
        let drop: HashSet<usize> = pairs.iter().filter(|p| p.2).map(|p| p.1).collect();
        let keep: Vec<usize> = (0..rc.len()).filter(|j| !drop.contains(j)).collect();
        let mut rows = vec![];
        for l in &lr {
            match index.get(&pairs.iter().map(|p| l[p.0].key()).collect::<Vec<_>>()) {
                Some(ms) => {
                    for &m in ms {
                        if rows.len() % 1024 == 0 { eval_checkpoint()?; }
                        rows.push(l.iter().cloned().chain(keep.iter().map(|&j| rr[m][j].clone())).collect());
                    }
                }
                None if outer => rows.push(l.iter().cloned().chain(keep.iter().map(|_| Value::Blank)).collect()),
                None => {}
            }
        }
        let cols = lc.iter().cloned().chain(keep.iter().map(|&j| rc[j].clone())).collect();
        Ok(Tbl::Virt { cols, rows })
    }

    fn substitute_with_index(&self, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Tbl> {
        let (tc, tr) = self.to_virt(self.table_expr(&args[0], ctx, home, vars)?)?;
        let Value::Str(name) = self.eval(&args[1], ctx, home, vars)? else { return dax_err("SUBSTITUTEWITHINDEX needs a column name") };
        let (ic, ir) = self.to_virt(self.table_expr(&args[2], ctx, home, vars)?)?;
        // table columns that also appear in the index table (same lineage, else same name)
        let mut matched: Vec<(usize, usize)> = vec![]; // (index col, table col)
        for (j, (jn, jl)) in ic.iter().enumerate() {
            let hit = tc.iter().position(|(n, l)| match (l, jl) { (Some(a), Some(b)) => a == b, _ => n.eq_ignore_ascii_case(jn) });
            // index columns without a counterpart only take part in the ordering
            if let Some(i) = hit {
                matched.push((j, i));
            }
        }
        if matched.is_empty() {
            return dax_err("SUBSTITUTEWITHINDEX: no matching column");
        }
        let mut orders: Vec<(&Expr, bool)> = vec![];
        let mut i = 3;
        while i < args.len() {
            let (desc, has) = desc_flag(args.get(i + 1));
            // engine-verified: without a direction the order is descending
            orders.push((&args[i], desc || !has));
            i += if has { 2 } else { 1 };
        }
        let src = Tbl::Virt { cols: ic.clone(), rows: ir.clone() };
        let mut keys: Vec<Vec<Value>> = vec![];
        if orders.is_empty() {
            keys = ir.clone();
        } else {
            self.each_row(&src, ctx, |_, c| {
                keys.push(orders.iter().map(|(e, _)| self.eval(e, c, home, vars)).collect::<R<Vec<_>>>()?);
                Ok(())
            })?;
        }
        let mut ord: Vec<usize> = (0..ir.len()).collect();
        ord.sort_by(|&a, &b| {
            for (k, d) in orders.iter().map(|o| o.1).chain(std::iter::repeat(false)).take(keys.first().map_or(0, |k| k.len())).enumerate() {
                let o = self.cmp_values(&keys[a][k], &keys[b][k]);
                let o = if d { o.reverse() } else { o };
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            std::cmp::Ordering::Equal
        });
        let mut pos: HashMap<Vec<Key>, usize> = HashMap::new();
        for (p, &r) in ord.iter().enumerate() {
            pos.entry(matched.iter().map(|m| ir[r][m.0].key()).collect()).or_insert(p);
        }
        let drop: HashSet<usize> = matched.iter().map(|m| m.1).collect();
        let cols: Vec<(String, Lineage)> = tc.iter().enumerate().filter(|(i, _)| !drop.contains(i)).map(|(_, c)| c.clone()).chain([(name.to_string(), None)]).collect();
        // engine-verified: rows without a counterpart in the index table are dropped
        let rows = tr
            .iter()
            .filter_map(|r| {
                let k: Vec<Key> = matched.iter().map(|m| r[m.1].key()).collect();
                let ix = Value::Num(*pos.get(&k)? as f64);
                Some(r.iter().enumerate().filter(|(i, _)| !drop.contains(i)).map(|(_, v)| v.clone()).chain([ix]).collect())
            })
            .collect();
        Ok(Tbl::Virt { cols, rows })
    }

    fn table_of(&self, a: &Expr, ctx: &Ctx, home: &str) -> R<Tbl> {
        let t = match a {
            Expr::Column { table, .. } => self.table(table)?.name.clone(),
            Expr::Bracket(n) => match self.measures.get(&n.to_lowercase()) {
                Some((h, _)) => self.table(h)?.name.clone(),
                None => self.resolve_col(a, home)?.0,
            },
            Expr::Ident(t) => self.table(t)?.name.clone(),
            _ => return dax_err("TABLEOF needs a column or measure reference"),
        };
        Ok(Tbl::Phys { idx: self.visible_idx(&t, ctx)?, table: t })
    }

    fn column_statistics(&self) -> Tbl {
        let cols = ["Table Name", "Column Name", "Min", "Max", "Cardinality", "Max Length"].iter().map(|c| (c.to_string(), None)).collect();
        let mut rows = vec![];
        for t in &self.tables {
            rows.push(vec![Value::Str(t.name.clone().into()), Value::Str(crate::info::ROW_NUMBER.into()), Value::Blank, Value::Blank, Value::Num(t.rows() as f64), Value::Blank]);
            for (n, v) in &t.cols {
                let nonblank: Vec<&Value> = v.iter().filter(|x| **x != Value::Blank).collect();
                let (mut mn, mut mx): (Option<&Value>, Option<&Value>) = (None, None);
                for x in &nonblank {
                    if mn.is_none_or(|m| self.cmp_values(x, m) == std::cmp::Ordering::Less) {
                        mn = Some(x);
                    }
                    if mx.is_none_or(|m| self.cmp_values(x, m) == std::cmp::Ordering::Greater) {
                        mx = Some(x);
                    }
                }
                let card = v.iter().map(|x| x.key()).collect::<HashSet<_>>().len();
                let maxlen = nonblank.iter().filter_map(|x| if let Value::Str(s) = x { Some(s.chars().count()) } else { None }).max();
                rows.push(vec![Value::Str(t.name.clone().into()), Value::Str(n.clone().into()), mn.cloned().unwrap_or(Value::Blank), mx.cloned().unwrap_or(Value::Blank), Value::Num(card as f64), maxlen.map_or(Value::Blank, |l| Value::Num(l as f64))]);
            }
        }
        Tbl::Virt { cols, rows }
    }

    pub(crate) fn table_m10(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Tbl>> {
        if f.starts_with("INFO.") {
            return self.info_table(f);
        }
        Ok(Some(match f {
            "NATURALINNERJOIN" | "NATURALLEFTOUTERJOIN" if args.len() == 2 => self.natural_join(f == "NATURALLEFTOUTERJOIN", args, ctx, home, vars)?,
            "SUBSTITUTEWITHINDEX" if args.len() >= 4 => self.substitute_with_index(args, ctx, home, vars)?,
            "TABLEOF" | "DETAILROWS" if args.len() == 1 => self.table_of(&args[0], ctx, home)?,
            "COLUMNSTATISTICS" => self.column_statistics(),
            "LINEST" if args.len() >= 2 => {
                let ncols = args.iter().take_while(|a| matches!(a, Expr::Column { .. })).count();
                if ncols < 2 {
                    return dax_err("The LINEST function only accepts a column reference as the argument number 1.");
                }
                let constant = match args.get(ncols) {
                    None => true,
                    Some(e) => match as_const(e) {
                        Some(b) => b,
                        None => return dax_err(&format!("The LINEST function only accepts a column reference as the argument number {}.", ncols + 1)),
                    },
                };
                let (t0, _) = self.resolve_col(&args[0], home)?;
                let col = |e: &Expr| -> R<Vec<f64>> {
                    let (t, c) = self.resolve_col(e, home)?;
                    if !t.eq_ignore_ascii_case(&t0) {
                        return dax_err("LINEST columns must be from the same table");
                    }
                    self.visible(&t, &c, ctx)?.iter().map(num_or_err).collect()
                };
                let y = col(&args[0])?;
                let xs: Vec<Vec<f64>> = args[1..ncols].iter().map(col).collect::<R<_>>()?;
                linest_table(&ols(&y, &xs, constant), constant)
            }
            "LINESTX" if args.len() >= 3 => {
                let mut xe: Vec<&Expr> = args[2..].iter().collect();
                let constant = match xe.last().and_then(|e| as_const(e)) {
                    Some(b) if xe.len() > 1 => {
                        xe.pop();
                        b
                    }
                    _ => true,
                };
                let tbl = self.table_expr(&args[0], ctx, home, vars)?;
                let mut y = vec![];
                let mut xs: Vec<Vec<f64>> = vec![vec![]; xe.len()];
                self.each_row(&tbl, ctx, |_, c| {
                    // engine-verified: a row whose regressor column is blank (the blank member of a dimension) is skipped;
                    // other blanks count as 0
                    let mut vals = vec![self.eval(&args[1], c, home, vars)?];
                    for e in &xe {
                        vals.push(self.eval(e, c, home, vars)?);
                    }
                    if xe.iter().zip(&vals[1..]).any(|(e, v)| matches!(e, Expr::Column { .. }) && *v == Value::Blank) {
                        return Ok(());
                    }
                    y.push(num_or_err(&vals[0])?);
                    for (j, v) in vals[1..].iter().enumerate() {
                        xs[j].push(num_or_err(v)?);
                    }
                    Ok(())
                })?;
                linest_table(&ols(&y, &xs, constant), constant)
            }
            "TOPNSKIP" => return dax_err("The TOPNSKIP function is incompatible with the DirectQuery data source, as it does not support skipping rows before returning the result rows."),
            "SAMPLEAXISWITHLOCALMINMAX" | "SAMPLECARTESIANPOINTSBYCOVER" => return dax_err("sampling functions need a visual query"),
            "ALLCROSSFILTERED" => return dax_err("ALLCROSSFILTERED function cannot be used as a table expression. It can appear only as a filter in CALCULATE."),
            "ROLLUP" | "ROLLUPGROUP" => return dax_err(&format!("{f} function can only be used on groupBy_ColumnName parameters of the SUMMARIZE function.")),
            "NONVISUAL" => return dax_err("'NONVISUAL' function can only be used as a value filter of SUMMARIZECOLUMNS."),
            _ if WEEK_FNS.contains(&f) => return dax_err(&format!("{f}'s parameter 1 must be a calendar reference.")),
            _ => return Ok(None),
        }))
    }

    /// CALCULATE filter ALLCROSSFILTERED(table): clears the filters of the table and of every table connected to it by relationships.
    pub(crate) fn all_cross_filtered(&self, t: &str, ctx: &mut Ctx) -> R<()> {
        let mut seen = vec![self.table(t)?.name.to_lowercase()];
        let mut i = 0;
        while i < seen.len() {
            let cur = seen[i].clone();
            for r in &self.rels {
                let (a, b) = (r.from.0.to_lowercase(), r.to.0.to_lowercase());
                for (x, y) in [(&a, &b), (&b, &a)] {
                    if *x == cur && !seen.contains(y) {
                        seen.push(y.clone());
                    }
                }
            }
            i += 1;
        }
        for tl in seen {
            ctx.filters.retain(|k, _| k.0 != tl);
            ctx.rowsets.remove(&tl);
            ctx.pins.remove(&tl);
        }
        Ok(())
    }

    /// Group-by columns a NONVISUAL filter may touch: all of its columns must be group-by columns.
    pub(crate) fn check_nonvisual(&self, e: &Expr, groups: &[(String, String)], home: &str) -> R<()> {
        let mut cols = vec![];
        collect_cols(e, &mut cols);
        if matches!(e, Expr::Binary { .. } | Expr::In { .. }) {
            if let Some((t, c)) = cols.first() {
                return dax_err(&format!("A single value for column '{c}' in table '{t}' cannot be determined."));
            }
        }
        for (t, c) in cols {
            let t = self.table(&t).map(|x| x.name.to_lowercase()).unwrap_or(t);
            if !groups.iter().any(|g| g.0.to_lowercase() == t && g.1.to_lowercase() == c) {
                return dax_err("NONVISUAL function cannot be applied on non group-by columns.");
            }
        }
        let _ = home;
        Ok(())
    }

    pub(crate) fn scalar_m10(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Value>> {
        let ev = |i: usize| self.eval(&args[i], ctx, home, vars);
        Ok(Some(match f {
            "CUSTOMDATA" => Value::Blank,
            _ if VISUAL_CALC.contains(&f) => return dax_err(&format!("{f} can only be used in the expression of a visual calculation.")),
            "APPROXIMATEDISTINCTCOUNT" => return dax_err("The function APPROXIMATEDISTINCTCOUNT isn't supported for this storage mode."),
            "RANK.EQ" if args.len() >= 2 => {
                let (t, c) = match &args[1] {
                    e @ (Expr::Column { .. } | Expr::Bracket(_)) => self.resolve_col(e, home)?,
                    _ => return dax_err("The RANK.EQ function only accepts a column reference as the argument number 2."),
                };
                let v = ev(0)?;
                let asc = match args.get(2) {
                    Some(Expr::Ident(o)) => o.eq_ignore_ascii_case("ASC"),
                    Some(Expr::Num(n)) => n != "0",
                    _ => false,
                };
                let vals = self.visible(&t, &c, ctx)?;
                if v == Value::Blank || !vals.iter().any(|x| x.key() == v.key()) {
                    return Ok(Some(Value::Blank));
                }
                let better = vals.iter().filter(|x| **x != Value::Blank && (if asc { self.cmp_values(x, &v) == std::cmp::Ordering::Less } else { self.cmp_values(x, &v) == std::cmp::Ordering::Greater })).count();
                Value::Num((better + 1) as f64)
            }
            "PATH" if args.len() == 2 => {
                let (Ok((t1, c1)), Ok((t2, c2))) = (self.resolve_col(&args[0], home), self.resolve_col(&args[1], home)) else {
                    return dax_err("Function Path expects a column reference as argument number 1.");
                };
                if !t1.eq_ignore_ascii_case(&t2) || c1.eq_ignore_ascii_case(&c2) {
                    return dax_err("The columns specified in the PATH function must be from the same table, have the same data type and that type must be Integer or Text. It is incorrect to reference the same column twice.");
                }
                let tab = self.table(&t1)?;
                let (ids, parents) = (tab.col(&c1).ok_or_else(|| Unsupported(format!("column {c1}")))?, tab.col(&c2).ok_or_else(|| Unsupported(format!("column {c2}")))?);
                // a table defined by the query behaves as a computed table even when its rows are iterated physically
                let phys = ctx.rows.iter().rev().find_map(|r| match r { RowCtx::Phys(t, i) => Some((t.to_string(), *i)), _ => None });
                let virt_row = phys.is_none() || self.query_tables.contains(&t1.to_lowercase());
                if virt_row && ids.iter().any(|v| matches!(v, Value::Str(_))) {
                    return dax_err("The following system error occurred: PATH over text columns of a computed table.");
                }
                let (rt, ri) = match phys {
                    Some(r) => r,
                    None => {
                        // row of a computed table (ADDCOLUMNS over a virtual table): locate the model row by its id value
                        let want = (t1.to_lowercase(), c1.to_lowercase());
                        let Some(v) = ctx.rows_with(&want.0, &want.1).find_map(|h| if let RowHit::Val(v) = h { Some(v.key()) } else { None }) else { return dax_err("PATH needs a row context") };
                        let Some(i) = ids.iter().position(|x| x.key() == v) else { return dax_err("PATH needs a row context") };
                        (want.0, i)
                    }
                };
                if rt != t1.to_lowercase() {
                    return dax_err("PATH needs a row context of its table");
                }
                let ri = &ri;
                let mut parent_of: HashMap<Key, Value> = HashMap::new();
                for (i, p) in ids.iter().zip(parents) {
                    parent_of.entry(i.key()).or_insert_with(|| p.clone());
                }
                let show = |v: &Value| text(v);
                let mut path = vec![ids[*ri].clone()];
                let mut cur = ids[*ri].clone();
                loop {
                    let p = parent_of[&cur.key()].clone();
                    if p == Value::Blank || p.key() == cur.key() {
                        break;
                    }
                    if !parent_of.contains_key(&p.key()) {
                        if virt_row {
                            // engine-verified: in a computed table an unknown parent simply ends the path
                            path.push(p.clone());
                            break;
                        }
                        return dax_err(&format!("The value '{}' in '{t1}'[{c2}] must also exist in '{t1}'[{c1}]. Please add the missing data and try again.", show(&p)));
                    }
                    if path.iter().any(|x| x.key() == p.key()) {
                        return dax_err("The PATH function has found a loop");
                    }
                    path.push(p.clone());
                    cur = p;
                }
                path.reverse();
                Value::Str(path.iter().map(show).collect::<Vec<_>>().join("|").into())
            }
            "PATHLENGTH" | "PATHITEM" | "PATHITEMREVERSE" | "PATHCONTAINS" if !args.is_empty() => {
                let p = match ev(0)? {
                    Value::Blank => return Ok(Some(Value::Blank)),
                    v => text(&v),
                };
                let items = path_items(&p);
                match f {
                    "PATHLENGTH" => Value::Num(items.len() as f64),
                    "PATHCONTAINS" => {
                        let want = text(&ev(1)?);
                        Value::Bool(items.iter().any(|i| i.eq_ignore_ascii_case(&want)))
                    }
                    _ => {
                        let k = match ev(1)? {
                            Value::Num(n) | Value::Currency(n) => n as i64,
                            Value::Int(n) => n,
                            _ => return dax_err("PATHITEM position must be a number"),
                        };
                        let n = items.len() as i64;
                        if !(1..=n).contains(&k) {
                            return Ok(Some(Value::Blank));
                        }
                        let idx = if f == "PATHITEM" { k - 1 } else { n - k };
                        let item = items[idx as usize];
                        let as_int = matches!(args.get(2), Some(Expr::Ident(t)) if t.eq_ignore_ascii_case("INTEGER")) || matches!(args.get(2), Some(Expr::Num(n)) if n == "1");
                        if as_int { match Value::number_literal(item.trim()) { Some(n) => n, None => return dax_err(&format!("Cannot convert value '{item}' of type Text to type Number.")) } } else { Value::Str(item.to_string().into()) }
                    }
                }
            }
            _ if WEEK_FNS.contains(&f) => return dax_err(&format!("{f}'s parameter 1 must be a calendar reference.")),
            _ => return Ok(None),
        }))
    }
}

#[allow(dead_code)]
fn _unused() -> Vec<Key> {
    str_key(&Value::Blank)
}

/// True when the table expression is SELECTCOLUMNS, possibly under FILTER.
fn selectcolumns_root(e: &Expr) -> bool {
    match e {
        Expr::Call { name, .. } if name.eq_ignore_ascii_case("SELECTCOLUMNS") => true,
        Expr::Call { name, args } if name.eq_ignore_ascii_case("FILTER") => args.first().is_some_and(selectcolumns_root),
        _ => false,
    }
}
