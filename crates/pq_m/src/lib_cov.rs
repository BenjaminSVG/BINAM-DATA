//! Coverage batch (notes/06): functions whose behaviour reachable without a server was measured against the real engine
//! (oracle/m_cov.txt -> corpus/eval/m_cov.json, crates/pq_m/tests/cov.rs):
//! - lazy database / cloud sources (Oracle, Teradata, DB2, Informix, Sybase, SapHana, AnalysisServices, Essbase, AzureStorage, HdInsight, Hdfs,
//!   Salesforce, Exchange, GoogleAnalytics, AdobeAnalytics, MQ, AdoDotNet, OleDb, Soda, Cdm, DeltaLake, Excel.CurrentWorkbook): arguments are
//!   validated, the schema of the navigation table is known and reading rows raises `Credentials.Required` / `Permission.Required`
//!   (same mechanism as lib_remote.rs);
//! - Cube.* (a value that is not a cube: every one fails or returns null like the engine);
//! - Geography/Geometry well-known text and points;
//! - Diagnostics.*, Module.Versions, Embedded.Value, Excel.ShapeTable, Value.ViewError/ViewFunction and a few that always fail.

use crate::eval::apply;
use crate::lib_remote::{arity, credentials, lazy_table, navigation, odbc_path, record_opt, text, url_path, want, K};
use crate::ty;
use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "Oracle.Database", "Teradata.Database", "DB2.Database", "Informix.Database", "Sybase.Database", "SapHana.Database", "AnalysisServices.Databases", "AnalysisServices.Database",
    "Essbase.Cubes", "AzureStorage.Blobs", "AzureStorage.Tables", "HdInsight.Containers", "HdInsight.Contents", "HdInsight.Files", "Hdfs.Contents", "Hdfs.Files",
    "Salesforce.Data", "Salesforce.Reports", "Exchange.Contents", "GoogleAnalytics.Accounts", "AdobeAnalytics.Cubes", "MQ.Queue", "AdoDotNet.DataSource", "AdoDotNet.Query",
    "OleDb.DataSource", "OleDb.Query", "Soda.Feed", "Cdm.Contents", "DeltaLake.Table", "DeltaLake.Metadata", "Excel.CurrentWorkbook",
    "Cube.DisplayFolders", "Cube.Dimensions", "Cube.Measures", "Cube.ReplaceDimensions", "Cube.Transform", "Cube.AddMeasureColumn", "Cube.AddAndExpandDimensionColumn", "Cube.CollapseAndRemoveColumns",
    "Cube.AttributeMemberId", "Cube.AttributeMemberProperty", "Cube.PropertyKey", "Cube.MeasureProperty", "Cube.Properties", "Cube.MeasureProperties", "Cube.Parameters", "Cube.ApplyParameter",
    "Geography.FromWellKnownText", "Geography.ToWellKnownText", "GeographyPoint.From", "Geometry.FromWellKnownText", "Geometry.ToWellKnownText", "GeometryPoint.From",
    "Diagnostics.Trace", "Diagnostics.ActivityId", "Diagnostics.CorrelationId", "TraceLevel.Critical", "TraceLevel.Error", "TraceLevel.Warning", "TraceLevel.Verbose",
    "Module.Versions", "Progress.DataSourceProgress", "DirectQueryCapabilities.From", "Embedded.Value", "Excel.ShapeTable", "Value.ViewError", "Value.ViewFunction",
    "Identity.From", "Identity.IsMemberOf", "IdentityProvider.Default", "AccessControlEntry.ConditionToIdentities", "SqlExpression.SchemaFrom", "Web.BrowserContents", "Tables.GetRelationships", "RData.FromBinary",
];

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    let a: Vec<Value> = a.iter().map(|v| v.strip().clone()).collect();
    Some(dispatch(name, &a))
}

