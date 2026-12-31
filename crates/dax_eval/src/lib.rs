//! DAX evaluator over an in-memory columnar model (first slice: scalar measures under a filter context).
//! Semantics follow the public DAX documentation; parity is measured against the oracle in oracle/export_eval_case.py.

mod api;
mod case_read;
mod context;
mod dq;
mod dx;
mod udf;
mod extra;
mod fin;
mod format;
mod group_scan;
mod info;
mod info_cols;
mod m10;
mod mathx;
mod more;
mod stats;
mod scalar;
mod tables;
mod time;
mod window;

pub use case_read::{read_case, CaseCells};
pub use dq::*;
pub use mathx::set_user_name;
pub use group_scan::{group_scans, set_group_scan};
pub use format::{format_date_secs, format_number, general_number, locale};
pub use scalar::text;
pub use tables::cmp_values;
pub use api::{json_value, json_value_float_only, looks_like_date, value_json, share_text, SharedText, DaxResult, Query, QueryResult};

use dax_parser::{parse, Expr};
use scalar::{dax_err, is_dax_error};
use tables::Cross;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::rc::Rc;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

type Interrupt = Box<dyn Fn() -> bool>;

thread_local! {
    static EVAL_INTERRUPT: RefCell<Option<Interrupt>> = const { RefCell::new(None) };
}

