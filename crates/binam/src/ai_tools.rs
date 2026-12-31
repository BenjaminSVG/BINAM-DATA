//! Read-only DAX tools over a private snapshot with sensitive columns removed.

use crate::{
    ai::Settings,
    App,
};
use crate::limites::{Presupuesto, DAX_MEMORY, MEMORY_MESSAGE};
use dax_eval::{value_json, CalcGroup, Ctx, Model, Rel};
use dax_parser::Expr;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

pub(crate) const NAMES: [&str; 3] = ["get_schema", "validate_dax", "run_dax"];
pub(crate) const READ_CALL_LIMIT: usize = 6;
const MAX_CELL: usize = 512;
const MAX_RESULT: usize = 16 * 1024;
const TOOL_TIMEOUT: Duration = Duration::from_secs(20);
pub(crate) const TURN_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) fn definitions() -> Vec<Value> {
    [
        (NAMES[0], "Obtiene el esquema del modelo", None),
        (NAMES[1], "Comprueba una expresión escalar DAX en el modelo", Some("expr")),
        (NAMES[2], "Ejecuta un EVALUATE con un resultado agregado (ROW, SUMMARIZE o SUMMARIZECOLUMNS)", Some("query")),
    ]
    .into_iter()
    .map(|(name, description, arg)| {
        let (mut properties, required) = arg.map_or((json!({}), json!([])), |arg| {
            (json!({(arg): {"type":"string"}}), json!([arg]))
        });
        if name == "run_dax" {
            properties["max_rows"] = json!({"type":"integer","minimum":1});
        }
        json!({"type":"function", "function":{"name":name,"description":description,
            "parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}})
    })
    .collect()
}

pub(crate) struct Tools {
    model: Option<Model>,
    schema: String,
    max_rows: usize,
    // Retain the chat slot until a timed-out engine invocation actually ends.
    slot: Arc<Settings>,
}

impl Tools {
    pub(crate) fn model(&self) -> Option<&Model> {
        self.model.as_ref()
    }

    pub(crate) fn new(app: &App, schema: String, max_rows: usize, slot: Arc<Settings>) -> Self {
        let mut model = Model::empty();
        let private = crate::sensitive::for_chat(app, slot.allow_sensitive);
        for table in app.model.tables.iter().filter(|t| !private.hidden(&t.name)) {
            model.set_table(
                &table.name,
                table
                    .cols
                    .iter()
                    .filter(|(name, _)| !private.column(&table.name, name))
                    .cloned()
                    .collect(),
            );
        }
        model.measures = app
            .model
            .measures
            .iter()
            .filter(|(key, (_, source))| !private.measure(key) && permitted_source(source))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        model.measure_names = app
            .model
            .measure_names
            .iter()
            .filter(|(key, _)| model.measures.contains_key(*key))
            .map(|(key, name)| (key.clone(), name.clone()))
            .collect();
        model.rels = app
            .model
            .rels
            .iter()
            .filter(|rel| {
                !private.column(&rel.from.0, &rel.from.1) && !private.column(&rel.to.0, &rel.to.1)
            })
            .map(|rel| Rel {
                from: rel.from.clone(),
                to: rel.to.clone(),
                active: rel.active,
                both: rel.both,
            })
            .collect();
        model.calc_groups = app
            .model
            .calc_groups
            .iter()
            .filter(|group| !private.column(&group.table, &group.col))
            .map(|group| CalcGroup {
                table: group.table.clone(),
                col: group.col.clone(),
                prec: group.prec,
                items: group
                    .items
                    .iter()
                    .filter(|(_, source)| !private.uses(source) && permitted_source(source))
                    .cloned()
                    .collect(),
                fmts: group
                    .fmts
                    .iter()
                    .filter(|(_, source)| !private.uses(source) && permitted_source(source))
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            })
            .collect();
        model.date_tables = app
            .model
            .date_tables
            .iter()
            .filter(|(table, column)| !private.column(table, column))
            .map(|(table, column)| (table.clone(), column.clone()))
            .collect();
        model.sort_by = app
            .model
            .sort_by
            .iter()
            .filter(|((table, column), (by_table, by_column))| {
                !private.column(table, column) && !private.column(by_table, by_column)
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        Self {
            model: Some(model),
            schema,
            max_rows,
            slot,
        }
    }

    pub(crate) fn call(
        &mut self,
        name: &str,
        args: &Value,
        remaining: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Output {
        if remaining.is_zero() || cancelled() {
            return Output::error("Se agotó el tiempo de herramientas.");
        }
        let Some(args) = args.as_object() else {
            return Output::error("Argumentos de herramienta inválidos.");
        };
        if name == "get_schema" && args.is_empty() {
            return Output::value(
                json!({"schema":serde_json::from_str::<Value>(&self.schema).ok()}),
            );
        }
        let field = match name {
            "run_dax" => "query",
            "validate_dax" => "expr",
            _ => return Output::error("Herramienta o argumentos no admitidos."),
        };
        let run = name == "run_dax";
        let max_rows = match args.get("max_rows") {
            Some(value) if run => match value.as_u64().filter(|n| *n > 0) {
                Some(n) => n.min(self.max_rows as u64) as usize,
                None => return Output::error("El máximo de filas debe ser un entero positivo."),
            },
            _ => self.max_rows,
        };
        let expected = 1 + usize::from(run && args.contains_key("max_rows"));
        let Some(source) = args
            .get(field)
            .and_then(Value::as_str)
            .filter(|s| args.len() == expected && !s.trim().is_empty() && s.len() <= 4096)
        else {
            return Output::error("Argumentos DAX inválidos.");
        };
        let source = source.to_owned();
        self.evaluate(remaining, cancelled, move |model| {
            if run {
                run_dax(model, &source, max_rows)
            } else {
                validate_dax(model, &source)
            }
        })
        .unwrap_or_else(Output::error)
    }

    /// Una columna calculada se prueba primero sin las columnas sensibles (conector MCP).
    /// El mensaje es fijo: el del motor puede citar el contenido de una celda.
    pub(crate) fn check_column(&mut self, table: &str, expr: &str) -> Result<(), String> {
        let parsed = dax_parser::parse(expr).map_err(|_| "La expresión DAX tiene un error de sintaxis.")?;
        if !check_functions(&parsed, proposal_function) {
            return Err("La expresión usa una función DAX no admitida aquí.".into());
        }
        let query = format!("EVALUATE ADDCOLUMNS('{}', \"__binam\", {expr})", table.replace('\'', "''"));
        match self.evaluate(TOOL_TIMEOUT, || false, move |model| model.run_dax(&query).is_ok()) {
            Ok(true) => Ok(()),
            Ok(false) => Err("La expresión no se pudo evaluar con las columnas visibles.".into()),
            Err(message) => Err(message.to_string()),
        }
    }

    pub(crate) fn sample_measure(
        &mut self,
        source: &str,
        table: &str,
        remaining: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Result<Value, &'static str> {
        let (source, table) = (source.to_owned(), table.to_owned());
        self.evaluate(remaining, cancelled, move |model| {
            let invalid = "La medida debe ser una expresión DAX escalar válida.";
            let expr = dax_parser::parse(&source).map_err(|_| invalid)?;
            if !check_functions(&expr, proposal_function) || !scalar_result(&expr) {
                return Err(invalid);
            }
            let value = model
                .eval(&expr, &Ctx::default(), &table, &Default::default())
                .map_err(|_| invalid)?;
            if matches!(value, dax_eval::Value::Num(n) if !n.is_finite()) {
                return Err(invalid);
            }
            Ok(value_json(&value))
        })?
    }

    fn evaluate<R: Send + 'static>(
        &mut self,
        remaining: Duration,
        cancelled: impl Fn() -> bool,
        evaluate: impl FnOnce(&mut Model) -> R + Send + 'static,
    ) -> Result<R, &'static str> {
        let Some(mut model) = self.model.take() else {
            return Err("El motor DAX sigue ocupado.");
        };
        struct InterruptOnDrop(Arc<AtomicBool>);
        impl Drop for InterruptOnDrop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let interrupt = InterruptOnDrop(Arc::new(AtomicBool::new(false)));
        let interrupted = interrupt.0.clone();
        let slot = self.slot.clone();
        let (send, receive) = mpsc::sync_channel(1);
        let deadline = Instant::now() + remaining.min(TOOL_TIMEOUT);
        let budget = Presupuesto::nuevo(DAX_MEMORY);
        if std::thread::Builder::new()
            .name("binam-ai-dax".into())
            .stack_size(256 << 20)
            .spawn(move || {
                let _slot = slot;
                let result = dax_eval::with_eval_interrupt(
                    move || interrupted.load(Ordering::Relaxed) || Instant::now() >= deadline,
                    || evaluate(&mut model),
                );
                let _ = send.send((model, result));
            })
            .is_err()
        {
            return Err("No se pudo iniciar el motor DAX.");
        }
        loop {
            if cancelled() {
                return Err("Solicitud cancelada.");
            }
            if budget.agotado() {
                return Err(MEMORY_MESSAGE);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("Se agotó el tiempo de evaluación DAX.");
            }
            match receive.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok((model, result)) => {
                    self.model = Some(model);
                    return if cancelled() {
                        Err("Solicitud cancelada.")
                    } else if budget.agotado() {
                        Err(MEMORY_MESSAGE)
                    } else if Instant::now() >= deadline {
                        Err("Se agotó el tiempo de evaluación DAX.")
                    } else {
                        Ok(result)
                    };
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("La evaluación DAX se interrumpió.");
                }
            }
        }
    }
}

fn permitted_source(source: &str) -> bool {
    source.len() <= 32 * 1024 && dax_parser::parse(source).is_ok_and(|expr| permitted(&expr))
}

fn permitted(expr: &Expr) -> bool {
    check_functions(expr, |name| {
        // Introspection can expose expressions or names; text serialization can
        // pack a table into one cell. Generators can expand without model rows.
        !name.starts_with("INFO.")
            && !matches!(
                name,
                "NAMEOF"
                    | "TOCSV"
                    | "TOJSON"
                    | "CONCATENATEX"
                    | "CROSSJOIN"
                    | "GENERATE"
                    | "GENERATEALL"
                    | "GENERATESERIES"
                    | "CALENDAR"
            )
    })
}

fn check_functions(expr: &Expr, permitted: fn(&str) -> bool) -> bool {
    let visit = |expr| check_functions(expr, permitted);
    match expr {
        Expr::Call { name, args } => {
            permitted(&name.to_ascii_uppercase()) && args.iter().all(visit)
        }
        Expr::Unary { e, .. } => visit(e),
        Expr::Binary { l, r, .. } | Expr::In { l, r } => visit(l) && visit(r),
        Expr::Table(items) | Expr::Tuple(items) => items.iter().all(visit),
        Expr::Var { vars, ret } => vars.iter().all(|(_, expr)| visit(expr)) && visit(ret),
        _ => true,
    }
}

// Safe, local functions implemented by dax_eval. Inspect every branch, including
// branches the engine may skip while evaluating the example value.
fn proposal_function(name: &str) -> bool {
    proposal_table_function(name)
        || matches!(
            name,
            "SUM"
                | "AVERAGE"
                | "MIN"
                | "MAX"
                | "COUNT"
                | "COUNTA"
                | "DISTINCTCOUNT"
                | "DISTINCTCOUNTNOBLANK"
                | "COUNTROWS"
                | "SUMX"
                | "AVERAGEX"
                | "MINX"
                | "MAXX"
                | "COUNTX"
                | "COUNTAX"
                | "RANKX"
                | "RELATED"
                | "LOOKUPVALUE"
                | "HASONEVALUE"
                | "BLANK"
                | "TRUE"
                | "FALSE"
                | "ISBLANK"
                | "NOT"
                | "AND"
                | "OR"
                | "IF"
                | "COALESCE"
                | "IFERROR"
                | "ISERROR"
                | "DIVIDE"
                | "SWITCH"
                | "ISINSCOPE"
                | "SELECTEDVALUE"
                | "CALCULATE"
                | "TOTALYTD"
                | "TOTALQTD"
                | "TOTALMTD"
                | "ABS"
                | "ROUND"
                | "ROUNDUP"
                | "ROUNDDOWN"
                | "INT"
                | "TRUNC"
                | "MOD"
                | "POWER"
                | "SQRT"
                | "SIGN"
                | "EXP"
                | "LN"
                | "LOG"
                | "CEILING"
                | "FLOOR"
                | "CONCATENATE"
                | "FORMAT"
                | "VALUE"
                | "LEN"
                | "LEFT"
                | "RIGHT"
                | "MID"
                | "UPPER"
                | "LOWER"
                | "TRIM"
                | "REPLACE"
                | "SUBSTITUTE"
                | "SEARCH"
                | "FIND"
                | "CONTAINSSTRING"
                | "EXACT"
                | "ISNUMBER"
                | "ISTEXT"
                | "CONVERT"
                | "DATE"
                | "DATEVALUE"
                | "YEAR"
                | "MONTH"
                | "DAY"
                | "WEEKDAY"
                | "WEEKNUM"
                | "DATEDIFF"
                | "TODAY"
                | "NOW"
                | "EDATE"
                | "EOMONTH"
                | "ISFILTERED"
                | "ISCROSSFILTERED"
                | "HASONEFILTER"
                | "USERELATIONSHIP"
                | "CROSSFILTER"
                | "REMOVEFILTERS"
                | "MEDIAN"
                | "MEDIANX"
                | "PRODUCT"
                | "PRODUCTX"
        )
}

fn proposal_table_function(name: &str) -> bool {
    matches!(
        name,
        "ALL"
            | "ALLEXCEPT"
            | "ALLNOBLANKROW"
            | "ALLSELECTED"
            | "VALUES"
            | "DISTINCT"
            | "FILTER"
            | "ADDCOLUMNS"
            | "SELECTCOLUMNS"
            | "ROW"
            | "UNION"
            | "INTERSECT"
            | "EXCEPT"
            | "TREATAS"
            | "TOPN"
            | "RELATEDTABLE"
            | "CALCULATETABLE"
            | "KEEPFILTERS"
            | "SUMMARIZE"
            | "SUMMARIZECOLUMNS"
            | "GROUPBY"
            | "DATESYTD"
            | "DATESQTD"
            | "DATESMTD"
            | "DATESBETWEEN"
            | "DATESINPERIOD"
            | "DATEADD"
            | "SAMEPERIODLASTYEAR"
            | "PREVIOUSMONTH"
            | "PREVIOUSYEAR"
            | "NEXTMONTH"
            | "NEXTYEAR"
    )
}

fn scalar_result(expr: &Expr) -> bool {
    match expr {
        Expr::Table(_) | Expr::Tuple(_) => false,
        Expr::Var { ret, .. } => scalar_result(ret),
        Expr::Call { name, args } => match name.to_ascii_uppercase().as_str() {
            "CALCULATE" | "TOTALYTD" | "TOTALQTD" | "TOTALMTD" => {
                args.first().is_some_and(scalar_result)
            }
            "IF" => args.iter().skip(1).all(scalar_result),
            "COALESCE" | "IFERROR" | "SWITCH" => args.iter().all(scalar_result),
            name => !proposal_table_function(name),
        },
        _ => true,
    }
}

fn validate_dax(model: &Model, source: &str) -> Output {
    match dax_parser::parse(source) {
        Ok(expr) if permitted(&expr) && model.eval_scalar(&expr, &Ctx::default()).is_ok() => {
            Output::value(json!({"valid":true}))
        }
        _ => Output::error("La expresión DAX escalar no es válida en este contexto."),
    }
}

pub(crate) struct Output {
    pub(crate) data: Value,
    pub(crate) rows: usize,
    pub(crate) columns: Vec<String>,
    pub(crate) truncated: bool,
    pub(crate) error: Option<&'static str>,
}

impl Output {
    pub(crate) fn value(data: Value) -> Self {
        Self {
            data,
            rows: 0,
            columns: Vec::new(),
            truncated: false,
            error: None,
        }
    }

    pub(crate) fn error(message: &'static str) -> Self {
        Self {
            error: Some(message),
            ..Self::value(json!({"error":message}))
        }
    }
}

fn aggregate_result(expr: &Expr) -> bool {
    match expr {
        Expr::Call { name, args } => match name.to_ascii_uppercase().as_str() {
            "ROW" | "SUMMARIZE" | "SUMMARIZECOLUMNS" | "GROUPBY" => true,
            "TOPN" => args.get(1).is_some_and(aggregate_result),
            "FILTER" => args.first().is_some_and(aggregate_result),
            _ => false,
        },
        Expr::Var { ret, .. } => aggregate_result(ret),
        _ => false,
    }
}

fn run_dax(model: &mut Model, source: &str, max_rows: usize) -> Output {
    let query = match dax_parser::parse_query(source) {
        Ok(query) => query,
        Err(_) => return Output::error("La consulta DAX tiene un error de sintaxis: revisa paréntesis, comas y comillas."),
    };
    // The parser accepts an empty DEFINE block, so also check the opening token.
    let starts_evaluate = source
        .trim_start()
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("EVALUATE"));
    let [evaluate] = query.evaluates.as_slice() else {
        return Output::error("Solo se permite un EVALUATE de lectura.");
    };
    if !starts_evaluate
        || !query.defines.is_empty()
        || evaluate.start_at.len() > evaluate.order_by.len()
    {
        return Output::error("Solo se permite un EVALUATE de lectura.");
    }
    if !aggregate_result(&evaluate.expr) {
        return Output::error("EVALUATE debe devolver un resultado agregado.");
    }
    if !permitted(&evaluate.expr)
        || !evaluate.order_by.iter().all(|(expr, _)| permitted(expr))
        || !evaluate.start_at.iter().all(permitted)
    {
        return Output::error(
            "La consulta utiliza una función DAX fuera del alcance del Asistente IA.",
        );
    }
    let Ok(mut results) = model.run_dax(source) else {
        return Output::error("La consulta DAX no se pudo evaluar con el esquema permitido.");
    };
    let result = results.remove(0);
    let mut clipped = false;
    let columns: Vec<_> = result
        .columns
        .into_iter()
        .map(|text| cap_text(text, &mut clipped))
        .collect();
    let mut bytes = json!(columns).to_string().len();
    if bytes > MAX_RESULT / 2 {
        return Output::error("Demasiadas columnas en el resultado DAX.");
    }
    let count = result.rows.len();
    let mut rows = Vec::new();
    for row in result.rows.into_iter().take(max_rows) {
        let row: Vec<_> = row
            .into_iter()
            .map(|cell| match cell {
                dax_eval::Value::Str(text) => Value::String(cap_text(text.to_string(), &mut clipped)),
                cell => value_json(&cell),
            })
            .collect();
        bytes += json!(row).to_string().len() + 1;
        if bytes > MAX_RESULT {
            break;
        }
        rows.push(row);
    }
    let truncated = clipped || rows.len() < count;
    Output {
        rows: rows.len(),
        data: json!({"columns":columns,"rows":rows,"truncated":truncated}),
        columns,
        truncated,
        error: None,
    }
}

fn cap_text(mut text: String, clipped: &mut bool) -> String {
    if text.len() > MAX_CELL {
        *clipped = true;
        let end = (0..=MAX_CELL)
            .rev()
            .find(|&i| text.is_char_boundary(i))
            .unwrap_or(0);
        text.truncate(end);
    }
    text
}
