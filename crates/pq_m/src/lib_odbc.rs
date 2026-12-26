//! ODBC: Odbc.DataSource, Odbc.Query and Odbc.InferOptions over the ODBC driver manager of Windows (odbc32.dll), loaded at run time
//! (LoadLibraryW + GetProcAddress, no crate and no import library: Binam Data still starts on machines without ODBC, and on other systems the
//! functions fail with a clear message). Shapes and types were measured against the engine with oracle/m_odbc.txt (notes/29-conectores-locales.md).
//!
//! Safety rules (differences from the engine, deliberate):
//! - only a single SELECT/WITH statement runs (`check_read_only`); the engine runs anything (a measured `drop table` deleted a file);
//! - the connection asks for SQL_ATTR_ACCESS_MODE = READ_ONLY, never shows a driver dialog (SQL_DRIVER_NOPROMPT) and is closed after each call;
//! - a source needs credentials registered in memory first (`set_credentials`, empty = implicit); user and password are appended only when
//!   connecting and are never part of the M text, never written to disk and never shown in errors;
//! - every call is bound by the evaluation time limit (BINAM_M_TIMEOUT_SECS): query timeout attribute + a watchdog that cancels the statement.

use crate::value::*;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Default)]
pub struct Opts {
    pub hier: bool,
    pub command_timeout: Option<f64>,
    pub connection_timeout: Option<f64>,
}

static CREDS: Mutex<Option<HashMap<String, (String, String)>>> = Mutex::new(None);
static ALLOW_ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

type Provider = std::rc::Rc<dyn Fn(&str) -> Option<(String, String)>>;

thread_local! {
    static STORED: std::cell::RefCell<Option<Provider>> = const { std::cell::RefCell::new(None) };
}

