use crate::{infer::ColType, pq_api, App};
use dax_eval::Value as Cell;
use pq_m::parser::{let_layout, lex, Expr, Tok, TyX};
use pq_m::{Table, Value};
use serde::Deserialize;
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::LazyLock;

static TEMPLATES: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../web/pq-cleanup.json"))
        .expect("plantillas de Binam Queries")
});

const PREVIOUS_DTYPE: &str = "/* Binam previous dtype: ";

fn template(name: &str, args: &[&str]) -> String {
    let mut parts = TEMPLATES[name].split('$');
    let mut output = parts.next().unwrap_or_default().to_owned();
    while let Some(part) = parts.next() {
        let (index, tail) = part.split_at(1);
        output.push_str(args[index.parse::<usize>().expect("índice de plantilla")]);
        output.push_str(tail);
    }
    output
}

fn string(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace("#(", "#(#)(")
            .replace('"', "\"\"")
            .replace('\r', "#(cr)")
            .replace('\n', "#(lf)")
            .replace('\t', "#(tab)")
    )
}

fn id(value: &str) -> String {
    format!("#{}", string(value))
}

fn field(value: &str) -> String {
    format!("[{}]", id(value))
}

fn list(values: impl IntoIterator<Item = String>) -> String {
    format!("{{{}}}", values.into_iter().collect::<Vec<_>>().join(", "))
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Scalar {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    Text(String),
}

impl Scalar {
    fn m(&self) -> String {
        match self {
            Self::Null => "null".into(),
            Self::Bool(value) => value.to_string(),
            Self::Number(value) => value.to_string(),
            Self::Text(value) => string(value),
        }
    }
}

pub(crate) const TYPES: &[&str] = &[
    "text",
    "integer",
    "number",
    "logical",
    "date",
    "datetime",
    "datetimezone",
    "time",
    "duration",
];
pub(crate) const COMPARISONS: &[&str] = &[
    "=",
    "<>",
    ">",
    ">=",
    "<",
    "<=",
    "starts",
    "ends",
    "contains",
    "nstarts",
    "nends",
    "ncontains",
];

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Operation {
    RemoveDuplicates {
        #[serde(default)]
        columns: Vec<String>,
    },
    RemoveEmpty {
        column: String,
    },
    FillEmpty {
        column: String,
        direction: String,
    },
    ChangeType {
        column: String,
        data_type: String,
    },
    RenameColumn {
        column: String,
        new_name: String,
    },
    RemoveColumns {
        columns: Vec<String>,
    },
    TrimText {
        column: String,
    },
    CleanText {
        column: String,
    },
    ReplaceValues {
        column: String,
        old_value: Scalar,
        new_value: Scalar,
    },
    FilterRows {
        column: String,
        operator: String,
        value: Scalar,
    },
    SplitColumn {
        column: String,
        delimiter: String,
        names: Vec<String>,
    },
    UndoQueryStep,
}

impl Operation {
    fn step(&self, source: &str, table: &Table) -> Result<(&'static str, String), &'static str> {
        use Operation::*;
        let columns = match self {
            RemoveDuplicates { columns } | RemoveColumns { columns } => columns.as_slice(),
            RemoveEmpty { column }
            | FillEmpty { column, .. }
            | ChangeType { column, .. }
            | RenameColumn { column, .. }
            | TrimText { column }
            | CleanText { column }
            | ReplaceValues { column, .. }
            | FilterRows { column, .. }
            | SplitColumn { column, .. } => std::slice::from_ref(column),
            UndoQueryStep => unreachable!(),
        };
        if columns.iter().any(|column| !table.cols.contains(column)) {
            return Err("Alguna columna no existe en el paso actual de la consulta.");
        }
        let selected = || list(columns.iter().map(|column| string(column)));
        let available = |name: &str| {
            !name.trim().is_empty() && !table.cols.iter().any(|c| c.eq_ignore_ascii_case(name))
        };
        Ok(match self {
            RemoveDuplicates { columns } => {
                let suffix = if columns.is_empty() {
                    String::new()
                } else {
                    format!(", {}", selected())
                };
                (
                    "Duplicados quitados",
                    template("distinct", &[source, &suffix]),
                )
            }
            RemoveEmpty { column } => (
                "Filas filtradas",
                template("remove_blank", &[source, &field(column)]),
            ),
            FillEmpty { direction, .. } => {
                let (label, direction) = match direction.as_str() {
                    "down" => ("Relleno hacia abajo", "Down"),
                    "up" => ("Relleno hacia arriba", "Up"),
                    _ => return Err("La dirección debe ser down o up."),
                };
                (label, template("fill", &[source, direction, &selected()]))
            }
            ChangeType { column, data_type } => {
                let ty = match data_type.as_str() {
                    "integer" => "Int64.Type".into(),
                    t if TYPES.contains(&t) => format!("type {t}"),
                    _ => return Err("Tipo de columna no admitido."),
                };
                (
                    "Tipo cambiado",
                    template(
                        "type",
                        &[source, &format!("{{{{{}, {ty}}}}}", string(column)), ""],
                    ),
                )
            }
            RenameColumn { column, new_name } => {
                if !available(new_name) {
                    return Err("El nombre nuevo debe ser distinto de los nombres existentes.");
                }
                (
                    "Columnas con nombre cambiado",
                    template("rename", &[source, &string(column), &string(new_name)]),
                )
            }
            RemoveColumns { columns } => {
                if columns.is_empty() {
                    return Err("Envía al menos una columna para quitar.");
                }
                (
                    "Columnas quitadas",
                    template("remove", &[source, &selected()]),
                )
            }
            TrimText { column } | CleanText { column } => {
                let (label, function) = if matches!(self, TrimText { .. }) {
                    ("Texto recortado", "Text.Trim")
                } else {
                    ("Texto limpio", "Text.Clean")
                };
                let spec = template("text_column", &[&string(column), function]);
                (label, template("text", &[source, &list([spec])]))
            }
            ReplaceValues {
                old_value,
                new_value,
                ..
            } => (
                "Valor reemplazado",
                template(
                    "replace",
                    &[
                        source,
                        &old_value.m(),
                        &new_value.m(),
                        "Replacer.ReplaceValue",
                        &selected(),
                    ],
                ),
            ),
            FilterRows {
                column,
                operator,
                value,
            } => {
                let field = field(column);
                let literal = value.m();
                let condition = match operator.as_str() {
                    op @ ("=" | "<>" | ">" | ">=" | "<" | "<=") => {
                        template("compare", &[&field, op, &literal])
                    }
                    op if matches!(value, Scalar::Text(_)) => {
                        let (not, op) =
                            op.strip_prefix('n').map_or(("", op), |rest| ("not ", rest));
                        let function = match op {
                            "starts" => "Text.StartsWith",
                            "ends" => "Text.EndsWith",
                            "contains" => "Text.Contains",
                            _ => return Err("Operador de filtro no admitido."),
                        };
                        template("text_compare", &[not, function, &field, &literal])
                    }
                    _ => return Err("Operador no admitido para este valor."),
                };
                // con un vacío, «>» o «contiene» dan null: la fila no cumple, no es un error
                let condition = match operator.as_str() {
                    "=" | "<>" => condition,
                    _ => format!("({condition}) ?? false"),
                };
                ("Filas filtradas", template("filter", &[source, &condition]))
            }
            SplitColumn {
                column,
                delimiter,
                names,
            } => {
                if delimiter.is_empty()
                    || !(2..=100).contains(&names.len())
                    || names.iter().enumerate().any(|(i, n)| {
                        !available(n) || names[..i].iter().any(|p| p.eq_ignore_ascii_case(n))
                    })
                {
                    return Err(
                        "Envía un delimitador y de 2 a 100 nombres de salida nuevos y distintos.",
                    );
                }
                let splitter = template("delimiter", &[&string(delimiter)]);
                (
                    "Columna dividida por delimitador",
                    template(
                        "split",
                        &[
                            source,
                            &string(column),
                            &splitter,
                            &list(names.iter().map(|n| string(n))),
                        ],
                    ),
                )
            }
            UndoQueryStep => unreachable!(),
        })
    }
}

fn fresh(base: &str, used: &mut Vec<String>) -> String {
    let name = std::iter::once(base.to_string())
        .chain((2..).map(|i| format!("{base} ({i})")))
        .find(|name| !used.contains(name))
        .expect("nombre de paso disponible");
    used.push(name.clone());
    name
}

fn append(
    m: &str,
    op: &Operation,
    table: &Table,
    previous_dtype: Option<&str>,
    query_names: impl Iterator<Item = String>,
) -> Result<(String, String, String), &'static str> {
    let mut used: Vec<_> = lex(m)
        .map_err(|_| "La consulta tiene errores de sintaxis.")?
        .into_iter()
        .filter_map(|tok| {
            if let Tok::Id(name) = tok {
                Some(name)
            } else {
                None
            }
        })
        .chain(query_names)
        .collect();
    let layout = let_layout(m).map_err(|_| "La consulta tiene errores de sintaxis.")?;
    let (prefix, previous) = if let Some(layout) = layout {
        let mut prefix = m[..layout.in_start].trim_end().to_string();
        let previous = if let Some(name) = layout
            .result_id
            .filter(|name| layout.names.last() == Some(name))
        {
            name
        } else {
            let name = fresh("Resultado anterior", &mut used);
            prefix.push_str(&format!(
                "\n    , {} = {}",
                id(&name),
                &m[layout.result_start..]
            ));
            name
        };
        (prefix, previous)
    } else {
        let source = fresh("Origen", &mut used);
        (format!("let\n    {} = {m}", id(&source)), source)
    };
    let (label, expression) = op.step(&id(&previous), table)?;
    let step = id(&fresh(label, &mut used));
    let annotation = previous_dtype.map_or_else(String::new, |dtype| format!(" {PREVIOUS_DTYPE}{dtype} */"));
    let candidate = format!("{prefix}\n    , {step} = {expression}{annotation}\nin\n    {step}");
    Ok((candidate, previous, expression))
}

fn undo(m: &str) -> Result<String, &'static str> {
    let layout = let_layout(m)
        .ok()
        .flatten()
        .ok_or("La consulta no tiene pasos que deshacer.")?;
    let end = layout
        .last_comma
        .ok_or("La consulta solo tiene el paso de origen.")?;
    if layout.result_id.as_ref() != layout.names.last() {
        return Err("La salida de la consulta no corresponde al último paso.");
    }
    let previous = id(&layout.names[layout.names.len() - 2]);
    Ok(format!("{}\nin\n    {previous}", &m[..end]))
}

