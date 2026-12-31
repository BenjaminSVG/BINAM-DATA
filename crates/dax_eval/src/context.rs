//! Evaluation contexts: the stack of row contexts, the filter context and the rows of a table it leaves visible.
//!
//! A filter context holds three kinds of restriction per table: allowed values per column (`filters`), explicit rows
//! (`rowsets`, from FILTER(table, ...) and friends) and the row fixed by a context transition (`pins`). A table with
//! unmatched foreign keys has an extra blank row, addressed everywhere as row number `rows()`.

use super::*;
use crate::tables::{Lineage, VRow};
use std::sync::{Arc, OnceLock};

pub(crate) type Field = (String, String);
const NO_ROW: u32 = u32::MAX;

/// One active row context.
#[derive(Clone)]
pub(crate) enum RowCtx {
    /// row of a model table (lowercase name)
    Phys(Rc<str>, usize),
    /// row of a computed table
    Virt(Rc<VRow>),
}

/// Rows of a table kept by a table filter. `cols` = the columns the filter covers (None = the whole table): a later filter
/// on one of them replaces that column only.
#[derive(Clone)]
pub(crate) struct RowSet {
    pub rows: Arc<Vec<u32>>,
    pub cols: Option<Rc<HashSet<String>>>,
}

/// Row fixed by a context transition and the columns whose restriction was lifted afterwards.
#[derive(Clone)]
pub(crate) struct Pin {
    pub row: usize,
    pub released: Vec<String>,
}

/// A column with each distinct value (by `Key`) numbered once, in order of appearance.
pub(crate) struct Dict {
    pub codes: Vec<u32>,
    pub keys: Vec<Key>,
    /// first row of each value
    pub first: Vec<u32>,
    pub(crate) map: HashMap<Key, u32>,
    counts: Vec<u32>,
    /// rows grouped by code: (start of each code, rows)
    index: OnceLock<(Vec<u32>, Vec<u32>)>,
}

impl Dict {
    fn new(col: &[Value]) -> Dict {
        let (mut map, mut keys, mut first, mut counts) = (HashMap::new(), vec![], vec![], vec![]);
        let codes = col
            .iter()
            .enumerate()
            .map(|(row, v)| {
                let code = *map.entry(v.key()).or_insert_with_key(|k: &Key| {
                    keys.push(k.clone());
                    first.push(row as u32);
                    counts.push(0u32);
                    keys.len() as u32 - 1
                });
                counts[code as usize] += 1;
                code
            })
            .collect();
        Dict { codes, keys, first, map, counts, index: OnceLock::new() }
    }

    fn rows_of(&self, code: usize) -> &[u32] {
        let (starts, rows) = self.index.get_or_init(|| {
            let mut starts = Vec::with_capacity(self.counts.len() + 1);
            let mut at = 0;
            starts.push(0);
            for n in &self.counts {
                at += n;
                starts.push(at);
            }
            let mut next = starts.clone();
            let mut rows = vec![0; self.codes.len()];
            for (row, code) in self.codes.iter().enumerate() {
                let slot = &mut next[*code as usize];
                rows[*slot as usize] = row as u32;
                *slot += 1;
            }
            (starts, rows)
        });
        &rows[starts[code] as usize..starts[code + 1] as usize]
    }
}

/// A relationship resolved to row numbers.
pub(crate) struct RelIndex {
    /// dictionary of the many side's key
    pub fk: Arc<Dict>,
    /// key code of the many side -> row of the one side (`NO_ROW` = unmatched)
    code_row: Vec<u32>,
    /// row of the one side -> key code of the many side (`NO_ROW` = no rows on the many side)
    one_code: Vec<u32>,
}

impl RelIndex {
    /// Row of the one side matching `row` of the many side.
    pub fn one_row(&self, row: usize) -> Option<usize> {
        let one = self.code_row[*self.fk.codes.get(row)? as usize];
        (one != NO_ROW).then_some(one as usize)
    }
}

