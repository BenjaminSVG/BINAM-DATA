//! «Mostrar valor como» computed in the engine: a measure spec of `/api/query` may carry `show`, and the request `nrow`
//! (how many leading groups are rows/categories; the rest are columns/series, default all). The percent modes divide by a
//! real total from a second query with the same filters and fewer groups, i.e. DIVIDE([m], CALCULATE([m], ALL(...))), so
//! they are right for non-additive measures too. The sequence modes (running total, differences, rank) walk the finished
//! rows in their order, restarting for every combination of the other groups (series, parents).

use dax_eval::{value_json, Model, Query, QueryResult, Value};
use serde_json::Value as Json;
use std::collections::HashMap;

pub const MODES: [&str; 12] = ["pct", "pctcol", "pctrow", "pctparent", "running", "diffprev", "diffnext", "difffirst", "difflast", "pctdiffprev", "pctdiffnext", "rank"];

fn key(row: &[Value], idx: &[usize]) -> String {
    idx.iter().map(|&k| value_json(&row[k]).to_string()).collect::<Vec<_>>().join("\u{1}")
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Int(n) => Some(*n as f64),
        Value::Num(n) | Value::Currency(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn out(v: Option<f64>) -> Value {
    v.filter(|x| x.is_finite()).map_or(Value::Blank, Value::Num)
}

pub fn apply(model: &Model, b: &Json, q: &Query, r: &mut QueryResult) -> Result<(), String> {
    let ng = q.groups.len();
    let nrow = b["nrow"].as_u64().map_or(ng, |n| (n as usize).min(ng));
    for (i, m) in b["measures"].as_array().map_or(&[][..], |a| a.as_slice()).iter().enumerate() {
        let Some(mode) = m["show"].as_str() else { continue };
        if !MODES.contains(&mode) {
            return Err(format!("«mostrar valor como» no admitido: {mode}"));
        }
        let j = ng + i;
        if j >= r.columns.len() || i >= q.measures.len() {
            continue;
        }
        let old: Vec<Option<f64>> = r.rows.iter().map(|x| num(&x[j])).collect();
        let new: Vec<Option<f64>> = if matches!(mode, "pct" | "pctcol" | "pctrow" | "pctparent") {
            let s: Vec<usize> = match mode {
                "pct" => vec![],
                "pctcol" => (nrow..ng).collect(),
                "pctrow" => (0..nrow).collect(),
                _ => (0..nrow.saturating_sub(1)).chain(nrow..ng).collect(),
            };
            let tq = Query { groups: s.iter().map(|&k| q.groups[k].clone()).collect(), measures: vec![q.measures[i].clone()], filters: q.filters.clone(), order: None, limit: 1_000_000 };
            let tr = model.query(&tq).map_err(|e| e.0.trim_start_matches('#').to_string())?;
            let kk: Vec<usize> = (0..s.len()).collect();
            let tot: HashMap<String, f64> = tr.rows.iter().filter_map(|x| num(&x[s.len()]).map(|t| (key(x, &kk), t))).collect();
            r.rows.iter().zip(&old).map(|(x, v)| match (v, tot.get(&key(x, &s))) { (Some(v), Some(t)) if *t != 0.0 => Some(v / t), _ => None }).collect()
        } else {
            let part: Vec<usize> = (0..ng).filter(|&k| nrow == 0 || k != nrow - 1).collect();
            let mut order: Vec<String> = vec![];
            let mut seqs: HashMap<String, Vec<usize>> = HashMap::new();
            for (t, x) in r.rows.iter().enumerate() {
                let k = key(x, &part);
                seqs.entry(k.clone()).or_insert_with(|| { order.push(k); vec![] }).push(t);
            }
            let mut new = vec![None; old.len()];
            for k in &order {
                let ix = &seqs[k];
                let v: Vec<Option<f64>> = ix.iter().map(|&t| old[t]).collect();
                let mut run = 0.0;
                for (p, &t) in ix.iter().enumerate() {
                    let at = |q: Option<usize>| q.and_then(|q| v.get(q).copied().flatten());
                    let cur = v[p];
                    let (prev, next) = (at(p.checked_sub(1)), at(Some(p + 1)));
                    let rel = |c: Option<f64>, o: Option<f64>| match (c, o) { (Some(c), Some(o)) if o != 0.0 => Some((c - o) / o.abs()), _ => None };
                    let dif = |c: Option<f64>, o: Option<f64>| match (c, o) { (Some(c), Some(o)) => Some(c - o), _ => None };
                    new[t] = match mode {
                        "running" => cur.map(|c| { run += c; run }),
                        "diffprev" => dif(cur, prev),
                        "diffnext" => dif(cur, next),
                        "difffirst" => dif(cur, at(Some(0))),
                        "difflast" => dif(cur, at(Some(v.len() - 1))),
                        "pctdiffprev" => rel(cur, prev),
                        "pctdiffnext" => rel(cur, next),
                        _ => cur.map(|c| 1.0 + v.iter().flatten().filter(|o| **o > c).count() as f64),
                    };
                }
            }
            new
        };
        for (x, v) in r.rows.iter_mut().zip(new) {
            x[j] = out(v);
        }
    }
    Ok(())
}