/// Los proyectos antiguos no guardaban el tipo anterior. Al deshacer un cambio
/// a texto, se quita esa conversión del modelo para que Actualizar lea el tipo de M.
fn restore_dtype(app: &mut App, table: &str, m: &str) {
    let Ok(Some(layout)) = let_layout(m) else { return };
    let Some(start) = layout.last_comma else { return };
    let Ok(Expr::Let(bindings, _)) = pq_m::parse(m) else { return };
    let Some((step, Expr::Call(function, args))) = bindings.last() else { return };
    let type_step = step == "Tipo cambiado"
        || step.strip_prefix("Tipo cambiado (").and_then(|s| s.strip_suffix(')'))
            .is_some_and(|n| n.parse::<usize>().is_ok());
    if !type_step || !matches!(function.as_ref(), Expr::Id(name) if name == "Table.TransformColumnTypes") {
        return;
    }
    let [Expr::Id(input), Expr::List(changes)] = args.as_slice() else { return };
    if bindings.iter().rev().nth(1).map(|(name, _)| name) != Some(input) {
        return;
    }
    let [Expr::List(change)] = changes.as_slice() else { return };
    let [Expr::Str(column), target] = change.as_slice() else { return };
    let target = match target {
        Expr::Id(name) if name == "Int64.Type" => "int64",
        Expr::Type(TyX::Name(name)) => match name.as_str() {
            "number" => "decimal",
            "logical" => "bool",
            other => other,
        },
        _ => return,
    };
    let source = m[start..layout.in_start].trim_end();
    let previous = source.rsplit_once(PREVIOUS_DTYPE)
        .and_then(|(_, dtype)| dtype.strip_suffix(" */"))
        .and_then(ColType::from_id);
    if previous.is_none() && target != "text" {
        return;
    }
    let key = format!("{table}[{column}]");
    let Some(cols) = app.meta["cols"].as_object_mut() else { return };
    let Some((_, entry)) = cols.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&key)) else { return };
    if entry["dtype"] == target {
        if let Some(dtype) = previous {
            entry["dtype"] = json!(dtype.id());
        } else if let Some(entry) = entry.as_object_mut() {
            entry.remove("dtype");
        }
    }
}

