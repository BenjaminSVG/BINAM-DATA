//! Pure DAX analysis for DirectQuery visual queries: column pruning, filter push safety and aggregation folding.

use super::*;
use dax_parser::{parse, Expr};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Error of the DirectQuery analysis layer. `code` is a stable DQnnn code, or a measured DAX function name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DqErr {
    pub code: &'static str,
    pub message: String,
}

impl DqErr {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    pub fn calculated_table(table: &str, name: &str) -> Self {
        Self::new("DQ030", format!("No se puede calcular «{name}»: depende de la tabla DirectQuery «{table}»."))
    }

    pub fn calculated_column(table: &str, column: &str) -> Self {
        Self::new("DQ031", format!("No se puede calcular «{table}[{column}]»: es una columna calculada de una tabla DirectQuery."))
    }

    pub fn multiple_sources() -> Self {
        Self::new("DQ040", "Este visual usa más de un origen DirectQuery.")
    }

    pub fn measured(code: &'static str, message: &'static str) -> Self {
        Self::new(code, message)
    }
}

impl std::fmt::Display for DqErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for DqErr {}

impl From<DqErr> for Unsupported {
    fn from(e: DqErr) -> Self {
        Unsupported(format!("{}: {}", e.code, e.message))
    }
}

/// Columns each DirectQuery table must return, keyed by lowercase table name.
#[derive(Debug, Default, Clone)]
pub struct Needs {
    pub by_table: BTreeMap<String, BTreeSet<String>>,
}

impl Needs {
    pub fn table_columns(&self, table: &str) -> Option<&BTreeSet<String>> {
        self.by_table.get(&table.to_lowercase())
    }

    pub fn tables(&self) -> impl Iterator<Item = (&String, &BTreeSet<String>)> {
        self.by_table.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.by_table.values().all(BTreeSet::is_empty)
    }
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

fn canon_table(model: &Model, name: &str) -> Option<String> {
    model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(name)).map(|t| t.name.clone())
}

fn canon_col(model: &Model, table: &str, col: &str) -> Option<(String, String)> {
    let t = model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(table))?;
    let c = t.cols.iter().find(|(n, _)| n.eq_ignore_ascii_case(col))?.0.clone();
    Some((t.name.clone(), c))
}

fn is_dq(dq_tables: &HashSet<String>, table: &str) -> bool {
    dq_tables.contains(&lower(table))
}

fn calc_group_used(q: &Query, g: &CalcGroup) -> bool {
    q.filters.iter().any(|(t, c, _)| t.eq_ignore_ascii_case(&g.table) && c.eq_ignore_ascii_case(&g.col))
        || q.groups.iter().any(|(t, c)| t.eq_ignore_ascii_case(&g.table) && c.eq_ignore_ascii_case(&g.col))
}

fn measured_call(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "TOPNSKIP" => Some(("TOPNSKIP", "The TOPNSKIP function is incompatible with the DirectQuery data source, as it does not support skipping rows before returning the result rows.")),
        "APPROXIMATEDISTINCTCOUNT" => Some(("APPROXIMATEDISTINCTCOUNT", "The function APPROXIMATEDISTINCTCOUNT isn't supported for this storage mode.")),
        _ => None,
    }
}

struct NeedsBuilder<'a> {
    model: &'a Model,
    dq_tables: &'a HashSet<String>,
    needs: Needs,
    involved_dq: BTreeSet<String>,
    involved_other: BTreeSet<String>,
    measure_exprs: HashMap<String, (String, Expr)>,
    visiting: Vec<String>,
    visited_functions: HashSet<FunctionVisit>,
}

#[derive(Eq, Hash, PartialEq)]
struct FunctionVisit {
    name: String,
    home: String,
    table_arguments: Vec<Option<String>>,
}

impl<'a> NeedsBuilder<'a> {
    fn new(model: &'a Model, dq_tables: &'a HashSet<String>) -> Self {
        Self { model, dq_tables, needs: Needs::default(), involved_dq: BTreeSet::new(), involved_other: BTreeSet::new(), measure_exprs: HashMap::new(), visiting: vec![], visited_functions: HashSet::new() }
    }

