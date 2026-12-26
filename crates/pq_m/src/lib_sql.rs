use crate::lib_remote::{arity, Opts};
use crate::net_policy::{sql_origin, SqlNetwork};
use crate::value::*;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use zeroize::Zeroizing;

pub mod dq;
mod sspi;
mod wire;

type Provider = dyn Fn(&str) -> Option<SqlCredentials>;

thread_local! {
    static CREDENTIALS: RefCell<Option<Rc<Provider>>> = const { RefCell::new(None) };
}

/// Host-only credentials for a canonical TDS origin. Neither field is an M value.
pub struct SqlCredentials {
    user: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl SqlCredentials {
    pub fn new(user: String, password: String) -> Self {
        Self {
            user: Zeroizing::new(user),
            password: Zeroizing::new(password),
        }
    }

    fn valid(&self) -> bool {
        !self.user.is_empty()
            && [&*self.user, &*self.password]
                .into_iter()
                .all(|s| s.encode_utf16().count() <= 128 && !s.contains('\0'))
    }
}

thread_local! {
    static WEB_CREDENTIALS: RefCell<Option<Rc<Provider>>> = const { RefCell::new(None) };
}

/// Same, for HTTP Basic (Web.Contents / OData.Feed): the provider receives the canonical origin of each request.
pub fn with_web_credentials<T>(
    provider: impl Fn(&str) -> Option<SqlCredentials> + 'static,
    run: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<Rc<Provider>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            WEB_CREDENTIALS.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(WEB_CREDENTIALS.with(|slot| slot.replace(Some(Rc::new(provider)))));
    run()
}

/// The `Authorization` value for this origin, if the host holds a credential for it.
pub(crate) fn web_authorization(origin: &str) -> Option<Zeroizing<String>> {
    let provider = WEB_CREDENTIALS.with(|slot| slot.borrow().clone())?;
    let creds = provider(origin).filter(SqlCredentials::valid)?;
    let pair = Zeroizing::new(format!("{}:{}", *creds.user, *creds.password));
    Some(Zeroizing::new(format!("Basic {}", crate::base64(pair.as_bytes()))))
}

thread_local! {
    static WEB_API_KEYS: std::cell::RefCell<Option<Rc<ApiKeys>>> = const { std::cell::RefCell::new(None) };
}
type ApiKeys = dyn Fn(&str) -> Option<Zeroizing<String>>;

/// Same, for `ApiKeyName`: the provider receives the canonical origin and returns its stored key.
pub fn with_web_api_keys<T>(provider: impl Fn(&str) -> Option<Zeroizing<String>> + 'static, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<Rc<ApiKeys>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            WEB_API_KEYS.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(WEB_API_KEYS.with(|slot| slot.replace(Some(Rc::new(provider)))));
    run()
}

pub(crate) fn web_api_key(origin: &str) -> Option<Zeroizing<String>> {
    let provider = WEB_API_KEYS.with(|slot| slot.borrow().clone())?;
    provider(origin).filter(|k| !k.is_empty())
}

/// Install the host credential store reader for this synchronous evaluation.
pub fn with_sql_credentials<T>(
    provider: impl Fn(&str) -> Option<SqlCredentials> + 'static,
    run: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<Rc<Provider>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CREDENTIALS.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(CREDENTIALS.with(|slot| slot.replace(Some(Rc::new(provider)))));
    run()
}

pub(super) fn failure(message: &'static str) -> MError {
    MError::new("DataSource.Error", message)
}

const NATIVE: &str = "OpenBI.Sql.Native";
const DEFERRED: &str = "OpenBI.Sql.NavigationData";
const MAX_NATIVE: usize = 64 * 1024;

#[derive(Clone)]
struct Source {
    server: String,
    database: Option<String>,
    connect: Duration,
    command: Duration,
    hierarchical: bool,
    integrated: bool,
}

impl Source {
    fn query(&self, query: &str) -> R<Table> {
        self.with_connection(|network, database, authentication| {
            wire::query(network, database, authentication, query, self.command)
        })
    }