pub(crate) fn steps(m: &str) -> Vec<String> {
    match pq_m::parse(m) {
        Ok(pq_m::parser::Expr::Let(bindings, _)) => {
            bindings.into_iter().map(|(name, _)| name).collect()
        }
        Ok(_) => vec!["Origen".into()],
        Err(_) => vec![],
    }
}

fn evaluate(app: &App, index: usize, m: &str) -> Result<Rc<Table>, &'static str> {
    let mut context = pq_api::Context::new(app);
    let (value, _) = pq_api::evaluate_offline(&mut context, index, m).map_err(|_| {
        "No se pudo evaluar la consulta sin acceso a orígenes externos. Revisa sus pasos en Binam Queries."
    })?;
    match value.strip() {
        Value::Table(table) if !table.cols.is_empty() => Ok(table.clone()),
        _ => Err("La consulta debe devolver una tabla con al menos una columna."),
    }
}

fn can_read(app: &App, name: &str, tables: &[&Table]) -> bool {
    let private = crate::sensitive::analyze(app);
    !private.hidden(name)
        && tables
            .iter()
            .all(|t| t.cols.iter().all(|col| !private.column(name, col)))
}

fn available(app: &App, name: &str, allow_sensitive: bool) -> bool {
    !crate::dq::is_table(&app.meta, name) && (allow_sensitive || !crate::sensitive::analyze(app).hidden(name))
}

const PRIVATE: &str = "La consulta contiene columnas sensibles o usa DirectQuery.";
const STALE: &str = "Los datos cargados no corresponden a la consulta. Actualiza los datos antes de seguir limpiando.";
const PROFILE_ROWS: usize = 1000;

fn cell(value: &Value) -> Json {
    match value.strip() {
        Value::Err(_) => json!({"error": true}),
        Value::Text(text) => json!(text.chars().take(256).collect::<String>()),
        Value::Bool(_)
        | Value::Null
        | Value::Num(_)
        | Value::Date(_)
        | Value::DateTime(_)
        | Value::DateTimeZone(..)
        | Value::Time(_)
        | Value::Duration(_) => pq_api::cell(value),
        other => json!({"type": other.type_name()}),
    }
}

