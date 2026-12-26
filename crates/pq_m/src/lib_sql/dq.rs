//! Translation of a closed subset of M and a typed visual request to SQL Server.

use super::{identifier, read_only_with_limit, valid_database, Source};
use crate::parser::{parse, Expr};
use crate::sql_origin;
use crate::value::{MError, Table, R};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::time::Duration;

pub use super::wire::{Limits, SqlParam};

const MAX_COLUMNS: usize = 1024;
const MAX_ROWS: usize = 1_000_000;
const MAX_PARAMS: usize = 2098; // SQL Server also counts the statement and parameter declaration.
const MAX_STATEMENT_BYTES: usize = 1024 * 1024;

pub type DqError = MError;

fn unsupported() -> DqError {
    MError::new(
        "DQ010",
        "El origen no es una tabla de SQL Server o usa pasos que Binam Data no traduce.",
    )
}

#[derive(Clone, Debug)]
pub struct DqSource {
    server: String,
    database: String,
    schema: String,
    object: String,
    integrated: bool,
    projection: Projection,
    columns: BTreeMap<String, String>,
}

impl DqSource {
    pub fn server(&self) -> &str {
        &self.server
    }
    pub fn database(&self) -> &str {
        &self.database
    }
    pub fn schema(&self) -> &str {
        &self.schema
    }
    pub fn object(&self) -> &str {
        &self.object
    }
    pub fn integrated(&self) -> bool {
        self.integrated
    }
    pub fn columns(&self) -> &BTreeMap<String, String> {
        &self.columns
    }

    pub fn origin(&self) -> R<String> {
        sql_origin(&self.server)
    }

    /// Bind the final column names from trusted model metadata before building SQL.
    /// The keys in the resulting map are model names and the values are SQL names.
    pub fn with_model_columns<'a>(mut self, columns: impl IntoIterator<Item = &'a str>) -> R<Self> {
        let mut known = BTreeMap::new();
        for name in columns {
            check_identifier(name)?;
            let physical = self.projection.physical(name).ok_or_else(unsupported)?;
            if known.insert(name.to_owned(), physical.to_owned()).is_some()
                || known.len() > MAX_COLUMNS
            {
                return Err(unsupported());
            }
        }
        self.columns = known;
        Ok(self)
    }

    fn quoted_column(&self, name: &str) -> R<String> {
        self.columns
            .get(name)
            .map(|name| identifier(name))
            .ok_or_else(unsupported)
    }

    fn selected_column(&self, name: &str) -> R<String> {
        let quoted = self.quoted_column(name)?;
        Ok(if self.columns[name] == name {
            quoted
        } else {
            format!("{quoted} AS {}", identifier(name))
        })
    }
}

// Missing entries refer to source columns until an explicit SelectColumns closes the set.
#[derive(Clone, Debug, Default)]
struct Projection {
    overrides: BTreeMap<String, Option<String>>,
    closed: bool,
}

impl Projection {
    fn physical<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        match self.overrides.get(name) {
            Some(value) => value.as_deref(),
            None => (!self.closed).then_some(name),
        }
    }

    fn select(&mut self, columns: &[&str]) -> R<()> {
        let mut selected = BTreeMap::new();
        for &name in columns {
            let physical = self.physical(name).ok_or_else(unsupported)?.to_owned();
            if selected.insert(name.to_owned(), Some(physical)).is_some() {
                return Err(unsupported());
            }
        }
        self.overrides = selected;
        self.closed = true;
        Ok(())
    }

    fn remove(&mut self, name: &str) -> R<()> {
        self.physical(name).ok_or_else(unsupported)?;
        self.overrides.insert(name.to_owned(), None);
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> R<()> {
        let physical = self.physical(from).ok_or_else(unsupported)?.to_owned();
        if from != to {
            if self.overrides.get(to).is_some_and(Option::is_some) {
                return Err(unsupported());
            }
            self.remove(from)?;
            self.overrides.insert(to.to_owned(), Some(physical));
        }
        Ok(())
    }
}

