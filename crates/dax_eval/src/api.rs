//! Embedding API used by Binam Data: model editing, JSON (de)serialization and the visual query (group by + measures + filters).

use super::*;

/// A visual's data request: group-by columns, measures (label, DAX, home table) and slicer filters.
#[derive(Debug, Default, Clone)]
pub struct Query {
    pub groups: Vec<(String, String)>,
    pub measures: Vec<(String, String, String)>,
    pub filters: Vec<(String, String, Vec<Value>)>,
    /// sort by output column index; descending when true
    pub order: Option<(usize, bool)>,
    pub limit: usize,
}

#[derive(Debug)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    /// rows dropped by `limit`
    pub truncated: usize,
    /// dynamic format strings (calculation items with a format definition): per row, per measure column; empty when none applies
    pub fmts: Vec<Vec<Option<String>>>,
}

/// JSON form of a value: Blank -> null, dates -> ISO text (date only at midnight), non-finite numbers -> text.
pub fn value_json(v: &Value) -> Json {
    match v {
        Value::Blank => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(n) => Json::from(*n),
        Value::Num(n) | Value::Currency(n) if n.is_finite() => serde_json::Number::from_f64(*n).map_or(Json::Null, Json::Number),
        Value::Num(n) | Value::Currency(n) => Json::String(scalar::number_text(*n)),
        Value::Str(s) => Json::String(s.clone().to_string()),
        Value::Date(d) => {
            let t = iso(*d);
            Json::String(t.strip_suffix("T00:00:00").map_or(t.clone(), String::from))
        }
    }
}

/// Inverse of `value_json` for client input: ISO dates become dates, everything else maps by JSON type.
pub fn json_value(j: &Json) -> Value {
    match j {
        Json::String(s) if looks_like_date(s) => parse_iso(s).map_or_else(|| Value::Str(s.clone().into()), Value::Date),
        other => cell(other),
    }
}

/// Filter decoding for hosts still using doubles in report JSON.
pub fn json_value_float_only(j: &Json) -> Value {
    numeric_mode(json_value(j), true)
}

pub fn looks_like_date(s: &str) -> bool {
    let b = s.as_bytes();
    (s.len() == 10 || (s.len() == 19 && b[10] == b'T')) && b[4] == b'-' && b[7] == b'-' && s[..4].bytes().all(|c| c.is_ascii_digit()) && s[5..7].bytes().all(|c| c.is_ascii_digit()) && s[8..10].bytes().all(|c| c.is_ascii_digit())
}

/// Una columna como valores de caso; dates repeat a lot, so each distinct instant is formatted once.
fn case_cells(col: &[Value]) -> Vec<Json> {
    let mut dates: HashMap<i64, String> = HashMap::new();
    col.iter()
        .map(|v| match v {
            Value::Date(d) => serde_json::json!({ "date": dates.entry(*d).or_insert_with(|| iso(*d)).clone() }),
            other => value_json(other),
        })
        .collect()
}

fn dtype(col: &[Value]) -> &'static str {
    match col.iter().find(|v| **v != Value::Blank) {
        Some(Value::Num(_) | Value::Currency(_) | Value::Int(_)) => "number",
        Some(Value::Date(_)) => "datetime",
        Some(Value::Bool(_)) => "bool",
        _ => "string",
    }
}

struct CaseDocument<'a> {
    model: &'a Model,
    part: Part<'a>,
}