impl App {
    /// La consulta como la conoce la ventana; `virtual` marca las tablas que no tienen ninguna.
    pub(crate) fn cleanup_query_json(&self, name: &str) -> Option<Json> {
        self.queries_json().into_iter().find(|q| q["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
            .or_else(|| query_m(self, name).map(|m| json!({"name": name, "m": m, "virtual": true})))
    }
}

pub(crate) fn preview(app: &App, name: &str, limit: usize, allow_sensitive: bool) -> Result<Json, &'static str> {
    if !available(app, name, allow_sensitive) {
        return Err(PRIVATE);
    }
    let mut declared = Vec::new();
    let table = match loaded(app, name).filter(|_| !stale(app, name)) {
        Some(data) => {
            declared = dtypes(app, &data);
            Rc::new(m_table(&data, &declared))
        }
        None => {
            let index = query_index(app, name).ok_or(STALE)?;
            evaluate(app, index, &app.queries[index].1)?
        }
    };
    if !allow_sensitive && !can_read(app, name, &[&table]) {
        return Err(PRIVATE);
    }
    let mut profile = Vec::new();
    let profile_rows = table.rows.len().min(PROFILE_ROWS);
    for (i, column) in table.cols.iter().enumerate() {
        let mut counts = BTreeMap::new();
        let mut seen: HashMap<u64, Vec<&Value>> = HashMap::new();
        let (mut empty, mut errors, mut repeated) = (0, 0, 0);
        for row in table.rows.iter().take(profile_rows) {
            let value = row[i].strip();
            match value {
                Value::Null => {
                    empty += 1;
                    continue;
                }
                Value::Text(text) if text.is_empty() => {
                    empty += 1;
                    continue;
                }
                Value::Err(_) => {
                    errors += 1;
                    continue;
                }
                _ => {}
            }
            *counts.entry(value.type_name()).or_insert(0) += 1;
            let bucket = seen.entry(pq_m::value_hash(value)).or_default();
            if bucket.contains(&value) {
                repeated += 1;
            } else {
                bucket.push(value);
            }
        }
        profile.push(
            json!({"column": column, "declared_type": declared.get(i).map_or_else(|| table.col_ty(i).show(), |t| (*t).to_owned()),
            "types": counts, "empty": empty, "errors": errors, "repeated": repeated}),
        );
    }
    let rows: Vec<_> = table
        .rows
        .iter()
        .take(limit)
        .map(|r| r.iter().map(cell).collect::<Vec<_>>())
        .collect();
    Ok(
        json!({"query": name, "columns": table.cols, "total_rows": table.rows.len(), "rows": rows,
        "profile_rows": profile_rows, "profile": profile}),
    )
}

/// Datos de una tabla: columnas cargadas (sin las calculadas, que se vuelven a calcular).
type Data = (String, Vec<(String, Vec<Cell>)>);

struct State {
    table: String,
    /// Textos M que corresponden a estos datos.
    m: Vec<String>,
    cols: Vec<(String, Vec<Cell>)>,
    meta: Vec<(String, Json)>,
}

/// Copias de los datos anteriores y posteriores a cada paso, para deshacer sin releer el origen.
/// Solo en memoria: el archivo guardado no conserva lo que la limpieza quitó.
#[derive(Default)]
pub(crate) struct States {
    serial: u64,
    list: VecDeque<State>,
    /// El M ficticio de cada tabla sin consulta.
    virtual_m: HashMap<String, String>,
}

const KEPT_CELLS: usize = 4_000_000;

impl States {
    fn find(&self, serial: u64, table: &str, m: &str) -> Option<&State> {
        let table = table.to_lowercase();
        (self.serial == serial)
            .then(|| self.list.iter().rev().find(|s| s.table == table && s.m.iter().any(|x| x == m)))
            .flatten()
    }

    /// Lo de otro proyecto no vale para este.
    fn enter(&mut self, serial: u64) {
        if self.serial != serial {
            *self = States { serial, ..States::default() };
        }
    }

    pub(crate) fn set_virtual(&mut self, serial: u64, table: &str, m: &str) {
        self.enter(serial);
        self.virtual_m.insert(table.to_lowercase(), m.to_owned());
    }

    fn put(&mut self, serial: u64, state: State) {
        self.enter(serial);
        self.list.retain(|s| s.table != state.table || !s.m.iter().any(|m| state.m.contains(m)));
        self.list.push_back(state);
        let cells = |s: &State| s.cols.iter().map(|c| c.1.len()).sum::<usize>();
        while self.list.len() > 2 && self.list.iter().map(cells).sum::<usize>() > KEPT_CELLS {
            self.list.pop_front();
        }
    }

    pub(crate) fn forget(&mut self, table: &str) {
        let table = table.to_lowercase();
        self.list.retain(|s| s.table != table);
        self.virtual_m.remove(&table);
    }
}

/// Las tablas sin consulta (CSV arrastrado, datos escritos) usan este origen ficticio: nunca se evalúa.
fn virtual_m(name: &str) -> String {
    format!("Binam.Tabla({})", string(name))
}

fn query_index(app: &App, name: &str) -> Option<usize> {
    app.queries.iter().position(|(n, _)| n.eq_ignore_ascii_case(name))
}

/// La tabla cargada en el modelo que corresponde a `name`, venga del origen que venga.
fn loaded(app: &App, name: &str) -> Option<Data> {
    let table = app.model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(name))?;
    let failed = app.load.get(&table.name).is_some_and(|x| matches!(x["status"].as_str(), Some("error" | "skipped")));
    if failed || app.is_calc("table", None, &table.name) || crate::dq::is_table(&app.meta, &table.name) {
        return None;
    }
    let cols: Vec<_> = table.cols.iter().filter(|(c, _)| !app.is_calc("column", Some(&table.name), c)).cloned().collect();
    (!cols.is_empty()).then(|| (table.name.clone(), cols))
}

/// Nombres que la limpieza puede tocar: las consultas y las tablas cargadas sin consulta.
pub(crate) fn names(app: &App) -> Vec<String> {
    let mut names: Vec<String> = app.queries.iter().map(|(n, _)| n.clone()).collect();
    names.extend(app.model.tables.iter().filter(|t| query_index(app, &t.name).is_none() && loaded(app, &t.name).is_some()).map(|t| t.name.clone()));
    names
}

/// El M actual de una consulta o de una tabla sin consulta.
pub(crate) fn query_m(app: &App, name: &str) -> Option<String> {
    if let Some(index) = query_index(app, name) {
        return Some(app.queries[index].1.clone());
    }
    let (table, _) = loaded(app, name)?;
    let kept = (app.states.serial == app.project_serial).then(|| app.states.virtual_m.get(&table.to_lowercase())).flatten();
    Some(kept.map_or_else(|| virtual_m(&table), String::clone))
}

/// Los datos cargados no corresponden al M actual: hay que actualizar antes de seguir.
fn stale(app: &App, name: &str) -> bool {
    app.meta["stale"][name.to_lowercase()] == true
}

pub(crate) fn set_stale(app: &mut App, name: &str, value: bool) {
    let key = name.to_lowercase();
    if value {
        app.meta["stale"][key] = json!(true);
    } else if let Some(stale) = app.meta.get_mut("stale").and_then(Json::as_object_mut) {
        stale.remove(&key);
    }
}