/// Credentials kept by the host (by normalised path), for this synchronous evaluation. Those typed in this session win.
pub fn with_credentials<T>(provider: impl Fn(&str) -> Option<(String, String)> + 'static, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<Provider>);
    impl Drop for Restore {
        fn drop(&mut self) {
            STORED.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(STORED.with(|slot| slot.replace(Some(std::rc::Rc::new(provider)))));
    run()
}

fn stored(path: &str) -> Option<(String, String)> {
    let provider = STORED.with(|slot| slot.borrow().clone())?;
    provider(path)
}

/// Test hook: every source counts as approved with implicit credentials (the web app never calls this).
pub fn allow_all(on: bool) {
    ALLOW_ALL.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Register (or replace) the credentials of a data source path (see `normalize`). Memory only.
pub fn set_credentials(path: &str, uid: &str, pwd: &str) {
    CREDS.lock().unwrap().get_or_insert_with(HashMap::new).insert(path.to_string(), (uid.to_string(), pwd.to_string()));
}

pub fn forget_credentials(path: Option<&str>) {
    let mut g = CREDS.lock().unwrap();
    match (g.as_mut(), path) {
        (Some(m), Some(p)) => {
            m.remove(p);
        }
        (Some(m), None) => m.clear(),
        _ => {}
    }
}

pub fn has_credentials(path: &str) -> bool {
    ALLOW_ALL.load(std::sync::atomic::Ordering::Relaxed) || CREDS.lock().unwrap().as_ref().is_some_and(|m| m.contains_key(path)) || stored(path).is_some()
}

fn creds_of(path: &str) -> (String, String) {
    let memory = CREDS.lock().unwrap().as_ref().and_then(|m| m.get(path).cloned());
    memory.or_else(|| stored(path)).unwrap_or_default()
}

/// Property names that carry a secret: they are never kept in a connection string saved with a project.
pub fn is_secret_key(k: &str) -> bool {
    let k = k.trim().to_lowercase();
    matches!(k.as_str(), "pwd" | "password" | "passwd" | "uid" | "user" | "user id" | "username" | "trusted_connection" | "integrated security")
        || ["pass", "pwd", "secret", "token", "accesskey", "accountkey", "apikey", "sharedaccess", "sas"].iter().any(|s| k.contains(s))
}

/// Split a connection string into (key, value) pairs; values may be braced (`{a;b}`), `}}` is a literal `}`.
pub fn split_conn(s: &str) -> Vec<(String, String)> {
    let c: Vec<char> = s.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < c.len() {
        while i < c.len() && (c[i] == ';' || c[i].is_whitespace()) {
            i += 1;
        }
        let ks = i;
        while i < c.len() && c[i] != '=' && c[i] != ';' {
            i += 1;
        }
        let key: String = c[ks..i].iter().collect::<String>().trim().to_string();
        if i >= c.len() || c[i] != '=' {
            if !key.is_empty() {
                out.push((key, String::new()));
            }
            continue;
        }
        i += 1;
        while i < c.len() && c[i] == ' ' {
            i += 1;
        }
        let mut v = String::new();
        if i < c.len() && c[i] == '{' {
            i += 1;
            while i < c.len() {
                if c[i] == '}' {
                    if i + 1 < c.len() && c[i + 1] == '}' {
                        v.push('}');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                v.push(c[i]);
                i += 1;
            }
            let mut v2 = format!("{{{}}}", v.replace('}', "}}"));
            while i < c.len() && c[i] != ';' {
                v2.push(c[i]);
                i += 1;
            }
            out.push((key, v2));
        } else {
            while i < c.len() && c[i] != ';' {
                v.push(c[i]);
                i += 1;
            }
            out.push((key, v.trim().to_string()));
        }
    }
    out
}

/// A connection string without credentials: returns it and the removed property names.
pub fn strip_secrets(s: &str) -> (String, Vec<String>) {
    let mut removed = vec![];
    let kept: Vec<String> = split_conn(s)
        .into_iter()
        .filter_map(|(k, v)| {
            if is_secret_key(&k) {
                removed.push(k);
                None
            } else if v.is_empty() {
                Some(k)
            } else {
                Some(format!("{k}={v}"))
            }
        })
        .collect();
    (kept.join(";"), removed)
}

// ---------------------------------------------------------------- read-only check

/// Only one SELECT (or WITH ... SELECT) statement, no SELECT INTO, no data or schema changes, no procedure calls.
pub fn check_read_only(sql: &str) -> Result<(), String> {
    let c: Vec<char> = sql.chars().collect();
    let (mut i, mut words, mut semi) = (0, Vec::<String>::new(), false);
    let bad = |m: &str| Err(format!("Binam Data only runs read-only queries: a single SELECT (or WITH ... SELECT) statement. {m}"));
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '-' && c.get(i + 1) == Some(&'-') {
            while i < c.len() && c[i] != '\n' && c[i] != '\r' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                // SQL Server nests block comments and other engines do not: the two readings would differ
                if c[i] == '/' && c[i + 1] == '*' {
                    return bad("Nested comments are not allowed.");
                }
                i += 1;
            }
            i += 2;
        } else if ch == '\'' || ch == '"' || ch == '`' || ch == '[' {
            if semi {
                return bad("Only one statement is allowed.");
            }
            let close = if ch == '[' { ']' } else { ch };
            i += 1;
            while i < c.len() {
                if c[i] == close {
                    if close != ']' && c.get(i + 1) == Some(&close) {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            if words.is_empty() {
                return bad("It must start with SELECT or WITH.");
            }
        } else if ch == ';' {
            semi = true;
            i += 1;
        } else if ch.is_alphanumeric() || ch == '_' || ch == '#' || ch == '@' || ch == '$' {
            if semi {
                return bad("Only one statement is allowed.");
            }
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '#' || c[i] == '@' || c[i] == '$') {
                i += 1;
            }
            words.push(c[s..i].iter().collect::<String>().to_uppercase());
        } else {
            if semi {
                return bad("Only one statement is allowed.");
            }
            if words.is_empty() && ch != '(' {
                return bad("It must start with SELECT or WITH.");
            }
            i += 1;
        }
    }
    match words.first().map(|s| s.as_str()) {
        Some("SELECT") | Some("WITH") => {}
        None => return bad("The statement is empty."),
        Some(_) => return bad("It must start with SELECT or WITH."),
    }
    const FORBIDDEN: &[&str] = &["INTO", "INSERT", "UPDATE", "DELETE", "DROP", "ALTER", "CREATE", "TRUNCATE", "MERGE", "EXEC", "EXECUTE", "CALL", "GRANT", "REVOKE", "ATTACH", "DETACH", "PRAGMA", "VACUUM", "REINDEX", "COPY", "LOCK"];
    if let Some(w) = words.iter().find(|w| FORBIDDEN.contains(&w.as_str())) {
        return bad(&format!("The keyword {w} is not allowed."));
    }
    Ok(())
}

/// Whether a (read-only checked) statement can leave the SQL Server it runs on: a four-part name (linked server) or one of
/// the rowset functions that open another connection. Views and synonyms that already point elsewhere cannot be seen here.
pub fn reaches_other_server(sql: &str) -> bool {
    let c: Vec<char> = sql.chars().collect();
    // `dots` counts the separators of the name being read; `after_name` tells whether a dot may continue it
    let (mut i, mut dots, mut after_name) = (0, 0, false);
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '-' && c.get(i + 1) == Some(&'-') {
            while i < c.len() && c[i] != '\n' && c[i] != '\r' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if ch == '.' && (after_name || dots > 0) {
            dots += 1;
            after_name = false;
            if dots >= 3 {
                return true;
            }
            i += 1;
        } else if ch == '[' || ch == '"' || ch == '\'' {
            let close = if ch == '[' { ']' } else { ch };
            i += 1;
            while i < c.len() {
                if c[i] == close {
                    if c.get(i + 1) == Some(&close) {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            if ch == '\'' || after_name {
                dots = 0;
            }
            after_name = ch != '\'';
        } else if ch.is_alphanumeric() || "_#@$".contains(ch) {
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || "_#@$".contains(c[i])) {
                i += 1;
            }
            let word = c[s..i].iter().collect::<String>().to_uppercase();
            if matches!(word.as_str(), "OPENQUERY" | "OPENROWSET" | "OPENDATASOURCE") {
                return true;
            }
            if after_name {
                dots = 0;
            }
            after_name = true;
        } else {
            dots = 0;
            after_name = false;
            i += 1;
        }
    }
    false
}

// ---------------------------------------------------------------- non-Windows

#[cfg(not(windows))]
mod sys {
    use super::*;
    pub fn unavailable<T>() -> R<T> {
        err("DataSource.Error", "ODBC is only available in the Windows build of Binam Data.")
    }
    pub fn drivers() -> R<(Vec<String>, Vec<(String, String, String)>)> {
        unavailable()
    }
    pub fn source(_: &str, _: &[(String, String)], _: &Opts) -> R<Value> {
        unavailable()
    }
    pub fn query(_: &str, _: &[(String, String)], _: &str, _: &Opts) -> R<Value> {
        unavailable()
    }
    pub fn infer(_: &str, _: &[(String, String)], _: &Opts) -> R<Value> {
        unavailable()
    }
}

#[cfg(windows)]
mod sys;

/// Installed drivers and data source names: (drivers, [(dsn, driver, "user" | "system")]).
pub fn list_sources() -> R<(Vec<String>, Vec<(String, String, String)>)> {
    sys::drivers()
}

fn gate(path: &str, props: &[(String, String)]) -> R<()> {
    if !crate::lib_data::files_allowed() {
        return err("Expression.Error", "ODBC access is disabled in this session.");
    }
    crate::net_policy::odbc::authorize(props)?;
    if !has_credentials(path) {
        return err("Credentials.Required", format!("Credentials are required to connect to the Odbc source. (Source at {path}.)"));
    }
    Ok(())
}

pub fn source(path: &str, props: &[(String, String)], o: &Opts) -> R<Value> {
    gate(path, props)?;
    sys::source(path, props, o)
}

pub fn query(path: &str, props: &[(String, String)], sql: &str, o: &Opts) -> R<Value> {
    gate(path, props)?;
    check_read_only(sql).map_err(|m| MError::new("Expression.Error", m))?;
    // the permission given for (localdb) covers this machine only, not what its engine can reach
    if crate::net_policy::odbc::is_localdb(props) && reaches_other_server(sql) {
        return err("Expression.Error", "Binam Data no permite en LocalDB nombres de cuatro partes ni OPENQUERY, OPENROWSET u OPENDATASOURCE: saldrían de este equipo. Si es una columna, usa un alias de tabla.");
    }
    sys::query(path, props, sql, o)
}

pub fn infer(path: &str, props: &[(String, String)], o: &Opts) -> R<Value> {
    gate(path, props)?;
    sys::infer(path, props, o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_accepts_selects() {
        for s in ["select 1", "  SELECT * FROM t;", "-- c\nselect a from t where x = 'delete; drop table t'", "with a as (select 1 x) select * from a", "select \"update\", [drop] from `into`", "(select 1)", "/* x */ select 1 /* ; */"] {
            assert!(check_read_only(s).is_ok(), "{s}");
        }
    }

    #[test]
    fn read_only_rejects_everything_else() {
        for s in ["drop table people.csv", "delete from t", "select 1; drop table t", "select * into t2 from t", "update t set a=1", "insert into t values (1)", "exec sp_x", "", "  ", "-- only a comment", "select 1; select 2", "with x as (select 1) delete from t", "pragma writable_schema=1", "create table t(a int)", "'select'", "select * from t for update"] {
            assert!(check_read_only(s).is_err(), "{s}");
        }
    }

    #[test]
    fn hidden_statements_and_other_servers_are_rejected() {
        for s in ["select 1 /* /* */ ' */ delete from t --'", "select 1 --x\r delete from t"] {
            assert!(check_read_only(s).is_err(), "{s}");
        }
        for s in ["select * from srv.db.dbo.t", "select * from [srv] . db ..t", "select * from \"a\"/*x*/.b.c.d", "select * from srv...t", "select * from openquery(s, 'select 1')", "SELECT * FROM OPENROWSET('x','y','z')"] {
            assert!(reaches_other_server(s), "{s}");
        }
        for s in ["select a.b from db.dbo.t a", "select 'a.b.c.d', 1.5, [x.y.z.w] from t", "select t.a, t.b from dbo.t -- a.b.c.d", "select * from db..t where x > .5"] {
            assert!(!reaches_other_server(s), "{s}");
        }
    }

    #[test]
    fn strips_secrets_and_keeps_the_rest() {
        let (s, r) = strip_secrets("Driver={SQL Server};Server=x;UID=ana;PWD=s3cret;Database=d;Trusted_Connection=yes");
        assert_eq!(s, "Driver={SQL Server};Server=x;Database=d");
        assert_eq!(r, vec!["UID", "PWD", "Trusted_Connection"]);
        let (s, r) = strip_secrets("dsn=Excel Files;AccountKey=abc");
        assert_eq!(s, "dsn=Excel Files");
        assert_eq!(r, vec!["AccountKey"]);
        let (_, r) = strip_secrets("PRIV_KEY_FILE_PWD=a;PWD1=b;pwd2=c");
        assert_eq!(r.len(), 3);
        assert_eq!(split_conn("Driver={A;B};x=1")[0], ("Driver".to_string(), "{A;B}".to_string()));
    }
}