fn dispatch(name: &str, a: &[Value]) -> R<Value> {
    let (fam, _) = name.split_once('.').unwrap_or((name, ""));
    match name {
        "Oracle.Database" | "Teradata.Database" | "DB2.Database" | "Informix.Database" | "Sybase.Database" | "SapHana.Database" | "AnalysisServices.Databases" | "AnalysisServices.Database" => db(name, a),
        "Essbase.Cubes" | "AzureStorage.Blobs" | "AzureStorage.Tables" | "HdInsight.Containers" | "HdInsight.Contents" | "HdInsight.Files" | "GoogleAnalytics.Accounts" | "AdobeAnalytics.Cubes" => lazy(name, a),
        "Hdfs.Contents" | "Hdfs.Files" => hdfs(name, a),
        "Salesforce.Data" | "Salesforce.Reports" => salesforce(a),
        "Exchange.Contents" => exchange(a),
        "MQ.Queue" => {
            arity(a.len(), 4, 5)?;
            for i in 0..4 {
                text(a, i)?;
            }
            record_opt(a, 4)?;
            credentials("MQ", &format!("{};{};{};{}", text(a, 0)?, text(a, 1)?, text(a, 2)?, text(a, 3)?))
        }
        "AdoDotNet.DataSource" | "AdoDotNet.Query" | "OleDb.DataSource" | "OleDb.Query" => ado(name, a),
        "Soda.Feed" => {
            arity(a.len(), 1, 1)?;
            let u = text(a, 0)?;
            let l = u.trim().to_lowercase();
            if !(l.starts_with("http://") || l.starts_with("https://")) || url_path(u, false).is_err() {
                return err("DataFormat.Error", "The function requires a valid absolute 'http:' or 'https:' URL.");
            }
            Ok(lazy_table(&[], vec![], vec![], MError::new("DataSource.Error", "Unable to connect to the remote server")))
        }
        "Cdm.Contents" => {
            arity(a.len(), 1, 1)?;
            let t = a[0].as_table()?;
            for c in ["Content", "Name"] {
                if !t.cols.iter().any(|x| x == c) {
                    return err("DataSource.Error", format!("The input table parameter is not valid. Column \"{c}\" is missing."));
                }
            }
            err("DataSource.Error", "Cdm.Contents is not supported.")
        }
        "DeltaLake.Table" | "DeltaLake.Metadata" => {
            arity(a.len(), 1, if name == "DeltaLake.Table" { 2 } else { 1 })?;
            a[0].as_table()?;
            if name == "DeltaLake.Table" {
                return err("DataFormat.Error", "There is no valid Delta table at this location.");
            }
            err("Expression.Error", "This table does not appear to be a valid Delta Lake table.")
        }
        "Excel.CurrentWorkbook" => {
            arity(a.len(), 0, 0)?;
            credentials("CurrentWorkbook", "")
        }
        _ if fam == "Cube" => cube(name, a),
        _ if fam == "Geography" || fam == "GeographyPoint" || fam == "Geometry" || fam == "GeometryPoint" => geo(name, a),
        "Diagnostics.Trace" => {
            arity(a.len(), 3, 4)?;
            a[0].as_num()?;
            if !matches!(a[1], Value::Text(_)) {
                return err("Expression.Error", format!("We cannot convert the value {} to type Text.", a[1].show()));
            }
            if matches!(a.get(3), Some(Value::Bool(true))) {
                return match &a[2] {
                    Value::Func(_) => apply(&a[2], &[]),
                    v => err("Expression.Error", format!("We cannot convert the value {} to type Function.", v.show())),
                };
            }
            Ok(a[2].clone())
        }
        "Diagnostics.ActivityId" => {
            arity(a.len(), 0, 0)?;
            Ok(Value::text(activity_id()))
        }
        "Diagnostics.CorrelationId" => {
            arity(a.len(), 0, 0)?;
            Ok(Value::text(""))
        }
        "TraceLevel.Critical" => Ok(Value::Num(1.0)),
        "TraceLevel.Error" => Ok(Value::Num(2.0)),
        "TraceLevel.Warning" => Ok(Value::Num(4.0)),
        "TraceLevel.Verbose" => Ok(Value::Num(16.0)),
        "Module.Versions" => {
            arity(a.len(), 0, 0)?;
            Ok(Value::record(vec![("Core".into(), Value::text("2.159.229.0"))]))
        }
        "Progress.DataSourceProgress" => {
            arity(a.len(), 0, 0)?;
            Ok(Value::Table(Rc::new(Table::new(vec![], vec![]))))
        }
        "DirectQueryCapabilities.From" => {
            arity(a.len(), 1, 1)?;
            Ok(Value::Table(Rc::new(Table::new(vec![], vec![]))))
        }
        "Embedded.Value" => {
            arity(a.len(), 2, 2)?;
            text(a, 1)?;
            Ok(a[0].clone())
        }
        "Excel.ShapeTable" => {
            arity(a.len(), 1, 2)?;
            let t = a[0].as_table()?;
            if let Some(opts) = record_opt(a, 1)? {
                if let Some((k, v)) = opts.first() {
                    let shown = if let Value::Text(s) = v { format!("\"{s}\"") } else { v.show() };
                    return err("Expression.Error", format!("This function doesn't support the query option \"{k}\" with value \"{shown}\"."));
                }
            }
            Ok(Value::Table(t))
        }
        "Value.ViewError" => {
            arity(a.len(), 1, 1)?;
            match &a[0] {
                Value::Record(_) if field(&a[0], "Reason").is_some() => Ok(a[0].clone()),
                Value::Record(_) => err("Expression.Error", "The field 'Reason' of the record wasn't found."),
                v => err("Expression.Error", format!("We cannot convert the value {} to type Record.", v.show())),
            }
        }
        "Value.ViewFunction" => {
            arity(a.len(), 1, 1)?;
            match &a[0] {
                Value::Func(_) => Ok(a[0].clone()),
                v => err("Expression.Error", format!("We cannot convert the value {} to type Function.", v.show())),
            }
        }
        "Identity.From" | "Identity.IsMemberOf" | "IdentityProvider.Default" | "AccessControlEntry.ConditionToIdentities" | "Tables.GetRelationships" => err("Expression.Error", format!("{name} is not supported at run time.")),
        "SqlExpression.SchemaFrom" => {
            arity(a.len(), 1, 1)?;
            let t = a[0].as_table()?;
            if !t.cols.iter().any(|c| c == "NativeDefaultExpression") {
                return err("Expression.Error", "The column 'NativeDefaultExpression' of the table wasn't found.");
            }
            err("Expression.Error", "SqlExpression.SchemaFrom is not supported.")
        }
        "Web.BrowserContents" => {
            arity(a.len(), 1, 2)?;
            text(a, 0)?;
            err("DataSource.Error", "Unable to retrieve the contents of the web page.")
        }
        "RData.FromBinary" => {
            arity(a.len(), 1, 1)?;
            match &a[0] {
                Value::Binary(_) => err("DataFormat.Error", "Invalid data found while decoding."),
                v => err("Expression.Error", format!("We cannot convert the value {} to type Binary.", v.show())),
            }
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

// ---------------------------------------------------------------- databases

struct Db {
    kind: &'static str,
    label: &'static str,
    with_db: bool,
    opts: &'static [(&'static str, K)],
    /// the engine fails as soon as the table is touched (no schema without credentials)
    immediate: bool,
    /// the shape of the navigation table when it is lazy: database sources (5 columns) or the plain Name/Data/Kind one
    nav_db: bool,
    query: bool,
}

const COMMON: &[(&str, K)] = &[("Query", K::Text), ("CommandTimeout", K::Dur), ("ConnectionTimeout", K::Dur), ("CreateNavigationProperties", K::Bool), ("NavigationPropertyNameGenerator", K::Func), ("HierarchicalNavigation", K::Bool)];
const HANA: &[(&str, K)] = &[("Query", K::Text), ("CommandTimeout", K::Dur), ("ConnectionTimeout", K::Dur), ("Implementation", K::Text)];
const AS_DB: &[(&str, K)] = &[("Query", K::Text), ("CommandTimeout", K::Dur), ("ConnectionTimeout", K::Dur), ("TypedMeasureColumns", K::Bool), ("SubQueries", K::Num), ("Culture", K::Text)];
const AS_DBS: &[(&str, K)] = &[("CommandTimeout", K::Dur), ("ConnectionTimeout", K::Dur), ("Implementation", K::Text), ("TypedMeasureColumns", K::Bool), ("SubQueries", K::Num), ("Culture", K::Text)];

fn kind_ok(k: K, v: &Value) -> bool {
    want(k, v).is_ok()
}

fn db(name: &str, a: &[Value]) -> R<Value> {
    let d = match name {
        "Oracle.Database" => Db { kind: "Oracle", label: "Oracle", with_db: false, opts: COMMON, immediate: false, nav_db: true, query: true },
        "Teradata.Database" => Db { kind: "Teradata", label: "Teradata", with_db: false, opts: COMMON, immediate: false, nav_db: true, query: true },
        "DB2.Database" => Db { kind: "DB2", label: "IBM DB2", with_db: true, opts: COMMON, immediate: false, nav_db: true, query: true },
        "Informix.Database" => Db { kind: "Informix", label: "Microsoft Informix Client", with_db: true, opts: COMMON, immediate: false, nav_db: true, query: true },
        "Sybase.Database" => Db { kind: "Sybase", label: "Sybase SQL Anywhere", with_db: true, opts: COMMON, immediate: false, nav_db: true, query: true },
        "SapHana.Database" => Db { kind: "SapHana", label: "SAPHANA", with_db: false, opts: HANA, immediate: true, nav_db: false, query: false },
        "AnalysisServices.Databases" => Db { kind: "AnalysisServices", label: "AnalysisServices", with_db: false, opts: AS_DBS, immediate: false, nav_db: false, query: false },
        _ => Db { kind: "AnalysisServices", label: "AnalysisServices", with_db: true, opts: AS_DB, immediate: true, nav_db: false, query: true },
    };
    let (lo, hi) = if d.with_db { (2, 3) } else { (1, 2) };
    arity(a.len(), lo, hi)?;
    let server = text(a, 0)?;
    let dbn = if d.with_db { Some(text(a, 1)?) } else { None };
    let opts = record_opt(a, hi - 1)?;
    if server.is_empty() {
        return err("Expression.Error", "The server parameter can't be empty.");
    }
    if dbn == Some("") && d.kind != "AnalysisServices" {
        return err("Expression.Error", "The database parameter can't be empty.");
    }
    let mut native = false;
    for (k, v) in opts.unwrap_or(&[]) {
        let spec = d.opts.iter().find(|(n, _)| n == k);
        if !spec.is_some_and(|(n, kk)| kind_ok(*kk, v) || (matches!(v, Value::Null) && !matches!(*n, "NavigationPropertyNameGenerator" | "SubQueries"))) {
            let shown = match v {
                Value::Text(s) => s.clone(),
                o => o.show(),
            };
            return err("DataSource.Error", format!("{}: This function doesn't support the query option \"{k}\" with value \"{shown}\".", d.label));
        }
        if let (true, Value::Text(c)) = (k == "Culture", v) {
            let mut parts = c.split('-');
            let lang = parts.next().unwrap_or("");
            if !((2..=3).contains(&lang.len()) && lang.chars().all(|x| x.is_ascii_alphabetic()) && parts.all(|p| !p.is_empty() && p.chars().all(|x| x.is_ascii_alphanumeric()))) {
                return err("DataFormat.Error", "The specified culture is not supported.");
            }
        }
        if k == "Query" && d.query && !matches!(v, Value::Null) {
            native = true;
        }
    }
    let path = match dbn {
        Some(x) => format!("{};{x}", server.to_lowercase()),
        None => server.to_lowercase(),
    };
    if native {
        return err("Permission.Required", format!("The evaluation requires a permission that has not been provided. Data source kind: '{}'. Data source path: '{path}'. Permission kind: 'NativeQuery'.", d.kind));
    }
    if d.immediate {
        // SapHana fails at once; AnalysisServices.Database is a lazy table whose schema is unknown without credentials
        if d.kind == "SapHana" {
            return credentials(d.kind, &path);
        }
        return Ok(lazy_table(&[], vec![], vec![], MError::new("Credentials.Required", format!("Credentials are required to connect to the {} source. (Source at {path}.)", d.kind))));
    }
    let hier = d.nav_db && opts.is_some_and(|o| o.iter().any(|(k, v)| k == "HierarchicalNavigation" && matches!(v, Value::Bool(true))));
    Ok(navigation(d.kind, &path, d.nav_db, hier))
}

// ---------------------------------------------------------------- URL / account based sources

fn account_url(acct: &str, svc: &str) -> R<String> {
    if acct.contains("://") {
        return url_path(acct, false);
    }
    let l = acct.to_lowercase();
    if l.contains('.') {
        return err("DataFormat.Error", "The account URL is not a valid URL.");
    }
    if l.len() < 3 || l.len() > 24 || !l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
        return err("DataFormat.Error", "The account name must be between 3 and 24 lower-case letters and numbers.");
    }
    Ok(format!("https://{l}.{svc}.core.windows.net/"))
}

