//! Remote data source functions, including the SQL Server and OData connectors.
//! Odbc.DataSource, Odbc.Query, SharePoint.Files/Tables/Contents. OData.Feed uses the HTTPS network policy when enabled.
//! Each function validates its
//! arguments exactly as the engine does (arity, argument types, option names and value types, URL / connection string parsing) and then
//! fails the way the engine does when the source has no credentials (measured with oracle/m_conn.txt).
//! That final failure is raised by the host, not by M, so `try` cannot trap it: reasons `Credentials.Required` and `Permission.Required`
//! are re-raised by `try ... otherwise` (see eval.rs).

use crate::ty;
use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &["Sql.Database", "Sql.Databases", "PostgreSQL.Database", "MySQL.Database", "Odbc.DataSource", "Odbc.Query", "Odbc.InferOptions", "OData.Feed", "SharePoint.Files", "SharePoint.Tables", "SharePoint.Contents"];

/// Reasons raised by the host (outside the M error system): `try` does not catch them.
pub fn untrappable(reason: &str) -> bool {
    matches!(reason, "Credentials.Required" | "Permission.Required")
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    let a: Vec<Value> = a.iter().map(|v| v.strip().clone()).collect();
    Some(match name {
        "Sql.Database" => sql(&a, "SQL", "Microsoft SQL", SQL_OPTS, true),
        "PostgreSQL.Database" => sql(&a, "PostgreSQL", "PostgreSQL", PG_OPTS, true),
        "MySQL.Database" => sql(&a, "MySql", "MySQL", MYSQL_OPTS, true),
        "Sql.Databases" => sql(&a, "SQL", "Microsoft SQL", SQL_OPTS, false),
        "Odbc.DataSource" => odbc(&a, false),
        "Odbc.Query" => odbc(&a, true),
        "Odbc.InferOptions" => odbc_infer(&a),
        "OData.Feed" => odata(&a),
        _ => sharepoint(name, &a),
    })
}

pub(crate) fn arity(n: usize, lo: usize, hi: usize) -> R<()> {
    if n < lo || n > hi {
        return err("Expression.Error", format!("{n} arguments were passed to a function which expects between {lo} and {hi}."));
    }
    Ok(())
}

pub(crate) fn text<'a>(a: &'a [Value], i: usize) -> R<&'a str> {
    match &a[i] {
        Value::Text(s) => Ok(s),
        v => err("Expression.Error", format!("We cannot convert the value {} to type Text.", v.show())),
    }
}

pub(crate) type Opts<'a> = Option<&'a [(String, Value)]>;

pub(crate) fn record_opt(a: &[Value], i: usize) -> R<Opts<'_>> {
    match a.get(i) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Record(r)) => Ok(Some(r.as_slice())),
        Some(v @ Value::List(_)) => err("Expression.Error", format!("We cannot convert a value of type {} to type Record.", cap(v.type_name()))),
        Some(v) => err("Expression.Error", format!("We cannot convert the value {} to type Record.", v.show())),
    }
}

pub(crate) fn credentials(kind: &str, path: &str) -> R<Value> {
    err("Credentials.Required", format!("Credentials are required to connect to the {kind} source. (Source at {path}.)"))
}

// ---------------------------------------------------------------- option kinds

#[derive(Clone, Copy)]
pub(crate) enum K {
    Text,
    Dur,
    Bool,
    Num,
    Bin,
    Func,
    Rec,
    List,
}

fn ok_kind(k: K, v: &Value) -> bool {
    matches!(
        (k, v),
        (K::Text, Value::Text(_)) | (K::Dur, Value::Duration(_)) | (K::Bool, Value::Bool(_)) | (K::Num, Value::Num(_)) | (K::Bin, Value::Binary(_)) | (K::Func, Value::Func(_)) | (K::Rec, Value::Record(_)) | (K::List, Value::List(_))
    )
}

fn kind_name(k: K) -> &'static str {
    match k {
        K::Text => "Text",
        K::Dur => "Duration",
        K::Bool => "Logical",
        K::Num => "Number",
        K::Bin => "Binary",
        K::Func => "Function",
        K::Rec => "Record",
        K::List => "List",
    }
}

/// Option value that must have a type: Expression.Error like the engine's implicit conversions.
pub(crate) fn want(k: K, v: &Value) -> R<()> {
    if ok_kind(k, v) {
        Ok(())
    } else {
        err("Expression.Error", format!("We cannot convert the value {} to type {}.", v.show(), kind_name(k)))
    }
}

