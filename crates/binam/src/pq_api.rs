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
    struct Restore(String);
    impl Drop for Restore {
        fn drop(&mut self) { pq_m::culture::set_default(&self.0); }
    }
    let _restore = ctx.culture.as_deref().map(|culture| {
        let previous = Restore(pq_m::culture::default_name());
        pq_m::culture::set_default(culture);
        previous
    });
    // lo que el aviso de confianza no vio tampoco se ejecuta: al abrir, al actualizar, en vista previa y en la tarea programada
    pq_m::with_source_grant(crate::trust::source_grant(m, queries), || pq_m::eval_queries(m, queries, step))
}

#[test]
fn model_culture_applies_to_calendar_preview_and_refresh_only() {
    let mut app = App::new();
    let previous = pq_m::culture::default_name();
    pq_m::culture::set_default("es-MX");
    app.meta = json!({"culture":"es-MX", "sourceQueryCulture":"en-US"});
    let m = r#"#table({"Day", "Month"}, {{Date.DayOfWeekName(#date(2024,1,1)), Date.MonthName(#date(2024,1,1))}})"#;
    assert_eq!(run(&Context::new(&app), &json!({"m":m})).unwrap()["rows"][0], json!(["Monday", "January"]));
    let columns = evaluate_table(&Context::for_load(&app), m).unwrap();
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

pub(super) type TableResult = Result<Vec<(String, Vec<dax_eval::Value>)>, String>;

pub(super) fn evaluate_table(ctx: &Context, m: &str) -> TableResult {
    let (value, _) = evaluate(ctx, m, &ctx.queries, None).map_err(|e| e.to_string())?;
    let columns = m_columns(&value)?;
    if columns.is_empty() {
        return Err("la consulta no devuelve ninguna columna; se conservan los datos cargados".to_string());
    }
    Ok(columns)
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

fn cell(v: &M) -> Json {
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
