//! Table.FuzzyJoin, Table.FuzzyNestedJoin, Table.FuzzyGroup and Table.AddFuzzyClusterColumn.
//! Written only from the behavioural specification in notes/10-fuzzy-spec.md (section numbers are cited in the comments, "spec §x").

use crate::eval::apply;
use crate::ty::Ty;
use crate::value::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub const NAMES: &[&str] = &["Table.FuzzyJoin", "Table.FuzzyNestedJoin", "Table.FuzzyGroup", "Table.AddFuzzyClusterColumn"];

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).map(|v| v.strip()).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn xerr<T>(m: impl Into<String>) -> R<T> {
    err("Expression.Error", m)
}

// ------------------------------------------------------------------ options (spec §1)

struct Opts {
    thr: f64,
    ic: bool,
    isp: bool,
    nmatch: usize,
    sim_col: Option<String>,
    trans: Vec<(String, String)>,
}

fn field<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v.strip() {
        Value::Record(r) => r.iter().find(|(n, _)| n == k).map(|(_, x)| x).filter(|x| !matches!(x.strip(), Value::Null)),
        _ => None,
    }
}

fn parse_opts(v: Option<&Value>) -> R<Opts> {
    let mut o = Opts { thr: 0.8, ic: true, isp: true, nmatch: usize::MAX, sim_col: None, trans: vec![] };
    let Some(v) = v.map(|x| x.strip()).filter(|x| !matches!(x, Value::Null)) else { return Ok(o) };
    if !matches!(v, Value::Record(_)) {
        return xerr("The options must be a record.");
    }
    if let Some(x) = field(v, "Threshold") {
        o.thr = x.as_num()?;
    }
    if let Some(x) = field(v, "IgnoreCase") {
        o.ic = x.as_bool()?;
    }
    if let Some(x) = field(v, "IgnoreSpace") {
        o.isp = x.as_bool()?;
    }
    if let Some(x) = field(v, "NumberOfMatches") {
        let n = x.as_num()?;
        o.nmatch = if n < 0.0 { 0 } else { n as usize };
    }
    if let Some(x) = field(v, "SimilarityColumnName") {
        o.sim_col = Some(x.as_text()?.to_string());
    }
    if let Some(x) = field(v, "TransformationTable") {
        let t = x.as_table()?;
        let (Some(f), Some(to)) = (t.cols.iter().position(|c| c == "From"), t.cols.iter().position(|c| c == "To")) else { return xerr("The TransformationTable needs the text columns From and To.") };
        for r in &t.rows {
            o.trans.push((r[f].as_text()?.to_string(), r[to].as_text()?.to_string()));
        }
    }
    Ok(o)
}

// ------------------------------------------------------------------ text preparation (spec §2.1)

fn in_ranges(t: &[(u32, u32)], c: u32) -> bool {
    match t.binary_search_by(|&(lo, hi)| if c < lo { std::cmp::Ordering::Greater } else if c > hi { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }) {
        Ok(_) => true,
        Err(_) => false,
    }
}

/// spec §2.1: NFD without non-spacing marks, optional invariant lowercase, words = letters and digits; S* symbols vanish without splitting; everything else separates.
fn tokenize(s: &str, ic: bool) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut buf = [0u32; 0];
    let _ = &mut buf;
    for c in s.chars() {
        let dec: Option<&str> = DECOMP.binary_search_by_key(&(c as u32), |e| e.0).ok().map(|i| DECOMP[i].1);
        let mut one = [0u8; 4];
        let seq: &str = dec.unwrap_or_else(|| c.encode_utf8(&mut one));
        for ch in seq.chars() {
            let cp = ch as u32;
            if in_ranges(MARK_RANGES, cp) || in_ranges(SYMBOL_RANGES, cp) {
                continue;
            }
            if ch.is_alphanumeric() {
                if ic {
                    cur.extend(ch.to_lowercase());
                } else {
                    cur.push(ch);
                }
            } else if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn cell_text(v: &Value) -> R<Option<String>> {
    match v.strip() {
        Value::Null => Ok(None),
        Value::Text(s) => Ok(Some(s.clone())),
        Value::Err(e) => Err((**e).clone()),
        _ => xerr("Fuzzy matching columns must be of type text."),
    }
}

// ------------------------------------------------------------------ weights, vocabulary, rules (spec §2.2, §4)

fn round_even(x: f64) -> f64 {
    let f = x.floor();
    let d = x - f;
    if d < 0.5 {
        f
    } else if d > 0.5 {
        f + 1.0
    } else if f % 2.0 == 0.0 {
        f
    } else {
        f + 1.0
    }
}

/// spec §2.2: integer weight from the reference table size and the document frequency (unknown tokens count as df = 2).
fn token_weight(n: usize, df: Option<usize>) -> f64 {
    let d = df.unwrap_or(2) as f64;
    let w = round_even((n as f64 / d).ln().max(1.0));
    w.max(1.0)
}

struct Rule {
    s: usize,
    e: usize,
    tg: Vec<u32>,
    pen: f64,
}

/// A left record prepared for scoring: tokens, unit rules per token (spec §4.1, §4.4), multi-token rules (§4.2-4.4) and their non-overlapping subsets (§5).
struct LP {
    toks: Vec<u32>,
    unit: Vec<Vec<(u32, f64)>>,
    multi: Vec<Rule>,
    sets: Vec<Vec<usize>>,
    sigs: Vec<HashSet<i64>>,
}

/// A right record: tokens plus the alternative spellings its static rules give (spec §4.4: static rules also act on the right side).
struct RP {
    toks: Vec<u32>,
    alt: Vec<Vec<(u32, f64)>>,
    multi: Vec<Rule>,
    sets: Vec<Vec<usize>>,
    sig: HashSet<i64>,
}

struct Ctx {
    thr: f64,
    isp: bool,
    nref: usize,
    df: Vec<HashMap<String, usize>>,
    vocab: Vec<Vec<String>>,
    pairs: Vec<HashSet<(String, String)>>,
    rid: HashMap<(usize, String), i64>,
    map: HashMap<(usize, String), u32>,
    wt: Vec<f64>,
    rids: Vec<i64>,
    stat: Vec<(Vec<String>, Vec<String>)>,
    next_neg: i64,
    edit_cache: HashMap<(usize, String), Vec<(u32, f64)>>,
}

/// spec §4.1: weighted edit distance. Insert/delete/substitute 10; adjacent transposition 9 (14 at positions 1-2; digit pairs 15 before position 5, else 10);
/// moving one character over two neighbours costs 10 when the window ends at position >= 5 (else 20).
fn edit_cost(t: &[char], u: &[char]) -> u32 {
    let (n, m) = (t.len(), u.len());
    let mut d = vec![vec![u32::MAX / 2; m + 1]; n + 1];
    d[0][0] = 0;
    for i in 0..=n {
        for j in 0..=m {
            let cur = d[i][j];
            if i > 0 {
                d[i][j] = d[i][j].min(d[i - 1][j] + 10);
            }
            if j > 0 {
                d[i][j] = d[i][j].min(d[i][j - 1] + 10);
            }
            if i > 0 && j > 0 {
                let c = if t[i - 1] == u[j - 1] { 0 } else { 10 };
                d[i][j] = d[i][j].min(d[i - 1][j - 1] + c);
            }
            if i >= 2 && j >= 2 && t[i - 1] == u[j - 2] && t[i - 2] == u[j - 1] && t[i - 1] != t[i - 2] {
                let c = if t[i - 1].is_ascii_digit() && t[i - 2].is_ascii_digit() {
                    if i < 5 { 15 } else { 10 }
                } else if i == 2 {
                    14
                } else {
                    9
                };
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + c);
            }
            if i >= 3 && j >= 3 {
                let (a, b, c) = (t[i - 3], t[i - 2], t[i - 1]);
                let bca = u[j - 3] == b && u[j - 2] == c && u[j - 1] == a;
                let cab = u[j - 3] == c && u[j - 2] == a && u[j - 1] == b;
                if bca || cab {
                    d[i][j] = d[i][j].min(d[i - 3][j - 3] + if i >= 5 { 10 } else { 20 });
                }
            }
            let _ = cur;
        }
    }
    d[n][m]
}

fn gen_sets(multi: &[Rule], from: usize, cur: &mut Vec<usize>, end: usize, sets: &mut Vec<Vec<usize>>) {
    sets.push(cur.clone());
    for i in from..multi.len() {
        if multi[i].s >= end {
            cur.push(i);
            gen_sets(multi, i + 1, cur, multi[i].e, sets);
            cur.pop();
        }
    }
}

impl Ctx {
    fn intern(&mut self, col: usize, tok: &str) -> u32 {
        if let Some(&i) = self.map.get(&(col, tok.to_string())) {
            return i;
        }
        let id = self.wt.len() as u32;
        self.wt.push(token_weight(self.nref, self.df[col].get(tok).copied()));
        let r = match self.rid.get(&(col, tok.to_string())) {
            Some(&r) => r,
            None => {
                // spec §6.2: tokens absent from the reference get ids below any reference token
                self.next_neg -= 1;
                self.next_neg
            }
        };
        self.rids.push(r);
        self.map.insert((col, tok.to_string()), id);
        id
    }

    /// spec §4.1: edit rules of a token against the reference vocabulary, best (smallest distance) first, at most 10.
    fn edit_rules(&mut self, col: usize, t: &str) -> Vec<(u32, f64)> {
        if let Some(v) = self.edit_cache.get(&(col, t.to_string())) {
            return v.clone();
        }
        let tc: Vec<char> = t.chars().collect();
        let n = tc.len();
        let maxd = 10 * ((0.35 * n as f64).ceil() as u32);
        let mut found: Vec<(u32, String)> = vec![];
        let vocab = self.vocab[col].clone();
        for u in &vocab {
            if u == t {
                continue;
            }
            let uc: Vec<char> = u.chars().collect();
            if (uc.len() as i64 - n as i64).unsigned_abs() * 10 > maxd as u64 {
                continue;
            }
            let d = edit_cost(&tc, &uc);
            if d <= maxd && 1.0 - d as f64 / (10.0 * n as f64) >= 0.65 {
                found.push((d, u.clone()));
            }
        }
        found.sort_by_key(|x| x.0); // stable: ties keep reference order
        found.truncate(10);
        let mut out = vec![];
        for (d, u) in found {
            let uc: Vec<char> = u.chars().collect();
            let pml = tc.iter().zip(&uc).take_while(|(a, b)| a == b).count();
            let k = 1.0 + if pml >= 1 { 0.0 } else { 3.0 };
            let ed = d as f64 / (10.0 * n as f64);
            let id = self.intern(col, &u);
            let pen = self.wt[id as usize] * (((ed * k).exp2() - 1.0) / k.exp2());
            out.push((id, pen));
        }
        self.edit_cache.insert((col, t.to_string()), out.clone());
        out
    }

    /// spec §4.4: occurrences of the static rules (TransformationTable) in a token list.
    fn static_hits(&self, toks: &[String]) -> Vec<(usize, usize, usize)> {
        let mut out = vec![];
        for (ri, (f, to)) in self.stat.iter().enumerate() {
            if f.is_empty() || f == to {
                continue;
            }
            for s in 0..toks.len() {
                if s + f.len() <= toks.len() && toks[s..s + f.len()] == f[..] {
                    out.push((ri, s, s + f.len()));
                }
            }
        }
        out
    }

    fn prep_left(&mut self, rec: &[Vec<String>]) -> LP {
        // flatten the key columns, remembering the column of each position
        let mut strs: Vec<(usize, &str)> = vec![];
        for (c, ts) in rec.iter().enumerate() {
            for t in ts {
                strs.push((c, t));
            }
        }
        let toks: Vec<u32> = strs.iter().map(|&(c, t)| self.intern(c, t)).collect();
        let mut unit: Vec<Vec<(u32, f64)>> = vec![];
        for &(c, t) in &strs {
            unit.push(self.edit_rules(c, t));
        }
        // keep at most 100 rules per record (spec §4.1)
        let mut left = 100usize;
        for u in unit.iter_mut() {
            u.truncate(left);
            left -= u.len();
        }
        let mut multi: Vec<Rule> = vec![];
        // spec §4.3 merge (only with IgnoreSpace): consecutive tokens whose concatenation is a reference token
        if self.isp {
            let mut start = 0;
            for (c, ts) in rec.iter().enumerate() {
                for s in 0..ts.len() {
                    let mut cat = ts[s].clone();
                    for e in s + 1..ts.len() {
                        cat.push_str(&ts[e]);
                        if self.df[c].contains_key(&cat) {
                            let id = self.intern(c, &cat);
                            multi.push(Rule { s: start + s, e: start + e + 1, tg: vec![id], pen: 0.05 * self.wt[id as usize] });
                        }
                    }
                }
                start += ts.len();
            }
        }
        // spec §4.2 split a token in two reference tokens adjacent in some reference row
        for (p, &(c, t)) in strs.iter().enumerate() {
            let ch: Vec<char> = t.chars().collect();
            for k in 1..ch.len() {
                let a: String = ch[..k].iter().collect();
                let b: String = ch[k..].iter().collect();
                if self.df[c].contains_key(&a) && self.df[c].contains_key(&b) && self.pairs[c].contains(&(a.clone(), b.clone())) {
                    let (ia, ib) = (self.intern(c, &a), self.intern(c, &b));
                    multi.push(Rule { s: p, e: p + 1, tg: vec![ia, ib], pen: 0.05 * (self.wt[ia as usize] + self.wt[ib as usize]) });
                }
            }
        }
        // spec §4.4 static rules from the transformation table, on each column
        let mut start = 0;
        for (c, ts) in rec.iter().enumerate() {
            for (ri, s, e) in self.static_hits(ts) {
                let to = self.stat[ri].1.clone();
                let ids: Vec<u32> = to.iter().map(|x| self.intern(c, x)).collect();
                let pen = 0.05 * ids.iter().map(|&i| self.wt[i as usize]).sum::<f64>();
                if e - s == 1 && ids.len() == 1 {
                    let p = start + s;
                    if let Some(x) = unit[p].iter_mut().find(|x| x.0 == ids[0]) {
                        x.1 = x.1.min(pen);
                    } else {
                        unit[p].push((ids[0], pen));
                    }
                } else {
                    multi.push(Rule { s: start + s, e: start + e, tg: ids, pen });
                }
            }
            start += ts.len();
        }
        multi.sort_by_key(|r| (r.s, r.e));
        multi.truncate(11);
        // spec §5: every set of non-overlapping multi-token rules, the empty set first
        let mut sets: Vec<Vec<usize>> = vec![];
        gen_sets(&multi, 0, &mut vec![], 0, &mut sets);
        let mut lp = LP { toks, unit, multi, sets, sigs: vec![] };
        if self.thr > 0.0 && self.thr < 0.8 {
            lp.sigs = lp.sets.iter().map(|s| self.left_sig(&lp, s)).collect();
        }
        lp
    }

    /// spec §6.2: weighted prefix signature. `groups` = one list of (weight, id) alternatives per position: a left position offers its own token
    /// plus the targets of its edit rules; a position counts as covered when all its alternatives were taken, and the remaining weight
    /// counts, per position, the largest weight not yet taken.
    fn signature(&self, groups: Vec<(f64, Vec<(f64, i64)>)>) -> HashSet<i64> {
        let mut flat: Vec<(f64, i64, usize)> = vec![];
        for (p, (_, g)) in groups.iter().enumerate() {
            let mut seen = HashSet::new();
            for &(w, id) in g {
                if seen.insert(id) {
                    flat.push((w, id, p));
                }
            }
        }
        flat.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&b.1)));
        let t = self.thr;
        let top: Vec<f64> = groups.iter().map(|g| g.0).collect();
        let mut taken = vec![false; flat.len()];
        let mut sig = HashSet::new();
        let mut idx = 0;
        loop {
            let (mut wp, mut wr) = (0.0, 0.0);
            for (p, tp) in top.iter().enumerate() {
                let rest = flat.iter().enumerate().filter(|(i, f)| f.2 == p && !taken[*i]).map(|(_, f)| f.0).fold(f64::NAN, f64::max);
                if rest.is_nan() {
                    wp += tp;
                } else {
                    wr += rest;
                }
            }
            if wp * t > (1.0 - t) * wr || idx >= flat.len() {
                break;
            }
            taken[idx] = true;
            sig.insert(flat[idx].1);
            idx += 1;
        }
        sig
    }

    fn left_sig(&self, lp: &LP, set: &[usize]) -> HashSet<i64> {
        let mut covered = vec![false; lp.toks.len()];
        let mut groups = vec![];
        for &r in set {
            for p in lp.multi[r].s..lp.multi[r].e {
                covered[p] = true;
            }
            for &t in &lp.multi[r].tg {
                groups.push((self.wt[t as usize], vec![(self.wt[t as usize], self.rids[t as usize])]));
            }
        }
        for p in 0..lp.toks.len() {
            if !covered[p] {
                let t = lp.toks[p] as usize;
                let mut g = vec![(self.wt[t], self.rids[t])];
                for &(u, _) in &lp.unit[p] {
                    g.push((self.wt[u as usize], self.rids[u as usize]));
                }
                groups.push((self.wt[t], g));
            }
        }
        self.signature(groups)
    }

    fn prep_right(&mut self, rec: &[Vec<String>]) -> RP {
        let mut toks = vec![];
        for (c, ts) in rec.iter().enumerate() {
            for t in ts {
                toks.push(self.intern(c, t));
            }
        }
        let mut alt: Vec<Vec<(u32, f64)>> = vec![vec![]; toks.len()];
        let mut multi: Vec<Rule> = vec![];
        let mut start = 0;
        for (c, ts) in rec.iter().enumerate() {
            for (ri, s, e) in self.static_hits(ts) {
                let to = self.stat[ri].1.clone();
                let ids: Vec<u32> = to.iter().map(|x| self.intern(c, x)).collect();
                let pen = 0.05 * ids.iter().map(|&i| self.wt[i as usize]).sum::<f64>();
                if e - s == 1 && ids.len() == 1 {
                    alt[start + s].push((ids[0], pen));
                } else {
                    // a multi-token static rule on the right record replaces the span by its target tokens (spec §4.4)
                    multi.push(Rule { s: start + s, e: start + e, tg: ids, pen });
                }
            }
            start += ts.len();
        }
        multi.sort_by_key(|r| (r.s, r.e));
        multi.truncate(11);
        let mut sets: Vec<Vec<usize>> = vec![];
        gen_sets(&multi, 0, &mut vec![], 0, &mut sets);
        let sig = if self.thr > 0.0 && self.thr < 0.8 { self.signature(toks.iter().map(|&t| (self.wt[t as usize], vec![(self.wt[t as usize], self.rids[t as usize])])).collect()) } else { HashSet::new() };
        RP { toks, alt, multi, sets, sig }
    }

    fn is_candidate(&self, lp: &LP, rp: &RP) -> bool {
        if !(self.thr > 0.0 && self.thr < 0.8) {
            return true;
        }
        lp.sigs.iter().any(|s| s.iter().any(|x| rp.sig.contains(x)))
    }
}