    fn add_col(&mut self, table: &str, col: &str) -> Result<(), DqErr> {
        let Some(tname) = canon_table(self.model, table) else { return Ok(()) };
        let tl = lower(&tname);
        let cname = canon_col(self.model, &tname, col).map(|(_, c)| c).unwrap_or_else(|| col.to_string());
        if is_dq(self.dq_tables, &tl) {
            if let Some(meta) = self.model.col_meta.get(&(tl.clone(), lower(&cname))) {
                if meta.kind != 1 || meta.expr.is_some() {
                    return Err(DqErr::calculated_column(&tname, &cname));
                }
            }
            self.involved_dq.insert(tl.clone());
            self.needs.by_table.entry(tl).or_default().insert(cname);
        } else {
            self.involved_other.insert(tl);
        }
        Ok(())
    }

    fn add_table(&mut self, table: &str) {
        if let Some(tname) = canon_table(self.model, table) {
            let tl = lower(&tname);
            if is_dq(self.dq_tables, &tl) {
                self.involved_dq.insert(tl);
            } else {
                self.involved_other.insert(tl);
            }
        }
    }

    fn measure_expr(&mut self, name: &str) -> Result<Option<(String, Expr)>, DqErr> {
        let key = lower(name);
        if let Some(v) = self.measure_exprs.get(&key) {
            return Ok(Some(v.clone()));
        }
        let Some((home, src)) = self.model.measures.get(&key) else { return Ok(None) };
        let expr = parse(src).map_err(|e| DqErr::new("DQ030", format!("No se puede analizar la medida «{name}»: {e}")))?;
        let v = (home.clone(), expr);
        self.measure_exprs.insert(key, v.clone());
        Ok(Some(v))
    }

    fn add_measure(&mut self, name: &str) -> Result<(), DqErr> {
        let key = lower(name);
        if self.visiting.iter().any(|n| *n == key) {
            return Err(DqErr::new("DQ030", format!("Dependencia circular en la medida «{name}».")));
        }
        let Some((home, expr)) = self.measure_expr(name)? else { return Ok(()) };
        self.visiting.push(key);
        let r = self.walk(&expr, &home);
        self.visiting.pop();
        r
    }

    fn bracket_column(&mut self, name: &str, home: &str) -> Result<(), DqErr> {
        if self.model.measures.contains_key(&lower(name)) {
            return self.add_measure(name);
        }
        if !home.is_empty() && canon_table(self.model, home).is_some() {
            return self.add_col(home, name);
        }
        for t in &self.model.tables {
            if t.cols.iter().any(|(c, _)| c.eq_ignore_ascii_case(name)) {
                self.add_col(&t.name, name)?;
            }
        }
        Ok(())
    }

    fn walk(&mut self, e: &Expr, home: &str) -> Result<(), DqErr> {
        self.walk_scoped(e, home, &HashMap::new())
    }