fn check_identifier(name: &str) -> R<()> {
    if !valid_database(name) || name.contains(['\u{2028}', '\u{2029}']) {
        return Err(unsupported());
    }
    Ok(())
}

fn literal(expr: &Expr) -> R<&str> {
    match expr {
        Expr::Str(text) => Ok(text),
        _ => Err(unsupported()),
    }
}

fn name_literal(expr: &Expr) -> R<&str> {
    let name = literal(expr)?;
    check_identifier(name)?;
    Ok(name)
}

struct Partition<'a> {
    bindings: BTreeMap<&'a str, &'a Expr>,
    visited: BTreeSet<&'a str>,
}

impl<'a> Partition<'a> {
    fn resolve(&mut self, mut expr: &'a Expr) -> R<&'a Expr> {
        let mut chain = BTreeSet::new();
        while let Expr::Id(name) = expr {
            if !chain.insert(name.as_str()) {
                return Err(unsupported());
            }
            expr = self.bindings.get(name.as_str()).ok_or_else(unsupported)?;
            self.visited.insert(name);
        }
        Ok(expr)
    }

    fn function(&self, expr: &'a Expr) -> R<&'a str> {
        match expr {
            Expr::Id(name) if !self.bindings.contains_key(name.as_str()) => Ok(name),
            _ => Err(unsupported()),
        }
    }

    fn table(&mut self, mut expr: &'a Expr) -> R<DqSource> {
        let mut steps = Vec::new();
        loop {
            expr = self.resolve(expr)?;
            match expr {
                Expr::Call(function, args) if steps.len() < 64 => {
                    let function = self.function(function)?;
                    let [input, spec] = args.as_slice() else {
                        return Err(unsupported());
                    };
                    match function {
                        "Table.SelectColumns" | "Table.RemoveColumns" | "Table.RenameColumns" => {
                            steps.push((function, spec));
                            expr = input;
                        }
                        _ => return Err(unsupported()),
                    }
                }
                Expr::Field(input, field, false) if field == "Data" => {
                    let Expr::Index(database, key, false) = self.resolve(input)? else {
                        return Err(unsupported());
                    };
                    let mut source = self.database(database, key)?;
                    for (function, spec) in steps.into_iter().rev() {
                        apply_step(&mut source.projection, function, spec)?;
                    }
                    return Ok(source);
                }
                _ => return Err(unsupported()),
            }
        }
    }

    fn database(&mut self, database: &'a Expr, key: &Expr) -> R<DqSource> {
        let Expr::Call(function, args) = self.resolve(database)? else {
            return Err(unsupported());
        };
        if self.function(function)? != "Sql.Database" {
            return Err(unsupported());
        }
        let (server, database, options) = match args.as_slice() {
            [server, database] => (server, database, &[][..]),
            [server, database, Expr::Record(options)] => (server, database, options.as_slice()),
            _ => return Err(unsupported()),
        };
        let mut integrated = false;
        let mut seen = BTreeSet::new();
        for (name, value) in options {
            if !seen.insert(name) {
                return Err(unsupported());
            }
            match (name.as_str(), value) {
                ("AuthenticationKind", Expr::Str(kind)) if kind == "Windows" => integrated = true,
                ("AuthenticationKind", Expr::Str(kind)) if kind == "Sql" => {}
                ("CreateNavigationProperties" | "HierarchicalNavigation", Expr::Bool(false)) => {}
                _ => return Err(unsupported()),
            }
        }
        let Expr::Record(fields) = key else {
            return Err(unsupported());
        };
        let [(first, x), (second, y)] = fields.as_slice() else {
            return Err(unsupported());
        };
        let (schema, object) = match (first.as_str(), second.as_str()) {
            ("Schema", "Item") => (x, y),
            ("Item", "Schema") => (y, x),
            _ => return Err(unsupported()),
        };
        let source = DqSource {
            server: literal(server)?.into(),
            database: name_literal(database)?.into(),
            schema: name_literal(schema)?.into(),
            object: name_literal(object)?.into(),
            integrated,
            projection: Projection::default(),
            columns: BTreeMap::new(),
        };
        source.origin().map_err(|_| unsupported())?;
        Ok(source)
    }
}

fn apply_step(projection: &mut Projection, function: &str, spec: &Expr) -> R<()> {
    if function == "Table.RenameColumns" {
        let Expr::List(items) = spec else {
            return Err(unsupported());
        };
        let mut rename_pair = |pair: &[Expr]| {
            let [from, to] = pair else {
                return Err(unsupported());
            };
            projection.rename(name_literal(from)?, name_literal(to)?)
        };
        if matches!(items.first(), Some(Expr::Str(_))) {
            return rename_pair(items);
        }
        for item in items {
            let Expr::List(pair) = item else {
                return Err(unsupported());
            };
            rename_pair(pair)?;
        }
        return Ok(());
    }
    let columns = match spec {
        Expr::List(items) => items.iter().map(name_literal).collect::<R<Vec<_>>>()?,
        _ => vec![name_literal(spec)?],
    };
    if function == "Table.SelectColumns" {
        projection.select(&columns)?;
    } else {
        for name in columns {
            projection.remove(name)?;
        }
    }
    Ok(())
}

/// Recognize a partition without evaluating M, resolving DNS or discovering a schema.
pub fn recognize_partition(m_text: &str) -> Result<DqSource, DqError> {
    if m_text.len() > 64 * 1024 {
        return Err(unsupported());
    }
    let ast = parse(m_text).map_err(|_| unsupported())?;
    let (bindings, body) = match &ast {
        Expr::Let(bindings, body) => (bindings.as_slice(), body.as_ref()),
        _ => (&[][..], &ast),
    };
    let mut partition = Partition {
        bindings: BTreeMap::new(),
        visited: BTreeSet::new(),
    };
    for (name, value) in bindings {
        if partition.bindings.insert(name.as_str(), value).is_some() {
            return Err(unsupported());
        }
    }
    let source = partition.table(body)?;
    if partition.visited.len() != partition.bindings.len() {
        return Err(unsupported());
    }
    Ok(source)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pred {
    Compare {
        column: String,
        op: CompareOp,
        value: SqlParam,
    },
    In {
        column: String,
        values: Vec<SqlParam>,
        negated: bool,
    },
    Between {
        column: String,
        low: SqlParam,
        high: SqlParam,
        negated: bool,
    },
    IsNull {
        column: String,
        negated: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aggregate {
    CountRows,
    Count(String),
    Sum(String),
    Min(String),
    Max(String),
    Average(String),
    DistinctCount(String),
}

#[derive(Clone, Debug)]
pub struct DqRequest {
    pub columns: Vec<String>,
    pub predicates: Vec<Pred>,
    pub group_by: Vec<String>,
    pub aggregates: Vec<Aggregate>,
    pub top: usize,
}

impl Default for DqRequest {
    fn default() -> Self {
        Self {
            columns: Vec::new(),
            predicates: Vec::new(),
            group_by: Vec::new(),
            aggregates: Vec::new(),
            top: MAX_ROWS + 1,
        }
    }
}

fn parameter(params: &mut Vec<SqlParam>, value: &SqlParam) -> R<String> {
    if params.len() >= MAX_PARAMS || matches!(value, SqlParam::Float(value) if !value.is_finite()) {
        return Err(unsupported());
    }
    params.push(value.clone());
    Ok(format!("@p{}", params.len()))
}

fn null_test(col: &str, negated: bool) -> String {
    let op = if negated { "IS NOT NULL" } else { "IS NULL" };
    format!("{col} {op}")
}

fn predicate(source: &DqSource, predicate: &Pred, params: &mut Vec<SqlParam>) -> R<String> {
    match predicate {
        Pred::IsNull { column, negated } => Ok(null_test(&source.quoted_column(column)?, *negated)),
        Pred::Compare { column, op, value } => {
            let col = source.quoted_column(column)?;
            let operator = match op {
                CompareOp::Eq => "=",
                CompareOp::Ne => "<>",
                CompareOp::Lt => "<",
                CompareOp::Le => "<=",
                CompareOp::Gt => ">",
                CompareOp::Ge => ">=",
            };
            if matches!(value, SqlParam::Null) {
                return match op {
                    CompareOp::Eq => Ok(null_test(&col, false)),
                    CompareOp::Ne => Ok(null_test(&col, true)),
                    _ => Err(unsupported()),
                };
            }
            Ok(format!("{col} {operator} {}", parameter(params, value)?))
        }
        Pred::Between {
            column,
            low,
            high,
            negated,
        } => {
            let col = source.quoted_column(column)?;
            if matches!(low, SqlParam::Null) || matches!(high, SqlParam::Null) {
                return Err(unsupported());
            }
            let low = parameter(params, low)?;
            let high = parameter(params, high)?;
            let operator = if *negated { "NOT BETWEEN" } else { "BETWEEN" };
            Ok(format!("{col} {operator} {low} AND {high}"))
        }
        Pred::In {
            column,
            values,
            negated,
        } => {
            let col = source.quoted_column(column)?;
            if values.is_empty() || values.len() > 1000 {
                return Err(unsupported());
            }
            let mut includes_null = false;
            let mut placeholders = Vec::new();
            for value in values {
                if matches!(value, SqlParam::Null) {
                    includes_null = true;
                } else {
                    placeholders.push(parameter(params, value)?);
                }
            }
            if placeholders.is_empty() {
                return Ok(null_test(&col, *negated));
            }
            let operator = if *negated { "NOT IN" } else { "IN" };
            let list = placeholders.join(", ");
            let mut condition = format!("{col} {operator} ({list})");
            match (*negated, includes_null) {
                (false, true) | (true, false) => {
                    condition = format!("({condition} OR {})", null_test(&col, false));
                }
                (true, true) => {
                    condition = format!("({condition} AND {})", null_test(&col, true));
                }
                (false, false) => {}
            }
            Ok(condition)
        }
    }
}

fn aggregate(source: &DqSource, aggregate: &Aggregate) -> R<String> {
    let column = |name: &str| source.quoted_column(name);
    Ok(match aggregate {
        Aggregate::CountRows => "COUNT_BIG(*)".into(),
        Aggregate::Count(name) => format!("COUNT_BIG({})", column(name)?),
        Aggregate::Sum(name) => format!("SUM(CAST({} AS float))", column(name)?),
        Aggregate::Min(name) => format!("MIN({})", column(name)?),
        Aggregate::Max(name) => format!("MAX({})", column(name)?),
        Aggregate::Average(name) => format!("AVG(CAST({} AS float))", column(name)?),
        Aggregate::DistinctCount(name) => {
            let col = column(name)?;
            format!("COUNT_BIG(DISTINCT {col}) + MAX(CASE WHEN {col} IS NULL THEN 1 ELSE 0 END)")
        }
    })
}

/// Generate one read-only statement. Model column names are resolved through the
/// bound catalog and predicate values travel separately as TDS RPC parameters.
pub fn build_select(
    source: &DqSource,
    request: &DqRequest,
) -> Result<(String, Vec<SqlParam>), DqError> {
    build_select_with_top(source, request, request.top)
}

fn build_select_with_top(
    source: &DqSource,
    request: &DqRequest,
    top: usize,
) -> R<(String, Vec<SqlParam>)> {
    if !(1..=MAX_ROWS + 1).contains(&request.top)
        || request
            .columns
            .len()
            .saturating_add(request.aggregates.len())
            > MAX_COLUMNS
        || request.group_by.len() > MAX_COLUMNS
        || request.predicates.len() > MAX_PARAMS
    {
        return Err(unsupported());
    }
    let projected: BTreeSet<_> = request.columns.iter().collect();
    let grouped: BTreeSet<_> = request.group_by.iter().collect();
    if projected.len() != request.columns.len()
        || grouped.len() != request.group_by.len()
        || ((!grouped.is_empty() || !request.aggregates.is_empty()) && projected != grouped)
    {
        return Err(unsupported());
    }
    let mut columns = request
        .columns
        .iter()
        .map(|name| source.selected_column(name))
        .collect::<R<Vec<_>>>()?;
    for (index, op) in request.aggregates.iter().enumerate() {
        let alias = format!("__binam_agg{}", index + 1);
        if request
            .columns
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&alias))
        {
            return Err(unsupported());
        }
        columns.push(format!(
            "{} AS {}",
            aggregate(source, op)?,
            identifier(&alias)
        ));
    }
    if columns.is_empty() {
        // Preserve cardinality for local COUNTROWS when no field values are needed.
        columns.push("1 AS [__binam_row]".into());
    }
    let mut sql = format!(
        "SELECT TOP ({}) {} FROM {}.{}",
        top,
        columns.join(", "),
        identifier(source.schema()),
        identifier(source.object()),
    );
    let mut params = Vec::new();
    if !request.predicates.is_empty() {
        let predicates = request
            .predicates
            .iter()
            .map(|pred| predicate(source, pred, &mut params))
            .collect::<R<Vec<_>>>()?;
        sql.push_str(" WHERE ");
        sql.push_str(&predicates.join(" AND "));
    }
    if !request.group_by.is_empty() {
        let group = request
            .group_by
            .iter()
            .map(|name| source.quoted_column(name))
            .collect::<R<Vec<_>>>()?;
        sql.push_str(" GROUP BY ");
        sql.push_str(&group.join(", "));
    }
    read_only_with_limit(&sql, MAX_STATEMENT_BYTES).map_err(|_| unsupported())?;
    Ok((sql, params))
}

/// Execute a generated SELECT using the current network policy and credential store.
pub fn run(source: &DqSource, request: &DqRequest, limits: &Limits) -> R<Table> {
    run_with_timeout(source, request, limits, Duration::from_secs(30))
}

pub fn run_with_timeout(
    source: &DqSource,
    request: &DqRequest,
    limits: &Limits,
    timeout: Duration,
) -> R<Table> {
    if limits
        .cancel
        .as_ref()
        .is_some_and(|flag| flag.load(Ordering::Acquire))
    {
        return Err(MError::new(
            "DQ.Cancelled",
            "Se canceló la consulta DirectQuery.",
        ));
    }
    let defaults = Limits::directquery();
    let limits = Limits {
        rows: limits.rows.min(defaults.rows),
        cells: limits.cells.min(defaults.cells),
        bytes: limits.bytes.min(defaults.bytes),
        cancel: limits.cancel.clone(),
    };
    let (sql, params) = build_select_with_top(source, request, request.top.min(limits.rows + 1))?;
    let timeout = timeout.clamp(Duration::from_secs(5), Duration::from_secs(300));
    let connection = Source::from_dq(source, timeout);
    connection
        .with_connection(|network, db, authentication| {
            super::wire::query_params(network, db, authentication, &sql, &params, limits, timeout)
        })
        .map_err(|error| match error.reason.as_str() {
            "Credentials.Required" if !crate::net_policy::enabled() => {
                MError::new("DQ050", "Las conexiones de red están desactivadas.")
            }
            "Credentials.Required" => MError::new(
                "DQ052",
                "Se requieren credenciales de SQL Server del almacén.",
            ),
            "Permission.Required" => MError::new(
                "DQ051",
                "El origen de SQL Server no está aprobado en esta sesión.",
            ),
            _ => error,
        })
}