// ---------------------------------------------------------------- SQL family

const SQL_OPTS: &[(&str, K)] = &[
    ("AuthenticationKind", K::Text),
    ("Query", K::Text),
    ("CommandTimeout", K::Dur),
    ("ConnectionTimeout", K::Dur),
    ("CreateNavigationProperties", K::Bool),
    ("NavigationPropertyNameGenerator", K::Func),
    ("MaxDegreeOfParallelism", K::Num),
    ("MultiSubnetFailover", K::Bool),
    ("UnsafeTypeConversions", K::Bool),
    ("ContextInfo", K::Bin),
    ("HierarchicalNavigation", K::Bool),
    ("EnableCrossDatabaseFolding", K::Bool),
];
const PG_OPTS: &[(&str, K)] = &[("Query", K::Text), ("CommandTimeout", K::Dur), ("ConnectionTimeout", K::Dur), ("CreateNavigationProperties", K::Bool), ("NavigationPropertyNameGenerator", K::Func), ("HierarchicalNavigation", K::Bool)];
const MYSQL_OPTS: &[(&str, K)] = &[
    ("Query", K::Text),
    ("CommandTimeout", K::Dur),
    ("ConnectionTimeout", K::Dur),
    ("CreateNavigationProperties", K::Bool),
    ("NavigationPropertyNameGenerator", K::Func),
    ("HierarchicalNavigation", K::Bool),
    ("ReturnSingleDatabase", K::Bool),
    ("TreatTinyAsBoolean", K::Bool),
    ("OldGuids", K::Bool),
];

fn sql(a: &[Value], kind: &str, prefix: &str, known: &[(&str, K)], with_db: bool) -> R<Value> {
    let (lo, hi) = if with_db { (2, 3) } else { (1, 2) };
    arity(a.len(), lo, hi)?;
    if kind == "SQL" {
        if !matches!(&a[0], Value::Text(_)) || with_db && !matches!(&a[1], Value::Text(_)) {
            return err("Expression.Error", "SQL Server and database names must be text.");
        }
        if !matches!(a.get(hi - 1), None | Some(Value::Null | Value::Record(_))) {
            return err("Expression.Error", "SQL Server options must be a record.");
        }
    }
    let server = text(a, 0)?;
    let db = if with_db { Some(text(a, 1)?) } else { None };
    let opts = record_opt(a, hi - 1)?;
    if kind != "SQL" {
        if server.is_empty() {
            return err("Expression.Error", "The server parameter can't be empty.");
        }
        if db == Some("") {
            return err("Expression.Error", "The database parameter can't be empty.");
        }
    }
    let mut native = false;
    for (k, v) in opts.unwrap_or(&[]) {
        // Sql.Databases has no Query and takes HierarchicalNavigation only as a logical
        let spec = known.iter().find(|(n, _)| n == k).filter(|(n, _)| with_db || !matches!(*n, "Query"));
        if !with_db && k == "HierarchicalNavigation" {
            if kind == "SQL" && !ok_kind(K::Bool, v) {
                return err("Expression.Error", "HierarchicalNavigation must be logical.");
            }
            want(K::Bool, v)?;
            continue;
        }
        let valid = spec.is_some_and(|(n, kk)| ok_kind(*kk, v) || (matches!(v, Value::Null) && *n != "MaxDegreeOfParallelism"));
        if !valid {
            if kind == "SQL" {
                return err("DataSource.Error", "Microsoft SQL: This function doesn't support the supplied query option.");
            }
            let shown = match v {
                Value::Text(s) => s.clone(),
                o => o.show(),
            };
            return err("DataSource.Error", format!("{prefix}: This function doesn't support the query option \"{k}\" with value \"{shown}\"."));
        }
        if k == "Query" && !matches!(v, Value::Null) {
            native = true;
        }
    }
    if kind == "SQL" {
        // Preserve the standalone offline M oracle's navigation schema and
        // credential gate. Host evaluations always supply a NetworkPolicy.
        if crate::net_policy::SqlNetwork::policy_in_scope() {
            return crate::lib_sql::source(server, db, opts);
        }
        if native { crate::net_policy::sql_origin(server)?; }
        crate::net_policy::note_blocked();
        if native {
            return err("Permission.Required", "SQL Server network access is disabled.");
        }
    }
    let path = match db {
        Some(d) => format!("{};{d}", server.to_lowercase()),
        None => server.to_lowercase(),
    };
    if native {
        return err("Permission.Required", format!("The evaluation requires a permission that has not been provided. Data source kind: '{kind}'. Data source path: '{path}'. Permission kind: 'NativeQuery'."));
    }
    let hier = with_db && opts.is_some_and(|o| o.iter().any(|(k, v)| k == "HierarchicalNavigation" && matches!(v, Value::Bool(true))));
    Ok(navigation(kind, &path, with_db, hier))
}