fn lazy(name: &str, a: &[Value]) -> R<Value> {
    let (lo, hi) = if name == "HdInsight.Files" { (2, 2) } else if name.starts_with("HdInsight") { (1, 1) } else if name.starts_with("GoogleAnalytics") || name.starts_with("AdobeAnalytics") { (0, 1) } else { (1, 2) };
    arity(a.len(), lo, hi)?;
    let text_ty = || ty::prim("text").unwrap();
    let table_ty = || ty::prim("table").unwrap();
    match name {
        "GoogleAnalytics.Accounts" | "AdobeAnalytics.Cubes" => {
            record_opt(a, 0)?;
            let kind = if name.starts_with("Google") { "GoogleAnalytics" } else { "AdobeAnalytics" };
            let p = MError::new("Credentials.Required", format!("Credentials are required to connect to the {kind} source. (Source at {kind}.)"));
            Ok(lazy_table(&["Id", "Name", "Data", "Kind"], vec![text_ty(), text_ty(), table_ty(), text_ty()], vec![], p))
        }
        "HdInsight.Files" => {
            let path = account_url(text(a, 0)?, "blob")?;
            let c = text(a, 1)?;
            let ok = (3..=63).contains(&c.len())
                && c.chars().all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '-')
                && !c.starts_with('-')
                && !c.ends_with('-')
                && !c.contains("--");
            if !ok {
                return err("DataFormat.Error", "The container name must be between 3 and 63 lower-case letters, numbers and hyphens, start with a letter or number, and have no consecutive hyphens.");
            }
            let p = MError::new("Credentials.Required", format!("Credentials are required to connect to the HDInsight source. (Source at {path}{c}.)"));
            let g = |n: &str| ty::prim(n).unwrap_or_else(ty::any);
            Ok(lazy_table(
                &["Content", "Name", "Extension", "Date accessed", "Date modified", "Date created", "Attributes", "Folder Path"],
                vec![g("binary"), g("text"), g("text"), g("datetime"), g("datetime"), g("datetime"), g("record"), g("text")],
                vec![],
                p,
            ))
        }
        _ => {
            let (kind, path) = match name {
                "Essbase.Cubes" => {
                    let u = text(a, 0)?;
                    let l = u.trim().to_lowercase();
                    if !(l.starts_with("http://") || l.starts_with("https://")) {
                        return err("Expression.Error", "The server parameter must be an HTTP URL.");
                    }
                    let full = url_path(u, false)?;
                    let root = full.find("://").map(|i| i + 3).and_then(|i| full[i..].find('/').map(|j| i + j + 1)).unwrap_or(full.len());
                    ("Essbase", full[..root].to_string())
                }
                "AzureStorage.Blobs" => ("AzureBlobs", account_url(text(a, 0)?, "blob")?),
                "AzureStorage.Tables" => ("AzureTables", account_url(text(a, 0)?, "table")?),
                _ => ("HDInsight", account_url(text(a, 0)?, "blob")?),
            };
            if lo != hi {
                record_opt(a, 1)?;
            }
            let p = MError::new("Credentials.Required", format!("Credentials are required to connect to the {kind} source. (Source at {path}.)"));
            Ok(lazy_table(&["Name", "Data"], vec![text_ty(), table_ty()], vec![], p))
        }
    }
}