    fn from_dq(source: &dq::DqSource, command: Duration) -> Self {
        Self {
            server: source.server().into(),
            database: Some(source.database().into()),
            connect: Duration::from_secs(30),
            command,
            hierarchical: false,
            integrated: source.integrated(),
        }
    }

    fn with_connection(
        &self,
        run: impl FnOnce(SqlNetwork, &str, wire::Authentication<'_>) -> R<Table>,
    ) -> R<Table> {
        let database = self.database.as_deref().unwrap_or("master");
        if !valid_database(database) {
            return err("Expression.Error", "Invalid SQL Server database name.");
        }
        let origin = sql_origin(&self.server)?;
        let network = SqlNetwork::authorize(&origin, self.connect)?;
        // LocalDB and local instance pipes are normally used with the Windows
        // identity: without a stored SQL login that is what they get.
        let provider = CREDENTIALS.with(|slot| slot.borrow().clone());
        let stored = provider
            .filter(|_| !self.integrated)
            .and_then(|get| get(&origin))
            .filter(SqlCredentials::valid);
        if self.integrated || network.is_pipe() && stored.is_none() {
            let target = network.service_principal();
            let mut context = sspi::acquire(&target)?;
            return run(
                network,
                database,
                wire::Authentication::Integrated(&mut *context),
            );
        }
        let creds = stored.ok_or_else(|| {
            MError::new(
                "Credentials.Required",
                "SQL Server credentials are required from the host credential store.",
            )
        })?;
        run(network, database, wire::Authentication::Sql(&creds))
    }

    fn native(&self, query: &str) -> R<Value> {
        read_only(query)?;
        self.query(query).map(|table| Value::Table(Rc::new(table)))
    }

    fn navigate(self) -> Value {
        let database = self.database.is_some();
        let mut table = self.navigation_schema();
        let source = self.clone();
        table.pending = Some(DeferredRows::new(move || {
            if database {
                source.objects()
            } else {
                source.databases()
            }
            .map(Rc::new)
        }));
        let mut value = Value::Table(Rc::new(table));
        if database {
            let native = Value::Func(Func::Builtin(
                NATIVE.into(),
                Rc::new(move |a| match a {
                    [Value::Text(query)] => self.native(query),
                    _ => err("Expression.Error", "SQL Server requires a text query."),
                }),
            ));
            value = Value::Meta(Rc::new(value), Rc::new(vec![(NATIVE.into(), native)]));
        }
        value
    }

    fn navigation_schema(&self) -> Table {
        let text = crate::ty::Ty::P("text");
        let data = crate::ty::Ty::P("table");
        match (self.database.is_some(), self.hierarchical) {
            (false, _) => {
                let mut schema = table(&["Name", "Data", "Kind"], vec![], &["Name"]);
                schema.types[1] = data;
                schema
            }
            (true, true) => {
                let mut schema = table(&["Schema", "Data"], vec![], &["Schema"]);
                schema.types[1] = crate::ty::nullable(data);
                schema
            }
            (true, false) => {
                let mut schema = table(
                    &["Name", "Data", "Schema", "Item", "Kind"],
                    vec![],
                    &["Schema", "Item"],
                );
                schema.types[2] = crate::ty::nullable(text);
                schema
            }
        }
    }

    fn databases(&self) -> R<Table> {
        let catalog = self.query("SELECT name FROM sys.databases WHERE state = 0 AND HAS_DBACCESS(name) = 1 ORDER BY name")?;
        let mut rows = Vec::new();
        for row in catalog.rows {
            let [Value::Text(name)] = row.as_slice() else {
                return Err(failure("Invalid SQL Server database catalog."));
            };
            if !valid_database(name) {
                return Err(failure("Invalid SQL Server database catalog."));
            }
            let database = Self {
                database: Some(name.clone()),
                ..self.clone()
            };
            rows.push(vec![
                Value::text(name),
                database.navigate(),
                Value::text("Database"),
            ]);
        }
        Ok(Table {
            rows,
            ..self.navigation_schema()
        })
    }

    fn objects(&self) -> R<Table> {
        let catalog = self.query(
            "SELECT s.name, o.name, CONVERT(nvarchar(5), CASE o.type WHEN 'V' THEN 'View' ELSE 'Table' END) \
             FROM sys.objects AS o JOIN sys.schemas AS s ON o.schema_id = s.schema_id \
             WHERE o.type IN ('U', 'V') AND o.is_ms_shipped = 0 ORDER BY s.name, o.name",
        )?;
        let mut rows = Vec::new();
        let mut schemas = std::collections::BTreeMap::<String, Vec<Vec<Value>>>::new();
        for row in catalog.rows {
            let [Value::Text(schema), Value::Text(item), Value::Text(kind)] = row.as_slice() else {
                return Err(failure("Invalid SQL Server object catalog."));
            };
            if !valid_database(schema)
                || !valid_database(item)
                || !matches!(kind.as_str(), "Table" | "View")
            {
                return Err(failure("Invalid SQL Server object catalog."));
            }
            let source = self.clone();
            let query = format!("SELECT * FROM {}.{}", identifier(schema), identifier(item));
            let data = defer(move || source.query(&query).map(|t| Value::Table(Rc::new(t))));
            let mut row = vec![Value::text(item), data];
            if self.hierarchical {
                row.push(Value::text(item));
                row.push(Value::text(kind));
                schemas.entry(schema.clone()).or_default().push(row);
            } else {
                row.extend([Value::text(schema), Value::text(item), Value::text(kind)]);
                rows.push(row);
            }
        }
        if self.hierarchical {
            rows = schemas
                .into_iter()
                .map(|(schema, rows)| {
                    let children = table(&["Name", "Data", "Item", "Kind"], rows, &["Item"]);
                    vec![Value::text(schema), Value::Table(Rc::new(children))]
                })
                .collect();
        }
        Ok(Table {
            rows,
            ..self.navigation_schema()
        })
    }
}

fn table(columns: &[&str], rows: Vec<Vec<Value>>, key: &[&str]) -> Table {
    let mut table = Table::new(columns.iter().map(|s| (*s).into()).collect(), rows);
    table.types = columns
        .iter()
        .map(|c| {
            if *c == "Data" {
                crate::ty::any()
            } else {
                crate::ty::Ty::P("text")
            }
        })
        .collect();
    table.keys.push(crate::ty::Key {
        cols: key.iter().map(|c| (*c).into()).collect(),
        primary: true,
    });
    table
}

fn identifier(name: &str) -> String {
    format!("[{}]", name.replace(']', "]]"))
}

fn valid_database(name: &str) -> bool {
    !name.is_empty() && name.encode_utf16().count() <= 128 && !name.chars().any(char::is_control)
}

// Navigation carries a callable internally but presents a table to M. Loading
// a Data cell is explicit, so browsing the catalog never scans every object.
fn defer(load: impl Fn() -> R<Value> + 'static) -> Value {
    let cache = OnceCell::new();
    let thunk = Value::Func(Func::Builtin(
        DEFERRED.into(),
        Rc::new(move |_| {
            if let Some(value) = cache.get() {
                return Ok(Value::clone(value));
            }
            let value = load()?;
            let _ = cache.set(value.clone());
            Ok(value)
        }),
    ));
    Value::Meta(
        Rc::new(Value::Table(Rc::new(Table::new(vec![], vec![])))),
        Rc::new(vec![(DEFERRED.into(), thunk)]),
    )
}

fn internal_callback<'a>(value: &'a Value, key: &str) -> Option<&'a Func> {
    let Value::Meta(_, fields) = value else {
        return None;
    };
    fields.iter().find_map(|(name, value)| match value {
        Value::Func(f @ Func::Builtin(tag, _)) if name == key && tag == key => Some(f),
        _ => None,
    })
}