pub(crate) fn lazy_table(cols: &[&str], types: Vec<ty::Ty>, keys: Vec<ty::Key>, p: MError) -> Value {
    let mut t = Table::new(cols.iter().map(|c| c.to_string()).collect(), vec![]);
    t.types = types;
    t.keys = keys;
    t.pending = Some(Rc::new(p));
    Value::Table(Rc::new(t))
}

/// The navigation table of a database source: its schema is known without credentials, the rows (and so the credentials error) are
/// deferred until they are read.
pub(crate) fn navigation(kind: &str, path: &str, with_db: bool, hier: bool) -> Value {
    let p = MError::new("Credentials.Required", format!("Credentials are required to connect to the {kind} source. (Source at {path}.)"));
    let text = || ty::prim("text").unwrap();
    let table = || ty::prim("table").unwrap();
    match (with_db, hier) {
        (false, _) => lazy_table(&["Name", "Data", "Kind"], vec![text(), table(), text()], vec![], p),
        (true, true) => lazy_table(&["Schema", "Data"], vec![text(), ty::nullable(table())], vec![], p),
        (true, false) => lazy_table(&["Name", "Data", "Schema", "Item", "Kind"], vec![text(), ty::any(), ty::nullable(text()), text(), text()], vec![ty::Key { cols: vec!["Schema".into(), "Item".into()], primary: true }], p),
    }
}

// ---------------------------------------------------------------- ODBC

const ODBC_SOURCE_OPTS: &[&str] = &["HierarchicalNavigation", "ClientConnectionPooling", "ConnectionTimeout", "CommandTimeout", "CreateNavigationProperties", "HideNativeQuery", "SqlCompatibleWindowsAuth", "SqlCapabilities", "SQLGetInfo", "SQLGetTypeInfo", "SQLColumns", "SQLTables", "SQLStatistics", "SoftNumbers", "TolerateConcatOverflow", "OnError", "Implementation"];
const ODBC_QUERY_OPTS: &[&str] = &["ClientConnectionPooling", "ConnectionTimeout", "CommandTimeout", "HideNativeQuery", "SqlCompatibleWindowsAuth", "SQLGetInfo"];

fn odbc_conn_err<T>(m: &str) -> R<T> {
    err("Expression.Error", format!("ODBC: The connection string is not valid. {m}"))
}

/// Parsed connection string (text or record): lower-case keys, sorted, and the normalized data source path the engine reports ("Source at ...").
fn odbc_props(v: &Value) -> R<(Vec<(String, String)>, String)> {
    let mut props: Vec<(String, String)> = vec![];
    match v {
        Value::Text(s) => {
            if s.trim().is_empty() {
                return odbc_conn_err("No properties were defined.");
            }
            for part in s.split(';') {
                if part.trim().is_empty() {
                    continue;
                }
                let Some((k, v)) = part.split_once('=') else { return odbc_conn_err("The initialization string format does not conform to the specification starting at index 0.") };
                let (k, v) = (k.trim().to_lowercase(), v.trim().to_string());
                if v.is_empty() {
                    continue;
                }
                let v = if k == "driver" && !v.starts_with('{') { format!("{{{}}}", v.replace('}', "}}")) } else { v };
                props.retain(|(x, _)| *x != k);
                props.push((k, v));
            }
        }
        Value::Record(r) => {
            if r.is_empty() {
                return odbc_conn_err("No properties were defined.");
            }
            for (k, v) in r.iter() {
                let s = match v {
                    Value::Text(s) => s.clone(),
                    Value::Num(_) => v.show(),
                    o => return odbc_conn_err(&format!("The value of property '{k}' was of type {}, but Number or Text was expected", cap(o.type_name()))),
                };
                let k = k.to_lowercase();
                let s = if k == "driver" || s.contains(';') { format!("{{{}}}", s.replace('}', "}}")) } else { s };
                props.retain(|(x, _)| *x != k);
                props.push((k, s));
            }
        }
        _ => {}
    }
    for (k, _) in &props {
        if matches!(k.as_str(), "uid" | "pwd" | "password" | "trusted_connection") {
            return odbc_conn_err(&format!("The connection property '{k}' cannot be provided with credentials."));
        }
    }
    props.sort();
    let path = props.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(";");
    Ok((props, path))
}