// ------------------------------------------------------------------ pair score (spec §3, §5)

struct Match<'a> {
    e: Vec<Vec<f64>>, // penalty of the edge, NaN = no edge
    ew: &'a [f64],    // right weights (edge weight = weight of the right token, spec §5.2)
    mw: Vec<f64>,     // MinWt of left nodes (spec §5.3)
    mwp: Vec<f64>,    // penalty of the rule that fixed MinWt
    tot_r: f64,
    rule_pen: f64,
    used: Vec<bool>,
    best: [(f64, f64); 3], // per type (Jaccard, ContainL, ContainR): (ratio, value)
    seen: [bool; 3],
}

/// spec §10.5: ties between equally good configurations are not established. No measured case depends on the policy
/// (all four candidates give identical results), so the first configuration found is kept.
fn tie_pref() -> u8 {
    0
}

impl Match<'_> {
    fn leaf(&mut self, n: f64, ul: f64, ur: f64, pm: f64, ulpen: f64) {
        let types = [(ul + ur, pm + self.rule_pen + ulpen), (ul, pm + self.rule_pen + ulpen), (ur, pm + self.rule_pen)];
        for (k, (u, pen)) in types.into_iter().enumerate() {
            let ratio = if n + u == 0.0 { 1.0 } else { n / (n + u) };
            let den = n + u + pen;
            let val = if den == 0.0 { 1.0 } else { n / den };
            let b = self.best[k];
            let better = if !self.seen[k] || ratio > b.0 + 1e-12 {
                true
            } else if ratio < b.0 - 1e-12 {
                false
            } else {
                match tie_pref() {
                    0 => false,
                    1 => true,
                    2 => val > b.1,
                    _ => val < b.1,
                }
            };
            if better {
                self.best[k] = (ratio, val);
                self.seen[k] = true;
            }
        }
    }

    fn go(&mut self, i: usize, n: f64, ul: f64, ur_m: f64, pm: f64, ulpen: f64) {
        if i == self.e.len() {
            self.leaf(n, ul, self.tot_r - ur_m, pm, ulpen);
            return;
        }
        // left node i unmatched
        self.go(i + 1, n, ul + self.mw[i], ur_m, pm, ulpen + self.mwp[i]);
        for j in 0..self.ew.len() {
            let p = self.e[i][j];
            if !p.is_nan() && !self.used[j] {
                self.used[j] = true;
                self.go(i + 1, n + self.ew[j], ul, ur_m + self.ew[j], pm + p, ulpen);
                self.used[j] = false;
            }
        }
    }
}

impl Ctx {
    /// spec §3: 0.5 * max(containment) + 0.5 * Jaccard, each with its own best configuration (§5).
    fn sim(&self, lp: &LP, rp: &RP) -> f64 {
        if lp.toks.is_empty() || rp.toks.is_empty() {
            return 0.0; // spec §2.1.6
        }
        if lp.toks == rp.toks {
            return 1.0;
        }
        let mut best = [(0.0, 0.0); 3];
        let mut seen = [false; 3];
        for rset in &rp.sets {
            // right nodes: uncovered right tokens (with their static alternatives) plus the targets of the applied right rules
            let mut rcov = vec![false; rp.toks.len()];
            let mut rrule_pen = 0.0;
            for &r in rset {
                rrule_pen += rp.multi[r].pen;
                for p in rp.multi[r].s..rp.multi[r].e {
                    rcov[p] = true;
                }
            }
            let mut rnodes: Vec<(u32, &[(u32, f64)])> = vec![];
            for p in 0..rp.toks.len() {
                if !rcov[p] {
                    rnodes.push((rp.toks[p], &rp.alt[p]));
                }
            }
            for &r in rset {
                for &t in &rp.multi[r].tg {
                    rnodes.push((t, &[]));
                }
            }
            let rw: Vec<f64> = rnodes.iter().map(|x| self.wt[x.0 as usize]).collect();
            let tot_r: f64 = rw.iter().sum();
            for set in &lp.sets {
                let mut covered = vec![false; lp.toks.len()];
                let mut rule_pen = rrule_pen;
                let mut nodes: Vec<(u32, &[(u32, f64)])> = vec![];
                for &r in set {
                    rule_pen += lp.multi[r].pen;
                    for p in lp.multi[r].s..lp.multi[r].e {
                        covered[p] = true;
                    }
                }
                for p in 0..lp.toks.len() {
                    if !covered[p] {
                        nodes.push((lp.toks[p], &lp.unit[p]));
                    }
                }
                for &r in set {
                    for &t in &lp.multi[r].tg {
                        nodes.push((t, &[]));
                    }
                }
                let mut e = vec![vec![f64::NAN; rnodes.len()]; nodes.len()];
                let (mut mw, mut mwp) = (vec![], vec![]);
                for (i, &(tx, units)) in nodes.iter().enumerate() {
                    let w = self.wt[tx as usize];
                    let mut m = w;
                    let mut mp = 0.0;
                    for &(u, pen) in units {
                        let wu = self.wt[u as usize];
                        if wu < m {
                            m = wu;
                            mp = pen;
                        } else if wu == m && m < w {
                            mp = mp.min(pen);
                        }
                    }
                    mw.push(m);
                    mwp.push(mp);
                    for (j, &(ty, alts)) in rnodes.iter().enumerate() {
                        let mut pen = f64::NAN;
                        let mut put = |p: f64| {
                            if pen.is_nan() || p < pen {
                                pen = p;
                            }
                        };
                        if tx == ty {
                            put(0.0);
                        }
                        for &(u, p) in units {
                            if u == ty {
                                put(p);
                            }
                        }
                        for &(u, p) in alts {
                            if u == tx {
                                put(p);
                            }
                        }
                        e[i][j] = pen;
                    }
                }
                let mut m = Match { e, ew: &rw, mw, mwp, tot_r, rule_pen, used: vec![false; rnodes.len()], best, seen };
                m.go(0, 0.0, 0.0, 0.0, 0.0, 0.0);
                best = m.best;
                seen = m.seen;
            }
        }
        0.5 * best[1].1.max(best[2].1) + 0.5 * best[0].1
    }
}

// ------------------------------------------------------------------ matching of two record lists

type Rec = Vec<Vec<String>>; // per key column: tokens

fn build_ctx(o: &Opts, reference: &[Rec], ncols: usize) -> Ctx {
    let mut df: Vec<HashMap<String, usize>> = vec![HashMap::new(); ncols];
    let mut vocab: Vec<Vec<String>> = vec![vec![]; ncols];
    let mut pairs: Vec<HashSet<(String, String)>> = vec![HashSet::new(); ncols];
    let mut rid = HashMap::new();
    for r in reference {
        for c in 0..ncols {
            let mut seen = HashSet::new();
            for t in &r[c] {
                if seen.insert(t.clone()) {
                    *df[c].entry(t.clone()).or_insert(0) += 1;
                }
                if !rid.contains_key(&(c, t.clone())) {
                    let id = rid.len() as i64;
                    rid.insert((c, t.clone()), id);
                    vocab[c].push(t.clone());
                }
            }
            for w in r[c].windows(2) {
                pairs[c].insert((w[0].clone(), w[1].clone()));
            }
        }
    }
    let stat = o.trans.iter().map(|(f, t)| (tokenize(f, o.ic), tokenize(t, o.ic))).collect();
    Ctx { thr: o.thr, isp: o.isp, nref: reference.len(), df, vocab, pairs, rid, map: HashMap::new(), wt: vec![], rids: vec![], stat, next_neg: 0, edit_cache: HashMap::new() }
}

fn empty(r: &Rec) -> bool {
    r.iter().all(|c| c.is_empty())
}

/// Candidate pairs scoring `sim >= T` and `sim > 0` (spec §6.1); `own` skips a record against itself.
fn score(ctx: &mut Ctx, left: &[Rec], right: &[Rec]) -> Vec<Vec<(usize, f64)>> {
    let lps: Vec<Option<LP>> = left.iter().map(|r| if empty(r) { None } else { Some(ctx.prep_left(r)) }).collect();
    let rps: Vec<Option<RP>> = right.iter().map(|r| if empty(r) { None } else { Some(ctx.prep_right(r)) }).collect();
    let mut out = vec![];
    for lp in &lps {
        let mut hits = vec![];
        if let Some(lp) = lp {
            for (j, rp) in rps.iter().enumerate() {
                if let Some(rp) = rp {
                    if !ctx.is_candidate(lp, rp) {
                        continue;
                    }
                    let s = ctx.sim(lp, rp);
                    if s > 0.0 && s >= ctx.thr {
                        hits.push((j, s));
                    }
                }
            }
        }
        out.push(hits);
    }
    out
}


/// Sort key: descending score, equal scores keep their input order (spec §6.3, §10.8).
fn shown(s: f64) -> std::cmp::Reverse<u64> {
    std::cmp::Reverse(s.to_bits())
}

/// spec §1: the shown score is truncated, never rounded.
fn trunc2(s: f64) -> f64 {
    (s * 100.0).trunc() / 100.0
}

fn key_cols(t: &Table, v: &Value) -> R<Vec<usize>> {
    let names: Vec<String> = match v.strip() {
        Value::Text(s) => vec![s.clone()],
        Value::List(l) => l.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?,
        o => return xerr(format!("We cannot convert a value of type {} to type List.", o.type_name())),
    };
    names.iter().map(|k| t.cols.iter().position(|c| c == k).ok_or_else(|| MError::new("Expression.Error", format!("The column '{k}' of the table wasn't found.")))).collect()
}

fn records(t: &Table, cols: &[usize], ic: bool) -> R<Vec<Rec>> {
    t.rows.iter().map(|r| cols.iter().map(|&c| Ok(cell_text(&r[c])?.map(|s| tokenize(&s, ic)).unwrap_or_default())).collect()).collect()
}

fn mkt(cols: Vec<String>, rows: Vec<Vec<Value>>, types: Vec<Ty>) -> Value {
    Value::Table(Rc::new(Table { cols, rows, types, keys: vec![], pending: None }))
}

fn num_ty() -> Ty {
    Ty::Nullable(Rc::new(Ty::P("number")))
}

