//! Power Query M interpreter: lexer/parser plus a lazy evaluator and a standard library subset.
//! Written from the public M language specification; behavior is checked with spec examples (tests/spec.rs).

pub mod culture;
pub mod parser;
mod encoding;
mod encoding_tables;
mod stream;
pub use stream::stream_csv;
mod eval;
mod lib_conn;
mod lib_data;
mod lib_date;
mod lib_list;
mod lib_more;
mod lib_table;
mod lib_text;
mod lib_binfmt;
mod lib_extra;
mod lib_fuzzy;
mod lib_measured;
mod lib_misc;
mod lib_cov;
mod lib_html;
mod lib_parquet;
mod lib_xls;
mod lib_odbc;
mod lib_remote;
mod lib_sql;
pub mod lib_script;
mod lib_split;
mod lib_type;
mod lib_xml;
#[cfg(all(feature = "prueba-actualizador", not(debug_assertions)))]
compile_error!("ACTUALIZADOR-DE-PRUEBA requiere una compilación de depuración.");
mod net_policy;
mod source_guard;
mod ty;
mod value;

pub use eval::{eval_queries, eval_str, eval_with, set_timeout_secs, timeout_secs, Env};
pub use lib_conn::{deny_web_port, set_web_ports};
pub use net_policy::fetch_release;
pub use net_policy::{blocked_network_attempts, fetch_image, sql_origin, with_network_policy, NetworkPolicy, WebChallenge};
pub use net_policy::{fixed_json_post, github_request, with_cancel, Auth, OutboundCancel};
pub use net_policy::{TileBatch, TileReply, AZURE_MAPS_ORIGIN};
pub use lib_data::{allow_files, is_local_path, without_local_access, with_local_root, base64, from_json, to_json};
pub use lib_odbc::{allow_all as odbc_allow_all, forget_credentials as odbc_forget, has_credentials as odbc_has_credentials, list_sources as odbc_sources, set_credentials as odbc_set_credentials, split_conn as odbc_split, strip_secrets as odbc_strip_secrets};
pub use lib_remote::odbc_path;
pub use lib_odbc::with_credentials as with_odbc_credentials;
pub use net_policy::odbc_origins;
pub use net_policy::network_forced_off;
pub use lib_sql::dq;
pub use lib_sql::dq::{
    build_select, recognize_partition, run as run_directquery, run_with_timeout, Aggregate,
    CompareOp, DqError, DqRequest, DqSource, Limits, Pred, SqlParam,
};
#[doc(hidden)]
pub use lib_sql::{with_sql_credentials, with_web_api_keys, with_web_credentials, SqlCredentials};
#[doc(hidden)]
pub use net_policy::web_origin;

/// Windows-1252 bytes as text (the ANSI fallback for uploaded CSV files).
pub fn decode_ansi(bytes: &[u8]) -> String {
    encoding::decode(bytes, Some(1252)).unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}
pub use parser::parse;
pub use lib_date::{iso, iso_duration, pin_clock_utc, set_local_zone};
pub use source_guard::{is_source_function, with_source_grant, SourceGrant};
pub use value::{MError, Table, Value};

/// Hashes a value for equality buckets. Callers compare values inside each bucket.
pub fn value_hash(value: &Value) -> u64 {
    value::huella(std::slice::from_ref(value))
}

/// Field names and types of a record or table type written in M (`table [a = number, b = text]`).
pub fn type_fields(ty: &str) -> Vec<(String, String)> {
    let Some(open) = ty.find('[') else { return vec![] };
    let inner = ty[open + 1..].trim_end().trim_end_matches(']');
    let mut parts: Vec<String> = vec![];
    let (mut depth, mut cur) = (0, String::new());
    for ch in inner.chars() {
        match ch {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    parts.push(cur);
    parts
        .into_iter()
        .filter(|p| !p.trim().is_empty() && p.trim() != "...")
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (k.trim().trim_start_matches("optional ").trim().trim_matches('"').to_string(), v.trim().to_string()),
            None => (p.trim().to_string(), "any".into()),
        })
        .collect()
}

/// Evaluate an M expression and render the result like the editor would (`{1, 2}`, `[a = 1]`, ...).
pub fn run(src: &str) -> Result<String, MError> {
    Ok(eval_str(src)?.show())
}