/// Normalized data source path of a connection string (the key of the credentials kept by `odbc_set_credentials`).
pub fn odbc_path(cs: &str) -> R<String> {
    odbc_props(&Value::text(cs)).map(|x| x.1)
}

fn odbc(a: &[Value], query: bool) -> R<Value> {
    arity(a.len(), if query { 2 } else { 1 }, if query { 3 } else { 2 })?;
    match &a[0] {
        Value::Text(_) | Value::Record(_) => {}
        v => return odbc_conn_err(&format!("The argument 'connectionString' was of type {}, but Text or Record was expected.", cap(v.type_name()))),
    }
    if query {
        text(a, 1)?;
    }
    let opts = record_opt(a, if query { 2 } else { 1 })?;
    let known = if query { ODBC_QUERY_OPTS } else { ODBC_SOURCE_OPTS };
    let mut oo = crate::lib_odbc::Opts::default();
    for (k, v) in opts.unwrap_or(&[]) {
        if !known.contains(&k.as_str()) {
            return err("Expression.Error", "The options provided are not valid.");
        }
        if k == "SqlCapabilities" {
            want(K::Rec, v)?;
        }
        if k == "CommandTimeout" || k == "ConnectionTimeout" {
            want(K::Dur, v)?;
        }
        match (k.as_str(), v.strip()) {
            ("HierarchicalNavigation", Value::Bool(b)) => oo.hier = *b,
            ("CommandTimeout", Value::Duration(d)) => oo.command_timeout = Some(*d),
            ("ConnectionTimeout", Value::Duration(d)) => oo.connection_timeout = Some(*d),
            _ => {}
        }
    }
    let (props, path) = odbc_props(&a[0])?;
    if query {
        if !crate::lib_odbc::has_credentials(&path) {
            // a native query is a table of unknown schema: only the kind is known until it runs
            return Ok(lazy_table(&[], vec![], vec![], crate::net_policy::odbc::authorize(&props).err().unwrap_or_else(|| MError::new("Credentials.Required", format!("Credentials are required to connect to the Odbc source. (Source at {path}.)")))));
        }
        return crate::lib_odbc::query(&path, &props, text(a, 1)?, &oo);
    }
    crate::lib_odbc::source(&path, &props, &oo)
}

/// Odbc.InferOptions(connectionString): the options the engine would infer for the driver (SqlCapabilities.LimitClauseKind).
fn odbc_infer(a: &[Value]) -> R<Value> {
    arity(a.len(), 1, 1)?;
    match &a[0] {
        Value::Text(_) | Value::Record(_) => {}
        v => return odbc_conn_err(&format!("The argument 'connectionString' was of type {}, but Text or Record was expected.", cap(v.type_name()))),
    }
    let (props, path) = odbc_props(&a[0])?;
    crate::lib_odbc::infer(&path, &props, &crate::lib_odbc::Opts::default())
}