fn join(name: &str, a: &[Value]) -> R<Value> {
    let nested = name == "Table.FuzzyNestedJoin";
    let t = arg(a, 0)?.as_table()?;
    let t2 = arg(a, 2)?.as_table()?;
    let (i1, i2) = (key_cols(&t, arg(a, 1)?)?, key_cols(&t2, arg(a, 3)?)?);
    if i1.len() != i2.len() {
        return xerr("The number of keys in both tables must match.");
    }
    let new_name = if nested { Some(arg(a, 4)?.as_text()?.to_string()) } else { None };
    let ki = if nested { 5 } else { 4 };
    let kind = match a.get(ki).map(|v| v.strip()) {
        Some(Value::Num(n)) => *n as i64,
        _ => if nested { 1 } else { 0 },
    };
    if !(0..=5).contains(&kind) {
        return xerr("The join kind is not supported by fuzzy joins.");
    }
    let o = parse_opts(a.get(ki + 1))?;
    let (l, r) = (records(&t, &i1, o.ic)?, records(&t2, &i2, o.ic)?);
    let mut ctx = build_ctx(&o, &r, i1.len());
    let mut hits = score(&mut ctx, &l, &r);
    // spec §6.3: best NumberOfMatches per left row by score, ties in right-row order
    for h in hits.iter_mut() {
        h.sort_by_key(|x| shown(x.1));
        h.truncate(o.nmatch);
    }
    let mut used2 = vec![false; t2.rows.len()];
    for h in &hits {
        for &(j, _) in h {
            used2[j] = true;
        }
    }
    let simv = |s: f64| Value::Num(trunc2(s));
    let n1 = t.cols.len();
    if nested {
        let mut cols2 = t2.cols.clone();
        let mut ty2: Vec<Ty> = (0..t2.cols.len()).map(|i| t2.col_ty(i)).collect();
        if let Some(sc) = &o.sim_col {
            cols2.push(sc.clone());
            ty2.push(num_ty());
        }
        let sub = |rows: Vec<Vec<Value>>| Value::Table(Rc::new(Table { cols: cols2.clone(), rows, types: if t2.types.is_empty() && o.sim_col.is_none() { vec![] } else { ty2.clone() }, keys: vec![], pending: None }));
        let with = |j: usize, s: Option<f64>| -> Vec<Value> {
            let mut v = t2.rows[j].clone();
            if o.sim_col.is_some() {
                v.push(s.map_or(Value::Null, simv));
            }
            v
        };
        let mut cols = t.cols.clone();
        cols.push(new_name.unwrap());
        let types: Vec<Ty> = if t.types.is_empty() { vec![] } else { t.types.iter().cloned().chain([Ty::P("table")]).collect() };
        // matched rows: LeftOuter keeps the left order; other kinds order by best score, like the flat join (spec §6.3)
        let (mut rows, mut matched, mut unl, mut extra) = (vec![], vec![], vec![], vec![]);
        for (i, h) in hits.iter().enumerate() {
            let row = &t.rows[i];
            if !h.is_empty() {
                if kind != 4 && kind != 5 {
                    let r = row.iter().cloned().chain([sub(h.iter().map(|&(j, s)| with(j, Some(s))).collect())]).collect::<Vec<_>>();
                    if kind == 1 {
                        rows.push(r);
                    } else {
                        matched.push((h[0].1, r));
                    }
                }
            } else if kind == 1 {
                rows.push(row.iter().cloned().chain([sub(vec![])]).collect());
            } else if kind == 3 {
                unl.push(row.iter().cloned().chain([sub(vec![])]).collect::<Vec<_>>());
            } else if kind == 4 {
                extra.push(row.iter().cloned().chain([sub(vec![])]).collect::<Vec<_>>());
            }
        }
        matched.sort_by_key(|x| shown(x.0));
        rows.extend(matched.into_iter().map(|x| x.1));
        rows.extend(unl);
        if matches!(kind, 2 | 3 | 5) {
            for j in 0..t2.rows.len() {
                if !used2[j] {
                    rows.push(vec![Value::Null; n1].into_iter().chain([sub(vec![with(j, None)])]).collect());
                }
            }
        }
        rows.extend(extra);
        return Ok(mkt(cols, rows, types));
    }
    // spec §6.3: columns = left, right (a right key with the same name as its left key is dropped), similarity
    let keep2: Vec<usize> = (0..t2.cols.len()).filter(|&j| !i2.iter().zip(&i1).any(|(&b, &p)| b == j && t.cols[p] == t2.cols[j])).collect();
    let mut cols = t.cols.clone();
    cols.extend(keep2.iter().map(|&j| t2.cols[j].clone()));
    if let Some(sc) = &o.sim_col {
        cols.push(sc.clone());
    }
    for (i, c) in cols.iter().enumerate() {
        if cols[..i].contains(c) {
            return xerr(format!("A join operation cannot result in a table with duplicate column names (\"{c}\")."));
        }
    }
    let row_of = |l: Option<usize>, j: Option<usize>, s: Option<f64>| -> Vec<Value> {
        let mut v: Vec<Value> = match l {
            Some(i) => t.rows[i].clone(),
            None => vec![Value::Null; n1],
        };
        v.extend(keep2.iter().map(|&c| j.map_or(Value::Null, |j| t2.rows[j][c].clone())));
        if o.sim_col.is_some() {
            v.push(s.map_or(Value::Null, simv));
        }
        v
    };
    // matched pairs: globally by score descending (stable), except LeftOuter which keeps the left order
    let mut pairs: Vec<(usize, usize, f64)> = vec![];
    for (i, h) in hits.iter().enumerate() {
        for &(j, s) in h {
            pairs.push((i, j, s));
        }
    }
    let mut rows = vec![];
    let unl: Vec<usize> = (0..t.rows.len()).filter(|&i| hits[i].is_empty()).collect();
    let unr: Vec<usize> = (0..t2.rows.len()).filter(|&j| !used2[j]).collect();
    match kind {
        1 => {
            for (i, h) in hits.iter().enumerate() {
                if h.is_empty() {
                    rows.push(row_of(Some(i), None, None));
                }
                for &(j, s) in h {
                    rows.push(row_of(Some(i), Some(j), Some(s)));
                }
            }
        }
        4 => rows.extend(unl.iter().map(|&i| row_of(Some(i), None, None))),
        5 => rows.extend(unr.iter().map(|&j| row_of(None, Some(j), None))),
        _ => {
            pairs.sort_by_key(|x| shown(x.2));
            rows.extend(pairs.iter().map(|&(i, j, s)| row_of(Some(i), Some(j), Some(s))));
            if kind == 3 {
                rows.extend(unl.iter().map(|&i| row_of(Some(i), None, None)));
            }
            if kind == 2 || kind == 3 {
                rows.extend(unr.iter().map(|&j| row_of(None, Some(j), None)));
            }
        }
    }
    let types = if t.types.is_empty() && t2.types.is_empty() {
        vec![]
    } else {
        let mut v: Vec<Ty> = (0..n1).map(|i| t.col_ty(i)).chain(keep2.iter().map(|&j| t2.col_ty(j))).collect();
        if o.sim_col.is_some() {
            v.push(num_ty());
        }
        v
    };
    Ok(mkt(cols, rows, types))
}

// ------------------------------------------------------------------ clustering (spec §7)

struct Cl {
    members: Vec<usize>,
    pairs: Vec<(usize, usize)>,
    top: Vec<usize>,
    count: f32,
}

fn top_insert(top: &mut Vec<usize>, id: usize, freq: &[f32]) {
    let pos = top.iter().position(|&x| freq[x] < freq[id]).unwrap_or(top.len());
    top.insert(pos, id);
    top.truncate(10);
}

struct Clustered {
    /// per distinct value: (representative id, similarity to it)
    repr: Vec<(usize, f32)>,
}

fn cluster(o: &Opts, vals: &[Rec], freq: &[f32]) -> Clustered {
    let n = vals.len();
    let mut ctx = build_ctx(o, vals, vals.first().map_or(1, |r| r.len()));
    let lps: Vec<Option<LP>> = vals.iter().map(|r| if empty(r) { None } else { Some(ctx.prep_left(r)) }).collect();
    let rps: Vec<Option<RP>> = vals.iter().map(|r| if empty(r) { None } else { Some(ctx.prep_right(r)) }).collect();
    // spec §7: every value queries all the others; the first direction seen is kept
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut pairs: Vec<(usize, usize, f32)> = vec![];
    for i in 0..n {
        let Some(lp) = &lps[i] else { continue };
        for j in 0..n {
            if i == j {
                continue;
            }
            let key = (i.min(j), i.max(j));
            if seen.contains(&key) {
                continue;
            }
            let Some(rp) = &rps[j] else { continue };
            if !ctx.is_candidate(lp, rp) {
                continue;
            }
            let s = ctx.sim(lp, rp);
            if s > 0.0 && s >= ctx.thr {
                seen.insert(key);
                pairs.push((key.0, key.1, s as f32));
            }
        }
    }
    pairs.sort_by(|x, y| y.2.partial_cmp(&x.2).unwrap());
    let mut adj: Vec<HashSet<usize>> = vec![HashSet::new(); n];
    for &(a, b, _) in &pairs {
        adj[a].insert(b);
        adj[b].insert(a);
    }
    let mut cl: Vec<Option<Cl>> = vec![];
    let mut of: Vec<Option<usize>> = vec![None; n];
    // spec §7: fusion allowed when both sides are linked enough through their top members (40 % rule, float32)
    let can_merge = |ca: &Cl, cb: &Cl| -> bool {
        let w1: f32 = ca.top.iter().filter(|&&u| cb.top.iter().any(|v| adj[u].contains(v))).map(|&u| freq[u]).sum();
        let w2: f32 = cb.top.iter().filter(|&&v| ca.top.iter().any(|u| adj[v].contains(u))).map(|&v| freq[v]).sum();
        w1 / ca.count > 0.4f32 && w2 / cb.count > 0.4f32
    };
    for &(a, b, _) in &pairs {
        match (of[a], of[b]) {
            (Some(x), Some(y)) => {
                if x == y {
                    continue;
                }
                if can_merge(cl[x].as_ref().unwrap(), cl[y].as_ref().unwrap()) {
                    let cb = cl[y].take().unwrap();
                    let ca = cl[x].as_mut().unwrap();
                    for &m in &cb.members {
                        top_insert(&mut ca.top, m, freq);
                        of[m] = Some(x);
                    }
                    ca.members.extend(cb.members);
                    ca.pairs.extend(cb.pairs);
                    ca.pairs.push((a, b));
                }
            }
            (None, None) => {
                let mut top = vec![];
                top_insert(&mut top, a, freq);
                top_insert(&mut top, b, freq);
                of[a] = Some(cl.len());
                of[b] = Some(cl.len());
                cl.push(Some(Cl { members: vec![a, b], pairs: vec![(a, b)], top, count: freq[a] + freq[b] }));
            }
            (Some(x), None) | (None, Some(x)) => {
                let other = if of[a].is_some() { b } else { a };
                let c = cl[x].as_mut().unwrap();
                c.members.push(other);
                top_insert(&mut c.top, other, freq);
                c.pairs.push((a, b));
                of[other] = Some(x);
            }
        }
    }
    let mut repr: Vec<(usize, f32)> = (0..n).map(|i| (i, 1.0)).collect();
    let sim_of: HashMap<(usize, usize), f32> = pairs.iter().map(|&(a, b, s)| ((a, b), s)).collect();
    for c in cl.iter().flatten() {
        // representative: highest frequency over the pairs in insertion order, first on ties
        let mut r = c.pairs[0].0;
        for &(a, b) in &c.pairs {
            for x in [a, b] {
                if freq[x] > freq[r] {
                    r = x;
                }
            }
        }
        // spec §7: similarity to the representative = widest (max-min) path over the cluster pairs
        let mut best: HashMap<usize, f32> = HashMap::new();
        best.insert(r, 1.0);
        loop {
            let mut ch = false;
            for &(a, b) in &c.pairs {
                let s = sim_of[&(a, b)];
                for (u, v) in [(a, b), (b, a)] {
                    if let Some(&bu) = best.get(&u) {
                        let cand = bu.min(s);
                        if best.get(&v).map_or(true, |&x| cand > x) {
                            best.insert(v, cand);
                            ch = true;
                        }
                    }
                }
            }
            if !ch {
                break;
            }
        }
        for &m in &c.members {
            repr[m] = (r, best.get(&m).copied().unwrap_or(0.0));
        }
    }
    Clustered { repr }
}

struct Groups {
    /// per row: Some(index of the cluster) or None for null keys
    row_repr: Vec<Option<(usize, f32)>>,
    vals: Vec<Vec<Option<String>>>,
}

fn group_rows(t: &Table, kc: &[usize], o: &Opts) -> R<Groups> {
    let mut idx: HashMap<Vec<Option<String>>, usize> = HashMap::new();
    let mut vals: Vec<Vec<Option<String>>> = vec![];
    let mut freq: Vec<f32> = vec![];
    let mut row_id: Vec<Option<usize>> = vec![];
    for r in &t.rows {
        let k: Vec<Option<String>> = kc.iter().map(|&c| cell_text(&r[c])).collect::<R<_>>()?;
        if k.iter().all(|x| x.is_none()) {
            row_id.push(None);
            continue;
        }
        let id = *idx.entry(k.clone()).or_insert_with(|| {
            vals.push(k.clone());
            freq.push(0.0);
            vals.len() - 1
        });
        freq[id] += 1.0;
        row_id.push(Some(id));
    }
    let recs: Vec<Rec> = vals.iter().map(|v| v.iter().map(|x| x.as_ref().map(|s| tokenize(s, o.ic)).unwrap_or_default()).collect()).collect();
    let cs = cluster(o, &recs, &freq);
    Ok(Groups { row_repr: row_id.iter().map(|x| x.map(|i| cs.repr[i])).collect(), vals })
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    match name {
        "Table.FuzzyJoin" | "Table.FuzzyNestedJoin" => join(name, a),
        "Table.AddFuzzyClusterColumn" => {
            let t = arg(a, 0)?.as_table()?;
            let kc = key_cols(&t, arg(a, 1)?)?;
            let new_name = arg(a, 2)?.as_text()?.to_string();
            let o = parse_opts(a.get(3))?;
            let g = group_rows(&t, &kc, &o)?;
            let mut cols = t.cols.clone();
            cols.push(new_name);
            if let Some(sc) = &o.sim_col {
                cols.push(sc.clone());
            }
            let rows: Vec<Vec<Value>> = t
                .rows
                .iter()
                .zip(&g.row_repr)
                .map(|(r, rr)| {
                    let mut v = r.clone();
                    match rr {
                        Some((id, s)) => {
                            v.push(match &g.vals[*id][0] {
                                Some(x) => Value::text(x.clone()),
                                None => Value::Null,
                            });
                            if o.sim_col.is_some() {
                                v.push(Value::Num((*s * 100.0).trunc() as f64 / 100.0));
                            }
                        }
                        None => {
                            v.push(Value::Null);
                            if o.sim_col.is_some() {
                                v.push(Value::Null);
                            }
                        }
                    }
                    v
                })
                .collect();
            let types = if t.types.is_empty() {
                vec![]
            } else {
                let mut v: Vec<Ty> = (0..t.cols.len()).map(|i| t.col_ty(i)).collect();
                v.push(Ty::Nullable(Rc::new(Ty::P("text"))));
                if o.sim_col.is_some() {
                    v.push(num_ty());
                }
                v
            };
            Ok(mkt(cols, rows, types))
        }
        _ => {
            // Table.FuzzyGroup: one row per cluster, in order of first appearance; key columns carry the representative
            let t = arg(a, 0)?.as_table()?;
            let kc = key_cols(&t, arg(a, 1)?)?;
            let aggs = arg(a, 2)?.as_list()?;
            let specs: Vec<Vec<Value>> = if matches!(aggs.first().map(|x| x.strip()), Some(Value::Text(_))) { vec![aggs.to_vec()] } else { aggs.iter().map(|s| s.as_list().map(|l| l.to_vec())).collect::<R<_>>()? };
            let o = parse_opts(a.get(3))?;
            let g = group_rows(&t, &kc, &o)?;
            let mut cols: Vec<String> = kc.iter().map(|&i| t.cols[i].clone()).collect();
            let mut gtypes: Vec<Ty> = kc.iter().map(|&i| t.col_ty(i)).collect();
            for s in &specs {
                let n = s.first().ok_or_else(|| MError::new("Expression.Error", "Invalid aggregation."))?.as_text()?.to_string();
                if cols.contains(&n) {
                    return xerr(format!("The field '{n}' already exists in the record."));
                }
                cols.push(n);
                gtypes.push(s.get(2).and_then(|x| if let Value::Type(t) = x.strip() { Some((**t).clone()) } else { None }).unwrap_or_else(crate::ty::any));
            }
            // groups keyed by representative id (None = the null-key group), in order of first row
            let mut order: Vec<Option<usize>> = vec![];
            let mut members: HashMap<Option<usize>, Vec<Vec<Value>>> = HashMap::new();
            for (r, rr) in t.rows.iter().zip(&g.row_repr) {
                let k = rr.map(|x| x.0);
                if !members.contains_key(&k) {
                    order.push(k);
                }
                members.entry(k).or_default().push(r.clone());
            }
            let mut rows = vec![];
            for k in order {
                let sub = Value::Table(Rc::new(Table { cols: t.cols.clone(), rows: members.remove(&k).unwrap(), types: t.types.clone(), keys: vec![], pending: None }));
                let mut row: Vec<Value> = match k {
                    Some(id) => g.vals[id].iter().map(|x| x.as_ref().map_or(Value::Null, |s| Value::text(s.clone()))).collect(),
                    None => vec![Value::Null; kc.len()],
                };
                for s in &specs {
                    row.push(apply(&s[1], &[sub.clone()])?);
                }
                rows.push(row);
            }
            let any_typed = !t.types.is_empty() || gtypes.iter().any(|x| !matches!(x, Ty::P("any")));
            Ok(mkt(cols, rows, if any_typed { gtypes } else { vec![] }))
        }
    }
}