/// Install a cooperative interruption check for one evaluation on this thread.
/// The previous check is restored when the evaluation returns or unwinds.
pub fn with_eval_interrupt<T>(check: impl Fn() -> bool + 'static, eval: impl FnOnce() -> T) -> T {
    struct Restore(Option<Interrupt>);
    impl Drop for Restore {
        fn drop(&mut self) {
            EVAL_INTERRUPT.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(EVAL_INTERRUPT.with(|slot| slot.replace(Some(Box::new(check)))));
    eval()
}

fn eval_checkpoint() -> R<()> {
    if EVAL_INTERRUPT.with(|slot| slot.borrow().as_ref().is_some_and(|check| check())) {
        unsupported("DAX evaluation interrupted")
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub enum Value {
    Blank,
    Num(f64),
    Currency(f64),
    Int(i64),
    Str(std::sync::Arc<str>),
    Bool(bool),
    /// Seconds since 1970-01-01.
    Date(i64),
}

#[derive(Debug)]
pub struct Unsupported(pub String);
type R<T> = Result<T, Unsupported>;
fn unsupported<T>(m: impl Into<String>) -> R<T> {
    Err(Unsupported(m.into()))
}

/// Hashable identity of a value (numbers compare by value, so Int64 and Float64 keys match).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Blank,
    Num(u64),
    Int(i64),
    Str(String),
    Bool(bool),
    Date(i64),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.numeric_cmp(other) == Some(std::cmp::Ordering::Equal)
            || match (self, other) {
                (Self::Blank, Self::Blank) => true,
                (Self::Str(a), Self::Str(b)) => a == b,
                (Self::Bool(a), Self::Bool(b)) => a == b,
                (Self::Date(a), Self::Date(b)) => a == b,
                _ => false,
            }
    }
}

impl Value {
    pub fn int(n: i64) -> Self {
        const EXACT: u64 = 1 << 53;
        if n.unsigned_abs() <= EXACT { Self::Num(n as f64) } else { Self::Int(n) }
    }

    fn number_literal(s: &str) -> Option<Self> {
        s.parse::<i64>().ok().map(Self::int).or_else(|| s.parse::<f64>().ok().map(Self::Num))
    }

    fn is_number(&self) -> bool {
        matches!(self, Self::Int(_) | Self::Num(_) | Self::Currency(_))
    }

    fn as_integer(&self) -> Option<i64> {
        match *self {
            Self::Int(n) => Some(n),
            Self::Num(n) | Self::Currency(n) if n.fract() == 0.0 && n >= i64::MIN as f64 && n < -(i64::MIN as f64) => Some(n as i64),
            _ => None,
        }
    }

    fn numeric_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        use std::cmp::Ordering;
        fn cmp_int_float(n: i64, f: f64) -> Option<Ordering> {
            if f.is_nan() { return None; }
            let whole = f.trunc();
            let ord = i128::from(n).cmp(&(whole as i128));
            if ord == Ordering::Equal { whole.partial_cmp(&f) } else { Some(ord) }
        }
        match (self, other) {
            (Self::Num(a) | Self::Currency(a), Self::Num(b) | Self::Currency(b)) => a.partial_cmp(b),
            (Self::Int(a), Self::Int(b)) => Some(a.cmp(b)),
            (Self::Int(a), Self::Num(b) | Self::Currency(b)) => cmp_int_float(*a, *b),
            (Self::Num(a) | Self::Currency(a), Self::Int(b)) => cmp_int_float(*b, *a).map(Ordering::reverse),
            _ => None,
        }
    }

    pub fn key(&self) -> Key {
        match self {
            Value::Blank => Key::Blank,
            Value::Num(n) | Value::Currency(n) => Key::Num(if *n == 0.0 { 0 } else { n.to_bits() }),
            Value::Int(n) => {
                let f = *n as f64;
                if f as i128 == i128::from(*n) { Key::Num(f.to_bits()) } else { Key::Int(*n) }
            }
            Value::Str(s) => Key::Str(s.to_lowercase()),
            Value::Bool(b) => Key::Bool(*b),
            Value::Date(d) => Key::Date(*d),
        }
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's civil algorithm).
pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

pub fn year_of(secs: i64) -> i64 {
    civil_from_days(secs.div_euclid(86400)).0
}

pub(crate) fn parse_iso(s: &str) -> Option<i64> {
    let (d, t) = s.split_once('T').unwrap_or((s, "00:00:00"));
    let mut p = d.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, dd) = (p.next()??, p.next()??, p.next()??);
    let mut tp = t.split(':').map(|x| x.split('.').next().and_then(|v| v.parse::<i64>().ok()).unwrap_or(0));
    Some(days_from_civil(y, m, dd) * 86400 + tp.next().unwrap_or(0) * 3600 + tp.next().unwrap_or(0) * 60 + tp.next().unwrap_or(0))
}

/// Do two related columns pair text with numbers? Desktop matches `"20140101"` with `20140101` (notes/68, R57).
pub fn text_number_pair(a: &[Value], b: &[Value]) -> bool {
    let first = |c: &[Value]| c.iter().find(|v| **v != Value::Blank).map(|v| match v { Value::Num(_) | Value::Currency(_) | Value::Int(_) => 1, Value::Str(_) => 2, _ => 0 });
    matches!((first(a), first(b)), (Some(1), Some(2)) | (Some(2), Some(1)))
}

/// Identity of a relationship key; in a text/number pair, numeric text takes the identity of its number.
pub fn join_key(k: Key, text_number: bool) -> Key {
    relationship_key(k, text_number, false)
}

fn numeric_mode(value: Value, float_only: bool) -> Value {
    match value {
        Value::Int(n) if float_only => Value::Num(n as f64),
        other => other,
    }
}

fn relationship_key(k: Key, text_number: bool, float_only: bool) -> Key {
    match &k {
        Key::Str(s) if text_number => Value::number_literal(s.trim()).filter(|v| !matches!(v, Value::Num(n) if !n.is_finite())).map_or(k, |v| numeric_mode(v, float_only).key()),
        _ => k,
    }
}

#[derive(Clone)]
pub struct Table {
    pub name: String,
    pub cols: Vec<(String, Vec<Value>)>,
}

impl Table {
    pub fn rows(&self) -> usize {
        self.cols.first().map_or(0, |c| c.1.len())
    }
    pub fn col(&self, name: &str) -> Option<&Vec<Value>> {
        // eq_ignore_ascii_case no dobla Ñ/ñ: las claves de filtro se guardan con to_lowercase (Unicode),
        // asi que una columna acentuada («AÑO») debe encontrarse tambien por minusculas Unicode.
        self.cols
            .iter()
            .find(|c| c.0.eq_ignore_ascii_case(name) || c.0.chars().flat_map(char::to_lowercase).eq(name.chars().flat_map(char::to_lowercase)))
            .map(|c| &c.1)
    }
}

#[derive(Clone)]
pub struct Rel {
    /// many side (foreign key)
    pub from: (String, String),
    /// one side
    pub to: (String, String),
    pub active: bool,
    /// cross-filter "Ambos": the one side is also filtered by the many side
    pub both: bool,
}

#[derive(Clone)]
pub struct CalcGroup {
    pub table: String,
    pub col: String,
    pub prec: i64,
    /// (item name, DAX expression)
    pub items: Vec<(String, String)>,
    /// item name -> DAX expression of its dynamic format string (FormatStringDefinition)
    pub fmts: HashMap<String, String>,
}

pub struct Model {
    float_only: bool,
    pub tables: Vec<Table>,
    pub rels: Vec<Rel>,
    /// lowercase measure name -> (home table, expression source)
    pub measures: HashMap<String, (String, String)>,
    pub calc_groups: Vec<CalcGroup>,
    /// lowercase measure name -> name as written
    pub measure_names: HashMap<String, String>,
    /// engine metadata per column ((lowercase table, lowercase column)): INFO.* only
    pub col_meta: HashMap<(String, String), ColMeta>,
    /// Metadata the model does not derive from its data (hierarchies, partitions, annotations...): INFO.* only, see info.rs
    pub info_meta: serde_json::Value,
    info_project_meta: Json,
    role_defs: Json,
    /// Sort by column: (lowercase table, lowercase column) -> (table, sort column) used to order visual groups
    pub sort_by: HashMap<(String, String), (String, String)>,
    /// Data category of a column: (lowercase table, lowercase column) -> category id (`City`, `Latitude`, `WebUrl`, ...)
    pub data_cat: HashMap<(String, String), String>,
    /// Tables marked as date table: lowercase table -> its date column
    pub date_tables: HashMap<String, String>,
    /// lowercase measure name -> its static format string (what SELECTEDMEASUREFORMATSTRING() returns); the host sets it before evaluating
    measure_fmts: RefCell<HashMap<String, String>>,
    /// visible rows per (context id, lowercase table)
    masks: RefCell<HashMap<(u64, String), Option<std::sync::Arc<Vec<u32>>>>>,
    rel_maps: RefCell<HashMap<usize, std::sync::Arc<context::RelIndex>>>,
    orphans: RefCell<HashMap<String, bool>>,
    /// dictionary-encoded columns (lowercase table, lowercase column), checked against the column's address and length on every use
    dicts: RefCell<HashMap<(String, String), (usize, usize, std::sync::Arc<context::Dict>)>>,
    /// row hashes without some columns: (hash per row, sorted (hash, row))
    row_hashes: RefCell<HashMap<(String, Vec<String>), std::sync::Arc<(Vec<u64>, Vec<(u64, u32)>)>>>,
    date_keys: RefCell<HashMap<(String, String), bool>>,
    /// relationship paths (from, to) over the active relationships
    paths: RefCell<HashMap<(String, String), Option<std::sync::Arc<Vec<usize>>>>>,
    /// parsed measure and calculation item sources
    parsed: RefCell<HashMap<String, std::sync::Arc<Expr>>>,
    /// user-defined functions bound by the query being run (`DEFINE FUNCTION`): lowercase name -> (params, body)
    udfs: RefCell<HashMap<String, (Vec<dax_parser::Parameter>, Expr)>>,
    /// lowercase names of the tables bound by the query being run (`DEFINE TABLE`)
    query_tables: HashSet<String>,
    loc: std::cell::Cell<Option<&'static format::Loc>>,
}

/// Column metadata the model export cannot derive from the data (kind, data type, visibility, source, expression).
#[derive(Clone, Debug, Default)]
pub struct ColMeta {
    /// 1 data, 2 calculated, 3 row number
    pub kind: i64,
    /// engine data type code (INFO.COLUMNS) and name (INFO.VIEW.COLUMNS)
    pub type_code: i64,
    pub type_name: String,
    pub hidden: bool,
    pub source: Option<String>,
    /// SourceColumn as INFO.COLUMNS reports it (differs from the view for calculated tables)
    pub info_source: Option<String>,
    pub expr: Option<String>,
}

#[derive(Clone, Default)]
pub struct Ctx {
    /// (lowercase table, lowercase column) -> allowed values
    filters: HashMap<(String, String), Rc<HashSet<Key>>>,
    /// columns grouped by the visual (ISINSCOPE)
    pub scope: HashSet<(String, String)>,
    /// what each column filter was before a visual group or an iteration replaced it (ALLSELECTED)
    shadow: HashMap<(String, String), Option<Rc<HashSet<Key>>>>,
    /// row-level restrictions produced by FILTER(table, cond), by lowercase table
    rowsets: HashMap<String, context::RowSet>,
    /// active row contexts, innermost last; the first `done` already became filters (context transition)
    rows: Vec<context::RowCtx>,
    done: usize,
    /// identity of the filter state (mask cache key); every mutation must call `touch`
    id: u64,
    /// relationships activated by USERELATIONSHIP (indices into Model::rels)
    userel: Vec<usize>,
    /// measure currently wrapped by a calculation item (SELECTEDMEASURE)
    selected: Option<String>,
    /// VAR bound to a table value
    tvars: HashMap<String, Rc<tables::Tbl>>,
    query_bindings: Option<Rc<udf::QueryBindings>>,
    /// rows of the group being aggregated (GROUPBY / CURRENTGROUP)
    group: Option<Rc<tables::Tbl>>,
    /// group-by columns rolled up in the current subtotal row (ISSUBTOTAL)
    subtotal: HashSet<(String, String)>,
    /// model rows pinned by context transition, by lowercase table
    pins: HashMap<String, context::Pin>,
    /// CROSSFILTER overrides (relationship index, mode)
    cross: Vec<(usize, Cross)>,
}

pub(crate) fn cell(j: &Json) -> Value {
    match j {
        Json::Null => Value::Blank,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => n.as_i64().map_or_else(|| Value::Num(n.as_f64().unwrap_or(f64::NAN)), Value::int),
        Json::String(s) => Value::Str(s.clone().into()),
        Json::Object(o) => o.get("date").and_then(|d| d.as_str()).and_then(parse_iso).map_or(Value::Blank, Value::Date),
        _ => Value::Blank,
    }
}

impl Model {
    /// Loads a case exported by oracle/export_eval_case.py.
    pub fn from_case(j: &Json) -> Option<Self> {
        Self::from_case_with_numbers(j, false)
    }

    /// Compatibility for hosts whose filters and persistence still use doubles.
    pub fn from_case_float_only(j: &Json) -> Option<Self> {
        Self::from_case_with_numbers(j, true)
    }

    fn from_case_with_numbers(j: &Json, float_only: bool) -> Option<Self> {
        let read_cell = |j: &Json| numeric_mode(cell(j), float_only);
        Self::from_case_columns(j, float_only, |values| values.as_array().map_or(vec![], |v| v.iter().map(read_cell).collect()))
    }

    /// `values` convierte el campo `values` de cada columna en sus celdas.
    fn from_case_columns(j: &Json, float_only: bool, values: impl Fn(&Json) -> Vec<Value>) -> Option<Self> {
        let tables = j["tables"]
            .as_object()?
            .iter()
            .map(|(n, t)| Table {
                name: n.clone(),
                cols: t["columns"].as_array().map_or(vec![], |cs| cs.iter().map(|c| (c["name"].as_str().unwrap_or("").to_string(), values(&c["values"]))).collect()),
            })
            .collect();
        let pair = |v: &Json| (v[0].as_str().unwrap_or("").to_string(), v[1].as_str().unwrap_or("").to_string());
        let rels = j["relationships"].as_array()?.iter().map(|r| Rel { from: pair(&r["from"]), to: pair(&r["to"]), active: r["active"].as_bool().unwrap_or(true), both: r["both"].as_bool().unwrap_or(false) }).collect();
        let calc_groups = j["calc_groups"].as_object().map_or(vec![], |o| {
            o.iter()
                .map(|(t, g)| {
                    let mut items: Vec<(i64, String, String)> = g["items"].as_object().map_or(vec![], |it| it.iter().map(|(n, i)| (i["ord"].as_i64().unwrap_or(0), n.clone(), i["expr"].as_str().unwrap_or("").to_string())).collect());
                    items.sort();
                    let fmts = g["items"].as_object().map_or(HashMap::new(), |it| it.iter().filter_map(|(n, i)| i["fmt"].as_str().filter(|f| !f.trim().is_empty()).map(|f| (n.clone(), f.to_string()))).collect());
                    CalcGroup { table: t.clone(), col: g["col"].as_str().unwrap_or("").to_string(), prec: g["prec"].as_i64().unwrap_or(0), items: items.into_iter().map(|(_, n, e)| (n, e)).collect(), fmts }
                })
                .collect()
        });
        let measures = j["measures"].as_object()?.iter().map(|(n, m)| (n.to_lowercase(), (m["home"].as_str().unwrap_or("").to_string(), m["expression"].as_str().unwrap_or("").to_string()))).collect();
        let measure_names = j["measures"].as_object()?.keys().map(|n| (n.to_lowercase(), n.clone())).collect();
        let mut col_meta = HashMap::new();
        for (t, cols) in j["col_meta"].as_object().into_iter().flatten() {
            for (c, m) in cols.as_object().into_iter().flatten() {
                let s = |k: &str| m[k].as_str().map(str::to_string);
                col_meta.insert((t.to_lowercase(), c.to_lowercase()), ColMeta { kind: m["kind"].as_i64().unwrap_or(1), type_code: m["type_code"].as_i64().unwrap_or(0), type_name: s("type_name").unwrap_or_default(), hidden: m["hidden"].as_bool().unwrap_or(false), source: s("source"), info_source: s("info_source"), expr: s("expr") });
            }
        }
        let mut info_meta = if j["info_meta"].is_object() { j["info_meta"].clone() } else { info::meta_from_user_hierarchies(&j["meta"]["hierarchies"]) };
        if let Some(culture) = j["meta"]["culture"].as_str().filter(|name| !name.trim().is_empty()) {
            info_meta["_culture"] = Json::String(culture.to_owned());
        }
        let role_defs = j["meta"]["roles"].clone();
        Some(Model { float_only, tables, rels, measures, calc_groups, measure_names, col_meta, info_meta, info_project_meta: info::project_info_meta(&j["meta"]), role_defs, sort_by: HashMap::new(), data_cat: HashMap::new(), date_tables: HashMap::new(), measure_fmts: RefCell::default(), masks: RefCell::default(), rel_maps: RefCell::default(), orphans: RefCell::default(), dicts: RefCell::default(), row_hashes: RefCell::default(), date_keys: RefCell::default(), paths: RefCell::default(), parsed: RefCell::default(), udfs: RefCell::default(), loc: std::cell::Cell::new(None), query_tables: HashSet::new() })
    }

    fn table(&self, n: &str) -> R<&Table> {
        self.tables.iter().find(|t| t.name.eq_ignore_ascii_case(n)).map_or_else(|| unsupported(format!("table {n}")), Ok)
    }

    /// A relationship filters when active, unless USERELATIONSHIP chose another one between the same tables.
    fn in_force(&self, i: usize, ctx: &Ctx) -> bool {
        if ctx.cross.iter().any(|(j, m)| *j == i && *m == Cross::None) {
            return false;
        }
        if ctx.userel.contains(&i) {
            return true;
        }
        let r = &self.rels[i];
        r.active && !ctx.userel.iter().any(|&u| same_pair(&self.rels[u], r))
    }

    fn parsed(&self, src: &str) -> R<std::sync::Arc<Expr>> {
        if let Some(e) = self.parsed.borrow().get(src) {
            return Ok(e.clone());
        }
        let e = std::sync::Arc::new(parse(src).map_err(|e| Unsupported(format!("parse: {e}")))?);
        self.parsed.borrow_mut().insert(src.to_string(), e.clone());
        Ok(e)
    }

    /// Evaluate a named measure in `ctx`.
    pub fn measure(&self, name: &str, ctx: &Ctx) -> R<Value> {
        if !ctx.rows.is_empty() {
            let c = self.transition(ctx, false);
            return self.measure(name, &c);
        }
        let (home, src) = self.measures.get(&name.to_lowercase()).ok_or_else(|| Unsupported(format!("measure {name}")))?;
        if let Some((g, item)) = self.calc_selection(ctx) {
            return self.apply_calc_item(name, g, item, ctx);
        }
        let e = self.parsed(src)?;
        // a persisted measure fails when it is evaluated, with the model script as the source of the error position (notes/44)
        self.eval(&e, ctx, home, &HashMap::new()).map_err(|x| if x.0 == format!("#{}", dx::EXTERNALMEASURE_UNRESOLVED) { Unsupported(format!("#MdxScript(Model) (1, 1) {}", dx::EXTERNALMEASURE_UNRESOLVED)) } else { x })
    }

    fn row_value(&self, t: &str, c: &str, i: usize) -> R<Value> {
        Ok(self.table(t)?.col(c).ok_or_else(|| Unsupported(format!("column {t}[{c}]")))?.get(i).cloned().unwrap_or(Value::Blank))
    }

    fn resolve_col(&self, e: &Expr, home: &str) -> R<(String, String)> {
        match e {
            Expr::Column { table, col, .. } => Ok((self.table(table)?.name.clone(), col.clone())),
            Expr::Bracket(c) => Ok((home.to_string(), c.clone())),
            _ => unsupported("column reference expected"),
        }
    }

    fn agg(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str) -> R<Value> {
        let (t, c) = self.resolve_col(args.first().ok_or_else(|| Unsupported("agg arg".into()))?, home)?;
        if f == "DISTINCTCOUNT" {
            // engine-verified (oracle/engine_check.py, AdventureWorks Product[Color]=Grey): no rows -> BLANK, not 0
            let n = self.distinct_visible(&t, &c, ctx)?.len();
            return Ok(if n == 0 { Value::Blank } else { Value::Num(n as f64) });
        }
        let mut acc = tables::Agg::for_function(f);
        self.for_visible(&t, &c, ctx, |v| acc.add(self, v))?;
        acc.finish(f)
    }

    /// Evaluate a table expression (what `EVALUATE` returns): column names and rows.
    pub fn eval_table(&self, e: &Expr, ctx: &Ctx) -> R<(Vec<String>, Vec<Vec<Value>>)> {
        let (cols, rows) = self.to_virt(self.table_expr(e, ctx, "", &HashMap::new())?)?;
        Ok((cols.into_iter().map(|c| c.0).collect(), rows))
    }

    fn is_table_fn(&self, f: &str) -> bool {
        const BASE: &[&str] = &["WINDOW", "OFFSET", "INDEX", "ALLSELECTED", "ALL", "VALUES", "DISTINCT", "FILTER", "ADDCOLUMNS", "SELECTCOLUMNS", "CALENDAR", "GENERATESERIES", "ROW", "UNION", "TREATAS", "TOPN", "RELATEDTABLE", "CALCULATETABLE", "KEEPFILTERS"];
        BASE.contains(&f) || more::MORE_TABLE_FNS.contains(&f) || time::TIME_FNS.contains(&f) || m10::M10_TABLE_FNS.contains(&f) || info::is_info_fn(f) || m10::M10_TABLE_FNS.contains(&f) || info::is_info_fn(f)
    }

    /// Does this expression produce a table (so a VAR holding it must keep the whole table)?
    fn is_table_expr(&self, e: &Expr, ctx: &Ctx) -> bool {
        let mut remaining = udf::MAX_EXPANSION_NODES;
        self.is_table_expr_at_depth(e, ctx, 0, &mut remaining)
    }

    fn is_table_expr_at_depth(&self, e: &Expr, ctx: &Ctx, depth: usize, remaining: &mut usize) -> bool {
        let Some(next) = remaining.checked_sub(1) else { return false };
        *remaining = next;
        match e {
            Expr::Table(_) => true,
            Expr::Call { name, args } => Self::is_udf_table_arg(name)
                || self.is_table_fn(&name.to_uppercase())
                || self.udf_returns_table(name, args, ctx, depth, remaining),
            Expr::Ident(i) => ctx.tvars.contains_key(&i.to_lowercase()) || self.table(i).is_ok(),
            Expr::Var { vars, ret } => {
                let mut cx = ctx.clone();
                for (name, value) in vars {
                    if self.is_table_expr_at_depth(value, &cx, depth, remaining) {
                        cx.tvars.insert(name.to_lowercase(), Rc::new(tables::Tbl::Virt { cols: vec![], rows: vec![] }));
                    }
                }
                self.is_table_expr_at_depth(ret, &cx, depth, remaining)
            }
            _ => false,
        }
    }

    /// Keep evaluation compatible with a host that stores every number as a double.
    pub fn empty_float_only() -> Self {
        Self { float_only: true, ..Self::empty() }
    }

    fn number_literal(&self, s: &str) -> Option<Value> {
        if self.float_only { s.parse().ok().map(Value::Num) } else { Value::number_literal(s) }
    }

    pub fn join_key(&self, key: Key, text_number: bool) -> Key {
        relationship_key(key, text_number, self.float_only)
    }

    pub fn eval(&self, e: &Expr, ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Value> {
        eval_checkpoint()?;
        scalar::set_loc(self.loc());
        let value = match e {
            Expr::Num(n) => self.number_literal(n).ok_or_else(|| Unsupported(format!("number {n}")))?,
            Expr::Str(s) => Value::Str(s.clone().into()),
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Ident(i) => match (vars.get(&i.to_lowercase()), i.to_uppercase().as_str()) {
                (Some(v), _) => v.clone(),
                (None, k @ ("DAY" | "WEEK" | "MONTH" | "QUARTER" | "YEAR" | "HOUR" | "MINUTE" | "SECOND" | "INTEGER" | "DOUBLE" | "CURRENCY" | "STRING" | "BOOLEAN" | "DATETIME")) => Value::Str(k.to_string().into()),
                _ => return unsupported(format!("identifier {i}")),
            },
            Expr::Bracket(n) => {
                let measure = self.measures.contains_key(&n.to_lowercase());
                match self.bracket_in_row(n, ctx, !measure) {
                    Some(v) => v,
                    None if measure => self.measure(n, ctx)?,
                    None if self.tables.iter().any(|t| t.cols.iter().any(|c| c.0.eq_ignore_ascii_case(n))) => return unsupported(format!("[{n}] outside row context")),
                    None => return unsupported(format!("[{n}] no existe: no hay ninguna medida ni columna con ese nombre (compruébalo con get_schema)")),
                }
            }
            Expr::Column { table, col, .. } => self.column_value(table, col, ctx)?,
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
                self.eval(ret, &cx, home, &v2)?
            }
            Expr::Unary { op, e } => {
                if !self.float_only && op == "-" && matches!(&**e, Expr::Num(n) if n.parse::<u64>().ok() == Some(1_u64 << 63)) {
                    return Ok(Value::int(i64::MIN));
                }
                let v = self.eval(e, ctx, home, vars)?;
                match (op.as_str(), v) {
                    ("-", Value::Blank) => Value::Blank,
                    ("-", Value::Int(n)) => n.checked_neg().map_or(Value::Num(-(n as f64)), Value::int),
                    ("-", v) => Value::Num(-scalar::num(&v)?),
                    ("+", v) => v,
                    (_, v) => Value::Bool(!scalar::to_bool(&v)?),
                }
            }
            Expr::Binary { op, l, r } if op == "&&" || op == "||" => {
                let a = self.eval(l, ctx, home, vars)?;
                let a = scalar::to_bool(&a)?;
                Value::Bool(if a == (op == "||") { a } else { scalar::to_bool(&self.eval(r, ctx, home, vars)?)? })
            }
            Expr::Binary { op, l, r } if op == "=" => {
                let (a, a_variant) = self.equality_operand(l, ctx, home, vars)?;
                let (b, b_variant) = self.equality_operand(r, ctx, home, vars)?;
                if !a_variant && !b_variant {
                    scalar::check_comparable("", &a, &b)?;
                }
                Value::Bool(compare(self, &a, op, &b))
            }
            Expr::Binary { op, l, r } if op == "&" => {
                let (a, b) = (self.eval(l, ctx, home, vars)?, self.eval(r, ctx, home, vars)?);
                let text = |e: &Expr, v: &Value| {
                    // Preserve the integer literal's precision when converting directly to text.
                    if let Expr::Num(n) = e {
                        if let Ok(integer) = n.parse::<i64>() {
                            return integer.to_string();
                        }
                    }
                    scalar::text(v)
                };
                if a == Value::Blank && b == Value::Blank {
                    Value::Blank
                } else {
                    Value::Str((text(l, &a) + &text(r, &b)).into())
                }
            }
            Expr::Binary { op, l, r } => {
                let (a, b) = (self.eval(l, ctx, home, vars)?, self.eval(r, ctx, home, vars)?);
                binary(self, op, a, b)?
            }
            Expr::In { l, r } => {
                let lhs: Vec<Value> = match &**l {
                    Expr::Tuple(xs) => xs.iter().map(|x| self.eval(x, ctx, home, vars)).collect::<R<_>>()?,
                    one => vec![self.eval(one, ctx, home, vars)?],
                };
                let rows: Vec<Vec<Value>> = match &**r {
                    // a plain list is evaluated item by item, without building a table
                    Expr::Table(items) if lhs.len() == 1 => items.iter().map(|i| self.eval(i, ctx, home, vars).map(|v| vec![v])).collect::<R<_>>()?,
                    other => self.to_virt(self.table_expr(other, ctx, home, vars)?)?.1,
                };
                for (v, k) in rows.iter().flat_map(|row| row.iter().zip(&lhs)) {
                    scalar::check_comparable("CONTAINSROW", v, k)?;
                }
                let lhs: Vec<Key> = lhs.iter().map(Value::key).collect();
                Value::Bool(rows.iter().any(|row| row.len() == lhs.len() && row.iter().zip(&lhs).all(|(v, k)| v.key() == *k)))
            }
            Expr::Call { name, args } => self.call(&name.to_uppercase(), args, ctx, home, vars)?,
            Expr::Lambda { .. } => return unsupported("lambda expression"),
            other => return unsupported(format!("expression {other}")),
        };
        Ok(numeric_mode(value, self.float_only))
    }

    fn is_date_table(&self, t: &str, c: &str) -> R<bool> {
        // measured (notes/19): a table marked as date table behaves as one even with gaps (monthly dates)
        if self.date_tables.get(&t.to_lowercase()).is_some_and(|m| m.eq_ignore_ascii_case(c)) {
            return Ok(true);
        }
        let key = (t.to_lowercase(), format!("{}\u{0}contiguous", c.to_lowercase()));
        if let Some(v) = self.date_keys.borrow().get(&key) {
            return Ok(*v);
        }
        let col = self.table(t)?.col(c).ok_or_else(|| Unsupported("col".into()))?;
        let mut d: Vec<i64> = col.iter().filter_map(|v| if let Value::Date(x) = v { Some(*x) } else { None }).collect();
        d.sort_unstable();
        let n = d.len();
        d.dedup();
        let is = n > 1 && d.len() == n && (d[n - 1] - d[0]) / 86400 + 1 == n as i64;
        self.date_keys.borrow_mut().insert(key, is);
        Ok(is)
    }

    fn calc_selection(&self, ctx: &Ctx) -> Option<(&CalcGroup, &(String, String))> {
        let mut best: Option<(&CalcGroup, &(String, String))> = None;
        for g in &self.calc_groups {
            if let Some(allowed) = ctx.filters.get(&(g.table.to_lowercase(), g.col.to_lowercase())) {
                if allowed.len() == 1 {
                    if let Some(item) = g.items.iter().find(|(n, _)| allowed.contains(&Value::Str(n.clone().into()).key())) {
                        if best.is_none_or(|(b, _)| g.prec > b.prec) {
                            best = Some((g, item));
                        }
                    }
                }
            }
        }
        best
    }

    fn apply_calc_item(&self, name: &str, g: &CalcGroup, item: &(String, String), ctx: &Ctx) -> R<Value> {
        let home = &self.measures.get(&name.to_lowercase()).ok_or_else(|| Unsupported(format!("measure {name}")))?.0;
        let mut c2 = ctx.clone();
        c2.filters.remove(&(g.table.to_lowercase(), g.col.to_lowercase()));
        c2.selected = Some(name.to_string());
        c2.touch();
        let e = self.parsed(&item.1)?;
        self.eval(&e, &c2, home, &HashMap::new())
    }

    /// Dynamic format string of a measure under `ctx`: the format expression of the outermost applied calculation item that defines one
    /// (None when no such item applies, so the caller keeps the measure's own format). Evaluated like the item itself: `SELECTEDMEASURE()` and
    /// `SELECTEDMEASUREFORMATSTRING()` (the format of what is inside) work in it; higher-precedence groups are outer.
    pub fn dynamic_format(&self, name: &str, ctx: &Ctx) -> R<Option<String>> {
        let Some((g, item)) = self.calc_selection(ctx) else { return Ok(None) };
        let mut c2 = ctx.clone();
        c2.filters.remove(&(g.table.to_lowercase(), g.col.to_lowercase()));
        c2.touch();
        let Some(src) = g.fmts.get(&item.0) else { return self.dynamic_format(name, &c2) };
        let home = self.measures.get(&name.to_lowercase()).ok_or_else(|| Unsupported(format!("measure {name}")))?.0.clone();
        c2.selected = Some(name.to_string());
        let e = self.parsed(src)?;
        match self.eval(&e, &c2, &home, &HashMap::new())? {
            Value::Str(s) => Ok(Some(s.to_string())),
            Value::Blank => Ok(None),
            _ => dax_err("Format string definition must have a DAX expression which is of type String."),
        }
    }

    /// Host-provided static format strings of the measures (lowercase name -> format), read by SELECTEDMEASUREFORMATSTRING().
    pub fn set_measure_fmts(&self, m: HashMap<String, String>) {
        *self.measure_fmts.borrow_mut() = m;
    }

    fn eval_if(&self, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<(Value, bool)> {
        let ev = |i: usize| self.eval(&args[i], ctx, home, vars);
        let has_else = args.len() > 2 && !matches!(&args[2], Expr::Ident(i) if i.is_empty());
        let hit = match scalar::to_bool(&ev(0)?) {
            Ok(h) => h,
            Err(e) => {
                // with identical branches (BLANK counts as FALSE) the engine never needs the condition
                if has_else {
                    if let (Ok(x), Ok(y)) = (ev(1), ev(2)) {
                        let same = |v: &Value| if *v == Value::Blank { Value::Bool(false) } else { v.clone() };
                        if same(&x) == same(&y) { return Ok((y, false)); }
                    }
                }
                return Err(e);
            }
        };
        let other = if hit { has_else.then(|| ev(2)).and_then(Result::ok) } else { ev(1).ok() };
        let chosen = if hit { ev(1)? } else if has_else { ev(2)? } else { Value::Blank };
        let variant = other.as_ref().is_some_and(|v| scalar::incomparable(&chosen, v).is_some());
        Ok((scalar::unify(chosen, other.as_slice()), variant))
    }

    fn equality_operand(&self, e: &Expr, ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<(Value, bool)> {
        if let Expr::Call { name, args } = e {
            if name.eq_ignore_ascii_case("IF") && (2..=3).contains(&args.len()) {
                eval_checkpoint()?;
                return self.eval_if(args, ctx, home, vars);
            }
        }
        Ok((self.eval(e, ctx, home, vars)?, false))
    }

    fn call(&self, f: &str, args: &[Expr], ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Value> {
        let ev = |i: usize| self.eval(&args[i], ctx, home, vars);
        dx::reject(f, args)?;
        if scalar::max_args(f).is_some_and(|m| args.len() > m) {
            return dax_err("too many arguments");
        }
        Ok(match f {
            "COUNTROWS" | "SUMX" | "AVERAGEX" | "MINX" | "MAXX" | "COUNTX" | "COUNTAX" | "RANKX" | "RELATED" | "LOOKUPVALUE" | "HASONEVALUE" => return self.table_fn(f, args, ctx, home, vars),
            "MAX" | "MIN" if args.len() == 2 => {
                let (a, b) = (ev(0)?, ev(1)?);
                if matches!(a, Value::Bool(_)) || matches!(b, Value::Bool(_)) || matches!((&a, &b), (Value::Str(_), Value::Num(_) | Value::Currency(_) | Value::Int(_) | Value::Date(_)) | (Value::Num(_) | Value::Currency(_) | Value::Int(_) | Value::Date(_), Value::Str(_))) {
                    return dax_err("MAX/MIN: incompatible argument types");
                }
                if a == Value::Blank && b == Value::Blank {
                    return Ok(Value::Blank);
                }
                // a blank takes part in the comparison as the zero/empty value of the other argument and wins as BLANK
                let zero = |o: &Value| match o { Value::Str(_) => Value::Str(String::new().into()), _ => Value::Num(0.0) };
                let (ca, cb) = (if a == Value::Blank { zero(&b) } else { a.clone() }, if b == Value::Blank { zero(&a) } else { b.clone() });
                let less = binary(self, "<", ca.clone(), cb.clone())? == Value::Bool(true);
                let greater = binary(self, ">", ca, cb)? == Value::Bool(true);
                let pick_b = if f == "MAX" { less } else { greater };
                let pick_a = if f == "MAX" { greater } else { less };
                let tie_blank = !pick_a && !pick_b && f == "MIN" && (a == Value::Blank || b == Value::Blank) && (matches!(a, Value::Str(_)) || matches!(b, Value::Str(_)));
                let r = if tie_blank { Value::Blank } else if pick_b { b.clone() } else if pick_a { a.clone() } else if a == Value::Blank { b.clone() } else { a.clone() };
                if matches!(r, Value::Date(_)) && (a == Value::Blank || b == Value::Blank) {
                    return Ok(Value::Num(scalar::num(&r)?));
                }
                scalar::unify(r, &[a, b])
            }
            "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT" | "COUNTA" | "DISTINCTCOUNT" => self.agg(f, args, ctx, home)?,
            "SELECTEDMEASURE" => {
                let name = ctx.selected.clone().ok_or_else(|| Unsupported("There is no measure reference in the current context to be applied as SELECTEDMEASURE.".into()))?;
                let mut c2 = ctx.clone();
                c2.selected = None;
                c2.touch();
                self.measure(&name, &c2)?
            }
            "BLANK" => Value::Blank,
            "TRUE" => Value::Bool(true),
            "FALSE" => Value::Bool(false),
            "ISBLANK" => Value::Bool(ev(0)? == Value::Blank),
            "NOT" => Value::Bool(!scalar::to_bool(&ev(0)?)?),
            "IF" => self.eval_if(args, ctx, home, vars)?.0,
            "COALESCE" => {
                let others: Vec<Value> = (0..args.len()).filter_map(|i| ev(i).ok()).collect();
                for i in 0..args.len() {
                    let v = ev(i)?;
                    if v != Value::Blank {
                        return Ok(scalar::unify(v, &others));
                    }
                }
                scalar::unify(Value::Blank, &others)
            }
            "IFERROR" | "ISERROR" => {
                let bad = match ev(0) {
                    Err(e) if f == "IFERROR" && e.0.strip_prefix("#SUMX: ") == Some(scalar::EMPTY_TEXT_TO_NUMBER) => return Err(e),
                    Err(e) if is_dax_error(&e) && !scalar::is_compile_error(&e) => true,
                    Err(e) => return Err(e),
                    Ok(Value::Num(n)) => !n.is_finite(),
                    Ok(_) => false,
                };
                match (f, bad) {
                    ("ISERROR", b) => Value::Bool(b),
                    (_, true) => scalar::unify(ev(1)?, ev(0).ok().as_slice()),
                    (_, false) => scalar::unify(ev(0)?, ev(1).ok().as_slice()),
                }
            }
            "DIVIDE" => match (ev(0)?, ev(1)?) {
                (Value::Blank, _) => Value::Blank,
                (a, b) => match (scalar::num(&a).ok(), scalar::num(&b).ok()) {
                    (Some(_), Some(d)) if d == 0.0 || b == Value::Blank => if args.len() > 2 { ev(2)? } else { Value::Blank },
                    (Some(a), Some(b)) => Value::Num(a / b),
                    _ => return dax_err("DIVIDE operands"),
                },
            },
            "SWITCH" => {
                let subject = ev(0)?;
                let mut i = 1;
                while i + 1 < args.len() {
                    let cand = ev(i)?;
                    scalar::check_comparable("SWITCH", &subject, &cand)?;
                    let blank_text = |v: &Value| matches!(v, Value::Blank) || matches!(v, Value::Str(t) if t.is_empty());
                    let hit = match (&subject, cand) { (Value::Bool(true), Value::Bool(b)) => b, (s, v) if matches!(s, Value::Str(_)) != matches!(v, Value::Str(_)) && blank_text(s) && blank_text(&v) => true, (s, v) => s.key() == v.key() };
                    if hit {
                        return ev(i + 1);
                    }
                    i += 2;
                }
                if i < args.len() { ev(i)? } else { Value::Blank }
            }
            "ISINSCOPE" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                Value::Bool(ctx.scope.contains(&(t.to_lowercase(), c.to_lowercase())))
            }
            "SELECTEDVALUE" => {
                let (t, c) = self.resolve_col(&args[0], home)?;
                let mut d = self.distinct_visible(&t, &c, ctx)?;
                if d.len() == 1 { d.remove(0) } else if args.len() > 1 { ev(1)? } else { Value::Blank }
            }
            "CALCULATE" => {
                let c2 = self.calculate_ctx(&args[1..], ctx, home, vars)?;
                self.eval(&args[0], &c2, home, vars)?
            }
            "TOTALYTD" | "TOTALQTD" | "TOTALMTD" => {
                // TOTALxTD(expression, dates [, filter] [, year_end_date])
                let fname = format!("DATES{}", &f[5..]);
                let mut dargs = vec![args[1].clone()];
                let mut filter = None;
                for extra in args.iter().skip(2) {
                    if matches!(extra, Expr::Str(_)) && f == "TOTALYTD" {
                        dargs.push(extra.clone());
                    } else {
                        filter = Some(extra);
                    }
                }
                let mut filters = vec![Expr::Call { name: fname, args: dargs }];
                filters.extend(filter.cloned());
                let c2 = self.calculate_ctx(&filters, ctx, home, vars)?;
                self.eval(&args[0], &c2, home, vars)?
            }
            _ => {
                if let Some(v) = self.scalar_more(f, args, ctx, home, vars)? {
                    return Ok(v);
                }
                if self.is_table_fn(f) {
                    return self.table_as_scalar(&Expr::Call { name: f.to_string(), args: args.to_vec() }, ctx, home, vars);
                }
                if let Some(result) = self.udf_scalar_arg(f, args, ctx, home, vars) {
                    return result;
                }
                if let Some(definition) = self.udf(f) {
                    let mut remaining = udf::MAX_EXPANSION_NODES;
                    if self.udf_returns_table(f, args, ctx, 0, &mut remaining) {
                        return self.table_as_scalar(&Expr::Call { name: f.into(), args: args.to_vec() }, ctx, home, vars);
                    }
                    return self.call_udf(f, definition, args, ctx, home, vars, |body, cx, home, locals| {
                        self.eval(body, cx, home, locals)
                    });
                }
                let vals = (0..args.len()).map(ev).collect::<R<Vec<_>>>()?;
                match scalar::call(f, &vals).or_else(|| mathx::call(f, &vals)).or_else(|| fin::call(f, &vals)) {
                    // the engine raises an error instead of returning infinity/NaN
                    Some(Ok(Value::Num(x))) if !x.is_finite() && matches!(f, "POWER" | "EXP" | "SINH" | "COSH" | "LOG" | "LN" | "LOG10" | "COMBIN" | "PERMUT" | "FACT") => return dax_err("numeric overflow"),
                    Some(r) => r?,
                    None => return unsupported(format!("function {f}")),
                }
            }
        })
    }
}

pub(crate) const COMPARISONS: [&str; 7] = ["=", "==", "<>", "<", ">", "<=", ">="];

fn compare(model: &Model, v: &Value, op: &str, lit: &Value) -> bool {
    use std::cmp::Ordering::*;
    let coerce = |blank: &Value, other: &Value| match other {
        Value::Num(_) | Value::Currency(_) | Value::Int(_) => Value::Num(0.0),
        Value::Str(_) => Value::Str(String::new().into()),
        Value::Bool(_) => Value::Bool(false),
        _ => blank.clone(),
    };
    // a date compared with a number uses its day serial
    let (v, lit) = match (v, lit) {
        (Value::Date(d), n) if n.is_number() => (&Value::Num(more::date_serial(*d)), lit),
        (n, Value::Date(d)) if n.is_number() => (v, &Value::Num(more::date_serial(*d))),
        (Value::Blank, o) | (o, Value::Blank) if op == "==" => return *o == Value::Blank,
        (Value::Blank, o) if *o != Value::Blank => (&coerce(v, o), lit),
        (o, Value::Blank) if *o != Value::Blank => (v, &coerce(lit, o)),
        _ => (v, lit),
    };
    let ord = match (v, lit) {
        (a, b) if a.is_number() && b.is_number() => a.numeric_cmp(b),
        (Value::Str(_), Value::Str(_)) => Some(model.cmp_values(v, lit)),
        (Value::Date(a), Value::Date(b)) => Some(a.cmp(b)),
        (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
        (Value::Blank, Value::Blank) => Some(Equal),
        _ => None,
    };
    match (ord, op) {
        (Some(o), "=" | "==") => o == Equal,
        (Some(o), "<>") => o != Equal,
        (Some(o), "<") => o == Less,
        (Some(o), ">") => o == Greater,
        (Some(o), "<=") => o != Greater,
        (Some(o), ">=") => o != Less,
        (None, "<>") => true,
        _ => false,
    }
}

fn binary(model: &Model, op: &str, a: Value, b: Value) -> R<Value> {
    if COMPARISONS.contains(&op) {
        scalar::check_comparable("", &a, &b)?;
        return Ok(Value::Bool(compare(model, &a, op, &b)));
    }
    if matches!((&a, &b, op), (Value::Date(_), Value::Int(_), "+" | "-") | (Value::Int(_), Value::Date(_), "+")) {
        return scalar::dax_err("date out of range");
    }
    // dates are day counts from 1899-12-30: Date +/- number is a date; Date - Date is a (date-typed) day difference
    if let (Value::Date(x), "+" | "-") = (&a, op) {
        return Ok(match &b {
            Value::Date(y) if op == "-" => Value::Date(scalar::OLE_EPOCH + (x - y)),
            Value::Date(y) => Value::Date(x + (y - scalar::OLE_EPOCH)),
            other => Value::Date(x + (if op == "+" { 1.0 } else { -1.0 } * scalar::num(other)? * 86400.0).round() as i64),
        });
    }
    if let (Value::Date(y), "+") = (&b, op) {
        return Ok(Value::Date(y + (scalar::num(&a)? * 86400.0).round() as i64));
    }
    if matches!((&a, &b), (Value::Int(_), _) | (_, Value::Int(_))) {
        let integer = |v: &Value| match v {
            Value::Blank => Some(0),
            Value::Bool(b) => Some(*b as i64),
            _ => v.as_integer(),
        };
        if let (Some(x), Some(y)) = (integer(&a), integer(&b)) {
            let result = match op {
                "+" => x.checked_add(y),
                "-" => x.checked_sub(y),
                "*" if a != Value::Blank && b != Value::Blank => x.checked_mul(y),
                _ => None,
            };
            if let Some(n) = result { return Ok(Value::int(n)); }
        }
    }
    let (x, y) = (scalar::num(&a)?, scalar::num(&b)?);
    let both_blank = a == Value::Blank && b == Value::Blank;
    Ok(match op {
        "+" | "-" if both_blank => Value::Blank,
        "+" => Value::Num(x + y),
        "-" => Value::Num(x - y),
        "*" if a == Value::Blank || b == Value::Blank => Value::Blank,
        "*" => Value::Num(x * y),
        "/" if a == Value::Blank => Value::Blank,
        "/" => Value::Num(x / y),
        "^" => Value::Num(x.powf(y)),
        _ => return unsupported(format!("operator {op}")),
    })
}

fn same_pair(a: &Rel, b: &Rel) -> bool {
    let (a1, a2, b1, b2) = (a.from.0.to_lowercase(), a.to.0.to_lowercase(), b.from.0.to_lowercase(), b.to.0.to_lowercase());
    (a1 == b1 && a2 == b2) || (a1 == b2 && a2 == b1)
}

/// Dates (seconds) of a date column under some context, sorted and unique.
struct DateSet {
    table: String,
    col: String,
    dates: Vec<i64>,
}

fn add_months(secs: i64, months: i64) -> i64 {
    let (y, m, d) = civil_from_days(secs.div_euclid(86400));
    let total = y * 12 + (m - 1) + months;
    let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    days_from_civil(ny, nm, d.min(days_in_month(ny, nm))) * 86400 + secs.rem_euclid(86400)
}

pub(crate) fn days_in_month(y: i64, m: i64) -> i64 {
    days_from_civil(if m == 12 { y + 1 } else { y }, if m == 12 { 1 } else { m + 1 }, 1) - days_from_civil(y, m, 1)
}

fn month_end(secs: i64) -> i64 {
    let (y, m, _) = civil_from_days(secs.div_euclid(86400));
    days_from_civil(y, m, days_in_month(y, m)) * 86400
}

/// First day of the year ('Y'), quarter ('Q') or month ('M') containing `secs`.
fn first_of(secs: i64, kind: char) -> i64 {
    let (y, m, _) = civil_from_days(secs.div_euclid(86400));
    let m1 = match kind {
        'Y' => 1,
        'Q' => 3 * ((m - 1) / 3) + 1,
        _ => m,
    };
    days_from_civil(y, m1, 1) * 86400
}

/// ISO-8601 text of a date value (`YYYY-MM-DDTHH:MM:SS`), as the engine client reports dates.
pub fn iso(secs: i64) -> String {
    scalar::format_date(secs, "yyyy-MM-dd") + "T" + &scalar::format_date(secs, "HH:mm:ss")
}

impl Model {
    /// Evaluation copy with selected tables replaced by retrieved columns.
    pub fn with_partial_tables(&self, tables: Vec<(String, Vec<(String, Vec<Value>)>)>) -> Model {
        let mut out = Model {
            float_only: self.float_only,
            tables: self.tables.iter().map(|t| Table { name: t.name.clone(), cols: t.cols.iter().map(|(n, v)| (n.clone(), v.clone())).collect() }).collect(),
            rels: self.rels.iter().map(|r| Rel { from: r.from.clone(), to: r.to.clone(), active: r.active, both: r.both }).collect(),
            measures: self.measures.clone(),
            calc_groups: self.calc_groups.iter().map(|g| CalcGroup { table: g.table.clone(), col: g.col.clone(), prec: g.prec, items: g.items.clone(), fmts: g.fmts.clone() }).collect(),
            measure_names: self.measure_names.clone(),
            col_meta: self.col_meta.clone(),
            info_meta: self.info_meta.clone(),
            info_project_meta: self.info_project_meta.clone(),
            role_defs: self.role_defs.clone(),
            sort_by: self.sort_by.clone(),
            data_cat: self.data_cat.clone(),
            date_tables: self.date_tables.clone(),
            measure_fmts: RefCell::new(self.measure_fmts.borrow().clone()),
            masks: RefCell::default(),
            rel_maps: RefCell::default(),
            orphans: RefCell::default(),
            dicts: RefCell::default(), row_hashes: RefCell::default(), date_keys: RefCell::default(), paths: RefCell::default(), parsed: RefCell::default(),
            udfs: RefCell::new(self.udfs.borrow().clone()),
            query_tables: self.query_tables.clone(),
            loc: self.loc.clone(),
        };
        for (name, cols) in tables {
            match out.tables.iter_mut().find(|t| t.name.eq_ignore_ascii_case(&name)) {
                Some(t) => t.cols = cols,
                None => out.tables.push(Table { name, cols }),
            }
        }
        out.invalidate();
        out
    }

    /// A model without tables, for scalar expressions.
    pub fn empty() -> Self {
        Model { float_only: false, tables: vec![], rels: vec![], measures: HashMap::new(), calc_groups: vec![], measure_names: HashMap::new(), col_meta: HashMap::new(), info_meta: serde_json::Value::Null, info_project_meta: Json::Null, role_defs: Json::Null, sort_by: HashMap::new(), data_cat: HashMap::new(), date_tables: HashMap::new(), measure_fmts: RefCell::default(), masks: RefCell::default(), rel_maps: RefCell::default(), orphans: RefCell::default(), dicts: RefCell::default(), row_hashes: RefCell::default(), date_keys: RefCell::default(), paths: RefCell::default(), parsed: RefCell::default(), udfs: RefCell::default(), loc: std::cell::Cell::new(None), query_tables: HashSet::new() }
    }

    /// Evaluate an expression that needs no table context.
    /// Cultura del modelo (`meta.culture`), en-US si no la tiene.
    fn loc(&self) -> &'static format::Loc {
        self.loc.get().unwrap_or_else(|| {
            let l = locale(self.info_meta["_culture"].as_str().unwrap_or("en-US"));
            self.loc.set(Some(l));
            l
        })
    }

    pub fn eval_scalar(&self, e: &Expr, ctx: &Ctx) -> R<Value> {
        self.eval(e, ctx, "", &HashMap::new())
    }
}