    fn walk_scoped(&mut self, e: &Expr, home: &str, locals: &HashMap<String, Option<String>>) -> Result<(), DqErr> {
        match e {
            Expr::Column { table, col, .. } => match locals.get(&lower(table)) {
                Some(Some(table)) => self.add_col(table, col),
                Some(None) => Ok(()),
                None => self.add_col(table, col),
            },
            Expr::Bracket(name) => self.bracket_column(name, home),
            Expr::Ident(name) => {
                if !locals.contains_key(&lower(name)) {
                    self.add_table(name);
                }
                Ok(())
            }
            Expr::Call { name, args } => {
                if let Some((params, body)) = self.model.udf(name) {
                    for arg in args {
                        self.walk_scoped(arg, home, locals)?;
                    }
                    let table_arguments: Vec<_> = params.iter().enumerate().map(|(index, parameter)| {
                        let explicit = args.get(index).filter(|expr| !matches!(expr, Expr::Ident(name) if name.is_empty()));
                        let Expr::Ident(table) = explicit.or(parameter.default.as_ref())? else { return None };
                        if let Some(alias) = explicit.and_then(|_| locals.get(&lower(table))) {
                            return alias.clone();
                        }
                        canon_table(self.model, table)
                    }).collect();
                    let parameters = params.iter().zip(&table_arguments)
                        .map(|(parameter, table)| (lower(&parameter.name), table.clone())).collect();
                    let visit = FunctionVisit { name: lower(name), home: lower(home), table_arguments };
                    if self.visited_functions.insert(visit) {
                        self.model.check_udf_cycles(name, &params, &body)
                            .map_err(|e| DqErr::new("DQ030", e.0))?;
                        for default in params.iter().filter_map(|p| p.default.as_ref()) {
                            self.walk(default, home)?;
                        }
                        self.walk_scoped(&body, home, &parameters)?;
                    }
                    return Ok(());
                }
                if let Some((code, message)) = measured_call(&name.to_uppercase()) {
                    let mut seen = HashSet::new();
                    if args.iter().any(|a| self.expr_touches_dq(a, home, locals, &mut seen, 0)) {
                        return Err(DqErr::measured(code, message));
                    }
                }
                for a in args {
                    self.walk_scoped(a, home, locals)?;
                }
                Ok(())
            }
            Expr::Unary { e, .. } => self.walk_scoped(e, home, locals),
            Expr::Binary { l, r, .. } | Expr::In { l, r } => {
                self.walk_scoped(l, home, locals)?;
                self.walk_scoped(r, home, locals)
            }
            Expr::Var { vars, ret } => {
                let mut locals = locals.clone();
                for (name, v) in vars {
                    self.walk_scoped(v, home, &locals)?;
                    locals.insert(lower(name), None);
                }
                self.walk_scoped(ret, home, &locals)
            }
            Expr::Table(items) | Expr::Tuple(items) => {
                for i in items {
                    self.walk_scoped(i, home, locals)?;
                }
                Ok(())
            }
            Expr::Lambda { body, .. } => self.walk_scoped(body, home, locals),
            _ => Ok(()),
        }
    }

    fn expr_touches_dq(&self, e: &Expr, home: &str, locals: &HashMap<String, Option<String>>, seen: &mut HashSet<(bool, String, String)>, depth: usize) -> bool {
        if depth > 16 {
            return false;
        }
        match e {
            Expr::Column { table, .. } | Expr::Ident(table) if locals.contains_key(&lower(table)) =>
                locals[&lower(table)].as_ref().is_some_and(|name| is_dq(self.dq_tables, name)),
            Expr::Column { table, .. } => is_dq(self.dq_tables, table),
            Expr::Bracket(name) => {
                if self.model.measures.contains_key(&lower(name)) {
                    seen.insert((false, lower(name), String::new()))
                        && self.model.measures.get(&lower(name)).is_some_and(|(h, src)| parse(src).ok().is_some_and(|x| self.expr_touches_dq(&x, h, &HashMap::new(), seen, depth + 1)))
                } else {
                    canon_table(self.model, home).is_some_and(|t| t.eq_ignore_ascii_case(home) && is_dq(self.dq_tables, home))
                }
            }
            Expr::Ident(name) => canon_table(self.model, name).is_some_and(|t| is_dq(self.dq_tables, &t)),
            Expr::Call { name, args } => {
                args.iter().any(|a| self.expr_touches_dq(a, home, locals, seen, depth + 1))
                    || self.model.udf(name).is_some_and(|(params, body)| {
                        seen.insert((true, lower(name), lower(home)))
                            && (params.iter().filter_map(|p| p.default.as_ref()).any(|e|
                                self.expr_touches_dq(e, home, &HashMap::new(), seen, depth + 1))
                            || self.expr_touches_dq(&body, home, &params.iter().map(|p| (lower(&p.name), None)).collect(), seen, depth + 1))
                    })
            }
            Expr::Var { vars, ret } => {
                let mut locals = locals.clone();
                for (name, value) in vars {
                    if self.expr_touches_dq(value, home, &locals, seen, depth + 1) {
                        return true;
                    }
                    locals.insert(lower(name), None);
                }
                self.expr_touches_dq(ret, home, &locals, seen, depth + 1)
            }
            _ => crate::udf::children(e).any(|child| self.expr_touches_dq(child, home, locals, seen, depth + 1)),
        }
    }

