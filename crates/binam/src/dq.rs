//! DirectQuery visual execution. Retrieved rows live only in the temporary DAX model and optional in-memory cache.

use crate::{exact_i64, filter_i64, m_cell, App, Json, Model, Query, Value};
use pq_m::{CompareOp, DqRequest, DqSource, Limits, OutboundCancel, Pred, SqlParam};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const ROLE_ERROR: &str =
    "DQ032 Los roles de seguridad no se admiten en tablas DirectQuery.";
const TIMEOUT: u64 = 30;
const MAX_TTL: u64 = 300;
type Columns = Vec<(String, Vec<Value>)>;

thread_local! {
    static REQUEST_CANCEL: RefCell<Option<OutboundCancel>> = const { RefCell::new(None) };
}

pub(crate) fn with_request_cancel<T>(cancel: OutboundCancel, run: impl FnOnce() -> T) -> T {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            REQUEST_CANCEL.with(|slot| slot.take());
        }
    }
    REQUEST_CANCEL.with(|slot| slot.replace(Some(cancel)));
    let _clear = Clear;
    run()
}

pub(crate) fn request_cancel() -> OutboundCancel {
    REQUEST_CANCEL.with(|slot| slot.borrow().clone().unwrap_or_default())
}

fn table_names(meta: &Json) -> HashSet<String> {
    partitions(meta).map(|(t, _)| t.to_lowercase()).collect()
}

pub(crate) fn check_expression(app: &App, source: &str, home: &str) -> Result<(), String> {
    let tables = table_names(&app.meta);
    if tables.is_empty() {
        return Ok(());
    }
    let q = Query {
        measures: vec![(String::new(), source.into(), home.into())],
        ..Default::default()
    };
    if !dax_eval::needs(&app.model, &q, &tables).is_ok_and(|n| n.is_empty()) {
        return Err("DQ030 La expresión depende de DirectQuery o no se pudo analizar.".into());
    }
    Ok(())
}

