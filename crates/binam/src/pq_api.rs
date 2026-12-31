//! Power Query editor API: previews with column kinds, per-step status, parameter queries.

use super::{m_columns, value_json, App};
use serde_json::{json, Value as Json};

type M = pq_m::Value;
pub(super) struct Context {
    culture: Option<String>,
    queries: Vec<(String, String)>,
}

impl Context {
    pub(super) fn new(app: &App) -> Self {
        let culture = ["sourceQueryCulture", "culture"].iter()
            .find_map(|key| app.meta[*key].as_str().map(str::trim).filter(|s| !s.is_empty()))
            .map(str::to_owned);
        Self { culture, queries: app.queries.clone() }
    }

    pub(super) fn for_load(app: &App) -> Self {
        let mut ctx = Self::new(app);
        ctx.queries.retain(|(name, _)| !super::dq::is_table(&app.meta, name));
        ctx
    }
}

pub(super) fn evaluate(ctx: &Context, m: &str, queries: &[(String, String)], step: Option<&str>) -> Result<(M, Vec<String>), pq_m::MError> {
    // lo que el aviso de confianza no vio tampoco se ejecuta: al abrir, al actualizar, en vista previa y en la tarea programada
    in_culture(ctx, || pq_m::with_source_grant(crate::trust::source_grant(m, queries), || pq_m::eval_queries(m, queries, step)))
}

pub(super) fn evaluate_offline(ctx: &mut Context, index: usize, m: &str) -> Result<(M, Vec<String>), pq_m::MError> {
    ctx.queries.remove(index);
    offline(ctx, || pq_m::eval_queries(m, &ctx.queries, None))
}

/// Evalúa `expression` con la tabla ya cargada bajo el nombre `name`.
pub(super) fn eval_loaded(ctx: &Context, expression: &str, name: &str, table: M) -> Result<M, pq_m::MError> {
    offline(ctx, || pq_m::eval_with(expression, vec![(name.to_owned(), table)]))
}

/// Sin red, scripts ni archivos, y con la referencia cultural del modelo.
fn offline<T>(ctx: &Context, run: impl FnOnce() -> T) -> T {
    in_culture(ctx, || pq_m::without_local_access(|| {
        pq_m::with_network_policy(&pq_m::NetworkPolicy::default(), || {
            pq_m::lib_script::with_script_policy(&pq_m::lib_script::ScriptPolicy::default(), || {
                pq_m::with_source_grant(Some(Default::default()), run)
            })
        })
    }))
}

fn in_culture<T>(ctx: &Context, run: impl FnOnce() -> T) -> T {
    struct Restore(String);
    impl Drop for Restore {
        fn drop(&mut self) { pq_m::culture::set_default(&self.0); }
    }
    let _restore = ctx.culture.as_deref().map(|culture| {
        let previous = Restore(pq_m::culture::default_name());
        pq_m::culture::set_default(culture);
        previous
    });
    run()
}

#[test]
fn model_culture_applies_to_calendar_preview_and_refresh_only() {
    let mut app = App::new();
    let previous = pq_m::culture::default_name();
    pq_m::culture::set_default("es-MX");
    app.meta = json!({"culture":"es-MX", "sourceQueryCulture":"en-US"});
    let m = r#"#table({"Day", "Month"}, {{Date.DayOfWeekName(#date(2024,1,1)), Date.MonthName(#date(2024,1,1))}})"#;
    assert_eq!(run(&Context::new(&app), &json!({"m":m})).unwrap()["rows"][0], json!(["Monday", "January"]));
    let (columns, _) = evaluate_table(&Context::for_load(&app), m).unwrap();
    assert_eq!(columns[0].1[0], dax_eval::Value::Str("Monday".into()));
    assert_eq!(columns[1].1[0], dax_eval::Value::Str("January".into()));
    assert_eq!(pq_m::culture::default_name(), "es-MX");
    app.meta = json!({});
    assert_eq!(run(&Context::new(&app), &json!({"m":m})).unwrap()["rows"][0][0], "lunes");
    pq_m::culture::set_default(&previous);
}

/// A parameter query is `value meta [IsParameterQuery=true, ...]`: it is never loaded into the model.
pub fn is_param(m: &str) -> bool {
    m.contains("IsParameterQuery") && m.contains("meta")
}