fn hdfs(_name: &str, a: &[Value]) -> R<Value> {
    arity(a.len(), 1, 1)?;
    let u = text(a, 0)?;
    if u.is_empty() {
        return err("Expression.Error", "The URL can't be empty.");
    }
    let path = if u.contains("://") { url_path(u, false)? } else { format!("http://{}:50070/webhdfs/v1", u.to_lowercase()) };
    credentials("Hdfs", &path)
}

fn salesforce(a: &[Value]) -> R<Value> {
    arity(a.len(), 0, 2)?;
    let url = match a.first() {
        None | Some(Value::Null) => "https://login.salesforce.com/".to_string(),
        Some(Value::Text(s)) if s.trim().to_lowercase().starts_with("http://") => return err("Expression.Error", "The input URL must use an https scheme."),
        Some(Value::Text(s)) => match url_path(s, false) {
            Ok(p) if p.split("://").nth(1).and_then(|r| r.split('/').next()).is_some_and(|h| h.ends_with("salesforce.com")) => if p.ends_with('/') { p } else { format!("{p}/") },
            _ => return err("DataSource.Error", format!("The URI \"{s}\" is not a supported Salesforce.com login URI.")),
        },
        Some(v) => return err("Expression.Error", format!("We cannot convert the value {} to type Text.", v.show())),
    };
    record_opt(a, 1)?;
    credentials("Salesforce", &url)
}