fn cap(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

// ---------------------------------------------------------------- URL based sources

/// Normalized data source path of an http(s) URL (lower-case scheme and host, default port and trailing slash dropped).
pub(crate) fn url_path(u: &str, sharepoint: bool) -> R<String> {
    let u = u.trim();
    let bad_host = || MError::new("DataFormat.Error", "Invalid URI: The hostname could not be parsed.");
    let (scheme, rest) = u.split_once("://").ok_or_else(bad_host)?;
    let scheme = scheme.to_lowercase();
    if scheme != "http" && scheme != "https" {
        return err("DataFormat.Error", "The URL provided must be a valid 'http:' or 'https:' URL.");
    }
    if sharepoint && (rest.contains('?') || rest.contains('#')) {
        return err("DataFormat.Error", "The input URL is invalid. Please provide a URL to the root of a SharePoint site or to the service document or entity of its OData feed (without the query or fragment part).");
    }
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (auth, path) = match rest.find('/') {
        Some(k) => (&rest[..k], &rest[k..]),
        None => (rest, ""),
    };
    let (userinfo, hostport) = match auth.rsplit_once('@') {
        Some((ui, hp)) => (Some(ui), hp),
        None => (None, auth),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !p.contains(']') => (h, Some(p)),
        _ => (hostport, None),
    };
    if host.is_empty() {
        return Err(bad_host());
    }
    let port = match port {
        Some(p) => match p.parse::<u16>() {
            Ok(n) => Some(n),
            Err(_) => return err("DataFormat.Error", "Invalid URI: Invalid port specified."),
        },
        None => None,
    };
    let default = if scheme == "https" { 443 } else { 80 };
    let mut out = format!("{scheme}://");
    let _ = userinfo; // never keep credentials in the data source path
    out.push_str(&host.to_lowercase());
    if let Some(p) = port.filter(|&p| p != default) {
        out.push_str(&format!(":{p}"));
    }
    let path = path.trim_end_matches('/').replace(' ', "%20");
    out.push_str(if path.is_empty() { "/" } else { &path });
    Ok(out)
}

const ODATA_OPTS: &[&str] = &["ApiKeyName", "Concurrent", "EnableBatch", "ExcludedFromCacheKey", "FunctionOverloads", "Headers", "Implementation", "IncludeAnnotations", "IncludeMetadataAnnotations", "MaxUriLength", "MoreColumns", "ODataVersion", "OmitValues", "Query", "Timeout"];

fn bad_option<T>(fname: &str, k: &str, valid: &[&str]) -> R<T> {
    err("Expression.Error", format!("\"{k}\" is not a valid option for {fname}. Valid options:\r\n{}", valid.join(", ")))
}

fn odata(a: &[Value]) -> R<Value> {
    arity(a.len(), 1, 3)?;
    let url = text(a, 0)?;
    let explicit_headers = record_opt(a, 1)?;
    let opts = match a.get(2) {
        None | Some(Value::Null) | Some(Value::Bool(_)) => None,
        Some(Value::Record(r)) => Some(r.as_slice()),
        Some(_) => return err("Expression.Error", "OData.Feed requires the option parameter to be a record or logical value."),
    };
    let implementation = opts.and_then(|o| o.iter().find(|(k, _)| k == "Implementation")).map(|x| x.1.clone());
    for (k, v) in opts.unwrap_or(&[]) {
        if !ODATA_OPTS.contains(&k.as_str()) {
            return bad_option("OData.Feed", k, ODATA_OPTS);
        }
        match k.as_str() {
            "Timeout" => want(K::Dur, v)?,
            "Implementation" => {
                want(K::Text, v)?;
                if let Value::Text(s) = v {
                    if s != "1.0" && s != "2.0" {
                        return err("Expression.Error", format!("OData implementation \"{s}\" is not supported."));
                    }
                }
            }
            "Headers" | "Query" => want(K::Rec, v)?,
            "MoreColumns" | "EnableBatch" => want(K::Bool, v)?,
            "ODataVersion" => {
                want(K::Num, v)?;
                if let Value::Num(n) = v {
                    if *n != 3.0 && *n != 4.0 {
                        return err("Expression.Error", format!("OData version '{}' is not supported. Use version 3 or 4.", v.show()));
                    }
                }
            }
            "MaxUriLength" => want(K::Num, v)?,
            "ApiKeyName" => want(K::Text, v)?,
            "ExcludedFromCacheKey" => want(K::List, v)?,
            "OmitValues" if !matches!(&implementation, Some(Value::Text(s)) if s == "2.0") => return err("Expression.Error", "The option \"OmitValues\" is only supported in implementation \"2.0\"."),
            _ => {}
        }
    }
    if crate::net_policy::enabled() {
        let mut options = opts.unwrap_or_default().to_vec();
        if let Some(headers) = explicit_headers {
            if options.iter().any(|(name, _)| name == "Headers") {
                return err("Expression.Error", "OData.Feed headers were provided twice.");
            }
            options.push(("Headers".into(), Value::record(headers.to_vec())));
        }
        return odata_network(url, &Value::record(options));
    }
    crate::net_policy::note_blocked();
    let path = url_path(url, false)?;
    let (scheme, rest) = path.split_once("://").expect("validated URL");
    let (authority, resource) = rest.split_once('/').expect("normalized URL path");
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    credentials("OData", &format!("{scheme}://{host}/{resource}"))
}

pub(crate) fn web_credentials_required(url: &url::Url) -> MError {
    MError::new("Credentials.Required", format!("Web credentials are required from the host credential store (HTTP 401) for {}.", url.origin().ascii_serialization()))
}

fn odata_network(url: &str, options: &Value) -> R<Value> {
    use crate::net_policy::{Fetch, Request};
    use serde_json::Value as Json;
    use std::collections::BTreeSet;

    const MAX_PAGES: usize = 100;
    const MAX_CELLS: usize = 1_000_000;
    let mut req = Request::from_options(Some(options), false)?;
    // SAP Gateway y otros servicios OData v2 devuelven XML si no se pide JSON
    if !req.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("accept")) {
        req.headers.push(("Accept", "application/json"));
    }
    let fetch = Fetch::new(url, &req)?;
    let mut budget = 32 * 1024 * 1024;
    let mut page = fetch.first(&req, budget)?;
    let mut records = Vec::new();
    let mut columns = BTreeSet::new();
    for index in 0..MAX_PAGES {
        if page.status == 401 || page.status == 403 && req.api_key.is_some() {
            return Err(web_credentials_required(&page.url));
        }
        if !(200..300).contains(&page.status) {
            return err("DataSource.Error", format!("OData request failed with HTTP status {}.", page.status));
        }
        budget -= page.body.len();
        let mut doc: Json = serde_json::from_slice(&page.body)
            .map_err(|_| MError::new("DataFormat.Error", "Invalid OData JSON response."))?;
        let modern = doc.get("value").is_some();
        let (response, rows_key, next_key) = if modern {
            (&mut doc, "value", "@odata.nextLink")
        } else {
            let Some(d) = doc.get_mut("d") else {
                return err("DataFormat.Error", "Expected an OData JSON entity collection.");
            };
            (d, "results", "__next")
        };
        let Some(Json::Array(rows)) = response.get_mut(rows_key).map(Json::take) else {
            return err("DataFormat.Error", "Expected an OData JSON entity collection.");
        };
        for row in rows {
            let Json::Object(record) = row else {
                return err("DataFormat.Error", "Expected an OData entity record.");
            };
            columns.extend(record.keys().cloned());
            if (records.len() + 1).saturating_mul(columns.len().max(1)) > MAX_CELLS {
                return err("DataSource.Error", "OData table exceeds its size limit.");
            }
            records.push(record);
        }
        match response.get(next_key) {
            None | Some(Json::Null) => {
                let cols: Vec<_> = columns.into_iter().collect();
                let rows = records.into_iter().map(|record| {
                    cols.iter().map(|name| record.get(name).map_or(Value::Null, crate::from_json)).collect()
                }).collect();
                return Ok(Value::Table(Rc::new(Table::new(cols, rows))));
            }
            Some(Json::String(next)) if index + 1 < MAX_PAGES => {
                page = fetch.next(&page.url, next, &req, budget)?;
            }
            Some(Json::String(_)) => return err("DataSource.Error", "OData page limit exceeded."),
            _ => return err("DataFormat.Error", "Invalid OData next link."),
        }
    }
    unreachable!("the last allowed OData page cannot fetch a next page")
}