/// Consulta de relleno `let Source = #table(<columnas>, {}) in Source`: no lee ningun origen, solo dice que la tabla no tiene consulta.
/// La escriben los exportadores (`model_write::default_m`) y versiones anteriores al abrir un .pbix heredado.
pub fn is_placeholder(m: &str) -> bool {
    let t: String = m.chars().filter(|c| !c.is_whitespace()).collect();
    t.strip_prefix("letSource=#table(")
        .and_then(|r| r.strip_suffix(",{})inSource"))
        .is_some_and(|cols| cols == "{}" || cols.starts_with("typetable[") && cols.ends_with(']') && !cols.contains(")in"))
}

/// Queries in scope: the editor sends its working copies in `queries`; without them the saved ones are used.
fn scope<'a>(ctx: &'a Context, j: &Json) -> std::borrow::Cow<'a, [(String, String)]> {
    match j["queries"].as_array() {
        Some(a) => std::borrow::Cow::Owned(a.iter().filter_map(|q| Some((q["name"].as_str()?.to_string(), q["m"].as_str()?.to_string()))).collect()),
        None => std::borrow::Cow::Borrowed(&ctx.queries),
    }
}

/// Columnas listas para el modelo y el número de celdas que quedaron en blanco por un error de conversión.
pub(super) type TableResult = Result<(Vec<(String, Vec<dax_eval::Value>)>, usize), String>;

pub(super) const NO_COLUMNS: &str = "la consulta no devuelve ninguna columna; se conservan los datos cargados";

/// `evaluate_table` para la importación corriente de un CSV: las filas pasan al modelo según se leen.
fn stream_table(ctx: &Context, m: &str) -> Option<TableResult> {
    #[derive(Default)]
    struct Part {
        columns: Vec<Vec<dax_eval::Value>>,
        shared: Vec<dax_eval::SharedText>,
        errors: usize,
    }
    let streamed = in_culture(ctx, || pq_m::with_source_grant(crate::trust::source_grant(m, &ctx.queries), || pq_m::stream_csv(m, &ctx.queries, |part: &mut Part, row| {
        if part.columns.is_empty() {
            part.columns.resize_with(row.len(), Vec::new);
            part.shared.resize_with(row.len(), Default::default);
        }
        for ((column, shared), cell) in part.columns.iter_mut().zip(&mut part.shared).zip(row) {
            part.errors += usize::from(matches!(cell, M::Err(_)));
            column.push(crate::m_take_cell(cell, shared));
        }
    })))?;
    Some(streamed.map_err(|e| e.to_string()).map(|(names, parts)| {
        let mut errors = 0;
        let mut columns: Vec<(String, Vec<dax_eval::Value>)> = names.into_iter().map(|n| (n, Vec::new())).collect();
        let rows: usize = parts.iter().map(|p| p.columns.first().map_or(0, Vec::len)).sum();
        let mut parts: Vec<_> = parts.into_iter().map(|p| {
            errors += p.errors;
            p.columns.into_iter()
        }).collect();
        // columna a columna, para soltar cada trozo en cuanto se ha copiado
        for column in &mut columns {
            column.1.reserve_exact(rows);
            for part in &mut parts {
                column.1.extend(part.next().unwrap_or_default());
            }
        }
        unique_names(&mut columns);
        (columns, errors)
    }))
}

pub(super) fn evaluate_table(ctx: &Context, m: &str) -> TableResult {
    if let Some(result) = stream_table(ctx, m) {
        return result;
    }
    let (value, _) = evaluate(ctx, m, &ctx.queries, None).map_err(|e| e.to_string())?;
    let mut errors = 0;
    let mut columns = match value {
        M::Table(t) => {
            errors = t.rows.iter().flatten().filter(|v| matches!(v.strip(), M::Err(_))).count();
            // como Desktop, una columna anidada sin expandir (tabla, lista o registro) no llega al modelo
            let structured: Vec<bool> = (0..t.cols.len()).map(|i| {
                let mut cells = t.rows.iter().map(|r| r[i].strip()).filter(|v| !matches!(v, M::Null | M::Err(_))).peekable();
                cells.peek().is_some() && cells.all(|v| matches!(v, M::Table(_) | M::List(_) | M::Record(_)))
            }).collect();
            let mut columns = match std::rc::Rc::try_unwrap(t) {
                Ok(t) => crate::m_take_columns(t),
                Err(t) => m_columns(&M::Table(t))?,
            };
            let mut keep = structured.iter().map(|s| !s);
            columns.retain(|_| keep.next().unwrap_or(true));
            columns
        }
        other => m_columns(&other)?,
    };
    if columns.is_empty() {
        return Err(NO_COLUMNS.to_string());
    }
    unique_names(&mut columns);
    Ok((columns, errors))
}