    fn finish(mut self) -> Result<Needs, DqErr> {
        if self.involved_dq.len() > 1 {
            return Err(DqErr::multiple_sources());
        }
        let sorted: Vec<(String, String)> = self.needs.by_table.iter().flat_map(|(t, cols)| cols.iter().map(move |c| (t.clone(), c.clone()))).collect();
        for (t, c) in sorted {
            if let Some((st, sc)) = self.model.sort_by.get(&(lower(&t), lower(&c))) {
                self.add_col(st, sc)?;
            }
        }
        for rel in self.model.rels.iter().filter(|r| r.active) {
            let a = lower(&rel.from.0);
            let b = lower(&rel.to.0);
            let a_dq = self.involved_dq.contains(&a);
            let b_dq = self.involved_dq.contains(&b);
            if a_dq && (self.involved_other.contains(&b) || b_dq) {
                self.add_col(&rel.from.0, &rel.from.1)?;
            }
            if b_dq && (self.involved_other.contains(&a) || a_dq) {
                self.add_col(&rel.to.0, &rel.to.1)?;
            }
        }
        for t in self.involved_dq.clone() {
            if self.needs.by_table.get(&t).is_none_or(BTreeSet::is_empty) {
                if let Some(tab) = self.model.tables.iter().find(|t2| lower(&t2.name) == t) {
                    if let Some((c, _)) = tab.cols.first() {
                        self.needs.by_table.entry(t).or_default().insert(c.clone());
                    }
                }
            }
        }
        Ok(self.needs)
    }
}

/// Columns a visual query needs from each DirectQuery table: groups, filters, measure closure and relationship keys.
pub fn needs(model: &Model, q: &Query, dq_tables: &HashSet<String>) -> Result<Needs, DqErr> {
    let mut b = NeedsBuilder::new(model, dq_tables);
    for (t, c, _) in &q.filters {
        b.add_col(t, c)?;
    }
    for (t, c) in &q.groups {
        b.add_col(t, c)?;
    }
    for (_, src, home) in &q.measures {
        let expr = parse(src).map_err(|e| DqErr::new("DQ030", format!("No se puede analizar la consulta: {e}")))?;
        b.walk(&expr, home)?;
    }
    for g in &model.calc_groups {
        let used = q.filters.iter().any(|(t, c, _)| t.eq_ignore_ascii_case(&g.table) && c.eq_ignore_ascii_case(&g.col))
            || q.groups.iter().any(|(t, c)| t.eq_ignore_ascii_case(&g.table) && c.eq_ignore_ascii_case(&g.col));
        if !used {
            continue;
        }
        for src in g.items.iter().map(|(_, e)| e).chain(g.fmts.values()) {
            let expr = parse(src).map_err(|e| DqErr::new("DQ030", format!("No se puede analizar un elemento de cálculo: {e}")))?;
            b.walk(&expr, "")?;
        }
    }
    b.finish()
}

fn expr_refs_table(model: &Model, e: &Expr, table: &str, home: &str, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    let tl = lower(table);
    match e {
        Expr::Column { table: t, .. } => lower(t) == tl || canon_table(model, t).is_some_and(|x| lower(&x) == tl),
        Expr::Bracket(name) => {
            if model.measures.contains_key(&lower(name)) {
                return false;
            }
            canon_table(model, home).is_some_and(|h| lower(&h) == tl)
        }
        Expr::Ident(name) => canon_table(model, name).is_some_and(|t| lower(&t) == tl),
        Expr::Call { args, .. } | Expr::Table(args) | Expr::Tuple(args) => args.iter().any(|a| expr_refs_table(model, a, table, home, depth + 1)),
        Expr::Unary { e, .. } => expr_refs_table(model, e, table, home, depth + 1),
        Expr::Binary { l, r, .. } | Expr::In { l, r } => expr_refs_table(model, l, table, home, depth + 1) || expr_refs_table(model, r, table, home, depth + 1),
        Expr::Var { vars, ret } => vars.iter().any(|(_, v)| expr_refs_table(model, v, table, home, depth + 1)) || expr_refs_table(model, ret, table, home, depth + 1),
        _ => false,
    }
}