enum Cond {
    Codes { dict: Arc<Dict>, ok: Vec<bool>, count: usize },
    Rows(Arc<Vec<u32>>),
}

impl Cond {
    fn codes(dict: Arc<Dict>, ok: Vec<bool>) -> Cond {
        let count = ok.iter().zip(&dict.counts).filter(|(k, _)| **k).map(|(_, n)| *n as usize).sum();
        Cond::Codes { dict, ok, count }
    }
    fn count(&self) -> usize {
        match self {
            Cond::Codes { count, .. } => *count,
            Cond::Rows(rows) => rows.len(),
        }
    }
}

/// Sorted intersection of two sorted row lists.
pub(crate) fn intersect(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (small, big) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if small.len() * 16 < big.len() {
        return small.iter().copied().filter(|r| big.binary_search(r).is_ok()).collect();
    }
    let mut at = 0;
    small
        .iter()
        .copied()
        .filter(|r| {
            while at < big.len() && big[at] < *r {
                at += 1;
            }
            big.get(at) == Some(r)
        })
        .collect()
}

/// Rows that satisfy every condition, starting from the most selective one.
fn solve(n: usize, mut conds: Vec<Cond>) -> R<Vec<u32>> {
    conds.sort_by_key(Cond::count);
    let first = conds.remove(0);
    let mut rows: Vec<u32> = match first {
        Cond::Rows(rows) => rows.iter().copied().filter(|r| (*r as usize) < n).collect(),
        Cond::Codes { dict, ok, count } if count * 8 > n => {
            let mut out = Vec::with_capacity(count);
            out.extend(dict.codes.iter().enumerate().filter(|(_, c)| ok[**c as usize]).map(|(i, _)| i as u32));
            out
        }
        Cond::Codes { dict, ok, count } => {
            let mut out = Vec::with_capacity(count);
            let mut lists = 0;
            for (code, _) in ok.iter().enumerate().filter(|(_, k)| **k) {
                out.extend_from_slice(dict.rows_of(code));
                lists += 1;
            }
            if lists > 1 {
                out.sort_unstable();
            }
            out
        }
    };
    for cond in conds {
        eval_checkpoint()?;
        match cond {
            Cond::Rows(other) => rows = intersect(&rows, &other),
            Cond::Codes { dict, ok, .. } => rows.retain(|r| ok[dict.codes[*r as usize] as usize]),
        }
    }
    Ok(rows)
}

/// Filas que guarda como mucho la memoria de filas visibles (4 bytes cada una: 32 MB).
const MASK_ROWS: usize = 8_000_000;

impl Ctx {
    pub(crate) fn touch(&mut self) {
        self.id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    }

    /// Context of one visual row grouped by `table[col] = value` (filter + ISINSCOPE).
    pub fn grouped(&self, table: &str, col: &str, value: &Value) -> Ctx {
        let mut c = self.clone();
        c.touch();
        let k = (table.to_lowercase(), col.to_lowercase());
        c.narrow(k.clone(), value);
        c.scope.insert(k);
        c
    }

    /// Fix one column to a value, remembering what the user had selected there (ALLSELECTED).
    fn narrow(&mut self, k: Field, value: &Value) {
        let before = self.filters.insert(k.clone(), Rc::new(HashSet::from([value.key()])));
        self.shadow.entry(k).or_insert(before);
    }