/// El modelo no distingue mayúsculas en los nombres: «Total» y «total» pasan a «Total» y «total_1», y un nombre vacío a «ColumnN».
fn unique_names(columns: &mut [(String, Vec<dax_eval::Value>)]) {
    let mut taken = std::collections::HashSet::new();
    let mut next: std::collections::HashMap<String, usize> = Default::default();
    for (i, (name, _)) in columns.iter_mut().enumerate() {
        if name.is_empty() {
            *name = format!("Column{}", i + 1);
        }
        let base = name.clone();
        if taken.insert(name.to_lowercase()) {
            continue;
        }
        // se sigue desde el último sufijo probado para este nombre (sin contar mayúsculas)
        let k = next.entry(base.to_lowercase()).or_insert(1);
        loop {
            *name = format!("{base}_{k}");
            *k += 1;
            if taken.insert(name.to_lowercase()) {
                break;
            }
        }
    }
}

#[test]
fn evaluation_can_cross_threads() {
    fn assert_send<T: Send>() {}
    assert_send::<Context>();
    assert_send::<Vec<(String, TableResult)>>();
    assert_send::<Result<Json, String>>();
}

#[test]
fn refresh_applies_partial_results_only_with_table_status() {
    for tracked in [false, true] {
        let mut app = App::new();
        for name in ["Primera", "Segunda"] {
            app.model.set_table(name, vec![("v".into(), vec![dax_eval::Value::Num(1.0)])]);
            if tracked {
                app.load.insert(name.into(), json!({"status": "ok", "rows": 1}));
            }
        }
        app.queries = vec![
            ("Primera".into(), "#table({\"v\"}, {{2}})".into()),
            ("Segunda".into(), "error \"Fallo de prueba\"".into()),
        ];

        let result = app.refresh_all();

        assert_eq!(result.is_ok(), tracked);
        let first = app.model.tables.iter().find(|t| t.name == "Primera").unwrap();
        let second = app.model.tables.iter().find(|t| t.name == "Segunda").unwrap();
        assert_eq!(first.col("v").unwrap()[0],
            dax_eval::Value::Num(if tracked { 2.0 } else { 1.0 }));
        assert_eq!(second.col("v").unwrap()[0], dax_eval::Value::Num(1.0));
        if tracked {
            assert_eq!(app.load["Primera"]["status"], "ok");
            assert_eq!(app.load["Segunda"]["status"], "error");
        } else {
            assert!(result.unwrap_err().contains("Segunda"));
        }
    }
}

/// The engine's text, plus how to continue when an ODBC source has no credentials in memory (they are never saved with the project).
fn with_hint(e: &pq_m::MError) -> String {
    let s = e.to_string();
    if e.reason == "Credentials.Required" && s.contains("Odbc source") {
        format!("{s} Binam Data no guarda contraseñas ni credenciales en el proyecto: vuelve a conectar desde Obtener datos > ODBC para escribirlas (solo se mantienen en memoria durante la sesión).")
    } else {
        s
    }
}

pub(super) fn cell(v: &M) -> Json {
    match v.strip() {
        M::Null => Json::Null,
        M::Bool(b) => json!(b),
        M::Num(n) if n.is_finite() => json!(n),
        M::Num(n) => json!(n.to_string()),
        M::Text(s) => json!(s),
        d @ (M::Date(_) | M::DateTime(_) | M::DateTimeZone(..) | M::Time(_)) => json!(pq_m::iso(d)),
        M::Duration(s) => json!(pq_m::iso_duration(*s)),
        M::List(_) => json!("List"),
        M::Record(_) => json!("Record"),
        M::Table(_) => json!("Table"),
        M::Binary(_) => json!("Binary"),
        M::Err(e) => json!({ "error": e.message }),
        other => json!(other.show()),
    }
}