fn sharepoint(name: &str, a: &[Value]) -> R<Value> {
    arity(a.len(), 1, 2)?;
    let url = text(a, 0)?;
    let opts = record_opt(a, 1)?;
    let (label, valid): (&str, &[&str]) = match name {
        "SharePoint.Files" => ("SharePoint.Files", &["ApiVersion"]),
        "SharePoint.Contents" => ("SharePoint.Contents", &["ApiVersion", "Implementation"]),
        _ => ("SharePoint List", &["ApiVersion", "DisableAppendNoteColumns", "Implementation", "ViewMode"]),
    };
    let v2 = opts.is_some_and(|o| o.iter().any(|(k, v)| k == "Implementation" && matches!(v, Value::Text(s) if s == "2.0")));
    for (k, v) in opts.unwrap_or(&[]) {
        if !valid.contains(&k.as_str()) {
            return bad_option(label, k, valid);
        }
        match k.as_str() {
            "Implementation" => want(K::Text, v)?,
            "ApiVersion" => {
                let ok = match v {
                    Value::Num(n) => *n == 14.0 || *n == 15.0,
                    Value::Text(s) => s.eq_ignore_ascii_case("auto"),
                    _ => false,
                };
                if !ok {
                    let shown = if let Value::Text(s) = v { s.clone() } else { v.show() };
                    return err("Expression.Error", format!("SharePoint version '{shown}' is not supported. Use version 14, 15 or Auto."));
                }
            }
            "ViewMode" | "DisableAppendNoteColumns" if !v2 => return bad_option("SharePoint List 1.0", k, &["ApiVersion", "Implementation"]),
            _ => {}
        }
    }
    credentials("SharePoint", &url_path(url, true)?)
}