pub(crate) fn load_cell(value: Value) -> R<Value> {
    match internal_callback(&value, DEFERRED) {
        Some(Func::Builtin(_, load)) => load(&[]),
        _ => Ok(value),
    }
}

pub(crate) fn is_deferred_cell(value: &Value) -> bool {
    internal_callback(value, DEFERRED).is_some()
        || matches!(value.strip(), Value::Table(t) if t.pending.as_ref().is_some_and(|p| p.can_load()))
}

pub(crate) fn native_query(args: &[Value]) -> R<Value> {
    arity(args.len(), 2, 4)?;
    if args
        .iter()
        .skip(2)
        .any(|v| !matches!(v.strip(), Value::Null))
    {
        return err(
            "Expression.Error",
            "SQL Server native query parameters and options are unsupported.",
        );
    }
    match internal_callback(&args[0], NATIVE) {
        Some(Func::Builtin(_, query)) => query(&args[1..2]),
        _ => err(
            "Expression.Error",
            "Value.NativeQuery requires a SQL Server database target.",
        ),
    }
}

pub(crate) fn source(server: &str, database: Option<&str>, opts: Opts<'_>) -> R<Value> {
    let mut source = Source {
        server: server.to_owned(),
        database: database.map(str::to_owned),
        connect: Duration::from_secs(30),
        // the query timeout follows the host's evaluation limit (60 s by default, up to 10 min)
        command: Duration::from_secs(match crate::timeout_secs() { 0 => 600, s => s.clamp(60, 600) }),
        hierarchical: false,
        integrated: false,
    };
    let mut query = None;
    for (name, value) in opts.unwrap_or_default() {
        match (name.as_str(), value.strip()) {
            ("AuthenticationKind", Value::Text(kind)) if kind == "Windows" => {
                source.integrated = true;
            }
            ("AuthenticationKind", Value::Text(kind)) if kind == "Sql" => {
                source.integrated = false;
            }
            ("AuthenticationKind", Value::Text(_)) => {
                return err(
                    "Expression.Error",
                    "AuthenticationKind must be Sql or Windows.",
                );
            }
            ("Query", Value::Text(sql)) => query = Some(sql),
            ("HierarchicalNavigation", Value::Bool(value)) => source.hierarchical = *value,
            ("CommandTimeout" | "ConnectionTimeout", Value::Duration(seconds)) => {
                if !seconds.is_finite() || *seconds <= 0.0 {
                    return err(
                        "Expression.Error",
                        "SQL Server timeouts must be positive and finite.",
                    );
                }
                let timeout = Duration::from_secs_f64(seconds.clamp(0.001, 600.0));
                if name == "CommandTimeout" {
                    source.command = timeout;
                } else {
                    source.connect = timeout.min(Duration::from_secs(30));
                }
            }
            (_, Value::Null) | ("CreateNavigationProperties", Value::Bool(false)) => {}
            _ => return Err(failure("This SQL Server option is unsupported.")),
        }
    }
    match query {
        Some(sql) => source.native(sql),
        None => Ok(source.navigate()),
    }
}

