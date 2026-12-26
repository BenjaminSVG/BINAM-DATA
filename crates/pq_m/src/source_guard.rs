//! Second barrier for data sources: while a grant is active, a connector only runs with the origins the host's static
//! analysis found. Whatever that analysis misses fails here instead of reading without a warning.

use crate::value::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// Function -> allowed first arguments (`None` = any: the host already treats that call as computed).
pub type SourceGrant = BTreeMap<String, Option<BTreeSet<String>>>;

/// Functions that reach files, the network or other programs, or that evaluate text as M.
const SOURCES: &[&str] = &[
    "File.Contents", "Folder.Files", "Folder.Contents", "Sqlite.Database", "Sqlite.Tables", "Web.Contents", "Web.Headers", "OData.Feed",
    "Sql.Database", "Sql.Databases", "PostgreSQL.Database", "MySQL.Database", "Odbc.DataSource", "Odbc.Query", "Odbc.InferOptions",
    "SharePoint.Files", "SharePoint.Tables", "SharePoint.Contents", "Python.Execute", "R.Execute", "Expression.Evaluate",
];

pub fn is_source_function(name: &str) -> bool {
    SOURCES.contains(&name)
}

thread_local! {
    static GRANT: RefCell<Option<SourceGrant>> = const { RefCell::new(None) };
}

/// Runs `run` limited to `grant` (`None` = no limit).
pub fn with_source_grant<T>(grant: Option<SourceGrant>, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<SourceGrant>);
    impl Drop for Restore {
        fn drop(&mut self) {
            GRANT.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(GRANT.with(|slot| slot.replace(grant)));
    run()
}

pub(crate) fn check(name: &str, args: &[Value]) -> R<()> {
    let allowed = GRANT.with(|slot| {
        let slot = slot.borrow();
        let Some(grant) = slot.as_ref().filter(|_| is_source_function(name)) else { return true };
        match grant.get(name) {
            None => false,
            Some(None) => true,
            Some(Some(origins)) => matches!(args.first().map(Value::strip), Some(Value::Text(origin)) if origins.contains(origin)),
        }
    });
    if allowed {
        return Ok(());
    }
    err("DataSource.Error", format!("{name}: la consulta intenta usar un origen que Binam Data no pudo mostrar antes de ejecutarla. Escribe el origen directamente en la consulta."))
}

#[test]
fn a_grant_limits_each_connector_and_is_restored() {
    for name in SOURCES {
        let denied = with_source_grant(Some(SourceGrant::new()), || crate::eval::call_builtin(name, &[Value::text("x")]));
        assert!(denied.is_err_and(|e| e.message.contains("no pudo mostrar")), "{name}");
    }
    let grant = SourceGrant::from([("File.Contents".into(), Some(BTreeSet::from(["a.csv".into()])))]);
    with_source_grant(Some(grant), || {
        assert!(check("File.Contents", &[Value::text("a.csv")]).is_ok());
        assert!(check("File.Contents", &[Value::text("b.csv")]).is_err());
        assert!(check("Text.Upper", &[Value::text("b.csv")]).is_ok());
    });
    assert!(check("File.Contents", &[Value::text("b.csv")]).is_ok());
}