    /// Row contexts that hold a value for `table[col]` (lowercase), innermost first.
    pub(crate) fn rows_with<'a>(&'a self, tl: &'a str, cl: &'a str) -> impl Iterator<Item = RowHit<'a>> + 'a {
        self.rows.iter().rev().filter_map(move |r| match r {
            RowCtx::Phys(t, i) => (**t == *tl).then_some(RowHit::Row(*i)),
            RowCtx::Virt(v) => v
                .cols
                .iter()
                .position(|(n, lin)| match lin {
                    Some(l) => l.0 == tl && (l.1 == cl && n == cl || n == cl),
                    None => n == cl,
                })
                .map(|p| RowHit::Val(&v.vals[p])),
        })
    }

    /// Is `table[col]` itself restricted (ISFILTERED)?
    pub(crate) fn column_filtered(&self, k: &Field) -> bool {
        self.filters.contains_key(k)
            || self.pins.get(&k.0).is_some_and(|p| !p.released.contains(&k.1))
            || self.rowsets.get(&k.0).is_some_and(|r| r.cols.as_ref().is_none_or(|c| c.contains(&k.1)))
    }

    pub(crate) fn table_filtered(&self, tl: &str) -> bool {
        self.filters.keys().any(|k| k.0 == tl) || self.rowsets.contains_key(tl) || self.pins.contains_key(tl)
    }

    /// Lift every restriction of a table, except the columns in `keep`.
    pub(crate) fn clear_table(&mut self, tl: &str, keep: &HashSet<Field>) {
        self.filters.retain(|k, _| k.0 != tl || keep.contains(k));
        if !keep.contains(&whole(tl)) {
            self.rowsets.remove(tl);
        }
        self.pins.remove(tl);
    }
}

/// Marks a whole table inside a set of replaced columns.
pub(crate) fn whole(tl: &str) -> Field {
    (tl.to_string(), String::new())
}

pub(crate) enum RowHit<'a> {
    Row(usize),
    Val(&'a Value),
}

impl Model {
    // ---------------------------------------------------------------- row contexts

    /// Calls `f` once per row with a context where that row is the current (innermost) row.
    pub(crate) fn each_row(&self, tbl: &tables::Tbl, ctx: &Ctx, mut f: impl FnMut(usize, &Ctx) -> R<()>) -> R<()> {
        let mut c = ctx.clone();
        match tbl {
            tables::Tbl::Phys { table, idx } => {
                let tl: Rc<str> = table.to_lowercase().into();
                c.rows.push(RowCtx::Phys(tl.clone(), 0));
                for (n, &i) in idx.iter().enumerate() {
                    if n % 1024 == 0 { eval_checkpoint()?; }
                    *c.rows.last_mut().unwrap() = RowCtx::Phys(tl.clone(), i);
                    f(n, &c)?;
                }
            }
            tables::Tbl::Virt { cols, rows } => {
                let cols: Rc<Vec<(String, Lineage)>> = Rc::new(cols.iter().map(|(n, l)| (n.to_lowercase(), l.clone())).collect());
                c.rows.push(RowCtx::Virt(Rc::new(VRow { cols: cols.clone(), vals: vec![] })));
                for (n, r) in rows.iter().enumerate() {
                    if n % 1024 == 0 { eval_checkpoint()?; }
                    *c.rows.last_mut().unwrap() = RowCtx::Virt(Rc::new(VRow { cols: cols.clone(), vals: r.clone() }));
                    f(n, &c)?;
                }
            }
        }
        Ok(())
    }

    /// Context transition: every row context not yet turned into filters becomes one, outermost first so inner ones win.
    /// With `keep_row` the rows stay readable (CALCULATE); a measure never sees the rows of its caller.
    pub(crate) fn transition(&self, ctx: &Ctx, keep_row: bool) -> Ctx {
        let mut c = ctx.clone();
        for r in &ctx.rows[ctx.done..] {
            match r {
                RowCtx::Phys(t, i) => self.pin(&mut c, t, *i),
                RowCtx::Virt(v) => {
                    for ((_, lin), val) in v.cols.iter().zip(&v.vals) {
                        if let Some(k) = lin {
                            self.release(&mut c, k);
                            c.narrow(k.clone(), val);
                        }
                    }
                }
            }
        }
        if !keep_row {
            c.rows.clear();
        }
        c.done = c.rows.len();
        c.touch();
        c
    }