fn dtypes(app: &App, (table, cols): &Data) -> Vec<&'static str> {
    cols.iter().map(|(c, v)| app.col_dtype(table, c, v)).collect()
}

fn m_table((_, cols): &Data, dtypes: &[&str]) -> Table {
    let rows = cols.first().map_or(0, |c| c.1.len());
    let value = |i: usize, row: usize| match &cols[i].1[row] {
        Cell::Blank => Value::Null,
        Cell::Num(n) | Cell::Currency(n) => Value::Num(*n),
        Cell::Int(n) => Value::Num(*n as f64),
        Cell::Str(s) => Value::Text(s.clone().to_string()),
        Cell::Bool(b) => Value::Bool(*b),
        Cell::Date(s) if dtypes[i] == "date" => Value::Date(s.div_euclid(86400)),
        Cell::Date(s) => Value::DateTime(s * 10_000_000),
    };
    Table::new(
        cols.iter().map(|c| c.0.clone()).collect(),
        (0..rows).map(|row| (0..cols.len()).map(|i| value(i, row)).collect()).collect(),
    )
}

fn column_keys(app: &App, table: &str) -> std::collections::HashSet<String> {
    app.model.tables.iter().find(|t| t.name == table).into_iter()
        .flat_map(|t| &t.cols)
        .filter(|(column, _)| !app.is_calc("column", Some(table), column))
        .map(|(column, _)| format!("{table}[{column}]").to_lowercase())
        .collect()
}