fn no_args_affects_all(name: &str, args: &[Expr]) -> bool {
    args.is_empty() && matches!(name, "ALL" | "REMOVEFILTERS" | "ALLSELECTED" | "ALLNOBLANKROW")
}

fn filter_affects_table(model: &Model, e: &Expr, table: &str, home: &str, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    if let Expr::Call { name, args } = e {
        let up = name.to_uppercase();
        if no_args_affects_all(&up, args) {
            return true;
        }
        match up.as_str() {
            "ALL" | "ALLEXCEPT" | "ALLNOBLANKROW" | "REMOVEFILTERS" | "KEEPFILTERS" | "ALLSELECTED" | "TREATAS" | "USERELATIONSHIP" | "CROSSFILTER" => return args.iter().any(|a| expr_refs_table(model, a, table, home, depth + 1)) || (up == "KEEPFILTERS" && args.first().is_some_and(|a| filter_affects_table(model, a, table, home, depth + 1))),
            f if time::TIME_FNS.contains(&f) => return args.first().is_some_and(|a| expr_refs_table(model, a, table, home, depth + 1)),
            _ => {}
        }
    }
    expr_refs_table(model, e, table, home, depth + 1)
}

struct Safety<'a> {
    model: &'a Model,
    table: String,
    bad: bool,
    measure_exprs: HashMap<String, (String, Expr)>,
    visiting: Vec<String>,
}

impl<'a> Safety<'a> {
    fn new(model: &'a Model, table: &str) -> Self {
        Self { model, table: lower(table), bad: false, measure_exprs: HashMap::new(), visiting: vec![] }
    }

    fn measure_expr(&mut self, name: &str) -> Option<(String, Expr)> {
        let key = lower(name);
        if let Some(v) = self.measure_exprs.get(&key) {
            return Some(v.clone());
        }
        let (home, src) = self.model.measures.get(&key)?.clone();
        let expr = parse(&src).ok()?;
        self.measure_exprs.insert(key, (home.clone(), expr.clone()));
        Some((home, expr))
    }

    fn add_measure(&mut self, name: &str) {
        let key = lower(name);
        if self.bad || self.visiting.iter().any(|n| *n == key) {
            return;
        }
        let Some((home, expr)) = self.measure_expr(name) else { return };
        self.visiting.push(key);
        self.walk(&expr, &home, None);
        self.visiting.pop();
    }

    fn touches(&self, e: &Expr, home: &str) -> bool {
        expr_refs_table(self.model, e, &self.table, home, 0)
    }