    /// Restrict a table to one of its rows, and the tables it refers to, to the matching rows.
    fn pin(&self, c: &mut Ctx, tl: &str, row: usize) {
        for t in self.expanded(tl, c) {
            let removed: Vec<Field> = c.filters.keys().filter(|k| k.0 == t).cloned().collect();
            for k in removed {
                let before = c.filters.remove(&k);
                c.shadow.entry(k).or_insert(before);
            }
            c.clear_table(&t, &HashSet::new());
        }
        self.pin_chain(c, tl, row, &mut vec![]);
    }

    fn pin_chain(&self, c: &mut Ctx, tl: &str, row: usize, path: &mut Vec<String>) {
        c.pins.insert(tl.to_string(), Pin { row, released: vec![] });
        path.push(tl.to_string());
        for i in 0..self.rels.len() {
            let r = &self.rels[i];
            let to = r.to.0.to_lowercase();
            if r.from.0.to_lowercase() != tl || path.contains(&to) || !self.in_force(i, c) {
                continue;
            }
            let (Ok(ix), Ok(one)) = (self.rel_index(i), self.table(&to)) else { continue };
            self.pin_chain(c, &to, ix.one_row(row).unwrap_or(one.rows()), path);
        }
        path.pop();
    }

    // ---------------------------------------------------------------- filter context edits

    /// The table and every table on the one side of its relationships (its expanded table), lowercase.
    pub(crate) fn expanded(&self, tl: &str, ctx: &Ctx) -> Vec<String> {
        let mut out = vec![tl.to_string()];
        let mut at = 0;
        while at < out.len() {
            for (i, r) in self.rels.iter().enumerate() {
                let to = r.to.0.to_lowercase();
                if r.from.0.to_lowercase() == out[at] && !out.contains(&to) && self.in_force(i, ctx) {
                    out.push(to);
                }
            }
            at += 1;
        }
        out
    }

    /// ALL(table) / REMOVEFILTERS(table), and the reset before a table filter: lifts the filters of the expanded table.
    pub(crate) fn clear_expanded(&self, ctx: &mut Ctx, tl: &str, keep: &HashSet<Field>) {
        for t in self.expanded(tl, ctx) {
            ctx.clear_table(&t, keep);
        }
    }

    /// Stop restricting one column: its own filter stays with the caller, table filters and the fixed row forget it.
    pub(crate) fn release(&self, ctx: &mut Ctx, k: &Field) {
        if let Some(p) = ctx.pins.get_mut(&k.0) {
            if !p.released.contains(&k.1) {
                p.released.push(k.1.clone());
                p.released.sort();
            }
        }
        let Some(set) = ctx.rowsets.get(&k.0) else { return };
        let Ok(tab) = self.table(&k.0) else { return };
        let all: Vec<String> = tab.cols.iter().map(|c| c.0.to_lowercase()).filter(|c| set.cols.as_ref().is_none_or(|s| s.contains(c))).collect();
        if !all.contains(&k.1) {
            return;
        }
        let left: Vec<String> = all.into_iter().filter(|c| *c != k.1).collect();
        if left.is_empty() {
            ctx.rowsets.remove(&k.0);
            return;
        }
        let rows = self.same_values(tab, &set.rows, &left);
        ctx.rowsets.insert(k.0.clone(), RowSet { rows, cols: Some(Rc::new(left.into_iter().collect())) });
    }

    /// Rows whose values in `cols` appear among `rows`.
    fn same_values(&self, tab: &Table, rows: &Arc<Vec<u32>>, cols: &[String]) -> Arc<Vec<u32>> {
        let tl = tab.name.to_lowercase();
        let n = tab.rows();
        let mut dicts = vec![];
        for c in cols {
            let Some(col) = tab.col(c) else { continue };
            let d = self.dict(&tl, c, col);
            if d.keys.len() == n {
                return rows.clone();
            }
            dicts.push(d);
        }
        let tuple = |r: u32| dicts.iter().map(|d| d.codes[r as usize]).collect::<Vec<_>>();
        let wanted: HashSet<Vec<u32>> = rows.iter().filter(|r| (**r as usize) < n).map(|r| tuple(*r)).collect();
        let blank = rows.last().filter(|r| **r as usize == n).copied();
        Arc::new((0..n as u32).filter(|r| wanted.contains(&tuple(*r))).chain(blank).collect())
    }