fn column_meta(app: &App, table: &str) -> Vec<(String, Json)> {
    let keys = column_keys(app, table);
    app.meta["cols"].as_object().into_iter().flatten()
        .filter(|(k, _)| keys.contains(&k.to_lowercase()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn restore_meta(app: &mut App, table: &str, entries: &[(String, Json)]) {
    let keys = column_keys(app, table);
    let mut cols = app.meta["cols"].as_object().cloned().unwrap_or_default();
    cols.retain(|k, _| !keys.contains(&k.to_lowercase()));
    cols.extend(entries.iter().cloned());
    app.meta["cols"] = Json::Object(cols);
}

/// Pone los datos en el modelo y vuelve a calcular lo que dependía de ellos.
fn install(app: &mut App, table: &str, cols: Vec<(String, Vec<Cell>)>, meta: &[(String, Json)]) {
    restore_meta(app, table, meta);
    app.model.set_table(table, cols);
    if app.load.contains_key(table) {
        let rows = app.model.tables.iter().find(|t| t.name == table).map_or(0, |t| t.rows());
        app.load.insert(table.to_owned(), json!({"status": "ok", "rows": rows}));
    }
    app.recalc_all();
    app.model.invalidate();
}

/// Al volver a un M ya visto (deshacer o rehacer desde la ventana) se recuperan sus datos;
/// si no hay copia, la tabla queda pendiente de actualizar.
pub(crate) fn restore(app: &mut App, name: &str, m: &str) {
    let Some((table, _)) = loaded(app, name) else { return };
    match app.states.find(app.project_serial, &table, m).map(|s| (s.cols.clone(), s.meta.clone())) {
        Some((cols, meta)) => {
            install(app, &table, cols, &meta);
            set_stale(app, &table, false);
        }
        None => {
            if let Some(previous) = query_m(app, &table) {
                if undo(&previous).is_ok_and(|candidate| {
                    candidate == m || pq_m::parse(&candidate).is_ok_and(|old| pq_m::parse(m).is_ok_and(|new| old == new))
                }) {
                    restore_dtype(app, &table, &previous);
                }
            }
            set_stale(app, &table, true);
        }
    }
}

/// `POST /api/queries` que solo devuelve una consulta a un estado guardado (Ctrl+Z de una limpieza):
/// no ejecuta M, así que no necesita el permiso de lectura de un proyecto abierto.
pub(crate) fn is_restore(app: &App, body: &[u8]) -> bool {
    let j: Json = serde_json::from_slice(body).unwrap_or_default();
    let (Some(name), Some(m)) = (j["name"].as_str(), j["m"].as_str()) else { return false };
    j["load"] != true && j["storage"].is_null()
        && loaded(app, name).is_some_and(|(table, _)| app.states.find(app.project_serial, &table, m).is_some())
}

/// Evalúa solo el paso nuevo sobre los datos cargados: sin archivos, red ni consultas del proyecto.
fn run_step(app: &App, previous: &str, expression: &str, input: Table) -> Result<Rc<Table>, &'static str> {
    let ctx = pq_api::Context::new(app);
    let value = pq_api::eval_loaded(&ctx, expression, previous, Value::Table(Rc::new(input)))
        .map_err(|_| "No se pudo aplicar el paso a los datos cargados.")?;
    match value.strip() {
        Value::Table(table) if !table.cols.is_empty() => Ok(table.clone()),
        _ => Err("La consulta debe devolver una tabla con al menos una columna."),
    }
}

struct NewData {
    table: String,
    before: Vec<(String, Vec<Cell>)>,
    before_meta: Vec<(String, Json)>,
    after: Vec<(String, Vec<Cell>)>,
    after_meta: Vec<(String, Json)>,
}

enum Effect {
    /// La tabla no está cargada: solo cambia la consulta.
    Query,
    /// Cambian los datos cargados.
    Data(Box<NewData>),
    /// Se vuelve a una copia guardada (deshacer).
    Restore,
    /// Se deshace sin copia: hace falta actualizar.
    Stale,
}

pub(crate) struct Change {
    name: String,
    m: String,
    summary: Json,
    effect: Effect,
}

impl Change {
    pub(crate) fn apply(self, app: &mut App) -> Json {
        let previous = query_m(app, &self.name).unwrap_or_default();
        match query_index(app, &self.name) {
            Some(index) => app.queries[index].1 = self.m.clone(),
            None => app.states.set_virtual(app.project_serial, &self.name, &self.m),
        }
        match self.effect {
            Effect::Query => {}
            Effect::Restore => restore(app, &self.name, &self.m),
            Effect::Stale => {
                restore_dtype(app, &self.name, &previous);
                set_stale(app, &self.name, true);
            }
            Effect::Data(data) => {
                // el M que deja `undo` puede no ser idéntico al de partida: la copia vale para los dos
                let mut keys = vec![previous];
                keys.extend(undo(&self.m).ok());
                let table = data.table.to_lowercase();
                app.states.put(app.project_serial, State { table: table.clone(), m: keys, cols: data.before, meta: data.before_meta });
                app.states.put(app.project_serial, State { table, m: vec![self.m.clone()], cols: data.after.clone(), meta: data.after_meta.clone() });
                install(app, &data.table, data.after, &data.after_meta);
            }
        }
        self.summary
    }
}

pub(crate) fn prepare(app: &App, name: &str, op: &Operation, allow_sensitive: bool) -> Result<Change, &'static str> {
    if !available(app, name, allow_sensitive) {
        return Err(PRIVATE);
    }
    let m = query_m(app, name).ok_or("No existe la consulta indicada.")?;
    let data = loaded(app, name);
    let name = data.as_ref().map_or_else(
        || query_index(app, name).map_or_else(|| name.to_owned(), |i| app.queries[i].0.clone()),
        |d| d.0.clone(),
    );
    let types = data.as_ref().map(|d| dtypes(app, d)).unwrap_or_default();
    let undoing = matches!(op, Operation::UndoQueryStep);
    let input = data.as_ref().filter(|_| !stale(app, &name)).map(|d| Rc::new(m_table(d, &types)));
    let check = |tables: &[&Table]| {
        if allow_sensitive || can_read(app, &name, tables) { Ok(()) } else { Err(PRIVATE) }
    };
    let before = match (&input, &data, query_index(app, &name)) {
        (Some(table), ..) => Some(table.clone()),
        (None, Some(_), _) if !undoing => return Err(STALE),
        (None, None, Some(index)) if !undoing => Some(evaluate(app, index, &m)?),
        (None, None, Some(index)) => evaluate(app, index, &m).ok(),
        _ => None,
    };
    if let Some(before) = before.as_deref() {
        check(&[before])?;
    }

    let mut new_step = None;
    let candidate = if undoing {
        undo(&m)?
    } else {
        let table = before.as_deref().ok_or(STALE)?;
        let names = app.queries.iter().map(|(n, _)| n.clone());
        let previous_dtype = match (&data, op) {
            (Some(data), Operation::ChangeType { column, .. }) => data.1.iter()
                .position(|(name, _)| name == column).map(|i| types[i]),
            _ => None,
        };
        let (candidate, previous, expression) = append(&m, op, table, previous_dtype, names)?;
        new_step = Some((previous, expression));
        candidate
    };

    let (after, effect) = match (&data, new_step) {
        (Some(data), Some((previous, expression))) => {
            if data.1.iter().flat_map(|(_, values)| values).any(|value| {
                matches!(value, Cell::Int(n) if (*n as f64) as i128 != i128::from(*n))
            }) {
                return Err("La limpieza perdería precisión en algún entero de la tabla.");
            }
            let table = before.as_deref().expect("datos cargados").clone();
            let after = run_step(app, &previous, &expression, table)?;
            guard_columns(app, &data.0, op, &data.1, &after)?;
            let new = new_data(app, data, &types, op, &after);
            (Some(after), Effect::Data(Box::new(new)))
        }
        (Some(data), None) => match app.states.find(app.project_serial, &data.0, &candidate) {
            Some(state) => {
                let restored = (data.0.clone(), state.cols.clone());
                let types = state_types(&restored, &state.meta);
                (Some(Rc::new(m_table(&restored, &types))), Effect::Restore)
            }
            None if query_index(app, &name).is_some() => (None, Effect::Stale),
            None => return Err("No hay una copia anterior de esta tabla en la sesión; no se puede deshacer."),
        },
        (None, _) => {
            let index = query_index(app, &name).ok_or("No existe la consulta indicada.")?;
            (Some(evaluate(app, index, &candidate)?), Effect::Query)
        }
    };
    if let Some(after) = after.as_deref() {
        check(&[after])?;
        let errors = |table: &Table| {
            table.rows.iter().flatten().filter(|v| matches!(v.strip(), Value::Err(_))).count()
        };
        if !undoing && errors(after) > before.as_deref().map_or(0, errors) {
            return Err("El paso genera errores en las celdas y no se puede aplicar.");
        }
    }
    let pending = matches!(effect, Effect::Query | Effect::Stale);
    let summary = json!({
        "query": name, "before": {"rows": before.as_ref().map(|table| table.rows.len()), "columns": before.as_ref().map(|table| &table.cols), "step_count": steps(&m).len()},
        "after": {"rows": after.as_ref().map(|table| table.rows.len()), "columns": after.as_ref().map(|table| &table.cols), "step_count": steps(&candidate).len()},
        "rows_affected": before.as_deref().zip(after.as_deref()).map(|(before, after)| affected(before, after)), "refresh_required": pending
    });
    Ok(Change { name, m: candidate, summary, effect })
}

/// Una columna que desaparece no puede dejar rota una relación ni chocar con una columna calculada.
fn guard_columns(app: &App, table: &str, op: &Operation, before: &[(String, Vec<Cell>)], after: &Table) -> Result<(), &'static str> {
    let gone = |column: &str| {
        before.iter().any(|c| c.0.eq_ignore_ascii_case(column)) && !after.cols.iter().any(|c| c.eq_ignore_ascii_case(column))
    };
    if app.model.rels.iter().flat_map(|r| [&r.from, &r.to]).any(|(t, c)| t.eq_ignore_ascii_case(table) && gone(c)) {
        return Err("La columna participa en una relación; quita primero la relación.");
    }
    if let Operation::RenameColumn { new_name, .. } = op {
        if app.is_calc("column", Some(table), new_name) {
            return Err("El nombre nuevo debe ser distinto de los nombres existentes.");
        }
    }
    Ok(())
}