/// Dónde va la escritura dentro del documento: solo lo que lleva celdas se recorre a mano.
enum Part<'a> {
    Root(&'a Json),
    Tables(&'a Json),
    Table(&'a str, &'a Json),
    Columns(&'a str, &'a Json),
    Column(&'a [Value], &'a Json),
    Cells(&'a [Value]),
    Plain(&'a Json),
}

impl serde::Serialize for CaseDocument<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        let at = |part| CaseDocument { model: self.model, part };
        match self.part {
            Part::Root(Json::Object(map)) | Part::Tables(Json::Object(map)) | Part::Table(_, Json::Object(map)) | Part::Column(_, Json::Object(map)) => {
                let mut out = serializer.serialize_map(Some(map.len()))?;
                for (key, value) in map {
                    let part = match self.part {
                        Part::Root(_) if key == "tables" => Part::Tables(value),
                        Part::Tables(_) => Part::Table(key, value),
                        Part::Table(table, _) if key == "columns" => Part::Columns(table, value),
                        Part::Column(cells, _) if key == "values" => Part::Cells(cells),
                        _ => Part::Plain(value),
                    };
                    out.serialize_entry(key, &at(part))?;
                }
                out.end()
            }
            Part::Columns(table, Json::Array(columns)) => {
                // con dos tablas del mismo nombre, el esqueleto se quedó con la última
                let cells = self.model.tables.iter().rev().find(|t| t.name == table).map(|t| &t.cols);
                let mut out = serializer.serialize_seq(Some(columns.len()))?;
                for (i, column) in columns.iter().enumerate() {
                    let cells = cells.and_then(|c| c.get(i)).ok_or_else(|| serde::ser::Error::custom("columna sin datos"))?;
                    out.serialize_element(&at(Part::Column(&cells.1, column)))?;
                }
                out.end()
            }
            Part::Cells(cells) => {
                let mut dates: HashMap<i64, String> = HashMap::new();
                let mut out = serializer.serialize_seq(Some(cells.len()))?;
                for cell in cells {
                    match cell {
                        Value::Date(d) => out.serialize_element(&serde_json::json!({ "date": dates.entry(*d).or_insert_with(|| iso(*d)) }))?,
                        other => out.serialize_element(&value_json(other))?,
                    }
                }
                out.end()
            }
            Part::Root(value) | Part::Tables(value) | Part::Table(_, value) | Part::Columns(_, value) | Part::Column(_, value) | Part::Plain(value) => value.serialize(serializer),
        }
    }
}

impl Ctx {
    /// Slicer-style filter: keep rows of `table` whose `col` is one of `values`.
    pub fn with_filter(&self, table: &str, col: &str, values: &[Value]) -> Ctx {
        let mut c = self.clone();
        c.touch();
        c.filters.insert((table.to_lowercase(), col.to_lowercase()), Rc::new(values.iter().map(|v| v.key()).collect()));
        c
    }
}

impl Model {
    pub fn eval_expr(&self, src: &str, home: &str, ctx: &Ctx) -> R<Value> {
        let e = parse(src).map_err(|e| Unsupported(format!("#{e}")))?;
        self.eval(&e, ctx, home, &HashMap::new())
    }

    /// Drop caches after the model changed (tables, relationships, measures).
    pub fn set_user_hierarchies(&mut self, h: &Json) {
        let m = info::meta_from_user_hierarchies(h);
        if !m.is_object() && self.info_meta["_user"] != true {
            return;
        }
        self.info_meta["_user"] = Json::Bool(true);
        for key in ["HIERARCHIES", "LEVELS"] {
            self.info_meta[key] = m[key].as_array().cloned().map_or_else(|| Json::Array(vec![]), Json::Array);
        }
    }

    pub fn set_roles(&mut self, roles: &Json) {
        self.role_defs = roles.clone();
    }
    pub fn invalidate(&self) {
        self.masks.borrow_mut().clear();
        self.rel_maps.borrow_mut().clear();
        self.orphans.borrow_mut().clear();
        self.dicts.borrow_mut().clear();
        self.row_hashes.borrow_mut().clear();
        self.date_keys.borrow_mut().clear();
        self.paths.borrow_mut().clear();
        self.parsed.borrow_mut().clear();
    }

    pub fn set_table(&mut self, name: &str, mut cols: Vec<(String, Vec<Value>)>) {
        cols.iter_mut().for_each(|c| share_text(&mut c.1));
        self.tables.retain(|t| !t.name.eq_ignore_ascii_case(name));
        self.tables.push(Table { name: name.to_string(), cols });
        self.invalidate();
    }

    /// Create or replace a calculation group: its table has one row per item (the name column plus a hidden `Ordinal`, the sort column),
    /// `items` = (name, DAX expression, optional DAX expression of the dynamic format string) in display order.
    pub fn set_calc_group(&mut self, table: &str, col: &str, prec: i64, items: Vec<(String, String, Option<String>)>) {
        self.calc_groups.retain(|g| !g.table.eq_ignore_ascii_case(table));
        let names: Vec<Value> = items.iter().map(|i| Value::Str(i.0.clone().into())).collect();
        let ords: Vec<Value> = (0..items.len()).map(|k| Value::Num(k as f64)).collect();
        let fmts = items.iter().filter_map(|i| i.2.clone().filter(|f| !f.trim().is_empty()).map(|f| (i.0.clone(), f))).collect();
        self.calc_groups.push(CalcGroup { table: table.to_string(), col: col.to_string(), prec, items: items.into_iter().map(|i| (i.0, i.1)).collect(), fmts });
        self.set_table(table, vec![(col.to_string(), names), ("Ordinal".to_string(), ords)]);
    }

    pub fn remove_table(&mut self, name: &str) {
        self.calc_groups.retain(|g| !g.table.eq_ignore_ascii_case(name));
        self.tables.retain(|t| !t.name.eq_ignore_ascii_case(name));
        self.rels.retain(|r| !r.from.0.eq_ignore_ascii_case(name) && !r.to.0.eq_ignore_ascii_case(name));
        self.invalidate();
    }

    pub fn add_relationship(&mut self, from: (String, String), to: (String, String)) -> R<()> {
        for (t, c) in [&from, &to] {
            if self.table(t)?.col(c).is_none() {
                return unsupported(format!("column {t}[{c}]"));
            }
        }
        self.rels.retain(|r| !(r.from.0.eq_ignore_ascii_case(&from.0) && r.from.1.eq_ignore_ascii_case(&from.1) && r.to.0.eq_ignore_ascii_case(&to.0) && r.to.1.eq_ignore_ascii_case(&to.1)));
        self.rels.push(Rel { from, to, active: true, both: false });
        self.invalidate();
        Ok(())
    }

    pub fn remove_relationship(&mut self, i: usize) {
        if i < self.rels.len() {
            self.rels.remove(i);
            self.invalidate();
        }
    }

    pub fn set_measure(&mut self, name: &str, home: &str, expr: &str) {
        self.measures.insert(name.to_lowercase(), (home.to_string(), expr.to_string()));
        self.measure_names.insert(name.to_lowercase(), name.to_string());
        self.invalidate();
    }

    pub fn remove_measure(&mut self, name: &str) {
        self.measures.remove(&name.to_lowercase());
        self.measure_names.remove(&name.to_lowercase());
        self.invalidate();
    }

    /// Measures sorted by name: (name, home table, expression).
    pub fn measure_list(&self) -> Vec<(String, String, String)> {
        let mut v: Vec<_> = self.measures.iter().map(|(k, (h, e))| (self.measure_names.get(k).cloned().unwrap_or_else(|| k.clone()), h.clone(), e.clone())).collect();
        v.sort_by_key(|m| m.0.to_lowercase());
        v
    }

    /// Serialize in the same shape `from_case` reads.
    pub fn to_case(&self) -> Json {
        self.case(true)
    }

    /// `to_case` con `values` en nulo: las celdas las escribe después `case_document` sin montarlas en memoria.
    pub fn case_skeleton(&self) -> Json {
        self.case(false)
    }

    /// Un documento hecho a partir de `case_skeleton`, que al escribirse toma las celdas de las columnas del modelo.
    pub fn case_document<'a>(&'a self, skeleton: &'a Json) -> impl serde::Serialize + 'a {
        CaseDocument { model: self, part: Part::Root(skeleton) }
    }

    fn case(&self, values: bool) -> Json {
        let tables: serde_json::Map<String, Json> = self
            .tables
            .iter()
            .map(|t| {
                let cols: Vec<Json> = t.cols.iter().map(|(n, v)| serde_json::json!({ "name": n, "dtype": dtype(v), "values": if values { Json::Array(case_cells(v)) } else { Json::Null } })).collect();
                (t.name.clone(), serde_json::json!({ "columns": cols }))
            })
            .collect();
        let rels: Vec<Json> = self.rels.iter().map(|r| serde_json::json!({ "from": [r.from.0, r.from.1], "to": [r.to.0, r.to.1], "active": r.active, "both": r.both })).collect();
        let measures: serde_json::Map<String, Json> = self.measure_list().into_iter().map(|(n, h, e)| (n, serde_json::json!({ "home": h, "expression": e }))).collect();
        let groups: serde_json::Map<String, Json> = self
            .calc_groups
            .iter()
            .map(|g| {
                let items: serde_json::Map<String, Json> = g.items.iter().enumerate().map(|(i, (n, e))| (n.clone(), match g.fmts.get(n) { Some(f) => serde_json::json!({ "ord": i, "expr": e, "fmt": f }), None => serde_json::json!({ "ord": i, "expr": e }) })).collect();
                (g.table.clone(), serde_json::json!({ "col": g.col, "prec": g.prec, "items": items }))
            })
            .collect();
        let mut case = serde_json::json!({ "tables": tables, "relationships": rels, "measures": measures, "calc_groups": groups });
        if self.info_meta.is_object() {
            case["info_meta"] = self.info_meta.clone();
        }
        if self.role_defs.is_array() {
            case["meta"]["roles"] = self.role_defs.clone();
        }
        case
    }

    /// When every result is a SUM over one fact table, combinations without
    /// fact rows cannot survive the visual's all-blank suppression.
    fn visual_sum_combos(&self, groups: &[(String, String)], parsed: &[Expr], ctx: &Ctx) -> R<Option<Vec<Vec<Value>>>> {
        if parsed.is_empty() || !self.calc_groups.is_empty() {
            return Ok(None);
        }
        let mut source: Option<String> = None;
        for expr in parsed {
            let measure;
            let expr = if let Expr::Bracket(name) = expr {
                let Some((_, formula)) = self.measures.get(&name.to_lowercase()) else { return Ok(None) };
                measure = self.parsed(formula)?;
                measure.as_ref()
            } else {
                expr
            };
            let Expr::Call { name, args } = expr else { return Ok(None) };
            let [Expr::Column { table, col, level: None }] = args.as_slice() else { return Ok(None) };
            if !name.eq_ignore_ascii_case("SUM") || source.as_deref().is_some_and(|s| !s.eq_ignore_ascii_case(table)) {
                return Ok(None);
            }
            if self.table(table)?.col(col).is_none() {
                return Ok(None);
            }
            source = Some(table.clone());
        }
        let Some(source) = source else { return Ok(None) };
        let fact = self.table(&source)?;
        let dimensions: HashSet<_> = groups.iter().map(|(t, _)| t.to_lowercase())
            .filter(|t| !t.eq_ignore_ascii_case(&fact.name)).collect();
        if dimensions.is_empty() {
            return Ok(None);
        }
        for dim in dimensions {
            let mut incoming = self.rels.iter().filter(|r| r.active && r.to.0.eq_ignore_ascii_case(&dim));
            let Some(rel) = incoming.next() else { return Ok(None) };
            if !rel.from.0.eq_ignore_ascii_case(&fact.name) || incoming.next().is_some()
                || self.rels.iter().any(|r| r.active && r.from.0.eq_ignore_ascii_case(&dim))
            {
                return Ok(None);
            }
            let Some(keys) = self.table(&dim)?.col(&rel.to.1) else { return Ok(None) };
            if keys.iter().map(|v| self.join_key(v.key(), true)).collect::<HashSet<_>>().len() != keys.len() {
                return Ok(None);
            }
        }
        for (t, c) in groups {
            if self.table(t)?.col(c).is_none() {
                return Ok(None);
            }
        }
        let fields: Vec<_> = groups.iter().map(|(t, c)| Expr::Column { table: t.clone(), col: c.clone(), level: None }).collect();
        let mut seen = HashSet::new();
        let mut combos = Vec::new();
        let mut collect = |row| -> R<()> {
            eval_checkpoint()?;
            let values = fields.iter().map(|field| self.group_value(&fact.name, row, field, ctx)).collect::<R<Vec<_>>>()?;
            if seen.insert(values.iter().map(Value::key).collect::<Vec<_>>()) {
                if combos.len() == more::MAX_COMBOS {
                    return more::too_many_group_combos();
                }
                combos.push(values);
            }
            Ok(())
        };
        match self.rows_in(&fact.name, ctx)? {
            Some(rows) => rows.iter().try_for_each(|&row| collect(row as usize))?,
            None => (0..fact.rows()).try_for_each(&mut collect)?,
        }
        Ok(Some(combos))
    }

    /// Visual query: distinct group combinations that exist under the filters, measures per combination,
    /// rows with every measure blank removed (SUMMARIZECOLUMNS behavior), sorted and limited.
    pub fn query(&self, q: &Query) -> R<QueryResult> {
        let mut base = Ctx::default();
        if !q.filters.is_empty() {
            base.touch();
        }
        // Slicers, filter panes and cross-selection may all constrain the same field.
        for (t, c, vals) in &q.filters {
            let field = (self.table(t)?.name.to_lowercase(), c.to_lowercase());
            let allowed: HashSet<Key> = vals.iter().map(Value::key).collect();
            base.filters.entry(field).and_modify(|existing| {
                *existing = Rc::new(existing.intersection(&allowed).cloned().collect());
            }).or_insert_with(|| Rc::new(allowed));
        }
        let parsed: Vec<Expr> = q.measures.iter().map(|(_, src, _)| parse(src).map_err(|e| Unsupported(format!("#{e}")))).collect::<R<_>>()?;
        // candidate combinations
        let combos = if q.groups.is_empty() {
            vec![vec![]]
        } else {
            self.group_combos_or(&q.groups, &base, || self.visual_sum_combos(&q.groups, &parsed, &base))?
        };
        let homed: Vec<(&Expr, &str)> = parsed.iter().zip(&q.measures).map(|(e, (_, _, home))| (e, home.as_str())).collect();
        let mut scanned = self.group_scan(&q.groups, &homed, &combos, &base)?.map(Vec::into_iter);
        let mut rows = vec![];
        for combo in combos {
            let mut row = combo;
            if let Some(values) = scanned.as_mut().and_then(Iterator::next) {
                eval_checkpoint()?;
                row.extend(values);
            } else {
                let mut ctx = base.clone();
                for ((t, c), v) in q.groups.iter().zip(&row) {
                    ctx = ctx.grouped(&self.table(t)?.name, c, v);
                }
                for (e, home) in &homed {
                    row.push(self.eval(e, &ctx, home, &HashMap::new())?);
                }
            }
            if q.measures.is_empty() || row[q.groups.len()..].iter().any(|v| *v != Value::Blank) {
                rows.push(row);
            }
        }
        // "Sort by column": a group column orders by the value of its sort column (first row per distinct value)
        let mut skeys: Vec<Option<HashMap<Key, Value>>> = vec![];
        for (t, c) in &q.groups {
            let mut m = None;
            if let Some((st, sc)) = self.sort_by.get(&(t.to_lowercase(), c.to_lowercase())) {
                if let (Ok(tab), true) = (self.table(t), st.eq_ignore_ascii_case(t)) {
                    if let (Some(a), Some(b)) = (tab.col(c), tab.col(sc)) {
                        let mut h: HashMap<Key, Value> = HashMap::new();
                        for (x, y) in a.iter().zip(b) {
                            h.entry(x.key()).or_insert_with(|| y.clone());
                        }
                        m = Some(h);
                    }
                }
            }
            skeys.push(m);
        }
        let cmp_col = |i: usize, x: &Value, y: &Value| -> std::cmp::Ordering {
            if let Some(Some(h)) = skeys.get(i) {
                if let (Some(a), Some(b)) = (h.get(&x.key()), h.get(&y.key())) {
                    let o = self.cmp_values(a, b);
                    if o != std::cmp::Ordering::Equal {
                        return o;
                    }
                }
            }
            self.cmp_values(x, y)
        };
        match q.order {
            Some((k, desc)) => rows.sort_by(|a, b| {
                let k = k.min(a.len().saturating_sub(1));
                let o = cmp_col(k, &a[k], &b[k.min(b.len().saturating_sub(1))]);
                // Desktop desempata por el nombre de los grupos, ascendente (notes/68 R119 y R93)
                let by_name = || (0..q.groups.len()).filter(|&i| i != k).map(|i| self.cmp_values(&a[i], &b[i])).find(|o| *o != std::cmp::Ordering::Equal).unwrap_or(std::cmp::Ordering::Equal);
                if desc { o.reverse() } else { o }.then_with(by_name)
            }),
            None => rows.sort_by(|a, b| a.iter().zip(b).enumerate().map(|(i, (x, y))| cmp_col(i, x, y)).find(|o| *o != std::cmp::Ordering::Equal).unwrap_or(std::cmp::Ordering::Equal)),
        }
        let truncated = if q.limit > 0 && rows.len() > q.limit { rows.len() - q.limit } else { 0 };
        if q.limit > 0 {
            rows.truncate(q.limit);
        }
        let mut columns: Vec<String> = q.groups.iter().map(|(_, c)| c.clone()).collect();
        columns.extend(q.measures.iter().map(|m| m.0.clone()));
        // dynamic format strings: only for a plain measure reference under an applied calculation item that defines one
        let mut fmts = vec![];
        if self.calc_groups.iter().any(|g| !g.fmts.is_empty()) {
            let names: Vec<Option<&str>> = parsed.iter().map(|e| if let Expr::Bracket(n) = e { Some(n.as_str()) } else { None }).collect();
            for row in &rows {
                let mut ctx = base.clone();
                for ((t, c), v) in q.groups.iter().zip(row) {
                    ctx = ctx.grouped(&self.table(t)?.name, c, v);
                }
                let mut out = vec![];
                for nm in &names {
                    out.push(match nm.filter(|n| self.measures.contains_key(&n.to_lowercase())) { Some(n) => self.dynamic_format(n, &ctx).unwrap_or(None), None => None });
                }
                fmts.push(out);
            }
            if fmts.iter().all(|r| r.iter().all(|f| f.is_none())) {
                fmts.clear();
            }
        }
        Ok(QueryResult { columns, rows, truncated, fmts })
    }
}

/// One `EVALUATE` result: engine-style column names (`Table[Column]` or `[name]`) and rows.
#[derive(Debug)]
pub struct DaxResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Model {
    /// Adds (or replaces) a model table from a table expression; returns the table it replaced.
    fn define_table(&mut self, name: &str, expr: &Expr) -> R<Option<Table>> {
        let (cols, rows) = self.to_virt(self.table_expr(expr, &Ctx::default(), "", &HashMap::new())?)?;
        let data: Vec<(String, Vec<Value>)> = cols.iter().enumerate().map(|(i, c)| (c.0.clone(), rows.iter().map(|r| r[i].clone()).collect())).collect();
        let old = self.tables.iter().position(|t| t.name.eq_ignore_ascii_case(name)).map(|i| self.tables.remove(i));
        self.tables.push(Table { name: name.to_string(), cols: data });
        self.invalidate();
        Ok(old)
    }

    /// Run a DAX query (`DEFINE` + `EVALUATE ... ORDER BY ... START AT ...`). Temporary measures defined in the query are removed afterwards.
    pub fn run_dax(&mut self, src: &str) -> R<Vec<DaxResult>> {
        let q = dax_parser::parse_query(src).map_err(|e| Unsupported(format!("#{e}")))?;
        let mut query_bindings = udf::QueryBindings::default();
        let mut vars = Vec::new();
        for define in &q.defines {
            match define {
                dax_parser::Define::Var { name, expr } => vars.push((name.to_lowercase(), expr)),
                dax_parser::Define::Function { name, expr: Expr::Lambda { params, .. } } => {
                    udf::validate_signature(params)?;
                    query_bindings.visible.insert(name.to_lowercase(), vars.len());
                }
                _ => {}
            }
        }
        // a DEFINE MEASURE that calls EXTERNALMEASURE fails when it is defined (a persisted one fails when evaluated, see Model::measure)
        if q.defines.iter().any(|d| matches!(d, dax_parser::Define::Measure { expr, .. } if dx::calls_externalmeasure(expr))) {
            return dax_err(dx::EXTERNALMEASURE_UNRESOLVED);
        }
        let saved: Vec<(String, Option<((String, String), Option<String>)>)> = q
            .defines
            .iter()
            .filter_map(|d| if let dax_parser::Define::Measure { name, .. } = d { Some(name.to_lowercase()) } else { None })
            .map(|k| (k.clone(), self.measures.get(&k).cloned().map(|m| (m, self.measure_names.get(&k).cloned()))))
            .collect();
        for d in &q.defines {
            if let dax_parser::Define::Measure { table, name, expr } = d {
                self.measures.insert(name.to_lowercase(), (table.clone(), expr.to_string()));
                self.measure_names.insert(name.to_lowercase(), name.clone());
            }
        }
        // los diccionarios e indices salen de los datos: solo se rehacen si la consulta define tablas
        let new_tables = q.defines.iter().any(|d| matches!(d, dax_parser::Define::Table { .. }));
        if new_tables { self.invalidate() } else { self.masks.borrow_mut().clear() }
        // DEFINE FUNCTION: query-scoped user-defined functions (notes/44), saved and restored like measures
        let saved_fns: Vec<(String, Option<(Vec<dax_parser::Parameter>, Expr)>)> = q
            .defines
            .iter()
            .filter_map(|d| if let dax_parser::Define::Function { name, .. } = d { Some(name.to_lowercase()) } else { None })
            .map(|k| (k.clone(), self.udfs.borrow().get(&k).cloned()))
            .collect();
        for d in &q.defines {
            if let dax_parser::Define::Function { name, expr } = d {
                if let Expr::Lambda { params, body } = expr {
                    self.udfs.borrow_mut().insert(name.to_lowercase(), (params.clone(), (**body).clone()));
                }
            }
        }
        // DEFINE TABLE t = <table expr>: a query-scoped model table (so t[col] works as a column reference)
        let mut added: Vec<(String, Option<Table>)> = vec![];
        let mut define_err = None;
        for d in &q.defines {
            if let dax_parser::Define::Table { name, expr } = d {
                match self.define_table(name, expr) {
                    Ok(old) => {
                        self.query_tables.insert(name.to_lowercase());
                        added.push((name.clone(), old));
                    }
                    Err(e) => {
                        define_err = Some(e);
                        break;
                    }
                }
            }
        }
        let out = if let Some(e) = define_err { Err(e) } else { (|| {
            let mut results = vec![];
            for ev in &q.evaluates {
                let mut ctx = Ctx::default();
                let mut scalar_vars = HashMap::new();
                if !query_bindings.visible.is_empty() && !vars.is_empty() {
                    ctx.query_bindings = Some(Rc::new(query_bindings.clone()));
                }
                for (name, expr) in &vars {
                    let value = if self.is_table_expr(expr, &ctx) {
                        let table = Rc::new(self.table_expr(expr, &ctx, "", &scalar_vars)?);
                        ctx.tvars.insert(name.clone(), Rc::clone(&table));
                        udf::QueryValue::Table(table)
                    } else {
                        let value = self.eval(expr, &ctx, "", &scalar_vars)?;
                        scalar_vars.insert(name.clone(), value.clone());
                        udf::QueryValue::Scalar(value)
                    };
                    if let Some(bindings) = &mut ctx.query_bindings {
                        Rc::make_mut(bindings).values.push((name.clone(), value));
                    }
                }
                let (cols, mut rows) = self.to_virt(self.table_expr(&ev.expr, &ctx, "", &scalar_vars)?)?;
                let names: Vec<String> = cols
                    .iter()
                    .map(|(n, lin)| match lin {
                        // a renamed column (SELECTCOLUMNS "p", T[c]) is shown as [p]; the table name stays only for its own column name
                        Some((t, c)) if c.eq_ignore_ascii_case(n) => format!("{}[{}]", self.table(t).map_or_else(|_| t.clone(), |tb| tb.name.clone()), n),
                        _ => format!("[{n}]"),
                    })
                    .collect();
                if !ev.order_by.is_empty() {
                    let src = tables::Tbl::Virt { cols: cols.clone(), rows: rows.clone() };
                    let mut keys: Vec<Vec<Value>> = vec![];
                    self.each_row(&src, &Ctx::default(), |_, c| {
                        keys.push(ev.order_by.iter().map(|(e, _)| self.eval(e, c, "", &HashMap::new())).collect::<R<Vec<_>>>()?);
                        Ok(())
                    })?;
                    let mut idx: Vec<usize> = (0..rows.len()).collect();
                    idx.sort_by(|&a, &b| {
                        for (k, (_, desc)) in ev.order_by.iter().enumerate() {
                            let o = self.cmp_values(&keys[a][k], &keys[b][k]);
                            let o = if *desc { o.reverse() } else { o };
                            if o != std::cmp::Ordering::Equal {
                                return o;
                            }
                        }
                        std::cmp::Ordering::Equal
                    });
                    let start: Vec<Value> = ev.start_at.iter().map(|e| self.eval(e, &Ctx::default(), "", &HashMap::new())).collect::<R<_>>()?;
                    let keep: Vec<usize> = idx
                        .into_iter()
                        .filter(|&i| {
                            if start.is_empty() {
                                return true;
                            }
                            for (k, v) in start.iter().enumerate() {
                                let o = self.cmp_values(&keys[i][k], v);
                                let o = if ev.order_by[k].1 { o.reverse() } else { o };
                                if o != std::cmp::Ordering::Equal {
                                    return o == std::cmp::Ordering::Greater;
                                }
                            }
                            true
                        })
                        .collect();
                    rows = keep.into_iter().map(|i| rows[i].clone()).collect();
                }
                results.push(DaxResult { columns: names, rows });
            }
            Ok(results)
        })() };
        for (name, old) in added.into_iter().rev() {
            self.query_tables.remove(&name.to_lowercase());
            self.tables.retain(|t| !t.name.eq_ignore_ascii_case(&name));
            if let Some(t) = old {
                self.tables.push(t);
            }
        }
        // restore the model's own measures
        for (k, prev) in saved {
            match prev {
                Some((m, n)) => {
                    self.measures.insert(k.clone(), m);
                    match n { Some(n) => { self.measure_names.insert(k, n); } None => { self.measure_names.remove(&k); } }
                }
                None => {
                    self.measures.remove(&k);
                    self.measure_names.remove(&k);
                }
            }
        }
        for (k, prev) in saved_fns {
            match prev {
                Some(u) => {
                    self.udfs.borrow_mut().insert(k, u);
                }
                None => {
                    self.udfs.borrow_mut().remove(&k);
                }
            }
        }
        if new_tables { self.invalidate() } else { self.masks.borrow_mut().clear() }
        out
    }
}

/// Textos de una columna, para que los iguales apunten a la misma copia. Si casi todos son distintos
/// (un identificador), deja de buscar: costaría más de lo que ahorra.
#[derive(Default)]
pub struct SharedText {
    seen: std::collections::HashSet<std::sync::Arc<str>>,
    texts: usize,
}

impl SharedText {
    pub fn get(&mut self, text: &str) -> std::sync::Arc<str> {
        const SAMPLE: usize = 20_000;
        self.texts += 1;
        if let Some(first) = self.seen.get(text) {
            return first.clone();
        }
        let new: std::sync::Arc<str> = text.into();
        if self.texts <= SAMPLE || self.seen.len() * 2 < self.texts {
            self.seen.insert(new.clone());
        }
        new
    }
}

/// `SharedText` sobre una columna ya creada.
pub fn share_text(column: &mut [Value]) {
    let mut shared = SharedText::default();
    for value in column {
        if let Value::Str(s) = value {
            *s = shared.get(s);
        }
    }
}

#[cfg(test)]
mod share_text_tests {
    use super::*;

    #[test]
    fn equal_texts_end_up_sharing_one_copy_and_keep_their_value() {
        let mut column: Vec<Value> = ["Sur", "Norte", "Sur", "sur"].iter().map(|s| Value::Str((*s).into())).collect();
        column.push(Value::Blank);
        share_text(&mut column);
        let text = |v: &Value| match v { Value::Str(s) => s.clone(), _ => panic!("{v:?}") };
        assert!(std::sync::Arc::ptr_eq(&text(&column[0]), &text(&column[2])));
        assert_eq!(column.iter().take(4).map(|v| text(v).to_string()).collect::<Vec<_>>(), ["Sur", "Norte", "Sur", "sur"]);
        assert!(matches!(column[4], Value::Blank));
    }
}