    /// ALLEXCEPT: keep only the restrictions of the columns in `keep`.
    pub(crate) fn clear_except(&self, ctx: &mut Ctx, tl: &str, keep: &HashSet<Field>) {
        for t in self.expanded(tl, ctx) {
            let kept: Vec<&Field> = keep.iter().filter(|k| k.0 == t).collect();
            // what the fixed row and the table filters imply for the kept columns becomes a plain column filter
            for k in &kept {
                if let Some(p) = ctx.pins.get(&t).filter(|p| !p.released.contains(&k.1)) {
                    if let Ok(v) = self.row_value(&t, &k.1, p.row) {
                        ctx.filters.insert((*k).clone(), Rc::new(HashSet::from([v.key()])));
                    }
                }
            }
            let set = ctx.rowsets.get(&t).cloned();
            ctx.filters.retain(|k, _| k.0 != t || keep.contains(k));
            ctx.pins.remove(&t);
            ctx.rowsets.remove(&t);
            if let (Some(set), Ok(tab)) = (set, self.table(&t)) {
                let cols: Vec<String> = kept.iter().map(|k| k.1.clone()).filter(|c| set.cols.as_ref().is_none_or(|s| s.contains(c))).collect();
                if !cols.is_empty() {
                    let rows = self.same_values(tab, &set.rows, &cols);
                    ctx.rowsets.insert(t.clone(), RowSet { rows, cols: Some(Rc::new(cols.into_iter().collect())) });
                }
            }
        }
    }