fn exchange(a: &[Value]) -> R<Value> {
    arity(a.len(), 0, 1)?;
    match a.first() {
        None => credentials("Exchange", "Exchange"),
        Some(Value::Null) => credentials("Exchange", "Exchange"),
        Some(Value::Text(s)) if s.contains('@') && !s.starts_with('@') && !s.ends_with('@') => credentials("Exchange", s),
        Some(Value::Text(_)) => err("DataFormat.Error", "The e-mail address specified is not valid."),
        Some(v) => err("Expression.Error", format!("We cannot convert the value {} to type Text.", v.show())),
    }
}

fn ado(name: &str, a: &[Value]) -> R<Value> {
    let (lo, hi, kind, query) = match name {
        "AdoDotNet.DataSource" => (2, 3, "AdoDotNet", false),
        "AdoDotNet.Query" => (3, 4, "AdoDotNet", true),
        "OleDb.DataSource" => (1, 2, "OleDb", false),
        _ => (2, 3, "OleDb", true),
    };
    arity(a.len(), lo, hi)?;
    let ado = kind == "AdoDotNet";
    let off = if ado { 1 } else { 0 };
    let mut path = String::new();
    if ado {
        path = format!("{}/", text(a, 0)?);
    }
    path.push_str(&odbc_path(text(a, off)?)?);
    if query {
        text(a, off + 1)?;
    }
    record_opt(a, hi - 1)?;
    if query {
        let p = MError::new("Permission.Required", format!("The evaluation requires a permission that has not been provided. Data source kind: '{kind}'. Data source path: '{path}'. Permission kind: 'NativeQuery'."));
        return Ok(lazy_table(&[], vec![], vec![], p));
    }
    if ado {
        return Ok(lazy_table(&[], vec![], vec![], MError::new("Credentials.Required", format!("Credentials are required to connect to the {kind} source. (Source at {path}.)"))));
    }
    credentials(kind, &path)
}

// ---------------------------------------------------------------- Cube.*