    fn walk(&mut self, e: &Expr, home: &str, parent: Option<&str>) {
        if self.bad {
            return;
        }
        match e {
            Expr::Bracket(name) if self.model.measures.contains_key(&lower(name)) => self.add_measure(name),
            Expr::Call { name, args } => {
                if self.model.udf(name).is_some() {
                    self.bad = true;
                    return;
                }
                let up = name.to_uppercase();
                match up.as_str() {
                    "ALL" | "ALLEXCEPT" | "ALLSELECTED" | "ALLNOBLANKROW" | "REMOVEFILTERS" | "KEEPFILTERS" => {
                        if no_args_affects_all(&up, args) || args.iter().any(|a| self.touches(a, home)) {
                            self.bad = true;
                            return;
                        }
                    }
                    "CALCULATE" | "CALCULATETABLE" => {
                        if args.iter().skip(1).any(|a| filter_affects_table(self.model, a, &self.table, home, 0)) {
                            self.bad = true;
                            return;
                        }
                    }
                    "TREATAS" | "USERELATIONSHIP" | "CROSSFILTER" => {
                        if args.iter().any(|a| self.touches(a, home)) {
                            self.bad = true;
                            return;
                        }
                    }
                    "VALUES" | "DISTINCT" | "SELECTEDVALUE" => {
                        let direct = parent.is_some_and(|p| matches!(p, "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT" | "COUNTA" | "DISTINCTCOUNT" | "COUNTROWS"));
                        if !direct && args.iter().any(|a| self.touches(a, home)) {
                            self.bad = true;
                            return;
                        }
                    }
                    "EARLIER" => {
                        if args.iter().any(|a| self.touches(a, home)) {
                            self.bad = true;
                            return;
                        }
                    }
                    f if time::TIME_FNS.contains(&f) => {
                        if args.first().is_some_and(|a| self.touches(a, home)) {
                            self.bad = true;
                            return;
                        }
                    }
                    _ => {}
                }
                for a in args {
                    self.walk(a, home, Some(&up));
                }
            }
            Expr::Unary { e, .. } => self.walk(e, home, None),
            Expr::Binary { l, r, .. } | Expr::In { l, r } => {
                self.walk(l, home, None);
                self.walk(r, home, None);
            }
            Expr::Var { vars, ret } => {
                for (_, v) in vars {
                    self.walk(v, home, None);
                }
                self.walk(ret, home, None);
            }
            Expr::Table(items) | Expr::Tuple(items) => {
                for i in items {
                    self.walk(i, home, None);
                }
            }
            _ => {}
        }
    }
}