pub(crate) fn check_dax(app: &App, source: &str) -> Result<(), String> {
    if partitions(&app.meta).next().is_none() {
        return Ok(());
    }
    use dax_parser::Define;
    let query = dax_parser::parse_query(source).map_err(|e| e.to_string())?;
    for definition in query.defines {
        let (expr, home) = match definition {
            Define::Measure { table, expr, .. } | Define::Column { table, expr, .. } => {
                (expr, table)
            }
            Define::Table { expr, .. } | Define::Var { expr, .. } | Define::Function { expr, .. } => (expr, String::new()),
        };
        check_expression(app, &expr.to_string(), &home)?;
    }
    for evaluation in query.evaluates {
        check_expression(app, &evaluation.expr.to_string(), "")?;
        for expr in evaluation
            .order_by
            .into_iter()
            .map(|(e, _)| e)
            .chain(evaluation.start_at)
        {
            check_expression(app, &expr.to_string(), "")?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Runtime {
    confirmed: BTreeSet<String>,
    ttl: Cell<u64>,
    cache: RefCell<Option<Cached>>,
}

struct Cached {
    key: String,
    at: Instant,
    columns: Arc<Columns>,
}

impl Runtime {
    pub(crate) fn reset_project(&mut self) {
        self.confirmed.clear();
        self.clear_cache();
    }

    pub(crate) fn clear_cache(&self) {
        self.cache.take();
    }

    pub(crate) fn set_ttl(&self, ttl: u64) {
        if self.ttl.replace(ttl) != ttl {
            self.clear_cache();
        }
    }

    fn get(&self, key: &str) -> Option<Arc<Columns>> {
        let ttl = Duration::from_secs(self.ttl.get());
        if ttl.is_zero() {
            return None;
        }
        let mut cache = self.cache.borrow_mut();
        if cache.as_ref().is_some_and(|c| c.at.elapsed() >= ttl) {
            *cache = None;
        }
        cache
            .as_ref()
            .filter(|c| c.key == key)
            .map(|c| Arc::clone(&c.columns))
    }

    fn insert(&self, key: String, columns: Arc<Columns>) {
        if self.ttl.get() != 0 {
            self.cache.replace(Some(Cached {
                key,
                at: Instant::now(),
                columns,
            }));
        }
    }
}

pub(crate) fn settings(ttl: u64) -> Json {
    let limits = Limits::directquery();
    json!({"ok": true, "dq_cache_ttl_secs": ttl, "limits": {
        "rows": limits.rows, "cells": limits.cells, "bytes": limits.bytes,
        "columns": 1024, "timeout_secs": TIMEOUT
    }})
}

pub(crate) fn load_ttl() -> u64 {
    std::env::var_os("APPDATA")
        .and_then(|dir| {
            std::fs::read(
                std::path::PathBuf::from(dir)
                    .join("Binam Data")
                    .join("settings.json"),
            )
            .ok()
        })
        .and_then(|bytes| serde_json::from_slice::<Json>(&bytes).ok())
        .and_then(|settings| settings["dq_cache_ttl_secs"].as_u64())
        .filter(|ttl| *ttl <= MAX_TTL)
        .unwrap_or_default()
}

pub(crate) fn settings_route(
    app: &App,
    network: &crate::network::NetworkSettings,
    method: &str,
    body: &[u8],
) -> crate::Resp {
    match method {
        "GET" => {}
        "PUT" => {
            let ttl = serde_json::from_slice::<Json>(body)
                .ok()
                .and_then(|v| v["dq_cache_ttl_secs"].as_u64())
                .filter(|n| *n <= MAX_TTL);
            let Some(ttl) = ttl else {
                return crate::fail(400, "dq_cache_ttl_secs debe ser un entero entre 0 y 300.");
            };
            if network
                .write(|v| v["dq_cache_ttl_secs"] = json!(ttl))
                .is_err()
            {
                return crate::fail(500, "No se pudieron guardar los ajustes de DirectQuery.");
            }
            app.dq.set_ttl(ttl);
        }
        _ => return crate::fail(405, "Método no admitido."),
    }
    crate::ok(status(app))
}

fn partitions(meta: &Json) -> impl Iterator<Item = (&String, &Json)> {
    meta["storage"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| {
            v["mode"]
                .as_str()
                .is_some_and(|m| m.eq_ignore_ascii_case("directQuery"))
        })
}

pub(crate) fn is_table(meta: &Json, name: &str) -> bool {
    partitions(meta).any(|(t, _)| t.eq_ignore_ascii_case(name))
}

pub(crate) fn m_preview(app: &App, mut request: Json) -> Result<Json, String> {
    if !request.is_object() || partitions(&app.meta).next().is_none() {
        return Ok(request);
    }
    let source = request["m"].as_str().unwrap_or("").trim();
    if request["storage"]
        .as_str()
        .is_some_and(|mode| mode.eq_ignore_ascii_case("directQuery"))
        || request["name"]
            .as_str()
            .is_some_and(|t| is_table(&app.meta, t))
        || partitions(&app.meta).any(|(_, p)| {
            p["source"]
                .as_str()
                .is_some_and(|m| !source.is_empty() && m.trim() == source)
        })
    {
        return Err("DQ010 Los datos DirectQuery solo se recuperan al consultar un visual.".into());
    }
    if let Some(queries) = request["queries"].as_array_mut() {
        queries.retain(|q| !q["name"].as_str().is_some_and(|t| is_table(&app.meta, t)));
    } else {
        request["queries"] = Json::Array(
            app.queries
                .iter()
                .filter(|(name, _)| !is_table(&app.meta, name))
                .map(|(name, m)| json!({"name": name, "m": m}))
                .collect(),
        );
    }
    Ok(request)
}

pub(crate) fn discard_rows(app: &mut App) {
    let mut discarded = false;
    for table in &mut app.model.tables {
        if is_table(&app.meta, &table.name)
            && table.cols.iter().any(|(_, values)| !values.is_empty())
        {
            for (_, values) in &mut table.cols {
                *values = Vec::new();
            }
            discarded = true;
        }
    }
    if discarded {
        app.model.invalidate();
    }
}

pub(crate) fn sources(meta: &Json) -> Vec<Json> {
    partitions(meta)
        .map(|(table, partition)| {
            let origin = pq_m::recognize_partition(partition["source"].as_str().unwrap_or(""))
                .and_then(|s| s.origin())
                .ok();
            json!({"table": table, "origin": origin})
        })
        .collect()
}

pub(crate) fn status(app: &App) -> Json {
    let mut tables = sources(&app.meta);
    for table in &mut tables {
        let confirmed = table["origin"]
            .as_str()
            .is_some_and(|o| app.dq.confirmed.contains(o));
        table["confirmed"] = json!(confirmed);
        if let Some(origin) = table["origin"].as_str() {
            if !confirmed {
                table["message"] = json!(format!("El proyecto consulta {origin} en vivo al actualizar un visual. Confirma para permitirlo."));
            }
        } else {
            table["code"] = json!("DQ010");
            table["message"] =
                json!("Binam Data no traduce el origen o los pasos M de esta tabla DirectQuery.");
        }
    }
    let pending = tables
        .iter()
        .any(|t| t["origin"].is_string() && t["confirmed"] != true);
    let mut out = settings(app.dq.ttl.get());
    out["directquery"] = json!(tables);
    if pending {
        out["status"] = json!("pending_confirmation");
        out["code"] = json!("DQ070");
        out["executes_code"] = json!(false);
        out["message"] = json!(
            "El proyecto necesita confirmación para consultar su origen DirectQuery en vivo."
        );
    }
    out
}

pub(crate) fn confirm(app: &mut App, body: &Json) -> Result<Json, String> {
    let requested = body["origins"]
        .as_array()
        .ok_or("DQ070 Indica los orígenes DirectQuery que confirmas.")?;
    let expected = sources(&app.meta);
    let mut origins = BTreeSet::new();
    for origin in requested {
        let origin = origin
            .as_str()
            .filter(|o| expected.iter().any(|t| t["origin"].as_str() == Some(*o)))
            .ok_or("DQ070 El origen no corresponde al proyecto abierto.")?;
        origins.insert(origin.to_owned());
    }
    app.dq.confirmed.extend(origins);
    Ok(status(app))
}

pub(crate) fn register(
    app: &mut App,
    name: &str,
    source: &str,
    schema: &Json,
) -> Result<(), String> {
    let unsupported =
        || format!("DQ010 La tabla «{name}» usa un origen o pasos M que Binam Data no traduce.");
    let source_info = pq_m::recognize_partition(source).map_err(|_| unsupported())?;
    if app.meta["roles"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|role| {
            role["filters"]
                .as_object()
                .into_iter()
                .flatten()
                .any(|(table, _)| table.eq_ignore_ascii_case(name))
        })
    {
        return Err(ROLE_ERROR.into());
    }
    let columns: Vec<_> = if let Some(columns) = schema.as_array() {
        columns
            .iter()
            .map(|c| {
                let name = c["name"]
                    .as_str()
                    .or_else(|| c.as_str())
                    .filter(|s| !s.is_empty())
                    .ok_or("DQ010 El esquema contiene un nombre de columna inválido.")?;
                Ok((
                    name.to_owned(),
                    c["dtype"].as_str().and_then(crate::infer::ColType::from_id),
                ))
            })
            .collect::<Result<_, String>>()?
    } else {
        app.model
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .map(|t| t.cols.iter().map(|(c, _)| (c.clone(), None)).collect())
            .unwrap_or_default()
    };
    if columns.is_empty() {
        return Err(
            "DQ010 Indica las columnas del origen DirectQuery antes de crear la tabla.".into(),
        );
    }
    let mut unique = HashSet::new();
    if !columns.iter().all(|(c, _)| unique.insert(c.to_lowercase())) {
        return Err("DQ010 El esquema contiene columnas duplicadas.".into());
    }
    source_info
        .with_model_columns(columns.iter().map(|(c, _)| c.as_str()))
        .map_err(|_| unsupported())?;
    let typed = columns
        .iter()
        .filter_map(|(c, t)| t.map(|ty| (c.clone(), ty)))
        .collect::<Vec<_>>();
    app.model.set_table(
        name,
        columns.into_iter().map(|(c, _)| (c, Vec::new())).collect(),
    );
    if !typed.is_empty() {
        app.set_dtypes(name, &typed);
    }
    let mut storage = app.meta["storage"].as_object().cloned().unwrap_or_default();
    storage.retain(|table, _| !table.eq_ignore_ascii_case(name));
    storage.insert(
        name.into(),
        json!({"mode": "directQuery", "source": source}),
    );
    app.meta["storage"] = Json::Object(storage);
    app.dq.clear_cache();
    app.load.insert(name.into(), json!({"status": "directquery", "message": "Tabla DirectQuery: confirma el origen para consultar en vivo."}));
    Ok(())
}

fn parameter(value: &Value) -> Option<SqlParam> {
    Some(match value {
        Value::Str(text) => SqlParam::Text(text.clone().to_string()),
        Value::Int(n) => SqlParam::Int(*n),
        Value::Num(n) | Value::Currency(n) if n.is_finite() => SqlParam::Float(*n),
        Value::Bool(value) => SqlParam::Bool(*value),
        Value::Date(sec) => {
            let days = sec.div_euclid(86400).checked_add(719162)?;
            if !(0..=3652058).contains(&days) {
                return None;
            }
            SqlParam::DateTime2 {
                days: days as u32,
                ticks: sec.rem_euclid(86400) as u64 * 10_000_000,
            }
        }
        _ => return None,
    })
}

fn predicate(column: &str, values: &[Value]) -> Option<Pred> {
    if values.is_empty() || values.len() > 1000 {
        return None;
    }
    if values.iter().all(|v| matches!(v, Value::Blank)) {
        return Some(Pred::IsNull {
            column: column.into(),
            negated: false,
        });
    }
    let params = if values.iter().any(|v| matches!(v, Value::Int(_))) {
        values.iter().map(|v| exact_i64(v).map(SqlParam::Int)).collect::<Option<Vec<_>>>()?
    } else {
        values.iter().map(parameter).collect::<Option<Vec<_>>>()?
    };
    let kind = std::mem::discriminant(&params[0]);
    if params.iter().any(|p| std::mem::discriminant(p) != kind) {
        return None;
    }
    Some(Pred::In {
        column: column.into(),
        values: params,
        negated: false,
    })
}

fn advanced_predicates(app: &App, table: &str, column: &str, filter: &Json) -> Vec<Pred> {
    // Visual comparisons coerce strings and collapse dates to a day. Push only
    // comparisons whose typed SQL operand has the same numeric/boolean meaning.
    let Some(ty) = app.meta["cols"]
        .as_object()
        .into_iter()
        .flatten()
        .find(|(key, _)| key.eq_ignore_ascii_case(&format!("{table}[{column}]")))
        .and_then(|(_, meta)| meta["dtype"].as_str())
        .and_then(crate::infer::ColType::from_id)
    else {
        return vec![];
    };
    if filter["logic"] == "or" {
        return vec![];
    }
    filter["conds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cond| {
            let raw = &cond["value"];
            let value = match ty.legacy() {
                "number" => match filter_i64(raw).map(Value::int) {
                    Some(value @ Value::Int(_)) => parameter(&value)?,
                    _ => SqlParam::Float(raw.as_f64()?),
                },
                "bool" => SqlParam::Bool(raw.as_bool()?),
                _ => return None,
            };
            let op = match cond["op"].as_str().unwrap_or("eq") {
                "eq" => CompareOp::Eq,
                "gt" if ty.legacy() == "number" => CompareOp::Gt,
                "ge" if ty.legacy() == "number" => CompareOp::Ge,
                "lt" if ty.legacy() == "number" => CompareOp::Lt,
                "le" if ty.legacy() == "number" => CompareOp::Le,
                _ => return None,
            };
            Some(Pred::Compare {
                column: column.into(),
                op,
                value,
            })
        })
        .collect()
}

fn related_predicate(
    model: &Model,
    q: &Query,
    tables: &HashSet<String>,
    table: &str,
) -> Option<Pred> {
    let mut filters = q
        .filters
        .iter()
        .filter(|(t, _, _)| !t.eq_ignore_ascii_case(table));
    let filter = filters.next()?;
    if filters.next().is_some()
        || filter.2.is_empty()
        || filter.2.contains(&Value::Blank)
        || tables.contains(&filter.0.to_lowercase())
        || !dax_eval::push_safe(model, q, &filter.0)
    {
        return None;
    }
    let mut rels = model.rels.iter().filter(|r| {
        r.active
            && !r.both
            && r.from.0.eq_ignore_ascii_case(table)
            && r.to.0.eq_ignore_ascii_case(&filter.0)
    });
    let rel = rels.next()?;
    if rels.next().is_some() {
        return None;
    }
    let keys = model
        .query(&Query {
            groups: vec![rel.to.clone()],
            filters: vec![filter.clone()],
            limit: 1001,
            ..Default::default()
        })
        .ok()?;
    if keys.truncated != 0 {
        return None;
    }
    let values = keys
        .rows
        .into_iter()
        .filter_map(|mut row| row.pop())
        .collect::<Vec<_>>();
    if values.contains(&Value::Blank) {
        return None;
    }
    predicate(&rel.from.1, &values)
}

fn needed_columns(
    model: &Model,
    q: &Query,
    tables: &HashSet<String>,
) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let describe = |e: dax_eval::DqErr| {
        if e.code.starts_with("DQ") {
            format!("{} {}", e.code, e.message)
        } else {
            e.message
        }
    };
    match dax_eval::needs(model, q, tables) {
        Ok(needs) => Ok(needs.by_table),
        // The DAX crate has table identities only. Resolve each dependency
        // separately here so the app can distinguish tables from origins.
        Err(e) if e.code == "DQ040" => {
            let mut columns = BTreeMap::new();
            for table in tables {
                let single = HashSet::from([table.clone()]);
                columns.extend(
                    dax_eval::needs(model, q, &single)
                        .map_err(describe)?
                        .by_table,
                );
            }
            Ok(columns)
        }
        Err(e) => Err(describe(e)),
    }
}

// SQL returns a multiplicity for each projected tuple. Keeping the tuple intact
// lets the regular evaluator apply DAX filters, relationships and measure math.
fn folded_request(
    model: &Model,
    q: &Query,
    table: &str,
    request: &DqRequest,
) -> Option<(DqRequest, bool)> {
    let plan = dax_eval::fold_shape(model, q, table)?;
    let needs_input_order = q.groups.iter().any(|(t, c)| {
        model.sort_by.contains_key(&(t.to_lowercase(), c.to_lowercase()))
    }) || (!q.groups.is_empty() && q.order.is_some_and(|(column, _)| {
        q.groups.len() != 1 || column != 0
    }));
    // Imported group candidates can keep their original order when the
    // compressed fact cannot filter an imported dimension.
    if plan.aggregates.is_empty()
        || !model.calc_groups.is_empty()
        || q.groups.first().is_some_and(|first| {
            q.groups.iter().any(|g| !g.0.eq_ignore_ascii_case(&first.0))
        })
        || (plan.mode == dax_eval::FoldMode::Own && needs_input_order)
        || model.rels.iter().any(|r| r.active
            && (r.to.0.eq_ignore_ascii_case(table)
                || (r.both && r.from.0.eq_ignore_ascii_case(table))))
    {
        return None;
    }
    let requires_exact_sum = plan.aggregates.iter().any(|a| {
        matches!(a.kind, dax_eval::AggKind::Sum | dax_eval::AggKind::Average)
    });
    let mut request = request.clone();
    request.group_by = request.columns.clone();
    request.aggregates = vec![pq_m::Aggregate::CountRows];
    Some((request, requires_exact_sum))
}

fn expand_fold(
    columns: &Columns,
    exact_sum: bool,
    limits: &Limits,
    cancel: &OutboundCancel,
) -> Option<Columns> {
    let ((_, counts), fields) = columns.split_last()?;
    if fields.is_empty() {
        return None;
    }
    let counts = counts.iter().map(|v| match v {
        Value::Num(n) | Value::Currency(n) if *n >= 1.0 && *n <= limits.rows as f64 && n.fract() == 0.0 => {
            Some(*n as usize)
        }
        _ => None,
    }).collect::<Option<Vec<_>>>()?;
    let rows: usize = counts.iter().try_fold(0usize, |total, &n| {
        total.checked_add(n).filter(|&sum| sum <= limits.rows)
    })?;
    let cells = rows.checked_mul(fields.len())?;
    if cells > limits.cells || cells.checked_mul(std::mem::size_of::<Value>())? > limits.bytes {
        return None;
    }
    // SQL can coalesce strings according to its collation. Only use numeric
    // and NULL operands, and exclude zero because DAX can display its sign.
    // For SUM/AVERAGE every possible intermediate sum must be exactly
    // representable, since the grouped result may reorder input rows.
    for (_, values) in fields {
        let mut magnitude = 0u128;
        for (v, &count) in values.iter().zip(&counts) {
            match v {
                Value::Blank => {}
                Value::Num(n) | Value::Currency(n) if n.is_finite() && *n != 0.0 && (!exact_sum || n.fract() == 0.0) => {
                    if exact_sum {
                        if n.abs() > (1u64 << 53) as f64 {
                            return None;
                        }
                        magnitude += n.abs() as u128 * count as u128;
                        if magnitude > 1u128 << 53 {
                            return None;
                        }
                    }
                }
                _ => return None,
            }
        }
    }
    let flag = cancel.flag();
    fields.iter().map(|(name, values)| {
        if flag.load(Ordering::Acquire) {
            return None;
        }
        let mut expanded = Vec::with_capacity(rows);
        for (value, &count) in values.iter().zip(&counts) {
            expanded.resize(expanded.len() + count, value.clone());
        }
        Some((name.clone(), expanded))
    }).collect()
}

pub(crate) fn prepare(
    app: &App,
    model: &Model,
    q: &Query,
    cancel: &OutboundCancel,
    visual: &Json,
    push: bool,
) -> Result<Option<(Model, Json)>, String> {
    let tables = table_names(&app.meta);
    if tables.is_empty() {
        return Ok(None);
    }
    let needs = needed_columns(model, q, &tables)?;
    if needs.values().all(BTreeSet::is_empty) {
        return Ok(None);
    }
    let start = Instant::now();
    let mut requests = Vec::new();
    let mut identity = None;
    for (table, columns) in &needs {
        let (name, partition) = partitions(&app.meta)
            .find(|(t, _)| t.to_lowercase() == *table)
            .ok_or("DQ010 Tabla DirectQuery desconocida.")?;
        let schema = model
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .ok_or("DQ010 Falta el esquema de la tabla DirectQuery.")?;
        let unsupported =
            || format!("DQ010 La tabla «{name}» usa un origen o pasos M que Binam Data no traduce.");
        let source = pq_m::recognize_partition(partition["source"].as_str().unwrap_or(""))
            .and_then(|s| s.with_model_columns(schema.cols.iter().map(|(name, _)| name.as_str())))
            .map_err(|_| unsupported())?;
        let origin = source.origin().map_err(|_| unsupported())?;
        let current = (
            origin.clone(),
            source.database().to_owned(),
            source.integrated(),
        );
        if identity.as_ref().is_some_and(|first| first != &current) {
            return Err("DQ040 Este visual usa más de un origen DirectQuery.".into());
        }
        identity = Some(current);
        let mut request = DqRequest {
            columns: columns.iter().cloned().collect(),
            ..Default::default()
        };
        if push && dax_eval::push_safe(model, q, table) {
            let mut param_budget = 2098;
            for (_, name, values) in q
                .filters
                .iter()
                .filter(|(t, _, _)| t.eq_ignore_ascii_case(table))
            {
                if values.len() <= param_budget {
                    if let Some(col) = columns.iter().find(|c| c.eq_ignore_ascii_case(name)) {
                        if let Some(pred) = predicate(col, values) {
                            param_budget -= values.len();
                            request.predicates.push(pred);
                        }
                    }
                }
            }
            for filter in visual["filters"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|f| f["kind"] == "adv")
            {
                let (Some(t), Some(c)) = (filter["table"].as_str(), filter["column"].as_str())
                else {
                    continue;
                };
                if !t.eq_ignore_ascii_case(table) {
                    continue;
                }
                if let Some(col) = columns.iter().find(|name| name.eq_ignore_ascii_case(c)) {
                    let preds = advanced_predicates(app, t, col, filter);
                    if preds.len() <= param_budget {
                        param_budget -= preds.len();
                        request.predicates.extend(preds);
                    }
                }
            }
            if param_budget >= 1000 {
                if let Some(pred) = related_predicate(model, q, &tables, table) {
                    request.predicates.push(pred);
                }
            }
        }
        let (stmt, params) = pq_m::build_select(&source, &request).map_err(|_| unsupported())?;
        requests.push((name, source, origin, request, stmt, params));
    }
    let mut loaded = Vec::new();
    let mut rows = 0;
    let mut sql_count = 0;
    let mut folded = Json::Bool(false);
    let mut per_visual = HashMap::<String, Arc<Columns>>::new();
    let deduplicate = requests.len() > 1;
    for (name, source, origin, request, stmt, params) in requests {
        if !app.dq.confirmed.contains(&origin) {
            return Err(format!(
                "DQ070 Confirma para permitir consultas DirectQuery a {origin}."
            ));
        }
        let principal = (app.dq.ttl.get() != 0 && source.cached_access_allowed(&origin))
            .then(|| cache_principal(&source, &origin))
            .flatten();
        let key_for = |stmt: &str, params: &[SqlParam]| {
            principal.as_ref().map(|user| {
                format!("{origin}\0{}\0{user:?}\0{stmt}\0{params:?}", source.database())
            })
        };
        let mut limits = Limits::directquery();
        limits.cancel = Some(cancel.flag());
        let execute = |request: &DqRequest, timeout| {
            DqSource::with_cancel(cancel, || pq_m::run_with_timeout(&source, request, &limits, timeout))
                .map_err(|e| if cancel.flag().load(Ordering::Acquire) {
                    pq_m::MError::new("DQ.Cancelled", "Se canceló la consulta DirectQuery.")
                } else { e })
        };
        let describe = |e: pq_m::MError| match e.reason.as_str() {
            "DQ020" => format!("DQ020 La consulta superó el límite de filas, celdas o bytes de «{name}». Filtra el visual o agrega los datos."),
            "DQ050" => format!("DQ050 Este visual necesita datos de «{name}» y las conexiones de red están desactivadas."),
            "DQ051" => format!("DQ051 El origen «{origin}» no está aprobado en esta sesión."),
            "DQ052" => format!("DQ052 Se requieren credenciales de SQL Server para «{origin}»."),
            "DQ060" => format!("DQ060 La consulta superó el tiempo máximo de {TIMEOUT} s y se canceló."),
            "DQ.Cancelled" => "DQ.Cancelled Se canceló la consulta DirectQuery.".into(),
            _ => "DQ010 No se pudo consultar el origen DirectQuery.".into(),
        };
        let budget = Duration::from_secs(TIMEOUT);
        let mut timeout = budget;
        if !deduplicate && push && !request.columns.is_empty()
            && !visual["filters"].as_array().into_iter().flatten().any(|f| f["kind"] == "adv")
        {
            if let Some((grouped, exact_sum)) = folded_request(model, q, name, &request) {
                if let Ok((sql, args)) = pq_m::build_select(&source, &grouped) {
                    let cache_key = key_for(&sql, &args);
                    // A folded cache entry contains the compressed reply. Validate it
                    // again for each visual, as its measure shape may have changed.
                    let cached = cache_key.as_deref().and_then(|k| app.dq.get(k));
                    let compressed = if let Some(cached) = cached {
                        Some(cached)
                    } else {
                        sql_count += 1;
                        match execute(&grouped, budget) {
                            Ok(data) => {
                                let names = grouped.columns.iter().cloned()
                                    .chain(["__binam_agg1".to_owned()]);
                                read_columns(names, data).map(Arc::new)
                            }
                            // A grouping unsupported by SQL (e.g. legacy text)
                            // or too wide due to its extra count may work in level 2.
                            Err(e) if e.reason == "DataSource.Error"
                                || (e.reason == "DQ020" && !e.message.contains("row limit")) => None,
                            Err(e) => return Err(describe(e)),
                        }
                    };
                    if let Some((compressed, expanded)) = compressed.and_then(|data| {
                        expand_fold(&data, exact_sum, &limits, cancel).map(|expanded| (data, expanded))
                    }) {
                        rows = compressed.last().map_or(0, |(_, values)| values.len());
                        if sql_count != 0 {
                            if let Some(key) = cache_key {
                                app.dq.insert(key, compressed);
                            }
                        }
                        folded = json!({
                            "aggregate": "COUNT_BIG",
                            "group_by": grouped.group_by,
                        });
                        loaded.push((name.clone(), Arc::new(expanded)));
                        continue;
                    }
                    timeout = budget.saturating_sub(start.elapsed());
                    if timeout < Duration::from_secs(5) {
                        return Err(format!("DQ060 La consulta superó el tiempo máximo de {TIMEOUT} s y se canceló."));
                    }
                }
            }
        }
        let lookup = (deduplicate || principal.is_some()).then(|| format!("{stmt}\0{params:?}"));
        let cache_key = key_for(&stmt, &params);
        let cached = lookup
            .as_ref()
            .and_then(|key| per_visual.get(key).cloned())
            .or_else(|| cache_key.as_deref().and_then(|key| app.dq.get(key)));
        let columns = if let Some(cached) = cached {
            cached
        } else {
            let data = execute(&request, timeout).map_err(describe)?;
            let result = read_columns(request.columns.into_iter(), data)
                .map(Arc::new)
                .ok_or("DQ010 El origen DirectQuery devolvió un esquema inesperado.")?;
            sql_count += 1;
            if let Some(key) = cache_key {
                app.dq.insert(key, Arc::clone(&result));
            }
            result
        };
        rows += columns.first().map_or(0, |(_, values)| values.len());
        if deduplicate {
            if let Some(key) = lookup {
                per_visual
                    .entry(key)
                    .or_insert_with(|| Arc::clone(&columns));
            }
        }
        loaded.push((name.clone(), columns));
    }
    drop(per_visual);
    let loaded = loaded
        .into_iter()
        .map(|(name, columns)| {
            (
                name,
                Arc::try_unwrap(columns).unwrap_or_else(|shared| (*shared).clone()),
            )
        })
        .collect();
    Ok(Some((
        model.with_partial_tables(loaded),
        json!({
            "ms": start.elapsed().as_millis(), "rows": rows, "folded": folded, "sql_count": sql_count
        }),
    )))
}

fn read_columns(names: impl Iterator<Item = String>, data: pq_m::Table) -> Option<Columns> {
    let mut columns: Columns = names.map(|c| (c, Vec::with_capacity(data.rows.len()))).collect();
    if data.cols.len() != columns.len() || data.rows.iter().any(|r| r.len() != columns.len()) {
        return None;
    }
    for row in &data.rows {
        for ((_, values), cell) in columns.iter_mut().zip(row) {
            values.push(m_cell(cell));
        }
    }
    Some(columns)
}

// The principal is part of the in-memory lookup key. A missing or changed
// credential cannot reuse another principal's rows.
fn cache_principal(source: &DqSource, origin: &str) -> Option<(bool, String)> {
    #[cfg(windows)]
    {
        if source.integrated() {
            return Some((true, String::new()));
        }
        crate::network_credentials::read_sql(origin)?;
        crate::network_credentials::list_sql()
            .ok()?
            .into_iter()
            .find(|(stored, _)| stored == origin)
            .map(|(_, user)| (false, user))
    }
    #[cfg(not(windows))]
    {
        let _ = (source, origin);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_numeric_values_require_an_exact_sum_bound_and_valid_counts() {
        let limits = Limits::directquery();
        let cancel = OutboundCancel::default();
        let columns = |value, count| {
            vec![
                ("Amount".into(), vec![Value::Num(value)]),
                ("Count".into(), vec![Value::Num(count)]),
            ]
        };
        assert!(expand_fold(&columns(0.1, 2.0), false, &limits, &cancel).is_some());
        assert!(expand_fold(&columns(0.1, 2.0), true, &limits, &cancel).is_none());
        assert!(expand_fold(&columns((1u64 << 53) as f64, 2.0), true, &limits, &cancel).is_none());
        assert!(expand_fold(&columns(1.0, 1_000_001.0), true, &limits, &cancel).is_none());
        assert!(expand_fold(&columns(1.0, 0.5), true, &limits, &cancel).is_none());
        assert_eq!(
            expand_fold(&columns(-5.0, 2.0), true, &limits, &cancel).unwrap()[0].1,
            vec![Value::Num(-5.0); 2]
        );
    }

    #[test]
    fn cache_is_disabled_by_default_and_drops_stale_rows() {
        let runtime = Runtime::default();
        let rows = Arc::new(vec![("Amount".into(), vec![Value::Num(24.0)])]);
        runtime.insert("principal-a".into(), Arc::clone(&rows));
        assert!(runtime.get("principal-a").is_none());
        runtime.set_ttl(60);
        runtime.insert("principal-a".into(), Arc::clone(&rows));
        assert!(Arc::ptr_eq(&runtime.get("principal-a").unwrap(), &rows));
        assert!(runtime.get("principal-b").is_none());
        runtime.cache.borrow_mut().as_mut().unwrap().at -= Duration::from_secs(61);
        assert!(runtime.get("principal-a").is_none());
        assert!(runtime.cache.borrow().is_none());
    }
}
