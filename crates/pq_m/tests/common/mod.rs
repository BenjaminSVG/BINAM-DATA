use pq_m::{eval_str, Value};
use serde_json::{json, Value as J};


fn to_json(v: &Value) -> Result<J, String> {
    Ok(match v {
        Value::Null => J::Null,
        Value::Bool(b) => json!(b),
        Value::Num(n) if n.is_finite() => json!(n),
        Value::Num(_) => J::Null,
        Value::Text(s) => json!(s),
        Value::Meta(v, _) => return to_json(v),
        Value::Err(e) => return Err(e.reason.clone()),
        Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_) => json!(pq_m::iso(v)),
        Value::Duration(s) => json!(pq_m::iso_duration(*s)),
        Value::Binary(b) => json!(pq_m::base64(b)),
        Value::List(l) => J::Array(l.iter().map(to_json).collect::<Result<_, _>>()?),
        Value::Record(r) => J::Object(r.iter().map(|(k, v)| to_json(v).map(|x| (k.clone(), x))).collect::<Result<_, _>>()?),
        Value::Table(t) => J::Array(t.rows.iter().map(|r| to_json(&Value::record(t.cols.iter().cloned().zip(r.iter().cloned()).collect()))).collect::<Result<_, _>>()?),
        other => return Err(format!("not serializable: {}", other.type_name())),
    })
}

fn same(a: &J, b: &J) -> bool {
    match (a, b) {
        (J::Number(x), J::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            (x - y).abs() <= 1e-9 * y.abs().max(1.0)
        }
        (J::Array(x), J::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (J::Object(x), J::Object(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|((k1, v1), (k2, v2))| k1 == k2 && same(v1, v2)),
        _ => a == b,
    }
}

pub fn check(path: &str, max_bad: usize, root: Option<&str>) {
    // the engine takes culture and time zone from the machine it ran on (es-PY: dd/MM/yyyy, America/Asuncion)
    pq_m::culture::set_default("es-PE");
    pq_m::set_local_zone(0, true);
    if !std::path::Path::new(path).exists() {
        eprintln!("skipped {path}: needs local data (oracle/m_cases.py); it is not redistributed");
        return;
    }
    // @ROOTW@ = repo root with backslashes and a drive (ODBC connection strings and the paths inside results): /w -> C:\w
    let mut txt = std::fs::read_to_string(path).unwrap();
    if let Some(r) = root {
        txt = txt.replace("@ROOTW@", &format!("C:{}", r.replace('/', "\\")).replace('\\', "\\\\"));
    }
    let j: J = serde_json::from_str(&txt).unwrap();
    let cases = j["cases"].as_array().unwrap();
    let mut bad = vec![];
    // cases measured relative to "now" (oracle/m/13_dates_rel.txt) were recorded on 2026-10-29 around 15:00 local (-03:00); pin the clock to that
    // day so they reproduce on any date. Hour/minute/second windows depend on the exact instant and cannot be reproduced: they are not counted.
    let clock_pinned = path.contains("m_cases");
    if clock_pinned {
        pq_m::pin_clock_utc(2026, 10, 29, 18);
    }
    let by_clock = |e: &str| -> bool {
        clock_pinned && (e.contains("LocalNow") || e.contains("UtcNow")) && e.contains("IsIn") && ["Hour", "Minute", "Second"].iter().any(|u| e.contains(u))
    };
    let mut skipped_clock = 0;
    for c in cases {
        let e0 = c["expr"].as_str().unwrap();
        if by_clock(e0) {
            skipped_clock += 1;
            continue;
        }
        let e = &root.map_or(e0.to_string(), |r| e0.replace("@ROOT@", r));
        // el motor solo abre rutas con letra de unidad en Windows; el corpus las escribe como `/w/...`
        let e = &if cfg!(windows) { e.replace("\"/w/", "\"C:/w/") } else { e.clone() };
        let got = eval_str(e).map_err(|x| x.reason).and_then(|v| to_json(&v).map_err(|r| if r.contains(' ') { "Expression.Error".to_string() } else { r }));
        match (c.get("error"), got) {
            (Some(want), Err(reason)) => {
                let want = want.as_str().unwrap();
                // (only m_cov.json: its host-error cases are exact) host errors surface as Probe.Error: the message says which reason M carries (Credentials.Required / Permission.Required)
                let msg = c["message"].as_str().unwrap_or("");
                let want_host = if !path.contains("m_cov") { None } else if want == "Probe.Error" && msg.contains("Credentials are required to connect") { Some("Credentials.Required") } else if want == "Probe.Error" && msg.contains("permission that has not been provided") { Some("Permission.Required") } else { None };
                if let Some(w) = want_host {
                    if w != reason {
                        bad.push(format!("{e}: error {reason} vs engine {w}"));
                    }
                } else if want != "Syntax.Error" && want != "Probe.Error" && want != reason {
                    bad.push(format!("{e}: error {reason} vs engine {want}"));
                }
            }
            (Some(want), Ok(v)) => bad.push(format!("{e}: got {v}, engine raises {} ({})", want, c["message"].as_str().unwrap_or(""))),
            (None, Err(reason)) => bad.push(format!("{e}: error {reason}, engine {}", c["json"])),
            (None, Ok(v)) => {
                if !same(&v, &c["json"]) {
                    bad.push(format!("{e}: {v} vs engine {}", c["json"]));
                }
            }
        }
    }
    eprintln!("{path}: {} / {} differ{}", bad.len(), cases.len() - skipped_clock, if skipped_clock > 0 { format!(" ({skipped_clock} clock-instant cases not counted)") } else { String::new() });
    let show = std::env::var("M_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(40usize);
    let width = std::env::var("M_W").ok().and_then(|v| v.parse().ok()).unwrap_or(230usize);
    for b in bad.iter().take(show) {
        eprintln!("   {}", b.chars().take(width).collect::<String>());
    }
    assert!(bad.len() <= max_bad, "{path}: {} > {max_bad}", bad.len());
}