    /// ALLSELECTED: undo what the visual's groups and the enclosing iterations fixed, back to the user's selection.
    /// `only` limits it to some columns; an empty column name stands for the whole table.
    pub(crate) fn restore_selected(&self, ctx: &mut Ctx, only: Option<&HashSet<Field>>) {
        let hit = |k: &Field| only.is_none_or(|o| o.contains(k) || o.contains(&whole(&k.0)));
        let undo: Vec<(Field, Option<Rc<HashSet<Key>>>)> = ctx.shadow.iter().filter(|(k, _)| hit(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
        for (k, before) in undo {
            match before {
                Some(f) => ctx.filters.insert(k, f),
                None => ctx.filters.remove(&k),
            };
        }
        match only {
            None => ctx.pins.clear(),
            Some(o) => {
                for k in o {
                    if k.1.is_empty() {
                        ctx.pins.remove(&k.0);
                    } else if let Some(p) = ctx.pins.get_mut(&k.0) {
                        p.released.push(k.1.clone());
                        p.released.sort();
                    }
                }
            }
        }
    }

    /// Is this the date column that identifies a date table? A filter on it replaces every other filter of the table.
    pub(crate) fn is_date_key(&self, k: &Field) -> bool {
        if let Some(v) = self.date_keys.borrow().get(k) {
            return *v;
        }
        let marked = self.date_tables.get(&k.0).is_some_and(|m| m.to_lowercase() == k.1);
        let related = || self.rels.iter().any(|r| r.to.0.to_lowercase() == k.0 && r.to.1.to_lowercase() == k.1);
        let dates = || self.table(&k.0).ok().and_then(|t| t.col(&k.1)).and_then(|c| c.iter().find(|v| **v != Value::Blank)).is_some_and(|v| matches!(v, Value::Date(_)));
        let is = marked || (dates() && related());
        self.date_keys.borrow_mut().insert(k.clone(), is);
        is
    }

    // ---------------------------------------------------------------- visible rows

    /// Dictionary encoding of a column (built once, reused by every filter/relationship test until the column changes).
    pub(crate) fn dict(&self, tl: &str, cl: &str, col: &[Value]) -> Arc<Dict> {
        let key = (tl.to_string(), cl.to_string());
        if let Some((p, n, d)) = self.dicts.borrow().get(&key) {
            if *p == col.as_ptr() as usize && *n == col.len() {
                return d.clone();
            }
        }
        let d = Arc::new(Dict::new(col));
        self.dicts.borrow_mut().insert(key, (col.as_ptr() as usize, col.len(), d.clone()));
        d
    }

    pub(crate) fn rel_index(&self, i: usize) -> R<Arc<RelIndex>> {
        if let Some(ix) = self.rel_maps.borrow().get(&i) {
            return Ok(ix.clone());
        }
        let r = &self.rels[i];
        let missing = || Unsupported("rel col".into());
        let (many, one) = (self.table(&r.from.0)?, self.table(&r.to.0)?);
        let (fk_col, pk) = (many.col(&r.from.1).ok_or_else(missing)?, one.col(&r.to.1).ok_or_else(missing)?);
        let mixed = text_number_pair(pk, fk_col);
        let fk = self.dict(&many.name.to_lowercase(), &r.from.1.to_lowercase(), fk_col);
        let mut one_row: HashMap<Key, u32> = HashMap::with_capacity(pk.len());
        for (row, v) in pk.iter().enumerate() {
            one_row.entry(self.join_key(v.key(), mixed)).or_insert(row as u32);
        }
        let code_row: Vec<u32> = fk.keys.iter().map(|k| if mixed { one_row.get(&self.join_key(k.clone(), true)) } else { one_row.get(k) }.copied().unwrap_or(NO_ROW)).collect();
        let mut one_code = vec![NO_ROW; pk.len()];
        if mixed {
            // several texts may stand for one number: every such code must reach the row, so equal numbers share the pass below
            for (code, row) in code_row.iter().enumerate().filter(|(_, r)| **r != NO_ROW) {
                one_code[*row as usize] = code as u32;
            }
        } else {
            for (row, v) in pk.iter().enumerate() {
                if let Some(code) = fk.map.get(&v.key()) {
                    one_code[row] = *code;
                }
            }
        }
        let ix = Arc::new(RelIndex { fk, code_row, one_code });
        self.rel_maps.borrow_mut().insert(i, ix.clone());
        Ok(ix)
    }

    /// Visible rows of `t` under `ctx`, sorted; `None` = unrestricted. Filters flow from the one side to the many side.
    pub(crate) fn rows_in(&self, t: &str, ctx: &Ctx) -> R<Option<Arc<Vec<u32>>>> {
        let key = (ctx.id, t.to_lowercase());
        if let Some(hit) = self.masks.borrow().get(&key) {
            return Ok(hit.clone());
        }
        let rows = self.solve_rows(t, ctx, &mut vec![])?;
        let mut cache = self.masks.borrow_mut();
        // contexts are fresh for every visual row, so old entries are never hit again: bound the cache (a 1M-row query kept >1 GB of masks)
        // también por tamaño: 48 listas casi completas de 1 M de filas eran 192 MB
        let held: usize = cache.values().flatten().map(|r| r.len()).sum();
        if cache.len() >= 48 || held + rows.as_ref().map_or(0, |r| r.len()) > MASK_ROWS {
            cache.clear();
        }
        cache.insert(key, rows.clone());
        Ok(rows)
    }

    /// `path` = tables being expanded; relationships back into it (1:1 / bidirectional pairs) are not followed again.
    fn solve_rows(&self, t: &str, ctx: &Ctx, path: &mut Vec<String>) -> R<Option<Arc<Vec<u32>>>> {
        eval_checkpoint()?;
        let tab = self.table(t)?;
        let tl = tab.name.to_lowercase();
        let n = tab.rows();
        let mut conds: Vec<Cond> = vec![];
        if let Some(set) = ctx.rowsets.get(&tl) {
            conds.push(Cond::Rows(set.rows.clone()));
        }
        if let Some(p) = ctx.pins.get(&tl) {
            if p.released.len() < tab.cols.len() {
                conds.push(Cond::Rows(Arc::new(self.twins(tab, p.row, &p.released)?)));
            }
        }
        for ((ft, fc), allowed) in &ctx.filters {
            if *ft == tl {
                let col = tab.col(fc).ok_or_else(|| Unsupported(format!("column {fc}")))?;
                let dict = self.dict(&tl, fc, col);
                let mut ok = vec![false; dict.keys.len()];
                for k in allowed.iter() {
                    if let Some(&c) = dict.map.get(k) {
                        ok[c as usize] = true;
                    }
                }
                conds.push(Cond::codes(dict, ok));
            }
        }
        path.push(tl.clone());
        for (i, r) in self.rels.iter().enumerate() {
            if !r.from.0.eq_ignore_ascii_case(&tab.name) || path.contains(&r.to.0.to_lowercase()) || !self.in_force(i, ctx) {
                continue;
            }
            if let Some(one) = self.solve_rows(&r.to.0, ctx, path)? {
                let ix = self.rel_index(i)?;
                // rows with an unmatched key belong to the blank row of the one side
                let blank = self.blank_row_visible(&r.to.0, ctx, path);
                let mut seen = vec![false; self.table(&r.to.0)?.rows()];
                for row in one.iter() {
                    seen[*row as usize] = true;
                }
                let mut ok: Vec<bool> = ix.code_row.iter().map(|row| if *row == NO_ROW { blank } else { seen[*row as usize] }).collect();
                // duplicated keys on the one side (many-to-many): any visible duplicate is enough
                for row in one.iter() {
                    let code = ix.one_code[*row as usize];
                    if code != NO_ROW {
                        ok[code as usize] = true;
                    }
                }
                conds.push(Cond::codes(ix.fk.clone(), ok));
            }
        }
        for (i, r) in self.rels.iter().enumerate() {
            let both = ctx.cross.iter().any(|(j, m)| *j == i && *m == Cross::Both) || (r.both && self.in_force(i, ctx));
            if !both || !r.to.0.eq_ignore_ascii_case(&tab.name) || path.contains(&r.from.0.to_lowercase()) {
                continue;
            }
            if let Some(many) = self.solve_rows(&r.from.0, ctx, path)? {
                let ix = self.rel_index(i)?;
                let mut hit = vec![false; ix.fk.keys.len()];
                for row in many.iter() {
                    hit[ix.fk.codes[*row as usize] as usize] = true;
                }
                let mut reached = vec![false; n];
                for (code, row) in ix.code_row.iter().enumerate() {
                    if *row != NO_ROW && hit[code] {
                        reached[*row as usize] = true;
                    }
                }
                let rows = (0..n).filter(|&row| reached[row] || (ix.one_code[row] != NO_ROW && hit[ix.one_code[row] as usize])).map(|row| row as u32).collect();
                conds.push(Cond::Rows(Arc::new(rows)));
            }
        }
        path.pop();
        if conds.is_empty() {
            return Ok(None);
        }
        solve(n, conds).map(|rows| Some(Arc::new(rows)))
    }

    /// Does the filter context let through the blank row that stands for unmatched keys?
    fn blank_row_visible(&self, t: &str, ctx: &Ctx, path: &mut Vec<String>) -> bool {
        let Ok(tab) = self.table(t) else { return false };
        let (tl, n) = (tab.name.to_lowercase(), tab.rows());
        if ctx.rowsets.get(&tl).is_some_and(|s| s.rows.last().is_none_or(|r| *r as usize != n))
            || ctx.pins.get(&tl).is_some_and(|p| p.row != n && p.released.len() < tab.cols.len())
            || ctx.filters.iter().any(|(k, allowed)| k.0 == tl && !allowed.contains(&Key::Blank))
        {
            return false;
        }
        path.push(tl);
        let ok = self.rels.iter().enumerate().all(|(i, r)| {
            !r.from.0.eq_ignore_ascii_case(&tab.name) || path.contains(&r.to.0.to_lowercase()) || !self.in_force(i, ctx) || self.blank_row_visible(&r.to.0, ctx, path)
        });
        path.pop();
        ok
    }

    /// The table has unmatched keys pointing at it and the context shows its blank row.
    pub(crate) fn shows_blank(&self, t: &str, ctx: &Ctx) -> bool {
        self.has_blank_member(t) && self.blank_row_visible(t, ctx, &mut vec![])
    }

    /// Rows equal to `row` in every column but `released`: a context transition cannot tell duplicated rows apart.
    fn twins(&self, tab: &Table, row: usize, released: &[String]) -> R<Vec<u32>> {
        use std::hash::{Hash, Hasher};
        if row >= tab.rows() {
            return Ok(vec![]);
        }
        let cols: Vec<&Vec<Value>> = tab.cols.iter().filter(|c| !released.contains(&c.0.to_lowercase())).map(|c| &c.1).collect();
        let key = (tab.name.to_lowercase(), released.to_vec());
        let cached = self.row_hashes.borrow().get(&key).cloned();
        let hashes = match cached {
            Some(h) => h,
            None => {
                let mut v: Vec<(u64, u32)> = Vec::with_capacity(tab.rows());
                for i in 0..tab.rows() {
                    if i % 1024 == 0 { eval_checkpoint()?; }
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    for c in &cols {
                        c[i].key().hash(&mut h);
                    }
                    v.push((h.finish(), i as u32));
                }
                let mut sorted = v.clone();
                sorted.sort_unstable();
                let h = Arc::new((v.into_iter().map(|x| x.0).collect::<Vec<u64>>(), sorted));
                let mut cache = self.row_hashes.borrow_mut();
                if cache.len() >= 16 {
                    cache.clear();
                }
                cache.insert(key, h.clone());
                h
            }
        };
        let want = hashes.0[row];
        let from = hashes.1.partition_point(|x| x.0 < want);
        Ok(hashes.1[from..].iter().take_while(|x| x.0 == want).map(|x| x.1).filter(|r| *r as usize == row || cols.iter().all(|c| c[*r as usize].key() == c[row].key())).collect())
    }

    /// Calls `f` with each visible value of a column.
    pub(crate) fn for_visible(&self, t: &str, c: &str, ctx: &Ctx, mut f: impl FnMut(&Value)) -> R<()> {
        let tab = self.table(t)?;
        let col = tab.col(c).ok_or_else(|| Unsupported(format!("column {t}[{c}]")))?;
        match self.rows_in(t, ctx)? {
            None => col.iter().for_each(f),
            Some(rows) => rows.iter().for_each(|r| f(&col[*r as usize])),
        }
        Ok(())
    }

    pub(crate) fn visible(&self, t: &str, c: &str, ctx: &Ctx) -> R<Vec<Value>> {
        let mut out = vec![];
        self.for_visible(t, c, ctx, |v| out.push(v.clone()))?;
        Ok(out)
    }

    /// Distinct visible values of a column, in order of appearance (without the blank row of unmatched keys).
    pub(crate) fn distinct_visible(&self, t: &str, c: &str, ctx: &Ctx) -> R<Vec<Value>> {
        let tab = self.table(t)?;
        let col = tab.col(c).ok_or_else(|| Unsupported(format!("column {t}[{c}]")))?;
        let rows = self.rows_in(t, ctx)?;
        if rows.as_ref().is_some_and(|r| r.len() < 64) {
            let mut seen = HashSet::new();
            return Ok(rows.iter().flat_map(|r| r.iter()).map(|r| &col[*r as usize]).filter(|v| seen.insert(v.key())).cloned().collect());
        }
        let d = self.dict(&tab.name.to_lowercase(), &c.to_lowercase(), col);
        Ok(match rows {
            None => d.first.iter().map(|r| col[*r as usize].clone()).collect(),
            Some(rows) => {
                let mut seen = vec![false; d.keys.len()];
                rows.iter().filter(|r| !std::mem::replace(&mut seen[d.codes[**r as usize] as usize], true)).map(|r| col[*r as usize].clone()).collect()
            }
        })
    }
}