// --- generated from the Unicode Character Database (python unicodedata), not from any third-party engine ---
const MARK_RANGES: &[(u32, u32)] = &[(768,879),(1155,1161),(1425,1469),(1471,1471),(1473,1474),(1476,1477),(1479,1479),(1552,1562),(1611,1631),(1648,1648),(1750,1756),(1759,1764),(1767,1768),(1770,1773),(1809,1809),(1840,1866),(1958,1968),(2027,2035),(2045,2045),(2070,2073),(2075,2083),(2085,2087),(2089,2093),(2137,2139),(2200,2207),(2250,2273),(2275,2306),(2362,2362),(2364,2364),(2369,2376),(2381,2381),(2385,2391),(2402,2403),(2433,2433),(2492,2492),(2497,2500),(2509,2509),(2530,2531),(2558,2558),(2561,2562),(2620,2620),(2625,2626),(2631,2632),(2635,2637),(2641,2641),(2672,2673),(2677,2677),(2689,2690),(2748,2748),(2753,2757),(2759,2760),(2765,2765),(2786,2787),(2810,2815),(2817,2817),(2876,2876),(2879,2879),(2881,2884),(2893,2893),(2901,2902),(2914,2915),(2946,2946),(3008,3008),(3021,3021),(3072,3072),(3076,3076),(3132,3132),(3134,3136),(3142,3144),(3146,3149),(3157,3158),(3170,3171),(3201,3201),(3260,3260),(3263,3263),(3270,3270),(3276,3277),(3298,3299),(3328,3329),(3387,3388),(3393,3396),(3405,3405),(3426,3427),(3457,3457),(3530,3530),(3538,3540),(3542,3542),(3633,3633),(3636,3642),(3655,3662),(3761,3761),(3764,3772),(3784,3790),(3864,3865),(3893,3893),(3895,3895),(3897,3897),(3953,3966),(3968,3972),(3974,3975),(3981,3991),(3993,4028),(4038,4038),(4141,4144),(4146,4151),(4153,4154),(4157,4158),(4184,4185),(4190,4192),(4209,4212),(4226,4226),(4229,4230),(4237,4237),(4253,4253),(4957,4959),(5906,5908),(5938,5939),(5970,5971),(6002,6003),(6068,6069),(6071,6077),(6086,6086),(6089,6099),(6109,6109),(6155,6157),(6159,6159),(6277,6278),(6313,6313),(6432,6434),(6439,6440),(6450,6450),(6457,6459),(6679,6680),(6683,6683),(6742,6742),(6744,6750),(6752,6752),(6754,6754),(6757,6764),(6771,6780),(6783,6783),(6832,6862),(6912,6915),(6964,6964),(6966,6970),(6972,6972),(6978,6978),(7019,7027),(7040,7041),(7074,7077),(7080,7081),(7083,7085),(7142,7142),(7144,7145),(7149,7149),(7151,7153),(7212,7219),(7222,7223),(7376,7378),(7380,7392),(7394,7400),(7405,7405),(7412,7412),(7416,7417),(7616,7679),(8400,8432),(11503,11505),(11647,11647),(11744,11775),(12330,12333),(12441,12442),(42607,42610),(42612,42621),(42654,42655),(42736,42737),(43010,43010),(43014,43014),(43019,43019),(43045,43046),(43052,43052),(43204,43205),(43232,43249),(43263,43263),(43302,43309),(43335,43345),(43392,43394),(43443,43443),(43446,43449),(43452,43453),(43493,43493),(43561,43566),(43569,43570),(43573,43574),(43587,43587),(43596,43596),(43644,43644),(43696,43696),(43698,43700),(43703,43704),(43710,43711),(43713,43713),(43756,43757),(43766,43766),(44005,44005),(44008,44008),(44013,44013),(64286,64286),(65024,65039),(65056,65071),(66045,66045),(66272,66272),(66422,66426),(68097,68099),(68101,68102),(68108,68111),(68152,68154),(68159,68159),(68325,68326),(68900,68903),(69291,69292),(69373,69375),(69446,69456),(69506,69509),(69633,69633),(69688,69702),(69744,69744),(69747,69748),(69759,69761),(69811,69814),(69817,69818),(69826,69826),(69888,69890),(69927,69931),(69933,69940),(70003,70003),(70016,70017),(70070,70078),(70089,70092),(70095,70095),(70191,70193),(70196,70196),(70198,70199),(70206,70206),(70209,70209),(70367,70367),(70371,70378),(70400,70401),(70459,70460),(70464,70464),(70502,70508),(70512,70516),(70712,70719),(70722,70724),(70726,70726),(70750,70750),(70835,70840),(70842,70842),(70847,70848),(70850,70851),(71090,71093),(71100,71101),(71103,71104),(71132,71133),(71219,71226),(71229,71229),(71231,71232),(71339,71339),(71341,71341),(71344,71349),(71351,71351),(71453,71455),(71458,71461),(71463,71467),(71727,71735),(71737,71738),(71995,71996),(71998,71998),(72003,72003),(72148,72151),(72154,72155),(72160,72160),(72193,72202),(72243,72248),(72251,72254),(72263,72263),(72273,72278),(72281,72283),(72330,72342),(72344,72345),(72752,72758),(72760,72765),(72767,72767),(72850,72871),(72874,72880),(72882,72883),(72885,72886),(73009,73014),(73018,73018),(73020,73021),(73023,73029),(73031,73031),(73104,73105),(73109,73109),(73111,73111),(73459,73460),(73472,73473),(73526,73530),(73536,73536),(73538,73538),(78912,78912),(78919,78933),(92912,92916),(92976,92982),(94031,94031),(94095,94098),(94180,94180),(113821,113822),(118528,118573),(118576,118598),(119143,119145),(119163,119170),(119173,119179),(119210,119213),(119362,119364),(121344,121398),(121403,121452),(121461,121461),(121476,121476),(121499,121503),(121505,121519),(122880,122886),(122888,122904),(122907,122913),(122915,122916),(122918,122922),(123023,123023),(123184,123190),(123566,123566),(123628,123631),(124140,124143),(125136,125142),(125252,125258),(917760,917999)];
const SYMBOL_RANGES: &[(u32, u32)] = &[(36,36),(43,43),(60,62),(94,94),(96,96),(124,124),(126,126),(162,166),(168,169),(172,172),(174,177),(180,180),(184,184),(215,215),(247,247),(706,709),(722,735),(741,747),(749,749),(751,767),(885,885),(900,901),(1014,1014),(1154,1154),(1421,1423),(1542,1544),(1547,1547),(1550,1551),(1758,1758),(1769,1769),(1789,1790),(2038,2038),(2046,2047),(2184,2184),(2546,2547),(2554,2555),(2801,2801),(2928,2928),(3059,3066),(3199,3199),(3407,3407),(3449,3449),(3647,3647),(3841,3843),(3859,3859),(3861,3863),(3866,3871),(3892,3892),(3894,3894),(3896,3896),(4030,4037),(4039,4044),(4046,4047),(4053,4056),(4254,4255),(5008,5017),(5741,5741),(6107,6107),(6464,6464),(6622,6655),(7009,7018),(7028,7036),(8125,8125),(8127,8129),(8141,8143),(8157,8159),(8173,8175),(8189,8190),(8260,8260),(8274,8274),(8314,8316),(8330,8332),(8352,8384),(8448,8449),(8451,8454),(8456,8457),(8468,8468),(8470,8472),(8478,8483),(8485,8485),(8487,8487),(8489,8489),(8494,8494),(8506,8507),(8512,8516),(8522,8525),(8527,8527),(8586,8587),(8592,8967),(8972,9000),(9003,9254),(9280,9290),(9372,9449),(9472,10087),(10132,10180),(10183,10213),(10224,10626),(10649,10711),(10716,10747),(10750,11123),(11126,11157),(11159,11263),(11493,11498),(11856,11857),(11904,11929),(11931,12019),(12032,12245),(12272,12283),(12292,12292),(12306,12307),(12320,12320),(12342,12343),(12350,12351),(12443,12444),(12688,12689),(12694,12703),(12736,12771),(12800,12830),(12842,12871),(12880,12880),(12896,12927),(12938,12976),(12992,13311),(19904,19967),(42128,42182),(42752,42774),(42784,42785),(42889,42890),(43048,43051),(43062,43065),(43639,43641),(43867,43867),(43882,43883),(64297,64297),(64434,64450),(64832,64847),(64975,64975),(65020,65023),(65122,65122),(65124,65126),(65129,65129),(65284,65284),(65291,65291),(65308,65310),(65342,65342),(65344,65344),(65372,65372),(65374,65374),(65504,65510),(65512,65518),(65532,65533),(65847,65855),(65913,65929),(65932,65934),(65936,65948),(65952,65952),(66000,66044),(67703,67704),(68296,68296),(71487,71487),(73685,73713),(92988,92991),(92997,92997),(113820,113820),(118608,118723),(118784,119029),(119040,119078),(119081,119140),(119146,119148),(119171,119172),(119180,119209),(119214,119274),(119296,119361),(119365,119365),(119552,119638),(120513,120513),(120539,120539),(120571,120571),(120597,120597),(120629,120629),(120655,120655),(120687,120687),(120713,120713),(120745,120745),(120771,120771),(120832,121343),(121399,121402),(121453,121460),(121462,121475),(121477,121478),(123215,123215),(123647,123647),(126124,126124),(126128,126128),(126254,126254),(126704,126705),(126976,127019),(127024,127123),(127136,127150),(127153,127167),(127169,127183),(127185,127221),(127245,127405),(127462,127490),(127504,127547),(127552,127560),(127568,127569),(127584,127589),(127744,128727),(128732,128748),(128752,128764),(128768,128886),(128891,128985),(128992,129003),(129008,129008),(129024,129035),(129040,129095),(129104,129113),(129120,129159),(129168,129197),(129200,129201),(129280,129619),(129632,129645),(129648,129660),(129664,129672),(129680,129725),(129727,129733),(129742,129755),(129760,129768),(129776,129784),(129792,129938),(129940,129994)];
const DECOMP: &[(u32, &str)] = &[(192,"\u{41}"),(193,"\u{41}"),(194,"\u{41}"),(195,"\u{41}"),(196,"\u{41}"),(197,"\u{41}"),(199,"\u{43}"),(200,"\u{45}"),(201,"\u{45}"),(202,"\u{45}"),(203,"\u{45}"),(204,"\u{49}"),(205,"\u{49}"),(206,"\u{49}"),(207,"\u{49}"),(209,"\u{4e}"),(210,"\u{4f}"),(211,"\u{4f}"),(212,"\u{4f}"),(213,"\u{4f}"),(214,"\u{4f}"),(217,"\u{55}"),(218,"\u{55}"),(219,"\u{55}"),(220,"\u{55}"),(221,"\u{59}"),(224,"\u{61}"),(225,"\u{61}"),(226,"\u{61}"),(227,"\u{61}"),(228,"\u{61}"),(229,"\u{61}"),(231,"\u{63}"),(232,"\u{65}"),(233,"\u{65}"),(234,"\u{65}"),(235,"\u{65}"),(236,"\u{69}"),(237,"\u{69}"),(238,"\u{69}"),(239,"\u{69}"),(241,"\u{6e}"),(242,"\u{6f}"),(243,"\u{6f}"),(244,"\u{6f}"),(245,"\u{6f}"),(246,"\u{6f}"),(249,"\u{75}"),(250,"\u{75}"),(251,"\u{75}"),(252,"\u{75}"),(253,"\u{79}"),(255,"\u{79}"),(256,"\u{41}"),(257,"\u{61}"),(258,"\u{41}"),(259,"\u{61}"),(260,"\u{41}"),(261,"\u{61}"),(262,"\u{43}"),(263,"\u{63}"),(264,"\u{43}"),(265,"\u{63}"),(266,"\u{43}"),(267,"\u{63}"),(268,"\u{43}"),(269,"\u{63}"),(270,"\u{44}"),(271,"\u{64}"),(274,"\u{45}"),(275,"\u{65}"),(276,"\u{45}"),(277,"\u{65}"),(278,"\u{45}"),(279,"\u{65}"),(280,"\u{45}"),(281,"\u{65}"),(282,"\u{45}"),(283,"\u{65}"),(284,"\u{47}"),(285,"\u{67}"),(286,"\u{47}"),(287,"\u{67}"),(288,"\u{47}"),(289,"\u{67}"),(290,"\u{47}"),(291,"\u{67}"),(292,"\u{48}"),(293,"\u{68}"),(296,"\u{49}"),(297,"\u{69}"),(298,"\u{49}"),(299,"\u{69}"),(300,"\u{49}"),(301,"\u{69}"),(302,"\u{49}"),(303,"\u{69}"),(304,"\u{49}"),(308,"\u{4a}"),(309,"\u{6a}"),(310,"\u{4b}"),(311,"\u{6b}"),(313,"\u{4c}"),(314,"\u{6c}"),(315,"\u{4c}"),(316,"\u{6c}"),(317,"\u{4c}"),(318,"\u{6c}"),(323,"\u{4e}"),(324,"\u{6e}"),(325,"\u{4e}"),(326,"\u{6e}"),(327,"\u{4e}"),(328,"\u{6e}"),(332,"\u{4f}"),(333,"\u{6f}"),(334,"\u{4f}"),(335,"\u{6f}"),(336,"\u{4f}"),(337,"\u{6f}"),(340,"\u{52}"),(341,"\u{72}"),(342,"\u{52}"),(343,"\u{72}"),(344,"\u{52}"),(345,"\u{72}"),(346,"\u{53}"),(347,"\u{73}"),(348,"\u{53}"),(349,"\u{73}"),(350,"\u{53}"),(351,"\u{73}"),(352,"\u{53}"),(353,"\u{73}"),(354,"\u{54}"),(355,"\u{74}"),(356,"\u{54}"),(357,"\u{74}"),(360,"\u{55}"),(361,"\u{75}"),(362,"\u{55}"),(363,"\u{75}"),(364,"\u{55}"),(365,"\u{75}"),(366,"\u{55}"),(367,"\u{75}"),(368,"\u{55}"),(369,"\u{75}"),(370,"\u{55}"),(371,"\u{75}"),(372,"\u{57}"),(373,"\u{77}"),(374,"\u{59}"),(375,"\u{79}"),(376,"\u{59}"),(377,"\u{5a}"),(378,"\u{7a}"),(379,"\u{5a}"),(380,"\u{7a}"),(381,"\u{5a}"),(382,"\u{7a}"),(416,"\u{4f}"),(417,"\u{6f}"),(431,"\u{55}"),(432,"\u{75}"),(461,"\u{41}"),(462,"\u{61}"),(463,"\u{49}"),(464,"\u{69}"),(465,"\u{4f}"),(466,"\u{6f}"),(467,"\u{55}"),(468,"\u{75}"),(469,"\u{55}"),(470,"\u{75}"),(471,"\u{55}"),(472,"\u{75}"),(473,"\u{55}"),(474,"\u{75}"),(475,"\u{55}"),(476,"\u{75}"),(478,"\u{41}"),(479,"\u{61}"),(480,"\u{41}"),(481,"\u{61}"),(482,"\u{c6}"),(483,"\u{e6}"),(486,"\u{47}"),(487,"\u{67}"),(488,"\u{4b}"),(489,"\u{6b}"),(490,"\u{4f}"),(491,"\u{6f}"),(492,"\u{4f}"),(493,"\u{6f}"),(494,"\u{1b7}"),(495,"\u{292}"),(496,"\u{6a}"),(500,"\u{47}"),(501,"\u{67}"),(504,"\u{4e}"),(505,"\u{6e}"),(506,"\u{41}"),(507,"\u{61}"),(508,"\u{c6}"),(509,"\u{e6}"),(510,"\u{d8}"),(511,"\u{f8}"),(512,"\u{41}"),(513,"\u{61}"),(514,"\u{41}"),(515,"\u{61}"),(516,"\u{45}"),(517,"\u{65}"),(518,"\u{45}"),(519,"\u{65}"),(520,"\u{49}"),(521,"\u{69}"),(522,"\u{49}"),(523,"\u{69}"),(524,"\u{4f}"),(525,"\u{6f}"),(526,"\u{4f}"),(527,"\u{6f}"),(528,"\u{52}"),(529,"\u{72}"),(530,"\u{52}"),(531,"\u{72}"),(532,"\u{55}"),(533,"\u{75}"),(534,"\u{55}"),(535,"\u{75}"),(536,"\u{53}"),(537,"\u{73}"),(538,"\u{54}"),(539,"\u{74}"),(542,"\u{48}"),(543,"\u{68}"),(550,"\u{41}"),(551,"\u{61}"),(552,"\u{45}"),(553,"\u{65}"),(554,"\u{4f}"),(555,"\u{6f}"),(556,"\u{4f}"),(557,"\u{6f}"),(558,"\u{4f}"),(559,"\u{6f}"),(560,"\u{4f}"),(561,"\u{6f}"),(562,"\u{59}"),(563,"\u{79}"),(884,"\u{2b9}"),(894,"\u{3b}"),(901,"\u{a8}"),(902,"\u{391}"),(903,"\u{b7}"),(904,"\u{395}"),(905,"\u{397}"),(906,"\u{399}"),(908,"\u{39f}"),(910,"\u{3a5}"),(911,"\u{3a9}"),(912,"\u{3b9}"),(938,"\u{399}"),(939,"\u{3a5}"),(940,"\u{3b1}"),(941,"\u{3b5}"),(942,"\u{3b7}"),(943,"\u{3b9}"),(944,"\u{3c5}"),(970,"\u{3b9}"),(971,"\u{3c5}"),(972,"\u{3bf}"),(973,"\u{3c5}"),(974,"\u{3c9}"),(979,"\u{3d2}"),(980,"\u{3d2}"),(1024,"\u{415}"),(1025,"\u{415}"),(1027,"\u{413}"),(1031,"\u{406}"),(1036,"\u{41a}"),(1037,"\u{418}"),(1038,"\u{423}"),(1049,"\u{418}"),(1081,"\u{438}"),(1104,"\u{435}"),(1105,"\u{435}"),(1107,"\u{433}"),(1111,"\u{456}"),(1116,"\u{43a}"),(1117,"\u{438}"),(1118,"\u{443}"),(1142,"\u{474}"),(1143,"\u{475}"),(1217,"\u{416}"),(1218,"\u{436}"),(1232,"\u{410}"),(1233,"\u{430}"),(1234,"\u{410}"),(1235,"\u{430}"),(1238,"\u{415}"),(1239,"\u{435}"),(1242,"\u{4d8}"),(1243,"\u{4d9}"),(1244,"\u{416}"),(1245,"\u{436}"),(1246,"\u{417}"),(1247,"\u{437}"),(1250,"\u{418}"),(1251,"\u{438}"),(1252,"\u{418}"),(1253,"\u{438}"),(1254,"\u{41e}"),(1255,"\u{43e}"),(1258,"\u{4e8}"),(1259,"\u{4e9}"),(1260,"\u{42d}"),(1261,"\u{44d}"),(1262,"\u{423}"),(1263,"\u{443}"),(1264,"\u{423}"),(1265,"\u{443}"),(1266,"\u{423}"),(1267,"\u{443}"),(1268,"\u{427}"),(1269,"\u{447}"),(1272,"\u{42b}"),(1273,"\u{44b}"),(1570,"\u{627}"),(1571,"\u{627}"),(1572,"\u{648}"),(1573,"\u{627}"),(1574,"\u{64a}"),(1728,"\u{6d5}"),(1730,"\u{6c1}"),(1747,"\u{6d2}"),(2345,"\u{928}"),(2353,"\u{930}"),(2356,"\u{933}"),(2392,"\u{915}"),(2393,"\u{916}"),(2394,"\u{917}"),(2395,"\u{91c}"),(2396,"\u{921}"),(2397,"\u{922}"),(2398,"\u{92b}"),(2399,"\u{92f}"),(2507,"\u{9c7}\u{9be}"),(2508,"\u{9c7}\u{9d7}"),(2524,"\u{9a1}"),(2525,"\u{9a2}"),(2527,"\u{9af}"),(2611,"\u{a32}"),(2614,"\u{a38}"),(2649,"\u{a16}"),(2650,"\u{a17}"),(2651,"\u{a1c}"),(2654,"\u{a2b}"),(2888,"\u{b47}"),(2891,"\u{b47}\u{b3e}"),(2892,"\u{b47}\u{b57}"),(2908,"\u{b21}"),(2909,"\u{b22}"),(2964,"\u{b92}\u{bd7}"),(3018,"\u{bc6}\u{bbe}"),(3019,"\u{bc7}\u{bbe}"),(3020,"\u{bc6}\u{bd7}"),(3264,"\u{cd5}"),(3271,"\u{cd5}"),(3272,"\u{cd6}"),(3274,"\u{cc2}"),(3275,"\u{cc2}\u{cd5}"),(3402,"\u{d46}\u{d3e}"),(3403,"\u{d47}\u{d3e}"),(3404,"\u{d46}\u{d57}"),(3546,"\u{dd9}"),(3548,"\u{dd9}\u{dcf}"),(3549,"\u{dd9}\u{dcf}"),(3550,"\u{dd9}\u{ddf}"),(3907,"\u{f42}"),(3917,"\u{f4c}"),(3922,"\u{f51}"),(3927,"\u{f56}"),(3932,"\u{f5b}"),(3945,"\u{f40}"),(4134,"\u{1025}"),(6918,"\u{1b05}\u{1b35}"),(6920,"\u{1b07}\u{1b35}"),(6922,"\u{1b09}\u{1b35}"),(6924,"\u{1b0b}\u{1b35}"),(6926,"\u{1b0d}\u{1b35}"),(6930,"\u{1b11}\u{1b35}"),(6971,"\u{1b35}"),(6973,"\u{1b35}"),(6976,"\u{1b3e}\u{1b35}"),(6977,"\u{1b3f}\u{1b35}"),(6979,"\u{1b35}"),(7680,"\u{41}"),(7681,"\u{61}"),(7682,"\u{42}"),(7683,"\u{62}"),(7684,"\u{42}"),(7685,"\u{62}"),(7686,"\u{42}"),(7687,"\u{62}"),(7688,"\u{43}"),(7689,"\u{63}"),(7690,"\u{44}"),(7691,"\u{64}"),(7692,"\u{44}"),(7693,"\u{64}"),(7694,"\u{44}"),(7695,"\u{64}"),(7696,"\u{44}"),(7697,"\u{64}"),(7698,"\u{44}"),(7699,"\u{64}"),(7700,"\u{45}"),(7701,"\u{65}"),(7702,"\u{45}"),(7703,"\u{65}"),(7704,"\u{45}"),(7705,"\u{65}"),(7706,"\u{45}"),(7707,"\u{65}"),(7708,"\u{45}"),(7709,"\u{65}"),(7710,"\u{46}"),(7711,"\u{66}"),(7712,"\u{47}"),(7713,"\u{67}"),(7714,"\u{48}"),(7715,"\u{68}"),(7716,"\u{48}"),(7717,"\u{68}"),(7718,"\u{48}"),(7719,"\u{68}"),(7720,"\u{48}"),(7721,"\u{68}"),(7722,"\u{48}"),(7723,"\u{68}"),(7724,"\u{49}"),(7725,"\u{69}"),(7726,"\u{49}"),(7727,"\u{69}"),(7728,"\u{4b}"),(7729,"\u{6b}"),(7730,"\u{4b}"),(7731,"\u{6b}"),(7732,"\u{4b}"),(7733,"\u{6b}"),(7734,"\u{4c}"),(7735,"\u{6c}"),(7736,"\u{4c}"),(7737,"\u{6c}"),(7738,"\u{4c}"),(7739,"\u{6c}"),(7740,"\u{4c}"),(7741,"\u{6c}"),(7742,"\u{4d}"),(7743,"\u{6d}"),(7744,"\u{4d}"),(7745,"\u{6d}"),(7746,"\u{4d}"),(7747,"\u{6d}"),(7748,"\u{4e}"),(7749,"\u{6e}"),(7750,"\u{4e}"),(7751,"\u{6e}"),(7752,"\u{4e}"),(7753,"\u{6e}"),(7754,"\u{4e}"),(7755,"\u{6e}"),(7756,"\u{4f}"),(7757,"\u{6f}"),(7758,"\u{4f}"),(7759,"\u{6f}"),(7760,"\u{4f}"),(7761,"\u{6f}"),(7762,"\u{4f}"),(7763,"\u{6f}"),(7764,"\u{50}"),(7765,"\u{70}"),(7766,"\u{50}"),(7767,"\u{70}"),(7768,"\u{52}"),(7769,"\u{72}"),(7770,"\u{52}"),(7771,"\u{72}"),(7772,"\u{52}"),(7773,"\u{72}"),(7774,"\u{52}"),(7775,"\u{72}"),(7776,"\u{53}"),(7777,"\u{73}"),(7778,"\u{53}"),(7779,"\u{73}"),(7780,"\u{53}"),(7781,"\u{73}"),(7782,"\u{53}"),(7783,"\u{73}"),(7784,"\u{53}"),(7785,"\u{73}"),(7786,"\u{54}"),(7787,"\u{74}"),(7788,"\u{54}"),(7789,"\u{74}"),(7790,"\u{54}"),(7791,"\u{74}"),(7792,"\u{54}"),(7793,"\u{74}"),(7794,"\u{55}"),(7795,"\u{75}"),(7796,"\u{55}"),(7797,"\u{75}"),(7798,"\u{55}"),(7799,"\u{75}"),(7800,"\u{55}"),(7801,"\u{75}"),(7802,"\u{55}"),(7803,"\u{75}"),(7804,"\u{56}"),(7805,"\u{76}"),(7806,"\u{56}"),(7807,"\u{76}"),(7808,"\u{57}"),(7809,"\u{77}"),(7810,"\u{57}"),(7811,"\u{77}"),(7812,"\u{57}"),(7813,"\u{77}"),(7814,"\u{57}"),(7815,"\u{77}"),(7816,"\u{57}"),(7817,"\u{77}"),(7818,"\u{58}"),(7819,"\u{78}"),(7820,"\u{58}"),(7821,"\u{78}"),(7822,"\u{59}"),(7823,"\u{79}"),(7824,"\u{5a}"),(7825,"\u{7a}"),(7826,"\u{5a}"),(7827,"\u{7a}"),(7828,"\u{5a}"),(7829,"\u{7a}"),(7830,"\u{68}"),(7831,"\u{74}"),(7832,"\u{77}"),(7833,"\u{79}"),(7835,"\u{17f}"),(7840,"\u{41}"),(7841,"\u{61}"),(7842,"\u{41}"),(7843,"\u{61}"),(7844,"\u{41}"),(7845,"\u{61}"),(7846,"\u{41}"),(7847,"\u{61}"),(7848,"\u{41}"),(7849,"\u{61}"),(7850,"\u{41}"),(7851,"\u{61}"),(7852,"\u{41}"),(7853,"\u{61}"),(7854,"\u{41}"),(7855,"\u{61}"),(7856,"\u{41}"),(7857,"\u{61}"),(7858,"\u{41}"),(7859,"\u{61}"),(7860,"\u{41}"),(7861,"\u{61}"),(7862,"\u{41}"),(7863,"\u{61}"),(7864,"\u{45}"),(7865,"\u{65}"),(7866,"\u{45}"),(7867,"\u{65}"),(7868,"\u{45}"),(7869,"\u{65}"),(7870,"\u{45}"),(7871,"\u{65}"),(7872,"\u{45}"),(7873,"\u{65}"),(7874,"\u{45}"),(7875,"\u{65}"),(7876,"\u{45}"),(7877,"\u{65}"),(7878,"\u{45}"),(7879,"\u{65}"),(7880,"\u{49}"),(7881,"\u{69}"),(7882,"\u{49}"),(7883,"\u{69}"),(7884,"\u{4f}"),(7885,"\u{6f}"),(7886,"\u{4f}"),(7887,"\u{6f}"),(7888,"\u{4f}"),(7889,"\u{6f}"),(7890,"\u{4f}"),(7891,"\u{6f}"),(7892,"\u{4f}"),(7893,"\u{6f}"),(7894,"\u{4f}"),(7895,"\u{6f}"),(7896,"\u{4f}"),(7897,"\u{6f}"),(7898,"\u{4f}"),(7899,"\u{6f}"),(7900,"\u{4f}"),(7901,"\u{6f}"),(7902,"\u{4f}"),(7903,"\u{6f}"),(7904,"\u{4f}"),(7905,"\u{6f}"),(7906,"\u{4f}"),(7907,"\u{6f}"),(7908,"\u{55}"),(7909,"\u{75}"),(7910,"\u{55}"),(7911,"\u{75}"),(7912,"\u{55}"),(7913,"\u{75}"),(7914,"\u{55}"),(7915,"\u{75}"),(7916,"\u{55}"),(7917,"\u{75}"),(7918,"\u{55}"),(7919,"\u{75}"),(7920,"\u{55}"),(7921,"\u{75}"),(7922,"\u{59}"),(7923,"\u{79}"),(7924,"\u{59}"),(7925,"\u{79}"),(7926,"\u{59}"),(7927,"\u{79}"),(7928,"\u{59}"),(7929,"\u{79}"),(7936,"\u{3b1}"),(7937,"\u{3b1}"),(7938,"\u{3b1}"),(7939,"\u{3b1}"),(7940,"\u{3b1}"),(7941,"\u{3b1}"),(7942,"\u{3b1}"),(7943,"\u{3b1}"),(7944,"\u{391}"),(7945,"\u{391}"),(7946,"\u{391}"),(7947,"\u{391}"),(7948,"\u{391}"),(7949,"\u{391}"),(7950,"\u{391}"),(7951,"\u{391}"),(7952,"\u{3b5}"),(7953,"\u{3b5}"),(7954,"\u{3b5}"),(7955,"\u{3b5}"),(7956,"\u{3b5}"),(7957,"\u{3b5}"),(7960,"\u{395}"),(7961,"\u{395}"),(7962,"\u{395}"),(7963,"\u{395}"),(7964,"\u{395}"),(7965,"\u{395}"),(7968,"\u{3b7}"),(7969,"\u{3b7}"),(7970,"\u{3b7}"),(7971,"\u{3b7}"),(7972,"\u{3b7}"),(7973,"\u{3b7}"),(7974,"\u{3b7}"),(7975,"\u{3b7}"),(7976,"\u{397}"),(7977,"\u{397}"),(7978,"\u{397}"),(7979,"\u{397}"),(7980,"\u{397}"),(7981,"\u{397}"),(7982,"\u{397}"),(7983,"\u{397}"),(7984,"\u{3b9}"),(7985,"\u{3b9}"),(7986,"\u{3b9}"),(7987,"\u{3b9}"),(7988,"\u{3b9}"),(7989,"\u{3b9}"),(7990,"\u{3b9}"),(7991,"\u{3b9}"),(7992,"\u{399}"),(7993,"\u{399}"),(7994,"\u{399}"),(7995,"\u{399}"),(7996,"\u{399}"),(7997,"\u{399}"),(7998,"\u{399}"),(7999,"\u{399}"),(8000,"\u{3bf}"),(8001,"\u{3bf}"),(8002,"\u{3bf}"),(8003,"\u{3bf}"),(8004,"\u{3bf}"),(8005,"\u{3bf}"),(8008,"\u{39f}"),(8009,"\u{39f}"),(8010,"\u{39f}"),(8011,"\u{39f}"),(8012,"\u{39f}"),(8013,"\u{39f}"),(8016,"\u{3c5}"),(8017,"\u{3c5}"),(8018,"\u{3c5}"),(8019,"\u{3c5}"),(8020,"\u{3c5}"),(8021,"\u{3c5}"),(8022,"\u{3c5}"),(8023,"\u{3c5}"),(8025,"\u{3a5}"),(8027,"\u{3a5}"),(8029,"\u{3a5}"),(8031,"\u{3a5}"),(8032,"\u{3c9}"),(8033,"\u{3c9}"),(8034,"\u{3c9}"),(8035,"\u{3c9}"),(8036,"\u{3c9}"),(8037,"\u{3c9}"),(8038,"\u{3c9}"),(8039,"\u{3c9}"),(8040,"\u{3a9}"),(8041,"\u{3a9}"),(8042,"\u{3a9}"),(8043,"\u{3a9}"),(8044,"\u{3a9}"),(8045,"\u{3a9}"),(8046,"\u{3a9}"),(8047,"\u{3a9}"),(8048,"\u{3b1}"),(8049,"\u{3b1}"),(8050,"\u{3b5}"),(8051,"\u{3b5}"),(8052,"\u{3b7}"),(8053,"\u{3b7}"),(8054,"\u{3b9}"),(8055,"\u{3b9}"),(8056,"\u{3bf}"),(8057,"\u{3bf}"),(8058,"\u{3c5}"),(8059,"\u{3c5}"),(8060,"\u{3c9}"),(8061,"\u{3c9}"),(8064,"\u{3b1}"),(8065,"\u{3b1}"),(8066,"\u{3b1}"),(8067,"\u{3b1}"),(8068,"\u{3b1}"),(8069,"\u{3b1}"),(8070,"\u{3b1}"),(8071,"\u{3b1}"),(8072,"\u{391}"),(8073,"\u{391}"),(8074,"\u{391}"),(8075,"\u{391}"),(8076,"\u{391}"),(8077,"\u{391}"),(8078,"\u{391}"),(8079,"\u{391}"),(8080,"\u{3b7}"),(8081,"\u{3b7}"),(8082,"\u{3b7}"),(8083,"\u{3b7}"),(8084,"\u{3b7}"),(8085,"\u{3b7}"),(8086,"\u{3b7}"),(8087,"\u{3b7}"),(8088,"\u{397}"),(8089,"\u{397}"),(8090,"\u{397}"),(8091,"\u{397}"),(8092,"\u{397}"),(8093,"\u{397}"),(8094,"\u{397}"),(8095,"\u{397}"),(8096,"\u{3c9}"),(8097,"\u{3c9}"),(8098,"\u{3c9}"),(8099,"\u{3c9}"),(8100,"\u{3c9}"),(8101,"\u{3c9}"),(8102,"\u{3c9}"),(8103,"\u{3c9}"),(8104,"\u{3a9}"),(8105,"\u{3a9}"),(8106,"\u{3a9}"),(8107,"\u{3a9}"),(8108,"\u{3a9}"),(8109,"\u{3a9}"),(8110,"\u{3a9}"),(8111,"\u{3a9}"),(8112,"\u{3b1}"),(8113,"\u{3b1}"),(8114,"\u{3b1}"),(8115,"\u{3b1}"),(8116,"\u{3b1}"),(8118,"\u{3b1}"),(8119,"\u{3b1}"),(8120,"\u{391}"),(8121,"\u{391}"),(8122,"\u{391}"),(8123,"\u{391}"),(8124,"\u{391}"),(8126,"\u{3b9}"),(8129,"\u{a8}"),(8130,"\u{3b7}"),(8131,"\u{3b7}"),(8132,"\u{3b7}"),(8134,"\u{3b7}"),(8135,"\u{3b7}"),(8136,"\u{395}"),(8137,"\u{395}"),(8138,"\u{397}"),(8139,"\u{397}"),(8140,"\u{397}"),(8141,"\u{1fbf}"),(8142,"\u{1fbf}"),(8143,"\u{1fbf}"),(8144,"\u{3b9}"),(8145,"\u{3b9}"),(8146,"\u{3b9}"),(8147,"\u{3b9}"),(8150,"\u{3b9}"),(8151,"\u{3b9}"),(8152,"\u{399}"),(8153,"\u{399}"),(8154,"\u{399}"),(8155,"\u{399}"),(8157,"\u{1ffe}"),(8158,"\u{1ffe}"),(8159,"\u{1ffe}"),(8160,"\u{3c5}"),(8161,"\u{3c5}"),(8162,"\u{3c5}"),(8163,"\u{3c5}"),(8164,"\u{3c1}"),(8165,"\u{3c1}"),(8166,"\u{3c5}"),(8167,"\u{3c5}"),(8168,"\u{3a5}"),(8169,"\u{3a5}"),(8170,"\u{3a5}"),(8171,"\u{3a5}"),(8172,"\u{3a1}"),(8173,"\u{a8}"),(8174,"\u{a8}"),(8175,"\u{60}"),(8178,"\u{3c9}"),(8179,"\u{3c9}"),(8180,"\u{3c9}"),(8182,"\u{3c9}"),(8183,"\u{3c9}"),(8184,"\u{39f}"),(8185,"\u{39f}"),(8186,"\u{3a9}"),(8187,"\u{3a9}"),(8188,"\u{3a9}"),(8189,"\u{b4}"),(8192,"\u{2002}"),(8193,"\u{2003}"),(8486,"\u{3a9}"),(8490,"\u{4b}"),(8491,"\u{41}"),(8602,"\u{2190}"),(8603,"\u{2192}"),(8622,"\u{2194}"),(8653,"\u{21d0}"),(8654,"\u{21d4}"),(8655,"\u{21d2}"),(8708,"\u{2203}"),(8713,"\u{2208}"),(8716,"\u{220b}"),(8740,"\u{2223}"),(8742,"\u{2225}"),(8769,"\u{223c}"),(8772,"\u{2243}"),(8775,"\u{2245}"),(8777,"\u{2248}"),(8800,"\u{3d}"),(8802,"\u{2261}"),(8813,"\u{224d}"),(8814,"\u{3c}"),(8815,"\u{3e}"),(8816,"\u{2264}"),(8817,"\u{2265}"),(8820,"\u{2272}"),(8821,"\u{2273}"),(8824,"\u{2276}"),(8825,"\u{2277}"),(8832,"\u{227a}"),(8833,"\u{227b}"),(8836,"\u{2282}"),(8837,"\u{2283}"),(8840,"\u{2286}"),(8841,"\u{2287}"),(8876,"\u{22a2}"),(8877,"\u{22a8}"),(8878,"\u{22a9}"),(8879,"\u{22ab}"),(8928,"\u{227c}"),(8929,"\u{227d}"),(8930,"\u{2291}"),(8931,"\u{2292}"),(8938,"\u{22b2}"),(8939,"\u{22b3}"),(8940,"\u{22b4}"),(8941,"\u{22b5}"),(9001,"\u{3008}"),(9002,"\u{3009}"),(10972,"\u{2add}"),(12364,"\u{304b}"),(12366,"\u{304d}"),(12368,"\u{304f}"),(12370,"\u{3051}"),(12372,"\u{3053}"),(12374,"\u{3055}"),(12376,"\u{3057}"),(12378,"\u{3059}"),(12380,"\u{305b}"),(12382,"\u{305d}"),(12384,"\u{305f}"),(12386,"\u{3061}"),(12389,"\u{3064}"),(12391,"\u{3066}"),(12393,"\u{3068}"),(12400,"\u{306f}"),(12401,"\u{306f}"),(12403,"\u{3072}"),(12404,"\u{3072}"),(12406,"\u{3075}"),(12407,"\u{3075}"),(12409,"\u{3078}"),(12410,"\u{3078}"),(12412,"\u{307b}"),(12413,"\u{307b}"),(12436,"\u{3046}"),(12446,"\u{309d}"),(12460,"\u{30ab}"),(12462,"\u{30ad}"),(12464,"\u{30af}"),(12466,"\u{30b1}"),(12468,"\u{30b3}"),(12470,"\u{30b5}"),(12472,"\u{30b7}"),(12474,"\u{30b9}"),(12476,"\u{30bb}"),(12478,"\u{30bd}"),(12480,"\u{30bf}"),(12482,"\u{30c1}"),(12485,"\u{30c4}"),(12487,"\u{30c6}"),(12489,"\u{30c8}"),(12496,"\u{30cf}"),(12497,"\u{30cf}"),(12499,"\u{30d2}"),(12500,"\u{30d2}"),(12502,"\u{30d5}"),(12503,"\u{30d5}"),(12505,"\u{30d8}"),(12506,"\u{30d8}"),(12508,"\u{30db}"),(12509,"\u{30db}"),(12532,"\u{30a6}"),(12535,"\u{30ef}"),(12536,"\u{30f0}"),(12537,"\u{30f1}"),(12538,"\u{30f2}"),(12542,"\u{30fd}"),(63744,"\u{8c48}"),(63745,"\u{66f4}"),(63746,"\u{8eca}"),(63747,"\u{8cc8}"),(63748,"\u{6ed1}"),(63749,"\u{4e32}"),(63750,"\u{53e5}"),(63751,"\u{9f9c}"),(63752,"\u{9f9c}"),(63753,"\u{5951}"),(63754,"\u{91d1}"),(63755,"\u{5587}"),(63756,"\u{5948}"),(63757,"\u{61f6}"),(63758,"\u{7669}"),(63759,"\u{7f85}"),(63760,"\u{863f}"),(63761,"\u{87ba}"),(63762,"\u{88f8}"),(63763,"\u{908f}"),(63764,"\u{6a02}"),(63765,"\u{6d1b}"),(63766,"\u{70d9}"),(63767,"\u{73de}"),(63768,"\u{843d}"),(63769,"\u{916a}"),(63770,"\u{99f1}"),(63771,"\u{4e82}"),(63772,"\u{5375}"),(63773,"\u{6b04}"),(63774,"\u{721b}"),(63775,"\u{862d}"),(63776,"\u{9e1e}"),(63777,"\u{5d50}"),(63778,"\u{6feb}"),(63779,"\u{85cd}"),(63780,"\u{8964}"),(63781,"\u{62c9}"),(63782,"\u{81d8}"),(63783,"\u{881f}"),(63784,"\u{5eca}"),(63785,"\u{6717}"),(63786,"\u{6d6a}"),(63787,"\u{72fc}"),(63788,"\u{90ce}"),(63789,"\u{4f86}"),(63790,"\u{51b7}"),(63791,"\u{52de}"),(63792,"\u{64c4}"),(63793,"\u{6ad3}"),(63794,"\u{7210}"),(63795,"\u{76e7}"),(63796,"\u{8001}"),(63797,"\u{8606}"),(63798,"\u{865c}"),(63799,"\u{8def}"),(63800,"\u{9732}"),(63801,"\u{9b6f}"),(63802,"\u{9dfa}"),(63803,"\u{788c}"),(63804,"\u{797f}"),(63805,"\u{7da0}"),(63806,"\u{83c9}"),(63807,"\u{9304}"),(63808,"\u{9e7f}"),(63809,"\u{8ad6}"),(63810,"\u{58df}"),(63811,"\u{5f04}"),(63812,"\u{7c60}"),(63813,"\u{807e}"),(63814,"\u{7262}"),(63815,"\u{78ca}"),(63816,"\u{8cc2}"),(63817,"\u{96f7}"),(63818,"\u{58d8}"),(63819,"\u{5c62}"),(63820,"\u{6a13}"),(63821,"\u{6dda}"),(63822,"\u{6f0f}"),(63823,"\u{7d2f}"),(63824,"\u{7e37}"),(63825,"\u{964b}"),(63826,"\u{52d2}"),(63827,"\u{808b}"),(63828,"\u{51dc}"),(63829,"\u{51cc}"),(63830,"\u{7a1c}"),(63831,"\u{7dbe}"),(63832,"\u{83f1}"),(63833,"\u{9675}"),(63834,"\u{8b80}"),(63835,"\u{62cf}"),(63836,"\u{6a02}"),(63837,"\u{8afe}"),(63838,"\u{4e39}"),(63839,"\u{5be7}"),(63840,"\u{6012}"),(63841,"\u{7387}"),(63842,"\u{7570}"),(63843,"\u{5317}"),(63844,"\u{78fb}"),(63845,"\u{4fbf}"),(63846,"\u{5fa9}"),(63847,"\u{4e0d}"),(63848,"\u{6ccc}"),(63849,"\u{6578}"),(63850,"\u{7d22}"),(63851,"\u{53c3}"),(63852,"\u{585e}"),(63853,"\u{7701}"),(63854,"\u{8449}"),(63855,"\u{8aaa}"),(63856,"\u{6bba}"),(63857,"\u{8fb0}"),(63858,"\u{6c88}"),(63859,"\u{62fe}"),(63860,"\u{82e5}"),(63861,"\u{63a0}"),(63862,"\u{7565}"),(63863,"\u{4eae}"),(63864,"\u{5169}"),(63865,"\u{51c9}"),(63866,"\u{6881}"),(63867,"\u{7ce7}"),(63868,"\u{826f}"),(63869,"\u{8ad2}"),(63870,"\u{91cf}"),(63871,"\u{52f5}"),(63872,"\u{5442}"),(63873,"\u{5973}"),(63874,"\u{5eec}"),(63875,"\u{65c5}"),(63876,"\u{6ffe}"),(63877,"\u{792a}"),(63878,"\u{95ad}"),(63879,"\u{9a6a}"),(63880,"\u{9e97}"),(63881,"\u{9ece}"),(63882,"\u{529b}"),(63883,"\u{66c6}"),(63884,"\u{6b77}"),(63885,"\u{8f62}"),(63886,"\u{5e74}"),(63887,"\u{6190}"),(63888,"\u{6200}"),(63889,"\u{649a}"),(63890,"\u{6f23}"),(63891,"\u{7149}"),(63892,"\u{7489}"),(63893,"\u{79ca}"),(63894,"\u{7df4}"),(63895,"\u{806f}"),(63896,"\u{8f26}"),(63897,"\u{84ee}"),(63898,"\u{9023}"),(63899,"\u{934a}"),(63900,"\u{5217}"),(63901,"\u{52a3}"),(63902,"\u{54bd}"),(63903,"\u{70c8}"),(63904,"\u{88c2}"),(63905,"\u{8aaa}"),(63906,"\u{5ec9}"),(63907,"\u{5ff5}"),(63908,"\u{637b}"),(63909,"\u{6bae}"),(63910,"\u{7c3e}"),(63911,"\u{7375}"),(63912,"\u{4ee4}"),(63913,"\u{56f9}"),(63914,"\u{5be7}"),(63915,"\u{5dba}"),(63916,"\u{601c}"),(63917,"\u{73b2}"),(63918,"\u{7469}"),(63919,"\u{7f9a}"),(63920,"\u{8046}"),(63921,"\u{9234}"),(63922,"\u{96f6}"),(63923,"\u{9748}"),(63924,"\u{9818}"),(63925,"\u{4f8b}"),(63926,"\u{79ae}"),(63927,"\u{91b4}"),(63928,"\u{96b8}"),(63929,"\u{60e1}"),(63930,"\u{4e86}"),(63931,"\u{50da}"),(63932,"\u{5bee}"),(63933,"\u{5c3f}"),(63934,"\u{6599}"),(63935,"\u{6a02}"),(63936,"\u{71ce}"),(63937,"\u{7642}"),(63938,"\u{84fc}"),(63939,"\u{907c}"),(63940,"\u{9f8d}"),(63941,"\u{6688}"),(63942,"\u{962e}"),(63943,"\u{5289}"),(63944,"\u{677b}"),(63945,"\u{67f3}"),(63946,"\u{6d41}"),(63947,"\u{6e9c}"),(63948,"\u{7409}"),(63949,"\u{7559}"),(63950,"\u{786b}"),(63951,"\u{7d10}"),(63952,"\u{985e}"),(63953,"\u{516d}"),(63954,"\u{622e}"),(63955,"\u{9678}"),(63956,"\u{502b}"),(63957,"\u{5d19}"),(63958,"\u{6dea}"),(63959,"\u{8f2a}"),(63960,"\u{5f8b}"),(63961,"\u{6144}"),(63962,"\u{6817}"),(63963,"\u{7387}"),(63964,"\u{9686}"),(63965,"\u{5229}"),(63966,"\u{540f}"),(63967,"\u{5c65}"),(63968,"\u{6613}"),(63969,"\u{674e}"),(63970,"\u{68a8}"),(63971,"\u{6ce5}"),(63972,"\u{7406}"),(63973,"\u{75e2}"),(63974,"\u{7f79}"),(63975,"\u{88cf}"),(63976,"\u{88e1}"),(63977,"\u{91cc}"),(63978,"\u{96e2}"),(63979,"\u{533f}"),(63980,"\u{6eba}"),(63981,"\u{541d}"),(63982,"\u{71d0}"),(63983,"\u{7498}"),(63984,"\u{85fa}"),(63985,"\u{96a3}"),(63986,"\u{9c57}"),(63987,"\u{9e9f}"),(63988,"\u{6797}"),(63989,"\u{6dcb}"),(63990,"\u{81e8}"),(63991,"\u{7acb}"),(63992,"\u{7b20}"),(63993,"\u{7c92}"),(63994,"\u{72c0}"),(63995,"\u{7099}"),(63996,"\u{8b58}"),(63997,"\u{4ec0}"),(63998,"\u{8336}"),(63999,"\u{523a}"),(64000,"\u{5207}"),(64001,"\u{5ea6}"),(64002,"\u{62d3}"),(64003,"\u{7cd6}"),(64004,"\u{5b85}"),(64005,"\u{6d1e}"),(64006,"\u{66b4}"),(64007,"\u{8f3b}"),(64008,"\u{884c}"),(64009,"\u{964d}"),(64010,"\u{898b}"),(64011,"\u{5ed3}"),(64012,"\u{5140}"),(64013,"\u{55c0}"),(64016,"\u{585a}"),(64018,"\u{6674}"),(64021,"\u{51de}"),(64022,"\u{732a}"),(64023,"\u{76ca}"),(64024,"\u{793c}"),(64025,"\u{795e}"),(64026,"\u{7965}"),(64027,"\u{798f}"),(64028,"\u{9756}"),(64029,"\u{7cbe}"),(64030,"\u{7fbd}"),(64032,"\u{8612}"),(64034,"\u{8af8}"),(64037,"\u{9038}"),(64038,"\u{90fd}"),(64042,"\u{98ef}"),(64043,"\u{98fc}"),(64044,"\u{9928}"),(64045,"\u{9db4}"),(64046,"\u{90de}"),(64047,"\u{96b7}"),(64048,"\u{4fae}"),(64049,"\u{50e7}"),(64050,"\u{514d}"),(64051,"\u{52c9}"),(64052,"\u{52e4}"),(64053,"\u{5351}"),(64054,"\u{559d}"),(64055,"\u{5606}"),(64056,"\u{5668}"),(64057,"\u{5840}"),(64058,"\u{58a8}"),(64059,"\u{5c64}"),(64060,"\u{5c6e}"),(64061,"\u{6094}"),(64062,"\u{6168}"),(64063,"\u{618e}"),(64064,"\u{61f2}"),(64065,"\u{654f}"),(64066,"\u{65e2}"),(64067,"\u{6691}"),(64068,"\u{6885}"),(64069,"\u{6d77}"),(64070,"\u{6e1a}"),(64071,"\u{6f22}"),(64072,"\u{716e}"),(64073,"\u{722b}"),(64074,"\u{7422}"),(64075,"\u{7891}"),(64076,"\u{793e}"),(64077,"\u{7949}"),(64078,"\u{7948}"),(64079,"\u{7950}"),(64080,"\u{7956}"),(64081,"\u{795d}"),(64082,"\u{798d}"),(64083,"\u{798e}"),(64084,"\u{7a40}"),(64085,"\u{7a81}"),(64086,"\u{7bc0}"),(64087,"\u{7df4}"),(64088,"\u{7e09}"),(64089,"\u{7e41}"),(64090,"\u{7f72}"),(64091,"\u{8005}"),(64092,"\u{81ed}"),(64093,"\u{8279}"),(64094,"\u{8279}"),(64095,"\u{8457}"),(64096,"\u{8910}"),(64097,"\u{8996}"),(64098,"\u{8b01}"),(64099,"\u{8b39}"),(64100,"\u{8cd3}"),(64101,"\u{8d08}"),(64102,"\u{8fb6}"),(64103,"\u{9038}"),(64104,"\u{96e3}"),(64105,"\u{97ff}"),(64106,"\u{983b}"),(64107,"\u{6075}"),(64108,"\u{242ee}"),(64109,"\u{8218}"),(64112,"\u{4e26}"),(64113,"\u{51b5}"),(64114,"\u{5168}"),(64115,"\u{4f80}"),(64116,"\u{5145}"),(64117,"\u{5180}"),(64118,"\u{52c7}"),(64119,"\u{52fa}"),(64120,"\u{559d}"),(64121,"\u{5555}"),(64122,"\u{5599}"),(64123,"\u{55e2}"),(64124,"\u{585a}"),(64125,"\u{58b3}"),(64126,"\u{5944}"),(64127,"\u{5954}"),(64128,"\u{5a62}"),(64129,"\u{5b28}"),(64130,"\u{5ed2}"),(64131,"\u{5ed9}"),(64132,"\u{5f69}"),(64133,"\u{5fad}"),(64134,"\u{60d8}"),(64135,"\u{614e}"),(64136,"\u{6108}"),(64137,"\u{618e}"),(64138,"\u{6160}"),(64139,"\u{61f2}"),(64140,"\u{6234}"),(64141,"\u{63c4}"),(64142,"\u{641c}"),(64143,"\u{6452}"),(64144,"\u{6556}"),(64145,"\u{6674}"),(64146,"\u{6717}"),(64147,"\u{671b}"),(64148,"\u{6756}"),(64149,"\u{6b79}"),(64150,"\u{6bba}"),(64151,"\u{6d41}"),(64152,"\u{6edb}"),(64153,"\u{6ecb}"),(64154,"\u{6f22}"),(64155,"\u{701e}"),(64156,"\u{716e}"),(64157,"\u{77a7}"),(64158,"\u{7235}"),(64159,"\u{72af}"),(64160,"\u{732a}"),(64161,"\u{7471}"),(64162,"\u{7506}"),(64163,"\u{753b}"),(64164,"\u{761d}"),(64165,"\u{761f}"),(64166,"\u{76ca}"),(64167,"\u{76db}"),(64168,"\u{76f4}"),(64169,"\u{774a}"),(64170,"\u{7740}"),(64171,"\u{78cc}"),(64172,"\u{7ab1}"),(64173,"\u{7bc0}"),(64174,"\u{7c7b}"),(64175,"\u{7d5b}"),(64176,"\u{7df4}"),(64177,"\u{7f3e}"),(64178,"\u{8005}"),(64179,"\u{8352}"),(64180,"\u{83ef}"),(64181,"\u{8779}"),(64182,"\u{8941}"),(64183,"\u{8986}"),(64184,"\u{8996}"),(64185,"\u{8abf}"),(64186,"\u{8af8}"),(64187,"\u{8acb}"),(64188,"\u{8b01}"),(64189,"\u{8afe}"),(64190,"\u{8aed}"),(64191,"\u{8b39}"),(64192,"\u{8b8a}"),(64193,"\u{8d08}"),(64194,"\u{8f38}"),(64195,"\u{9072}"),(64196,"\u{9199}"),(64197,"\u{9276}"),(64198,"\u{967c}"),(64199,"\u{96e3}"),(64200,"\u{9756}"),(64201,"\u{97db}"),(64202,"\u{97ff}"),(64203,"\u{980b}"),(64204,"\u{983b}"),(64205,"\u{9b12}"),(64206,"\u{9f9c}"),(64207,"\u{2284a}"),(64208,"\u{22844}"),(64209,"\u{233d5}"),(64210,"\u{3b9d}"),(64211,"\u{4018}"),(64212,"\u{4039}"),(64213,"\u{25249}"),(64214,"\u{25cd0}"),(64215,"\u{27ed3}"),(64216,"\u{9f43}"),(64217,"\u{9f8e}"),(64285,"\u{5d9}"),(64287,"\u{5f2}"),(64298,"\u{5e9}"),(64299,"\u{5e9}"),(64300,"\u{5e9}"),(64301,"\u{5e9}"),(64302,"\u{5d0}"),(64303,"\u{5d0}"),(64304,"\u{5d0}"),(64305,"\u{5d1}"),(64306,"\u{5d2}"),(64307,"\u{5d3}"),(64308,"\u{5d4}"),(64309,"\u{5d5}"),(64310,"\u{5d6}"),(64312,"\u{5d8}"),(64313,"\u{5d9}"),(64314,"\u{5da}"),(64315,"\u{5db}"),(64316,"\u{5dc}"),(64318,"\u{5de}"),(64320,"\u{5e0}"),(64321,"\u{5e1}"),(64323,"\u{5e3}"),(64324,"\u{5e4}"),(64326,"\u{5e6}"),(64327,"\u{5e7}"),(64328,"\u{5e8}"),(64329,"\u{5e9}"),(64330,"\u{5ea}"),(64331,"\u{5d5}"),(64332,"\u{5d1}"),(64333,"\u{5db}"),(64334,"\u{5e4}"),(69786,"\u{11099}"),(69788,"\u{1109b}"),(69803,"\u{110a5}"),(70475,"\u{11347}\u{1133e}"),(70476,"\u{11347}\u{11357}"),(70843,"\u{114b9}"),(70844,"\u{114b9}\u{114b0}"),(70846,"\u{114b9}\u{114bd}"),(71098,"\u{115b8}\u{115af}"),(71099,"\u{115b9}\u{115af}"),(71992,"\u{11935}\u{11930}"),(119134,"\u{1d157}\u{1d165}"),(119135,"\u{1d158}\u{1d165}"),(119136,"\u{1d158}\u{1d165}\u{1d16e}"),(119137,"\u{1d158}\u{1d165}\u{1d16f}"),(119138,"\u{1d158}\u{1d165}\u{1d170}"),(119139,"\u{1d158}\u{1d165}\u{1d171}"),(119140,"\u{1d158}\u{1d165}\u{1d172}"),(119227,"\u{1d1b9}\u{1d165}"),(119228,"\u{1d1ba}\u{1d165}"),(119229,"\u{1d1b9}\u{1d165}\u{1d16e}"),(119230,"\u{1d1ba}\u{1d165}\u{1d16e}"),(119231,"\u{1d1b9}\u{1d165}\u{1d16f}"),(119232,"\u{1d1ba}\u{1d165}\u{1d16f}"),(194560,"\u{4e3d}"),(194561,"\u{4e38}"),(194562,"\u{4e41}"),(194563,"\u{20122}"),(194564,"\u{4f60}"),(194565,"\u{4fae}"),(194566,"\u{4fbb}"),(194567,"\u{5002}"),(194568,"\u{507a}"),(194569,"\u{5099}"),(194570,"\u{50e7}"),(194571,"\u{50cf}"),(194572,"\u{349e}"),(194573,"\u{2063a}"),(194574,"\u{514d}"),(194575,"\u{5154}"),(194576,"\u{5164}"),(194577,"\u{5177}"),(194578,"\u{2051c}"),(194579,"\u{34b9}"),(194580,"\u{5167}"),(194581,"\u{518d}"),(194582,"\u{2054b}"),(194583,"\u{5197}"),(194584,"\u{51a4}"),(194585,"\u{4ecc}"),(194586,"\u{51ac}"),(194587,"\u{51b5}"),(194588,"\u{291df}"),(194589,"\u{51f5}"),(194590,"\u{5203}"),(194591,"\u{34df}"),(194592,"\u{523b}"),(194593,"\u{5246}"),(194594,"\u{5272}"),(194595,"\u{5277}"),(194596,"\u{3515}"),(194597,"\u{52c7}"),(194598,"\u{52c9}"),(194599,"\u{52e4}"),(194600,"\u{52fa}"),(194601,"\u{5305}"),(194602,"\u{5306}"),(194603,"\u{5317}"),(194604,"\u{5349}"),(194605,"\u{5351}"),(194606,"\u{535a}"),(194607,"\u{5373}"),(194608,"\u{537d}"),(194609,"\u{537f}"),(194610,"\u{537f}"),(194611,"\u{537f}"),(194612,"\u{20a2c}"),(194613,"\u{7070}"),(194614,"\u{53ca}"),(194615,"\u{53df}"),(194616,"\u{20b63}"),(194617,"\u{53eb}"),(194618,"\u{53f1}"),(194619,"\u{5406}"),(194620,"\u{549e}"),(194621,"\u{5438}"),(194622,"\u{5448}"),(194623,"\u{5468}"),(194624,"\u{54a2}"),(194625,"\u{54f6}"),(194626,"\u{5510}"),(194627,"\u{5553}"),(194628,"\u{5563}"),(194629,"\u{5584}"),(194630,"\u{5584}"),(194631,"\u{5599}"),(194632,"\u{55ab}"),(194633,"\u{55b3}"),(194634,"\u{55c2}"),(194635,"\u{5716}"),(194636,"\u{5606}"),(194637,"\u{5717}"),(194638,"\u{5651}"),(194639,"\u{5674}"),(194640,"\u{5207}"),(194641,"\u{58ee}"),(194642,"\u{57ce}"),(194643,"\u{57f4}"),(194644,"\u{580d}"),(194645,"\u{578b}"),(194646,"\u{5832}"),(194647,"\u{5831}"),(194648,"\u{58ac}"),(194649,"\u{214e4}"),(194650,"\u{58f2}"),(194651,"\u{58f7}"),(194652,"\u{5906}"),(194653,"\u{591a}"),(194654,"\u{5922}"),(194655,"\u{5962}"),(194656,"\u{216a8}"),(194657,"\u{216ea}"),(194658,"\u{59ec}"),(194659,"\u{5a1b}"),(194660,"\u{5a27}"),(194661,"\u{59d8}"),(194662,"\u{5a66}"),(194663,"\u{36ee}"),(194664,"\u{36fc}"),(194665,"\u{5b08}"),(194666,"\u{5b3e}"),(194667,"\u{5b3e}"),(194668,"\u{219c8}"),(194669,"\u{5bc3}"),(194670,"\u{5bd8}"),(194671,"\u{5be7}"),(194672,"\u{5bf3}"),(194673,"\u{21b18}"),(194674,"\u{5bff}"),(194675,"\u{5c06}"),(194676,"\u{5f53}"),(194677,"\u{5c22}"),(194678,"\u{3781}"),(194679,"\u{5c60}"),(194680,"\u{5c6e}"),(194681,"\u{5cc0}"),(194682,"\u{5c8d}"),(194683,"\u{21de4}"),(194684,"\u{5d43}"),(194685,"\u{21de6}"),(194686,"\u{5d6e}"),(194687,"\u{5d6b}"),(194688,"\u{5d7c}"),(194689,"\u{5de1}"),(194690,"\u{5de2}"),(194691,"\u{382f}"),(194692,"\u{5dfd}"),(194693,"\u{5e28}"),(194694,"\u{5e3d}"),(194695,"\u{5e69}"),(194696,"\u{3862}"),(194697,"\u{22183}"),(194698,"\u{387c}"),(194699,"\u{5eb0}"),(194700,"\u{5eb3}"),(194701,"\u{5eb6}"),(194702,"\u{5eca}"),(194703,"\u{2a392}"),(194704,"\u{5efe}"),(194705,"\u{22331}"),(194706,"\u{22331}"),(194707,"\u{8201}"),(194708,"\u{5f22}"),(194709,"\u{5f22}"),(194710,"\u{38c7}"),(194711,"\u{232b8}"),(194712,"\u{261da}"),(194713,"\u{5f62}"),(194714,"\u{5f6b}"),(194715,"\u{38e3}"),(194716,"\u{5f9a}"),(194717,"\u{5fcd}"),(194718,"\u{5fd7}"),(194719,"\u{5ff9}"),(194720,"\u{6081}"),(194721,"\u{393a}"),(194722,"\u{391c}"),(194723,"\u{6094}"),(194724,"\u{226d4}"),(194725,"\u{60c7}"),(194726,"\u{6148}"),(194727,"\u{614c}"),(194728,"\u{614e}"),(194729,"\u{614c}"),(194730,"\u{617a}"),(194731,"\u{618e}"),(194732,"\u{61b2}"),(194733,"\u{61a4}"),(194734,"\u{61af}"),(194735,"\u{61de}"),(194736,"\u{61f2}"),(194737,"\u{61f6}"),(194738,"\u{6210}"),(194739,"\u{621b}"),(194740,"\u{625d}"),(194741,"\u{62b1}"),(194742,"\u{62d4}"),(194743,"\u{6350}"),(194744,"\u{22b0c}"),(194745,"\u{633d}"),(194746,"\u{62fc}"),(194747,"\u{6368}"),(194748,"\u{6383}"),(194749,"\u{63e4}"),(194750,"\u{22bf1}"),(194751,"\u{6422}"),(194752,"\u{63c5}"),(194753,"\u{63a9}"),(194754,"\u{3a2e}"),(194755,"\u{6469}"),(194756,"\u{647e}"),(194757,"\u{649d}"),(194758,"\u{6477}"),(194759,"\u{3a6c}"),(194760,"\u{654f}"),(194761,"\u{656c}"),(194762,"\u{2300a}"),(194763,"\u{65e3}"),(194764,"\u{66f8}"),(194765,"\u{6649}"),(194766,"\u{3b19}"),(194767,"\u{6691}"),(194768,"\u{3b08}"),(194769,"\u{3ae4}"),(194770,"\u{5192}"),(194771,"\u{5195}"),(194772,"\u{6700}"),(194773,"\u{669c}"),(194774,"\u{80ad}"),(194775,"\u{43d9}"),(194776,"\u{6717}"),(194777,"\u{671b}"),(194778,"\u{6721}"),(194779,"\u{675e}"),(194780,"\u{6753}"),(194781,"\u{233c3}"),(194782,"\u{3b49}"),(194783,"\u{67fa}"),(194784,"\u{6785}"),(194785,"\u{6852}"),(194786,"\u{6885}"),(194787,"\u{2346d}"),(194788,"\u{688e}"),(194789,"\u{681f}"),(194790,"\u{6914}"),(194791,"\u{3b9d}"),(194792,"\u{6942}"),(194793,"\u{69a3}"),(194794,"\u{69ea}"),(194795,"\u{6aa8}"),(194796,"\u{236a3}"),(194797,"\u{6adb}"),(194798,"\u{3c18}"),(194799,"\u{6b21}"),(194800,"\u{238a7}"),(194801,"\u{6b54}"),(194802,"\u{3c4e}"),(194803,"\u{6b72}"),(194804,"\u{6b9f}"),(194805,"\u{6bba}"),(194806,"\u{6bbb}"),(194807,"\u{23a8d}"),(194808,"\u{21d0b}"),(194809,"\u{23afa}"),(194810,"\u{6c4e}"),(194811,"\u{23cbc}"),(194812,"\u{6cbf}"),(194813,"\u{6ccd}"),(194814,"\u{6c67}"),(194815,"\u{6d16}"),(194816,"\u{6d3e}"),(194817,"\u{6d77}"),(194818,"\u{6d41}"),(194819,"\u{6d69}"),(194820,"\u{6d78}"),(194821,"\u{6d85}"),(194822,"\u{23d1e}"),(194823,"\u{6d34}"),(194824,"\u{6e2f}"),(194825,"\u{6e6e}"),(194826,"\u{3d33}"),(194827,"\u{6ecb}"),(194828,"\u{6ec7}"),(194829,"\u{23ed1}"),(194830,"\u{6df9}"),(194831,"\u{6f6e}"),(194832,"\u{23f5e}"),(194833,"\u{23f8e}"),(194834,"\u{6fc6}"),(194835,"\u{7039}"),(194836,"\u{701e}"),(194837,"\u{701b}"),(194838,"\u{3d96}"),(194839,"\u{704a}"),(194840,"\u{707d}"),(194841,"\u{7077}"),(194842,"\u{70ad}"),(194843,"\u{20525}"),(194844,"\u{7145}"),(194845,"\u{24263}"),(194846,"\u{719c}"),(194847,"\u{243ab}"),(194848,"\u{7228}"),(194849,"\u{7235}"),(194850,"\u{7250}"),(194851,"\u{24608}"),(194852,"\u{7280}"),(194853,"\u{7295}"),(194854,"\u{24735}"),(194855,"\u{24814}"),(194856,"\u{737a}"),(194857,"\u{738b}"),(194858,"\u{3eac}"),(194859,"\u{73a5}"),(194860,"\u{3eb8}"),(194861,"\u{3eb8}"),(194862,"\u{7447}"),(194863,"\u{745c}"),(194864,"\u{7471}"),(194865,"\u{7485}"),(194866,"\u{74ca}"),(194867,"\u{3f1b}"),(194868,"\u{7524}"),(194869,"\u{24c36}"),(194870,"\u{753e}"),(194871,"\u{24c92}"),(194872,"\u{7570}"),(194873,"\u{2219f}"),(194874,"\u{7610}"),(194875,"\u{24fa1}"),(194876,"\u{24fb8}"),(194877,"\u{25044}"),(194878,"\u{3ffc}"),(194879,"\u{4008}"),(194880,"\u{76f4}"),(194881,"\u{250f3}"),(194882,"\u{250f2}"),(194883,"\u{25119}"),(194884,"\u{25133}"),(194885,"\u{771e}"),(194886,"\u{771f}"),(194887,"\u{771f}"),(194888,"\u{774a}"),(194889,"\u{4039}"),(194890,"\u{778b}"),(194891,"\u{4046}"),(194892,"\u{4096}"),(194893,"\u{2541d}"),(194894,"\u{784e}"),(194895,"\u{788c}"),(194896,"\u{78cc}"),(194897,"\u{40e3}"),(194898,"\u{25626}"),(194899,"\u{7956}"),(194900,"\u{2569a}"),(194901,"\u{256c5}"),(194902,"\u{798f}"),(194903,"\u{79eb}"),(194904,"\u{412f}"),(194905,"\u{7a40}"),(194906,"\u{7a4a}"),(194907,"\u{7a4f}"),(194908,"\u{2597c}"),(194909,"\u{25aa7}"),(194910,"\u{25aa7}"),(194911,"\u{7aee}"),(194912,"\u{4202}"),(194913,"\u{25bab}"),(194914,"\u{7bc6}"),(194915,"\u{7bc9}"),(194916,"\u{4227}"),(194917,"\u{25c80}"),(194918,"\u{7cd2}"),(194919,"\u{42a0}"),(194920,"\u{7ce8}"),(194921,"\u{7ce3}"),(194922,"\u{7d00}"),(194923,"\u{25f86}"),(194924,"\u{7d63}"),(194925,"\u{4301}"),(194926,"\u{7dc7}"),(194927,"\u{7e02}"),(194928,"\u{7e45}"),(194929,"\u{4334}"),(194930,"\u{26228}"),(194931,"\u{26247}"),(194932,"\u{4359}"),(194933,"\u{262d9}"),(194934,"\u{7f7a}"),(194935,"\u{2633e}"),(194936,"\u{7f95}"),(194937,"\u{7ffa}"),(194938,"\u{8005}"),(194939,"\u{264da}"),(194940,"\u{26523}"),(194941,"\u{8060}"),(194942,"\u{265a8}"),(194943,"\u{8070}"),(194944,"\u{2335f}"),(194945,"\u{43d5}"),(194946,"\u{80b2}"),(194947,"\u{8103}"),(194948,"\u{440b}"),(194949,"\u{813e}"),(194950,"\u{5ab5}"),(194951,"\u{267a7}"),(194952,"\u{267b5}"),(194953,"\u{23393}"),(194954,"\u{2339c}"),(194955,"\u{8201}"),(194956,"\u{8204}"),(194957,"\u{8f9e}"),(194958,"\u{446b}"),(194959,"\u{8291}"),(194960,"\u{828b}"),(194961,"\u{829d}"),(194962,"\u{52b3}"),(194963,"\u{82b1}"),(194964,"\u{82b3}"),(194965,"\u{82bd}"),(194966,"\u{82e6}"),(194967,"\u{26b3c}"),(194968,"\u{82e5}"),(194969,"\u{831d}"),(194970,"\u{8363}"),(194971,"\u{83ad}"),(194972,"\u{8323}"),(194973,"\u{83bd}"),(194974,"\u{83e7}"),(194975,"\u{8457}"),(194976,"\u{8353}"),(194977,"\u{83ca}"),(194978,"\u{83cc}"),(194979,"\u{83dc}"),(194980,"\u{26c36}"),(194981,"\u{26d6b}"),(194982,"\u{26cd5}"),(194983,"\u{452b}"),(194984,"\u{84f1}"),(194985,"\u{84f3}"),(194986,"\u{8516}"),(194987,"\u{273ca}"),(194988,"\u{8564}"),(194989,"\u{26f2c}"),(194990,"\u{455d}"),(194991,"\u{4561}"),(194992,"\u{26fb1}"),(194993,"\u{270d2}"),(194994,"\u{456b}"),(194995,"\u{8650}"),(194996,"\u{865c}"),(194997,"\u{8667}"),(194998,"\u{8669}"),(194999,"\u{86a9}"),(195000,"\u{8688}"),(195001,"\u{870e}"),(195002,"\u{86e2}"),(195003,"\u{8779}"),(195004,"\u{8728}"),(195005,"\u{876b}"),(195006,"\u{8786}"),(195007,"\u{45d7}"),(195008,"\u{87e1}"),(195009,"\u{8801}"),(195010,"\u{45f9}"),(195011,"\u{8860}"),(195012,"\u{8863}"),(195013,"\u{27667}"),(195014,"\u{88d7}"),(195015,"\u{88de}"),(195016,"\u{4635}"),(195017,"\u{88fa}"),(195018,"\u{34bb}"),(195019,"\u{278ae}"),(195020,"\u{27966}"),(195021,"\u{46be}"),(195022,"\u{46c7}"),(195023,"\u{8aa0}"),(195024,"\u{8aed}"),(195025,"\u{8b8a}"),(195026,"\u{8c55}"),(195027,"\u{27ca8}"),(195028,"\u{8cab}"),(195029,"\u{8cc1}"),(195030,"\u{8d1b}"),(195031,"\u{8d77}"),(195032,"\u{27f2f}"),(195033,"\u{20804}"),(195034,"\u{8dcb}"),(195035,"\u{8dbc}"),(195036,"\u{8df0}"),(195037,"\u{208de}"),(195038,"\u{8ed4}"),(195039,"\u{8f38}"),(195040,"\u{285d2}"),(195041,"\u{285ed}"),(195042,"\u{9094}"),(195043,"\u{90f1}"),(195044,"\u{9111}"),(195045,"\u{2872e}"),(195046,"\u{911b}"),(195047,"\u{9238}"),(195048,"\u{92d7}"),(195049,"\u{92d8}"),(195050,"\u{927c}"),(195051,"\u{93f9}"),(195052,"\u{9415}"),(195053,"\u{28bfa}"),(195054,"\u{958b}"),(195055,"\u{4995}"),(195056,"\u{95b7}"),(195057,"\u{28d77}"),(195058,"\u{49e6}"),(195059,"\u{96c3}"),(195060,"\u{5db2}"),(195061,"\u{9723}"),(195062,"\u{29145}"),(195063,"\u{2921a}"),(195064,"\u{4a6e}"),(195065,"\u{4a76}"),(195066,"\u{97e0}"),(195067,"\u{2940a}"),(195068,"\u{4ab2}"),(195069,"\u{29496}"),(195070,"\u{980b}"),(195071,"\u{980b}"),(195072,"\u{9829}"),(195073,"\u{295b6}"),(195074,"\u{98e2}"),(195075,"\u{4b33}"),(195076,"\u{9929}"),(195077,"\u{99a7}"),(195078,"\u{99c2}"),(195079,"\u{99fe}"),(195080,"\u{4bce}"),(195081,"\u{29b30}"),(195082,"\u{9b12}"),(195083,"\u{9c40}"),(195084,"\u{9cfd}"),(195085,"\u{4cce}"),(195086,"\u{4ced}"),(195087,"\u{9d67}"),(195088,"\u{2a0ce}"),(195089,"\u{4cf8}"),(195090,"\u{2a105}"),(195091,"\u{2a20e}"),(195092,"\u{2a291}"),(195093,"\u{9ebb}"),(195094,"\u{4d56}"),(195095,"\u{9ef9}"),(195096,"\u{9efe}"),(195097,"\u{9f05}"),(195098,"\u{9f0f}"),(195099,"\u{9f16}"),(195100,"\u{9f3b}"),(195101,"\u{2a600}")];