/// What the cells really hold: int, number, text, bool, date, datetime, datetimezone, time, duration, list, record, table, binary or any (all empty).
fn kind(t: &pq_m::Table, i: usize) -> &'static str {
    let mut k = "any";
    let mut all_int = true;
    for r in &t.rows {
        let v = r[i].strip();
        let this = match v {
            M::Null | M::Err(_) => continue,
            M::Num(n) => {
                all_int &= n.fract() == 0.0;
                "number"
            }
            M::Text(_) => "text",
            M::Bool(_) => "bool",
            M::Date(_) => "date",
            M::DateTime(_) => "datetime",
            M::DateTimeZone(..) => "datetimezone",
            M::Time(_) => "time",
            M::Duration(_) => "duration",
            M::List(_) => "list",
            M::Record(_) => "record",
            M::Table(_) => "table",
            _ => "binary",
        };
        if k == "any" {
            k = this;
        } else if k != this {
            return "mixed";
        }
    }
    if k == "number" && all_int {
        "int"
    } else {
        k
    }
}

/// `{kind, columns, rows, total, steps, kinds, types}`: rows limited to `limit` (the profile uses the first 1000).
pub(super) fn run(ctx: &Context, j: &Json) -> Result<Json, String> {
    let qs = scope(ctx, j);
    let (v, steps) = evaluate(ctx, j["m"].as_str().unwrap_or(""), &qs, j["step"].as_str()).map_err(|e| with_hint(&e))?;
    let v = v.strip().clone();
    let limit = j["limit"].as_u64().unwrap_or(200) as usize;
    if let M::Table(t) = &v {
        let rows: Vec<Json> = t.rows.iter().take(limit).map(|r| Json::Array(r.iter().map(cell).collect())).collect();
        let kinds: Vec<&str> = (0..t.cols.len()).map(|i| kind(t, i)).collect();
        let types: Vec<String> = (0..t.cols.len()).map(|i| t.col_ty(i).show()).collect();
        return Ok(json!({ "kind": "table", "columns": t.cols, "rows": rows, "total": t.rows.len(), "steps": steps, "kinds": kinds, "types": types }));
    }
    let cols = m_columns(&v)?;
    let total = cols.first().map_or(0, |c| c.1.len());
    let rows: Vec<Json> = (0..total.min(limit)).map(|i| Json::Array(cols.iter().map(|(_, c)| value_json(&c[i])).collect())).collect();
    let shown = if matches!(v, M::Num(_) | M::Text(_) | M::Bool(_) | M::Null) { json!(v.show()) } else { Json::Null };
    Ok(json!({ "kind": v.type_name(), "columns": cols.iter().map(|c| c.0.clone()).collect::<Vec<_>>(), "rows": rows, "total": total, "steps": steps, "kinds": vec!["any"; cols.len()], "types": vec!["any"; cols.len()], "shown": shown }))
}

/// Evaluate every step named in `steps`: `{steps: [{name, error?, columns?, total?}]}` or a top-level `error` when the text does not parse.
pub(super) fn steps(ctx: &Context, j: &Json) -> Result<Json, String> {
    let qs = scope(ctx, j);
    let m = j["m"].as_str().unwrap_or("");
    let mut out = vec![];
    for name in j["steps"].as_array().map_or(&vec![], |a| a).iter().filter_map(|s| s.as_str()) {
        out.push(match evaluate(ctx, m, &qs, Some(name)) {
            Ok((v, _)) => match v.strip() {
                M::Table(t) => json!({ "name": name, "columns": t.cols.len(), "total": t.rows.len() }),
                other => json!({ "name": name, "kind": other.type_name() }),
            },
            Err(e) => json!({ "name": name, "error": with_hint(&e) }),
        });
    }
    Ok(json!({ "steps": out }))
}

#[test]
fn new_project_persists_spanish_calendar_culture() {
    let app = App::new();
    let project = app.project_json();
    assert_eq!(project["meta"]["culture"], "es-ES");
    let expr = dax_parser::parse(r#"FORMAT(DATE(2026, 1, 1), "mmmm")"#).unwrap();
    assert_eq!(app.model.eval_scalar(&expr, &dax_eval::Ctx::default()).unwrap(),
        dax_eval::Value::Str("enero".into()));

    let mut reopened = App::new();
    reopened.open_project(&project).unwrap();
    assert_eq!(reopened.model.eval_scalar(&expr, &dax_eval::Ctx::default()).unwrap(),
        dax_eval::Value::Str("enero".into()));
    let month = r#"Date.MonthName(#date(2026, 1, 1))"#;
    assert_eq!(evaluate(&Context::new(&reopened), month, &[], None).unwrap().0.as_text().unwrap(), "enero");

    reopened.meta["culture"] = json!("en-US");
    assert_eq!(evaluate(&Context::new(&reopened), month, &[], None).unwrap().0.as_text().unwrap(), "January");
}