fn cube(name: &str, a: &[Value]) -> R<Value> {
    let want_n = match name {
        "Cube.AttributeMemberId" | "Cube.PropertyKey" | "Cube.Measures" | "Cube.DisplayFolders" | "Cube.Dimensions" | "Cube.Properties" | "Cube.MeasureProperties" | "Cube.Parameters" => 1,
        "Cube.AddAndExpandDimensionColumn" => 4,
        "Cube.AddMeasureColumn" => 3,
        "Cube.ApplyParameter" => 3,
        _ => 2,
    };
    // ApplyParameter has an optional third argument, the others are exact
    let (lo, hi) = if name == "Cube.ApplyParameter" { (2, 3) } else { (want_n, want_n) };
    arity(a.len(), lo, hi)?;
    match name {
        "Cube.AttributeMemberId" => Ok(Value::Null),
        // no transforms: the cube comes back unchanged
        "Cube.Transform" if matches!(&a[1], Value::List(l) if l.is_empty()) => Ok(Value::Table(a[0].as_table()?)),
        "Cube.PropertyKey" | "Cube.Measures" | "Cube.MeasureProperty" | "Cube.AttributeMemberProperty" => err("Expression.Error", "The query can't be evaluated because the cube doesn't support it."),
        _ => {
            a[0].as_table()?;
            err("Expression.Error", "The value is not a cube.")
        }
    }
}

// ---------------------------------------------------------------- spatial

fn activity_id() -> String {
    use std::cell::RefCell;
    thread_local!(static ID: RefCell<Option<String>> = const { RefCell::new(None) });
    ID.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| {
                let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
                let mut x = (n as u64) ^ 0x9E37_79B9_7F4A_7C15;
                let mut hex = String::new();
                while hex.len() < 32 {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    hex.push_str(&format!("{x:016x}"));
                }
                format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
            })
            .clone()
    })
}

fn num_or_null(a: &[Value], i: usize) -> R<Option<f64>> {
    match a.get(i) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Num(n)) => Ok(Some(*n)),
        Some(v) => err("Expression.Error", format!("We cannot convert the value {} to type Number.", v.show())),
    }
}

fn geo(name: &str, a: &[Value]) -> R<Value> {
    let geog = name.starts_with("Geography");
    match name {
        "GeographyPoint.From" | "GeometryPoint.From" => {
            arity(a.len(), 2, 5)?;
            let x = a[0].as_num()?;
            let y = a[1].as_num()?;
            let (z, m, srid) = (num_or_null(a, 2)?, num_or_null(a, 3)?, num_or_null(a, 4)?);
            Ok(point(geog, x, y, z, m, srid.filter(|s| *s != default_srid(geog))))
        }
        "Geography.FromWellKnownText" | "Geometry.FromWellKnownText" => {
            arity(a.len(), 1, 1)?;
            match &a[0] {
                Value::Null => Ok(Value::Null),
                Value::Text(s) => parse_wkt(s, geog),
                v => err("Expression.Error", format!("We cannot convert the value {} to type Text.", v.show())),
            }
        }
        _ => {
            arity(a.len(), 1, 2)?;
            let omit = match a.get(1) {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(v) => return err("Expression.Error", format!("We cannot convert the value {} to type Logical.", v.show())),
            };
            match &a[0] {
                Value::Null => Ok(Value::Null),
                Value::Record(_) => {
                    let mut s = String::new();
                    if !omit {
                        if let Some(Value::Num(n)) = field(&a[0], "SRID") {
                            s.push_str(&format!("SRID={};", fmt_num(*n)));
                        }
                    }
                    s.push_str(&wkt(&a[0])?);
                    Ok(Value::text(s))
                }
                v => err("Expression.Error", format!("We cannot convert the value {} to type Record.", v.show())),
            }
        }
    }
}

fn default_srid(geog: bool) -> f64 {
    if geog { 4326.0 } else { 0.0 }
}

fn point(geog: bool, x: f64, y: f64, z: Option<f64>, m: Option<f64>, srid: Option<f64>) -> Value {
    let mut r = vec![("Kind".to_string(), Value::text("POINT"))];
    r.push((if geog { "Longitude" } else { "X" }.to_string(), Value::Num(x)));
    r.push((if geog { "Latitude" } else { "Y" }.to_string(), Value::Num(y)));
    if let Some(z) = z {
        r.push(("Z".into(), Value::Num(z)));
    }
    if let Some(m) = m {
        r.push(("M".into(), Value::Num(m)));
    }
    if let Some(s) = srid {
        r.push(("SRID".into(), Value::Num(s)));
    }
    Value::record(r)
}

fn field<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Record(r) => r.iter().find(|(n, _)| n == k).map(|(_, v)| v),
        _ => None,
    }
}

fn list_field(v: &Value, k: &str) -> R<Rc<Vec<Value>>> {
    match field(v, k) {
        Some(Value::List(l)) => Ok(l.clone()),
        _ => err("Expression.Error", format!("The field '{k}' of the record wasn't found.")),
    }
}