fn state_types((table, cols): &Data, meta: &[(String, Json)]) -> Vec<&'static str> {
    cols.iter().map(|(c, _)| {
        let key = format!("{table}[{c}]");
        meta.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key))
            .and_then(|(_, v)| v["dtype"].as_str()).and_then(ColType::from_id).map_or("", ColType::id)
    }).collect()
}

/// Las columnas resultantes y sus metadatos: formato, oculta y sensible siguen a la columna.
fn new_data(app: &App, (table, cols): &Data, types: &[&'static str], op: &Operation, after: &Table) -> NewData {
    let old_meta = column_meta(app, table);
    let entry = |column: &str| {
        let key = format!("{table}[{column}]");
        old_meta.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key)).map(|(_, v)| v.clone())
    };
    let mut after_meta = Vec::new();
    let mut after_cols = Vec::new();
    for (i, column) in after.cols.iter().enumerate() {
        let (source, forced) = match op {
            Operation::RenameColumn { column: old, new_name } if new_name == column => (old.as_str(), None),
            Operation::ChangeType { column: changed, data_type } if changed == column => (column.as_str(), Some(data_type.as_str())),
            Operation::SplitColumn { column: split, names, .. } if names.contains(column) => (split.as_str(), Some("text")),
            _ => (column.as_str(), None),
        };
        let previous = cols.iter().position(|c| c.0 == source);
        let dtype = match forced {
            Some("integer") => Some("int64"),
            Some("number") => Some("decimal"),
            Some("logical") => Some("bool"),
            Some(other) => ColType::from_id(other).map(ColType::id),
            None => previous.map(|p| types[p]),
        };
        let mut values: Vec<Cell> = after.rows.iter().map(|r| crate::m_cell(&r[i])).collect();
        if dtype == Some("int64") {
            for value in &mut values {
                if let Cell::Num(n) = value {
                    if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n < -(i64::MIN as f64) {
                        *value = Cell::Int(*n as i64);
                    }
                }
            }
        }
        let mut meta = entry(source).unwrap_or_else(|| json!({}));
        match dtype {
            Some(dtype) => meta["dtype"] = json!(dtype),
            None => {
                meta.as_object_mut().map(|o| o.remove("dtype"));
            }
        }
        after_meta.push((format!("{table}[{column}]"), meta));
        after_cols.push((column.clone(), values));
    }
    NewData { table: table.clone(), before: cols.clone(), before_meta: old_meta, after: after_cols, after_meta }
}

