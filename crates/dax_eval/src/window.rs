//! Window functions (WINDOW, OFFSET, INDEX, RANK, ROWNUMBER), ORDERBY / PARTITIONBY, the blank member of dimensions,
//! week-based helpers and a few table functions. Behavior verified against the live engine (oracle/model_cases3.py).

use super::*;
use crate::context::RowCtx;
use crate::tables::{Lineage, Tbl};

type Cols = Vec<(String, Lineage)>;

struct Rel {
    cols: Cols,
    rows: Vec<Vec<Value>>,
}

fn kw(e: &Expr) -> Option<String> {
    match e {
        Expr::Ident(i) => Some(i.to_uppercase()),
        _ => None,
    }
}

impl Model {
    /// Does some relationship (active or not) point at `t` with foreign keys that find no member? Then `t` has a blank member.
    pub(crate) fn has_blank_member(&self, t: &str) -> bool {
        let key = t.to_lowercase();
        if let Some(v) = self.orphans.borrow().get(&key) {
            return *v;
        }
        let mut found = false;
        for r in self.rels.iter().filter(|r| r.to.0.eq_ignore_ascii_case(t)) {
            let (Ok(one), Ok(many)) = (self.table(&r.to.0), self.table(&r.from.0)) else { continue };
            let (Some(pk), Some(fk)) = (one.col(&r.to.1), many.col(&r.from.1)) else { continue };
            let mixed = text_number_pair(pk, fk);
            let keys: HashSet<Key> = pk.iter().map(|v| self.join_key(v.key(), mixed)).collect();
            if fk.iter().any(|v| !keys.contains(&self.join_key(v.key(), mixed))) {
                found = true;
                break;
            }
        }
        self.orphans.borrow_mut().insert(key, found);
        found
    }