/// Whether the filters of `q` may be pushed to SQL for `table`: no measure in the transitive closure may ignore or replace them.
pub fn push_safe(model: &Model, q: &Query, table: &str) -> bool {
    let mut s = Safety::new(model, table);
    let mut homes: Vec<&str> = q.measures.iter().map(|m| m.2.as_str()).collect();
    homes.sort_unstable();
    homes.dedup();
    if homes.is_empty() {
        homes.push("");
    }
    for g in model.calc_groups.iter().filter(|g| calc_group_used(q, g)) {
        for src in g.items.iter().map(|(_, e)| e).chain(g.fmts.values()) {
            for home in &homes {
                let Ok(expr) = parse(src) else { return false };
                s.walk(&expr, *home, None);
                if s.bad {
                    return false;
                }
            }
        }
    }
    for (_, src, home) in &q.measures {
        let Ok(expr) = parse(src) else { return false };
        s.walk(&expr, home, None);
        if s.bad {
            return false;
        }
    }
    !s.bad
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggKind {
    Sum,
    Count,
    CountRows,
    Min,
    Max,
    Average,
    DistinctCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AggSpec {
    pub kind: AggKind,
    pub column: Option<(String, String)>,
    pub alias: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FoldExpr {
    Agg(usize),
    Const(Value),
    Unary { op: String, e: Box<FoldExpr> },
    Binary { op: String, l: Box<FoldExpr>, r: Box<FoldExpr> },
    Divide { num: Box<FoldExpr>, den: Box<FoldExpr>, alt: Option<Box<FoldExpr>> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldMode {
    /// GROUP BY columns of the DirectQuery table itself.
    Own,
    /// GROUP BY foreign keys of the DirectQuery table, joined locally to imported dimensions.
    Related,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FoldGroup {
    /// Original visual group column.
    pub local: (String, String),
    /// Column sent in the SQL GROUP BY (a DirectQuery column).
    pub sql: (String, String),
    /// Relationship used for a related group; `None` for own-table groups.
    pub rel: Option<((String, String), (String, String))>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FoldPlan {
    pub table: String,
    pub mode: FoldMode,
    pub groups: Vec<FoldGroup>,
    pub aggregates: Vec<AggSpec>,
    /// One folded expression per `Query::measures` entry, in the same order.
    pub measures: Vec<FoldExpr>,
}

fn agg_kind(name: &str) -> Option<AggKind> {
    match name {
        "SUM" => Some(AggKind::Sum),
        "COUNT" => Some(AggKind::Count),
        "COUNTROWS" => Some(AggKind::CountRows),
        "MIN" => Some(AggKind::Min),
        "MAX" => Some(AggKind::Max),
        "AVERAGE" => Some(AggKind::Average),
        "DISTINCTCOUNT" => Some(AggKind::DistinctCount),
        _ => None,
    }
}

struct FoldBuilder<'a> {
    model: &'a Model,
    table: String,
    related: bool,
    aggregates: Vec<AggSpec>,
    agg_map: HashMap<(String, String), usize>,
    measure_exprs: HashMap<String, (String, Expr)>,
    visiting: Vec<String>,
}

impl<'a> FoldBuilder<'a> {
    fn new(model: &'a Model, table: &str) -> Option<Self> {
        Some(Self { model, table: canon_table(model, table)?, related: false, aggregates: vec![], agg_map: HashMap::new(), measure_exprs: HashMap::new(), visiting: vec![] })
    }

    fn tl(&self) -> String {
        lower(&self.table)
    }

    fn resolve_col(&self, e: &Expr, home: &str) -> Option<(String, String)> {
        match e {
            Expr::Column { table, col, level } if level.is_none() => canon_col(self.model, table, col),
            Expr::Bracket(name) if !self.model.measures.contains_key(&lower(name)) => {
                let h = if home.is_empty() { self.table.as_str() } else { home };
                canon_col(self.model, h, name)
            }
            _ => None,
        }
    }

    fn table_ref(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Ident(name) => canon_table(self.model, name),
            Expr::Column { table, .. } => canon_table(self.model, table),
            _ => None,
        }
    }

    fn add_agg(&mut self, kind: AggKind, column: Option<(String, String)>) -> usize {
        let key = (format!("{:?}", kind), column.as_ref().map(|(t, c)| format!("{t}|{c}")).unwrap_or_default());
        if let Some(&i) = self.agg_map.get(&key) {
            return i;
        }
        let i = self.aggregates.len();
        let alias = format!("a{i}");
        self.aggregates.push(AggSpec { kind, column: column.clone(), alias });
        self.agg_map.insert(key, i);
        i
    }

    fn measure_expr(&mut self, name: &str) -> Option<(String, Expr)> {
        let key = lower(name);
        if let Some(v) = self.measure_exprs.get(&key) {
            return Some(v.clone());
        }
        let (home, src) = self.model.measures.get(&key)?.clone();
        let expr = parse(&src).ok()?;
        self.measure_exprs.insert(key, (home.clone(), expr.clone()));
        Some((home, expr))
    }

    fn add_measure(&mut self, name: &str) -> Option<FoldExpr> {
        let key = lower(name);
        if self.visiting.iter().any(|n| *n == key) {
            return None;
        }
        let (home, expr) = self.measure_expr(name)?;
        self.visiting.push(key);
        let r = self.expr(&expr, &home);
        self.visiting.pop();
        r
    }

    fn expr(&mut self, e: &Expr, home: &str) -> Option<FoldExpr> {
        match e {
            Expr::Num(n) => self.model.number_literal(n).map(FoldExpr::Const),
            Expr::Str(s) => Some(FoldExpr::Const(Value::Str(s.clone().into()))),
            Expr::Bool(b) => Some(FoldExpr::Const(Value::Bool(*b))),
            Expr::Bracket(name) if self.model.measures.contains_key(&lower(name)) => self.add_measure(name),
            Expr::Unary { op, e } if op == "-" => Some(FoldExpr::Unary { op: op.clone(), e: Box::new(self.expr(e, home)?) }),
            Expr::Unary { op, e } if op == "+" => self.expr(e, home),
            Expr::Binary { op, l, r } if matches!(op.as_str(), "+" | "-" | "*" | "/") => Some(FoldExpr::Binary { op: op.clone(), l: Box::new(self.expr(l, home)?), r: Box::new(self.expr(r, home)?) }),
            Expr::Call { name, args } => {
                let up = name.to_uppercase();
                if args.is_empty() && matches!(up.as_str(), "BLANK" | "TRUE" | "FALSE") {
                    return Some(FoldExpr::Const(match up.as_str() { "BLANK" => Value::Blank, "TRUE" => Value::Bool(true), _ => Value::Bool(false) }));
                }
                if up == "DIVIDE" {
                    if args.len() != 2 && args.len() != 3 {
                        return None;
                    }
                    let alt = match args.get(2) {
                        Some(a) => Some(Box::new(self.expr(a, home)?)),
                        None => None,
                    };
                    return Some(FoldExpr::Divide { num: Box::new(self.expr(&args[0], home)?), den: Box::new(self.expr(&args[1], home)?), alt });
                }
                let kind = agg_kind(&up)?;
                if args.len() != 1 {
                    return None;
                }
                let column = if up == "COUNTROWS" {
                    let t = self.table_ref(&args[0])?;
                    if lower(&t) != self.tl() {
                        return None;
                    }
                    None
                } else {
                    let (t, c) = self.resolve_col(&args[0], home)?;
                    if lower(&t) != self.tl() {
                        return None;
                    }
                    Some((t, c))
                };
                if kind == AggKind::Average && self.related {
                    let sum = self.add_agg(AggKind::Sum, column.clone());
                    let count = self.add_agg(AggKind::Count, column);
                    return Some(FoldExpr::Divide { num: Box::new(FoldExpr::Agg(sum)), den: Box::new(FoldExpr::Agg(count)), alt: None });
                }
                Some(FoldExpr::Agg(self.add_agg(kind, column)))
            }
            _ => None,
        }
    }
}

fn related_group(model: &Model, dq_table: &str, group: &(String, String)) -> Option<FoldGroup> {
    let (gt, gc) = canon_col(model, &group.0, &group.1)?;
    for rel in model.rels.iter().filter(|r| r.active) {
        let from = canon_col(model, &rel.from.0, &rel.from.1);
        let to = canon_col(model, &rel.to.0, &rel.to.1);
        if let (Some((ft, fc)), Some((tt, tc))) = (from, to) {
            if lower(&ft) == lower(dq_table) && tt.eq_ignore_ascii_case(&gt) {
                return Some(FoldGroup { local: (gt.clone(), gc.clone()), sql: (ft.clone(), fc.clone()), rel: Some(((ft, fc), (tt, tc))) });
            }
        }
    }
    None
}

/// Aggregation-folding shape of a visual query over one DirectQuery table, or `None` to use the row-retrieval path.
pub fn fold_shape(model: &Model, q: &Query, table: &str) -> Option<FoldPlan> {
    let mut b = FoldBuilder::new(model, table)?;
    if q.measures.is_empty() || model.calc_groups.iter().any(|g| calc_group_used(q, g)) {
        return None;
    }
    let tl = b.tl();
    let mut groups = Vec::new();
    let mut mode = FoldMode::Own;
    let mut any_own = false;
    let mut any_related = false;
    for g in &q.groups {
        let (gt, gc) = canon_col(model, &g.0, &g.1)?;
        if lower(&gt) == tl {
            any_own = true;
            groups.push(FoldGroup { local: (gt.clone(), gc.clone()), sql: (gt, gc), rel: None });
        } else if canon_table(model, &gt).is_some() {
            if let Some(fg) = related_group(model, &b.table, g) {
                any_related = true;
                groups.push(fg);
            } else {
                return None;
            }
        } else {
            return None;
        }
    }
    if any_own && any_related {
        return None;
    }
    if any_related {
        mode = FoldMode::Related;
    }
    b.related = mode == FoldMode::Related;
    let mut measures = Vec::with_capacity(q.measures.len());
    for (_, src, home) in &q.measures {
        let expr = parse(src).ok()?;
        measures.push(b.expr(&expr, home)?);
    }
    if mode == FoldMode::Related && b.aggregates.iter().any(|a| a.kind == AggKind::DistinctCount) {
        return None;
    }
    if !push_safe(model, q, &b.table) && q.filters.iter().any(|(t, _, _)| lower(t) == tl) {
        return None;
    }
    Some(FoldPlan { table: b.table, mode, groups, aggregates: b.aggregates, measures })
}