fn coords(p: &Value) -> R<String> {
    let num = |k: &str| field(p, k).filter(|v| !matches!(v, Value::Null));
    let x = field(p, "X").or_else(|| field(p, "Longitude"));
    let y = field(p, "Y").or_else(|| field(p, "Latitude"));
    let (Some(x), Some(y)) = (x, y) else { return err("Expression.Error", "The field 'X' of the record wasn't found.") };
    let f = |v: &Value| match v {
        Value::Num(n) => g15(*n),
        _ => "null".to_string(),
    };
    let mut s = format!("{} {}", f(x), f(y));
    let z = num("Z");
    let m = num("M");
    if m.is_some() {
        s.push_str(&format!(" {} {}", z.map_or("null".to_string(), f), f(m.unwrap())));
    } else if let Some(z) = z {
        s.push_str(&format!(" {}", f(z)));
    }
    Ok(s)
}

/// Number text of the engine: 15 significant digits, exponent form from 1E+15 and below 1E-05 (.NET "G15").
fn g15(n: f64) -> String {
    if n == 0.0 || !n.is_finite() {
        return fmt_num(n);
    }
    let e = format!("{:.14e}", n);
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if !(-5..15).contains(&exp) {
        let m = mant.trim_end_matches('0').trim_end_matches('.');
        return format!("{m}E{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let t = format!("{:.*}", (14 - exp).max(0) as usize, n);
    if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t }
}

fn wkt(v: &Value) -> R<String> {
    let kind = match field(v, "Kind") {
        Some(Value::Text(k)) => k.clone(),
        _ => return err("Expression.Error", "The field 'Kind' of the record wasn't found."),
    };
    let join = |items: Vec<String>| items.join(", ");
    Ok(match kind.as_str() {
        "POINT" => {
            if matches!(field(v, "X").or_else(|| field(v, "Longitude")), Some(Value::Null)) {
                "POINT EMPTY".to_string()
            } else {
                format!("POINT({})", coords(v)?)
            }
        }
        "LINESTRING" => format!("LINESTRING({})", join(list_field(v, "Points")?.iter().map(coords).collect::<R<_>>()?)),
        "POLYGON" => {
            let rings: Vec<String> = list_field(v, "Rings")?.iter().map(ring).collect::<R<_>>()?;
            format!("POLYGON({})", join(rings))
        }
        "MULTIPOINT" => format!("MULTIPOINT({})", join(list_field(v, "Components")?.iter().map(|p| coords(p).map(|c| format!("({c})"))).collect::<R<_>>()?)),
        "MULTILINESTRING" => format!("MULTILINESTRING({})", join(list_field(v, "Components")?.iter().map(ring).collect::<R<_>>()?)),
        "MULTIPOLYGON" => {
            let polys: Vec<String> = list_field(v, "Components")?
                .iter()
                .map(|p| list_field(p, "Rings").and_then(|rs| rs.iter().map(ring).collect::<R<Vec<_>>>()).map(|rs| format!("({})", rs.join(", "))))
                .collect::<R<_>>()?;
            format!("MULTIPOLYGON({})", join(polys))
        }
        "GEOMETRYCOLLECTION" => format!("GEOMETRYCOLLECTION({})", join(list_field(v, "Components")?.iter().map(wkt).collect::<R<_>>()?)),
        k => return err("Expression.Error", format!("The spatial kind '{k}' is not supported.")),
    })
}

fn ring(l: &Value) -> R<String> {
    Ok(format!("({})", list_field(l, "Points")?.iter().map(coords).collect::<R<Vec<_>>>()?.join(", ")))
}

// -- parser

struct P<'a> {
    s: &'a [u8],
    i: usize,
    geog: bool,
    src: &'a str,
}