    /// Parse ORDERBY(...) / PARTITIONBY(...) / MATCHBY(...) arguments among `args`.
    fn win_args<'a>(&self, args: &'a [Expr]) -> (Vec<(&'a Expr, bool)>, Vec<&'a Expr>) {
        let (mut order, mut part) = (vec![], vec![]);
        for a in args {
            match a {
                Expr::Call { name, args: inner } if name.eq_ignore_ascii_case("ORDERBY") => {
                    let mut i = 0;
                    while i < inner.len() {
                        let desc = matches!(inner.get(i + 1), Some(Expr::Ident(o)) if o.eq_ignore_ascii_case("DESC")) || matches!(inner.get(i + 1), Some(Expr::Num(n)) if n == "0");
                        let has_dir = matches!(inner.get(i + 1), Some(Expr::Ident(o)) if ["ASC", "DESC"].contains(&o.to_uppercase().as_str())) || matches!(inner.get(i + 1), Some(Expr::Num(_)));
                        order.push((&inner[i], desc));
                        i += if has_dir { 2 } else { 1 };
                    }
                }
                Expr::Call { name, args: inner } if name.eq_ignore_ascii_case("PARTITIONBY") => part.extend(inner.iter()),
                _ => {}
            }
        }
        (order, part)
    }

    /// Relation rows sorted by partition then order keys; plus the indices of the current rows implied by the context.
    fn win_setup(&self, relation: &Expr, rest: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<(Rel, Vec<usize>, Vec<usize>, Vec<Vec<Value>>, Vec<Vec<Value>>)> {
        let tbl = self.table_expr(relation, ctx, home, vars)?;
        let (cols, rows) = self.to_virt(tbl)?;
        let (order, part) = self.win_args(rest);
        // partition columns -> indices into the relation
        let find = |e: &Expr| -> R<usize> {
            let (t, c) = match e {
                Expr::Column { table, col, .. } => (Some(table.to_lowercase()), col.to_lowercase()),
                Expr::Bracket(c) => (None, c.to_lowercase()),
                _ => return unsupported("PARTITIONBY needs columns"),
            };
            cols.iter().position(|(n, lin)| n.to_lowercase() == c && t.as_ref().is_none_or(|t| lin.as_ref().is_none_or(|l| l.0 == *t))).ok_or_else(|| Unsupported(format!("column {c} is not in the relation")))
        };
        let pidx: Vec<usize> = part.iter().map(|e| find(e)).collect::<R<_>>()?;
        // order keys per row: given expressions evaluated per relation row, or all columns ascending
        let src = Tbl::Virt { cols: cols.clone(), rows: rows.clone() };
        let mut keys: Vec<Vec<Value>> = vec![vec![]; rows.len()];
        let mut desc: Vec<bool> = vec![];
        if order.is_empty() {
            for (i, r) in rows.iter().enumerate() {
                keys[i] = r.clone();
            }
            desc = vec![false; cols.len()];
        } else {
            desc = order.iter().map(|(_, d)| *d).collect();
            self.each_row(&src, ctx, |n, c| {
                keys[n] = order.iter().map(|(e, _)| self.eval(e, c, home, vars)).collect::<R<Vec<_>>>()?;
                Ok(())
            })?;
        }
        let part_keys: Vec<Vec<Value>> = rows.iter().map(|r| pidx.iter().map(|&p| r[p].clone()).collect()).collect();
        let mut idx: Vec<usize> = (0..rows.len()).collect();
        idx.sort_by(|&a, &b| {
            let o = part_keys[a].iter().zip(&part_keys[b]).map(|(x, y)| self.cmp_values(x, y)).find(|o| *o != std::cmp::Ordering::Equal).unwrap_or(std::cmp::Ordering::Equal);
            if o != std::cmp::Ordering::Equal {
                return o;
            }
            for (k, d) in desc.iter().enumerate() {
                let o = self.cmp_values(&keys[a][k], &keys[b][k]);
                let o = if *d { o.reverse() } else { o };
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            for k in 0..rows[a].len() {
                let o = self.cmp_values(&rows[a][k], &rows[b][k]);
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            std::cmp::Ordering::Equal
        });
        // current rows: rows whose lineage columns agree with the filter context (and the enclosing row contexts)
        let mut current: Vec<usize> = vec![];
        'row: for (i, r) in rows.iter().enumerate() {
            for (k, (name, lin)) in cols.iter().enumerate() {
                let Some(l) = lin else { continue };
                if let Some(allowed) = ctx.filters.get(l) {
                    if !allowed.contains(&r[k].key()) {
                        continue 'row;
                    }
                }
                let _ = name;
                for v in ctx.rows.iter().filter_map(|r| if let RowCtx::Virt(v) = r { Some(v) } else { None }) {
                    if let Some(p) = v.cols.iter().position(|(_, vl)| vl.as_ref() == Some(l)) {
                        if v.vals[p].key() != r[k].key() {
                            continue 'row;
                        }
                    }
                }
            }
            current.push(i);
        }
        Ok((Rel { cols, rows }, idx, current, keys, part_keys))
    }

    pub(crate) fn window_table(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Tbl>> {
        let ev = |i: usize| self.eval(&args[i], ctx, home, vars);
        let num = |i: usize| -> R<i64> { match ev(i)? { Value::Num(n) | Value::Currency(n) => Ok(n as i64), Value::Int(n) => Ok(n), other => unsupported(format!("number expected, got {other:?}")) } };
        let (relation_pos, rest_from) = match f {
            "WINDOW" => (4, 5),
            "OFFSET" | "INDEX" => (1, 2),
            _ => return Ok(None),
        };
        // engine-verified: omitted arguments are accepted only when a MATCHBY follows them
        let has_matchby = args.iter().any(|a| matches!(a, Expr::Call { name, .. } if name.eq_ignore_ascii_case("MATCHBY")));
        if !has_matchby && args.iter().any(|a| matches!(a, Expr::Ident(i) if i.is_empty())) {
            return crate::scalar::dax_err("empty argument");
        }
        let Some(relation) = args.get(relation_pos) else { return unsupported(format!("{f} needs a relation")) };
        let (rel, sorted, current, _keys, part_keys) = self.win_setup(relation, &args[rest_from.min(args.len())..], ctx, home, vars)?;
        // positions of rows inside their partition, in sorted order
        let mut parts: Vec<(Vec<Value>, Vec<usize>)> = vec![];
        for &i in &sorted {
            match parts.iter_mut().find(|p| p.0.iter().zip(&part_keys[i]).all(|(a, b)| a.key() == b.key())) {
                Some(p) => p.1.push(i),
                None => parts.push((part_keys[i].clone(), vec![i])),
            }
        }
        let cur: HashSet<usize> = current.iter().copied().collect();
        let mut picked: Vec<usize> = vec![];
        for (_, members) in &parts {
            let n = members.len() as i64;
            let curs: Vec<i64> = members.iter().enumerate().filter(|(_, m)| cur.contains(m)).map(|(p, _)| p as i64).collect();
            let mut take = |lo: i64, hi: i64| {
                let (lo, hi) = (lo.max(0), hi.min(n - 1));
                for p in lo..=hi {
                    picked.push(members[p as usize]);
                }
            };
            match f {
                "INDEX" => {
                    if curs.is_empty() {
                        continue;
                    }
                    let k = num(0)?;
                    let p = if k > 0 { k - 1 } else if k < 0 { n + k } else { -1 };
                    if (0..n).contains(&p) {
                        take(p, p);
                    }
                }
                "OFFSET" => {
                    let d = num(0)?;
                    for &c in &curs {
                        let p = c + d;
                        if (0..n).contains(&p) {
                            take(p, p);
                        }
                    }
                }
                _ => {
                    let (from, ft, to, tt) = (num(0)?, kw(&args[1]).unwrap_or_default(), num(2)?, kw(&args[3]).unwrap_or_default());
                    let pos = |v: i64, ty: &str, c: i64| -> i64 { if ty == "REL" { c + v } else if v > 0 { v - 1 } else { n + v } };
                    if ft == "ABS" && tt == "ABS" || curs.is_empty() && false {
                        take(pos(from, &ft, 0), pos(to, &tt, 0));
                    } else {
                        for &c in &curs {
                            let (lo, hi) = (pos(from, &ft, c), pos(to, &tt, c));
                            if lo <= hi {
                                take(lo, hi);
                            }
                        }
                    }
                }
            }
        }
        // distinct rows in sorted order
        let rank: HashMap<usize, usize> = sorted.iter().enumerate().map(|(p, &i)| (i, p)).collect();
        picked.sort_by_key(|i| rank[i]);
        picked.dedup();
        Ok(Some(Tbl::Virt { cols: rel.cols.clone(), rows: picked.iter().map(|&i| rel.rows[i].clone()).collect() }))
    }

    /// RANK(ties, relation, orderBy, blanks, partitionBy, matchBy, reset) and ROWNUMBER(relation, orderBy, ...).
    pub(crate) fn rank_value(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<Value>> {
        let (dense, relation, rest) = if f == "RANK" {
            let ties = kw(&args[0]).unwrap_or_else(|| "SKIP".into());
            (ties == "DENSE", args.get(1), 2)
        } else {
            (false, args.first(), 1)
        };
        let Some(relation) = relation else { return unsupported(format!("{f} needs a relation")) };
        if let Some(i) = args.iter().position(|a| matches!(a, Expr::Ident(i) if i.is_empty())).filter(|_| f == "ROWNUMBER") {
            return crate::scalar::dax_err(&format!("Argument '{}' in {f} function is required.", i + 1));
        }
        let (rel, sorted, current, keys, part_keys) = self.win_setup(relation, &args[rest.min(args.len())..], ctx, home, vars)?;
        let _ = rel;
        if current.len() != 1 {
            return Ok(Some(Value::Blank));
        }
        let me = current[0];
        let mine: Vec<&usize> = sorted.iter().filter(|&&i| part_keys[i].iter().zip(&part_keys[me]).all(|(a, b)| a.key() == b.key())).collect();
        let pos = mine.iter().position(|&&i| i == me).unwrap_or(0);
        if f == "ROWNUMBER" {
            return Ok(Some(Value::Num((pos + 1) as f64)));
        }
        let order_len = keys[me].len();
        let before: Vec<&usize> = mine[..pos].iter().copied().filter(|&&i| (0..order_len).any(|k| keys[i][k].key() != keys[me][k].key())).collect();
        let r = if dense {
            let mut seen = HashSet::new();
            before.iter().filter(|&&&i| seen.insert(keys[i].iter().map(|v| v.key()).collect::<Vec<_>>())).count() + 1
        } else {
            before.len() + 1
        };
        Ok(Some(Value::Num(r as f64)))
    }
}