fn affected(before: &Table, after: &Table) -> usize {
    let removed_or_added = before.rows.len().abs_diff(after.rows.len());
    if before.cols != after.cols {
        before.rows.len().max(after.rows.len())
    } else if removed_or_added != 0 {
        removed_or_added
    } else {
        before
            .rows
            .iter()
            .zip(&after.rows)
            .filter(|(a, b)| {
                a.iter().zip(*b).any(|(a, b)| match (a.strip(), b.strip()) {
                    (Value::Err(a), Value::Err(b)) => {
                        a.reason != b.reason || a.message != b.message
                    }
                    (a, b) => a != b,
                })
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(m: Option<&str>) -> App {
        let mut app = App::new();
        let text = |v: &[Option<&str>]| v.iter().map(|v| v.map_or(Cell::Blank, |v| Cell::Str(v.into()))).collect();
        app.model.set_table("T", vec![
            ("ciudad".into(), text(&[Some("Lima"), Some("Lima"), None])),
            ("importe".into(), vec![Cell::Int(10), Cell::Int(10), Cell::Blank]),
        ]);
        if let Some(m) = m {
            app.queries.push(("T".into(), m.into()));
        }
        app
    }

    fn run(app: &mut App, op: Json) -> Result<Json, &'static str> {
        let op: Operation = serde_json::from_value(op).unwrap();
        prepare(app, "T", &op, false).map(|change| change.apply(app))
    }

    fn rows(app: &App) -> usize {
        app.model.tables[0].rows()
    }

    #[test]
    fn limpia_la_tabla_cargada_sin_leer_el_origen_y_se_deshace() {
        // una consulta cuyo archivo no existe: solo sirven los datos cargados
        for m in [Some(r#"Excel.Workbook(File.Contents("Z:/no/existe.xlsx"))"#), None] {
            let mut app = app(m);
            let before = app.model.tables[0].cols.clone();
            let summary = run(&mut app, json!({"operation":"remove_duplicates"})).unwrap();
            assert_eq!((rows(&app), summary["refresh_required"].as_bool()), (2, Some(false)));
            run(&mut app, json!({"operation":"filter_rows","column":"importe","operator":">","value":5})).unwrap();
            assert_eq!(rows(&app), 1);
            run(&mut app, json!({"operation":"undo_query_step"})).unwrap();
            run(&mut app, json!({"operation":"undo_query_step"})).unwrap();
            assert_eq!(app.model.tables[0].cols, before);
            assert_eq!(app.queries.len(), usize::from(m.is_some()), "una tabla sin consulta no gana ninguna");
        }
    }

    #[test]
    fn deshacer_sin_copia_no_mezcla_datos() {
        let mut queryless = app(None);
        run(&mut queryless, json!({"operation":"remove_duplicates"})).unwrap();
        queryless.project_serial += 1; // reabierto: las copias eran de la sesión
        assert!(run(&mut queryless, json!({"operation":"undo_query_step"})).is_err());
        assert_eq!(rows(&queryless), 2);

        let mut query = app(Some("Origen"));
        run(&mut query, json!({"operation":"remove_duplicates"})).unwrap();
        query.project_serial += 1;
        let summary = run(&mut query, json!({"operation":"undo_query_step"})).unwrap();
        assert_eq!(summary["refresh_required"], true);
        assert!(run(&mut query, json!({"operation":"remove_duplicates"})).is_err());
    }

    #[test]
    fn deshacer_tipo_de_texto_tras_reabrir_y_actualizar() {
        for legacy in [false, true] {
            let m = r#"let Source = #table({"importe"}, {{0.125}, {null}}) in Source"#;
            let mut original = App::new();
            original.load_query("T", m).unwrap();
            original.queries.push(("T".into(), m.into()));
            original.meta["cols"]["T[importe]"] = json!({
                "dtype": "percentage", "fmt": {"s": "0.0%"}, "summarize": "average"
            });
            run(&mut original, json!({"operation":"change_type","column":"importe","data_type":"text"})).unwrap();
            let mut saved = original.project_json();
            if legacy {
                let m = saved["queries"][0]["m"].as_str().unwrap();
                saved["queries"][0]["m"] = json!(m.replace(" /* Binam previous dtype: percentage */", ""));
            }
            let mut reopened = App::new();
            reopened.open_project(&saved).unwrap();
            assert!(matches!(reopened.model.tables[0].cols[0].1[0], Cell::Str(_)));
            let summary = run(&mut reopened, json!({"operation":"undo_query_step"})).unwrap();
            assert_eq!(summary["refresh_required"], true);
            reopened.refresh_all().unwrap();
            let (column, values) = &reopened.model.tables[0].cols[0];
            assert_eq!(values, &[Cell::Num(0.125), Cell::Blank]);
            assert_eq!(reopened.col_dtype("T", column, values), if legacy { "decimal" } else { "percentage" });
            let meta = &reopened.meta["cols"]["T[importe]"];
            assert_eq!(meta["fmt"], json!({"s": "0.0%"}));
            assert_eq!(meta["summarize"], "average");
        }
    }

    #[test]
    fn la_limpieza_no_redondea_los_identificadores_enteros() {
        let mut app = App::new();
        assert_eq!(app.handle("POST", "/api/import/csv?name=T",
            b"Id,Nombre\n9007199254740992, A \n9007199254740993, B \n").status, 200);
        let before = app.model.tables[0].cols.clone();
        let operation = json!({"operation":"trim_text","column":"Nombre"});
        assert_eq!(run(&mut app, operation.clone()).unwrap_err(),
            "La limpieza perdería precisión en algún entero de la tabla.");
        assert_eq!(app.model.tables[0].cols, before);

        assert_eq!(app.handle("POST", "/api/import/csv?name=T",
            b"Id,Nombre\n9007199254740992, A \n9007199254740994, B \n").status, 200);
        let ids = app.model.tables[0].cols[0].clone();
        run(&mut app, operation).unwrap();
        assert_eq!(app.model.tables[0].cols[0], ids);
    }

    #[test]
    fn la_limpieza_conserva_los_metadatos_de_otra_tabla_con_corchetes() {
        let mut app = app(None);
        app.model.set_table("T[2026]", vec![("ciudad".into(), vec![Cell::Str("Lima".into())])]);
        app.meta["cols"] = json!({
            "T[ciudad]": {"description": "Ciudad"},
            "T[2026][ciudad]": {"description": "Ciudad 2026"}
        });

        run(&mut app, json!({"operation":"rename_column","column":"ciudad","new_name":"lugar"})).unwrap();
        assert!(app.meta["cols"].get("T[ciudad]").is_none());
        assert_eq!(app.meta["cols"]["T[lugar]"]["description"], "Ciudad");
        assert_eq!(app.meta["cols"]["T[2026][ciudad]"]["description"], "Ciudad 2026");

        app.meta["cols"]["T[2026][ciudad]"]["description"] = json!("Editada");
        run(&mut app, json!({"operation":"undo_query_step"})).unwrap();
        assert!(app.meta["cols"].get("T[lugar]").is_none());
        assert_eq!(app.meta["cols"]["T[ciudad]"]["description"], "Ciudad");
        assert_eq!(app.meta["cols"]["T[2026][ciudad]"]["description"], "Editada");
    }

    #[test]
    fn los_metadatos_siguen_a_la_columna_y_las_relaciones_se_protegen() {
        let mut app = app(None);
        app.meta["cols"] = json!({"T[ciudad]": {"hidden": true}});
        run(&mut app, json!({"operation":"rename_column","column":"ciudad","new_name":"lugar"})).unwrap();
        assert_eq!(app.meta["cols"]["T[lugar]"]["hidden"], true);
        app.model.set_table("D", vec![("lugar".into(), vec![Cell::Str("Lima".into())])]);
        app.model.add_relationship(("T".into(), "lugar".into()), ("D".into(), "lugar".into())).unwrap();
        assert!(run(&mut app, json!({"operation":"remove_columns","columns":["lugar"]})).is_err());
    }
}