fn bad_wkt<T>(src: &str, why: &str) -> R<T> {
    err("DataFormat.Error", format!("The spatial text could not be parsed. The input \"{why}\" is not valid known text or uses unsupported features. ({src})"))
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, c: u8) -> R<()> {
        if self.eat(c) {
            Ok(())
        } else {
            bad_wkt(self.src, &format!("Expecting token '{}'", c as char))
        }
    }
    fn word(&mut self) -> String {
        self.ws();
        let st = self.i;
        while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[st..self.i]).to_uppercase()
    }
    fn number(&mut self) -> R<f64> {
        self.ws();
        let st = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || matches!(self.s[self.i], b'+' | b'-' | b'.' | b'e' | b'E')) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[st..self.i]).ok().and_then(|t| t.parse::<f64>().ok()).map_or_else(|| bad_wkt(self.src, "Expecting token type \"Number\""), Ok)
    }
    /// coordinates of one point (2 to 4 numbers)
    fn pt(&mut self) -> R<Value> {
        let mut n = vec![self.number()?, self.number()?];
        loop {
            self.ws();
            if n.len() < 4 && self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.')) {
                n.push(self.number()?);
            } else {
                break;
            }
        }
        if self.geog && !(-90.0..=90.0).contains(&n[1]) {
            return bad_wkt(self.src, &format!("Invalid latitude coordinate {}. A latitude coordinate must be a value between -90.0 and +90.0 degrees.", fmt_num(n[1])));
        }
        Ok(point(self.geog, n[0], n[1], n.get(2).copied(), n.get(3).copied(), None))
    }
    fn points(&mut self) -> R<Vec<Value>> {
        self.expect(b'(')?;
        let mut v = vec![self.pt()?];
        while self.eat(b',') {
            v.push(self.pt()?);
        }
        self.expect(b')')?;
        Ok(v)
    }
    fn empty(&mut self) -> bool {
        self.ws();
        if self.s.len() >= self.i + 5 && self.s[self.i..self.i + 5].eq_ignore_ascii_case(b"EMPTY") {
            self.i += 5;
            true
        } else {
            false
        }
    }
    fn line(&mut self) -> R<Value> {
        let pts = if self.empty() { vec![] } else { self.points()? };
        if pts.len() == 1 {
            return bad_wkt(self.src, "Invalid spatial data: the spatial type \"LineString\" needs at least two points.");
        }
        Ok(Value::record(vec![("Kind".into(), Value::text("LINESTRING")), ("Points".into(), Value::list(pts))]))
    }
    fn rings(&mut self) -> R<Vec<Value>> {
        self.expect(b'(')?;
        let mut v = vec![self.line()?];
        while self.eat(b',') {
            v.push(self.line()?);
        }
        self.expect(b')')?;
        Ok(v)
    }
    fn poly(&mut self) -> R<Value> {
        let rings = if self.empty() { vec![] } else { self.rings()? };
        Ok(Value::record(vec![("Kind".into(), Value::text("POLYGON")), ("Rings".into(), Value::list(rings))]))
    }
    fn many(&mut self, f: fn(&mut P<'a>) -> R<Value>) -> R<Vec<Value>> {
        self.expect(b'(')?;
        let mut v = vec![f(self)?];
        while self.eat(b',') {
            v.push(f(self)?);
        }
        self.expect(b')')?;
        Ok(v)
    }
    fn geom(&mut self) -> R<Value> {
        let kw = self.word();
        let comp = |k: &str, c: Vec<Value>| Value::record(vec![("Kind".into(), Value::text(k)), ("Components".into(), Value::list(c))]);
        match kw.as_str() {
            "POINT" => {
                self.ws();
                if self.s[self.i..].len() >= 5 && self.s[self.i..self.i + 5].eq_ignore_ascii_case(b"EMPTY") {
                    self.i += 5;
                    let (x, y) = if self.geog { ("Longitude", "Latitude") } else { ("X", "Y") };
                    return Ok(Value::record(vec![("Kind".into(), Value::text("POINT")), (x.into(), Value::Null), (y.into(), Value::Null)]));
                }
                self.expect(b'(')?;
                let p = self.pt()?;
                self.expect(b')')?;
                Ok(p)
            }
            "LINESTRING" => self.line(),
            "POLYGON" => self.poly(),
            "MULTIPOINT" => {
                self.expect(b'(')?;
                let mut v = vec![];
                loop {
                    let paren = self.eat(b'(');
                    v.push(self.pt()?);
                    if paren {
                        self.expect(b')')?;
                    }
                    if !self.eat(b',') {
                        break;
                    }
                }
                self.expect(b')')?;
                Ok(comp("MULTIPOINT", v))
            }
            "MULTILINESTRING" => Ok(comp("MULTILINESTRING", self.many(P::line)?)),
            "MULTIPOLYGON" => Ok(comp("MULTIPOLYGON", self.many(P::poly)?)),
            "GEOMETRYCOLLECTION" => Ok(comp("GEOMETRYCOLLECTION", self.many(P::geom)?)),
            k => bad_wkt(self.src, &format!("Unknown Tagged Text \"{k}\".")),
        }
    }
}

fn parse_wkt(s: &str, geog: bool) -> R<Value> {
    let t = s.trim();
    let (srid, body) = if t.len() > 5 && t[..5].eq_ignore_ascii_case("SRID=") {
        let Some((n, rest)) = t[5..].split_once(';') else { return bad_wkt(s, "Expecting token ';'") };
        match n.trim().parse::<f64>() {
            Ok(n) => (Some(n), rest),
            Err(_) => return bad_wkt(s, "Expecting token type \"Number\""),
        }
    } else {
        (None, t)
    };
    let mut p = P { s: body.as_bytes(), i: 0, geog, src: s };
    let mut v = p.geom()?;
    if let (Some(n), Value::Record(r)) = (srid.filter(|n| *n != default_srid(geog)), &mut v) {
        Rc::make_mut(r).push(("SRID".into(), Value::Num(n)));
    }
    Ok(v)
}