fn read_only(sql: &str) -> R<()> {
    read_only_with_limit(sql, MAX_NATIVE)
}

fn read_only_with_limit(sql: &str, max_bytes: usize) -> R<()> {
    let denied = || {
        MError::new(
            "Permission.Required",
            "SQL Server native queries require a single read-only SELECT or WITH statement.",
        )
    };
    if sql.len() > max_bytes
        || sql
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(denied());
    }
    let input = sql.as_bytes();
    let mut i = 0;
    let mut initial = None;
    let mut select = false;
    let mut end = false;
    let mut depth = 0usize;
    let mut set_operator = false;
    while i < input.len() {
        match input[i] {
            b if b.is_ascii_whitespace() => i += 1,
            b'-' if input.get(i + 1) == Some(&b'-') => {
                i += 2;
                while i < input.len() && !matches!(input[i], b'\r' | b'\n') {
                    i += 1;
                }
            }
            b'/' if input.get(i + 1) == Some(&b'*') => {
                i += 2;
                let mut depth = 1;
                while depth > 0 {
                    match input.get(i..i + 2) {
                        Some(b"/*") => {
                            depth += 1;
                            i += 2;
                        }
                        Some(b"*/") => {
                            depth -= 1;
                            i += 2;
                        }
                        Some(_) => i += 1,
                        None => return Err(denied()),
                    }
                }
            }
            _ if end => return Err(denied()),
            b';' if select && depth == 0 => {
                end = true;
                i += 1;
            }
            b'(' if initial.is_some() => {
                depth += 1;
                i += 1;
            }
            b')' if depth > 0 => {
                depth -= 1;
                i += 1;
            }
            b if initial.is_some() && matches!(b, b'\'' | b'"' | b'[') => {
                let close = if b == b'[' { b']' } else { b };
                i += 1;
                loop {
                    let byte = *input.get(i).ok_or_else(denied)?;
                    i += 1;
                    if byte == close {
                        if input.get(i) == Some(&close) {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                }
            }
            b if b.is_ascii_alphabetic() || b == b'_' => {
                let start = i;
                i += 1;
                while input.get(i).is_some_and(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'#' | b'@')
                }) {
                    i += 1;
                }
                let word = sql[start..i].to_ascii_uppercase();
                if initial.is_none() {
                    if !matches!(word.as_str(), "SELECT" | "WITH") {
                        return Err(denied());
                    }
                    initial = Some(());
                }
                if matches!(
                    word.as_str(),
                    "INTO"
                        | "INSERT"
                        | "UPDATE"
                        | "DELETE"
                        | "MERGE"
                        | "TRUNCATE"
                        | "EXEC"
                        | "EXECUTE"
                        | "CREATE"
                        | "ALTER"
                        | "DROP"
                        | "GRANT"
                        | "DENY"
                        | "REVOKE"
                        | "BACKUP"
                        | "RESTORE"
                        | "BULK"
                        | "DECLARE"
                        | "SET"
                        | "BEGIN"
                        | "COMMIT"
                        | "ROLLBACK"
                        | "SAVE"
                        | "USE"
                        | "DBCC"
                        | "WAITFOR"
                        | "KILL"
                        | "SHUTDOWN"
                        | "RECONFIGURE"
                        | "NEXT"
                        | "CHECKPOINT"
                        | "WRITETEXT"
                        | "UPDATETEXT"
                        | "SEND"
                        | "RECEIVE"
                        | "MOVE"
                        | "GET"
                        | "ENABLE"
                        | "DISABLE"
                        | "PRINT"
                        | "RAISERROR"
                        | "THROW"
                        | "RETURN"
                        | "IF"
                        | "WHILE"
                        | "GOTO"
                        | "BREAK"
                        | "CONTINUE"
                        | "SIGNATURE"
                        | "CONVERSATION"
                        | "CURSOR"
                        | "DEALLOCATE"
                        | "OPEN"
                        | "CLOSE"
                        | "REVERT"
                        | "UNBIND"
                        | "OPENROWSET"
                        | "OPENQUERY"
                        | "OPENDATASOURCE"
                        | "UPDLOCK"
                        | "XLOCK"
                ) {
                    return Err(denied());
                }
                if depth == 0 {
                    match word.as_str() {
                        "SELECT" if select && !set_operator => return Err(denied()),
                        "SELECT" => {
                            select = true;
                            set_operator = false;
                        }
                        "UNION" | "INTERSECT" | "EXCEPT" => set_operator = true,
                        "ALL" if set_operator => {}
                        _ => set_operator = false,
                    }
                }
            }
            // SQL Server treats non-ASCII characters as identifier characters,
            // but permissive Unicode whitespace can hide syntax boundaries.
            b if initial.is_some() && b.is_ascii() && !matches!(b, b';' | b')') => i += 1,
            _ => return Err(denied()),
        }
    }
    if select && depth == 0 {
        Ok(())
    } else {
        Err(denied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_read_queries() {
        for sql in [
            "SELECT 1",
            "/* a /* b */ */ WITH x AS (SELECT 1 AS a) SELECT a FROM x;",
            "SELECT 'a''; EXEC', [SET], \"DROP\" -- DELETE",
        ] {
            assert!(read_only(sql).is_ok(), "{sql}");
        }
        for sql in [
            "SELECT 1; SELECT 2",
            "SELECT * INTO copy FROM src",
            "SELECT NEXT VALUE FOR s",
            "WITH x AS (SELECT 1 AS a) DELETE FROM x",
            "SELECT 1 EXEC p",
            "SELECT 1; /* x */ EXEC p",
            "SELECT * FROM OPENROWSET('x', 'y', 'z')",
            "SELECT 'incomplete",
            "WITH x AS (SELECT 1 AS a) UPDATE t SET a=1",
        ] {
            assert!(read_only(sql).is_err(), "{sql}");
        }
    }
}
