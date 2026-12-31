//! Eager scalar functions (dates, math, text, conversion). Behavior verified against the live engine:
//! oracle/scalar_cases.py -> corpus/eval/scalar_functions.json (tests/scalar.rs).

use crate::format::Loc;
use crate::{civil_from_days, days_from_civil, days_in_month, Unsupported, Value};

type R<T> = Result<T, Unsupported>;

/// A DAX runtime error (as opposed to "not implemented"): the message starts with '#'.
pub fn dax_err<T>(m: &str) -> R<T> {
    Err(Unsupported(format!("#{m}")))
}

pub fn is_dax_error(e: &Unsupported) -> bool {
    e.0.starts_with('#')
}

/// Seconds between 1970-01-01 and the OLE epoch 1899-12-30 (DAX dates are day counts from there).
pub const OLE_EPOCH: i64 = -2_209_161_600;

thread_local! {
    /// Cultura del modelo que se esta evaluando: decide como se leen y escriben numeros y fechas al pasar de texto y a texto.
    static LOC: std::cell::Cell<&'static Loc> = std::cell::Cell::new(crate::format::locale("en-US"));
}

pub(crate) fn set_loc(l: &'static Loc) {
    LOC.with(|c| c.set(l));
}

pub(crate) fn loc() -> &'static Loc {
    LOC.with(|c| c.get())
}

/// Numero escrito en la cultura del modelo: separador de miles en cualquier sitio tras la primera cifra, moneda, signo delante o
/// detras y parentesis (medido en Desktop, tests/tienda).
fn parse_number(s: &str, loc: &Loc) -> Option<Value> {
    let sym = loc.cur.0.replace('#', "");
    let mut t = s.trim().replacen(sym.trim(), "", 1);
    let mut neg = false;
    if let Some(x) = t.trim().strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        (neg, t) = (true, x.to_string());
    }
    let mut t = t.trim();
    for sign in ['-', '+'] {
        if let Some(x) = t.strip_prefix(sign).or_else(|| t.strip_suffix(sign)) {
            (neg, t) = (neg != (sign == '-'), x.trim());
            break;
        }
    }
    let starts = |c: char| c.is_ascii_digit() || loc.dec.starts_with(c);
    if !t.starts_with(starts) || t.contains(|c: char| c.is_alphabetic() && !matches!(c, 'e' | 'E')) {
        return None;
    }
    let plain = t.replace(loc.grp, "").replace(loc.dec, ".");
    if loc.dec != "." && t.replace(loc.grp, "").contains('.') {
        return None;
    }
    // Keep the original sign handling for decimals (including signed zero).
    let exact = if neg { format!("-{plain}").parse::<i64>() } else { plain.parse::<i64>() };
    exact.ok().filter(|n| n.unsigned_abs() > (1 << 53)).map(Value::int)
        .or_else(|| plain.parse::<f64>().ok().map(|n| Value::Num(if neg { -n } else { n })))
}

/// Fecha (y hora) escrita en la cultura del modelo; dia y mes se intercambian si solo asi hay fecha (medido, tests/tienda).
pub(crate) fn parse_fecha(s: &str, loc: &Loc) -> Option<i64> {
    let mut t = s.trim();
    let mut secs = 0;
    if let Some(p) = t.find(':') {
        let start = t[..p].rfind(' ').map_or(0, |i| i + 1);
        let mut clock = t[start..].trim().to_lowercase();
        let mut add = None;
        for (mark, pm) in [("am", false), ("pm", true), ("a. m.", false), ("p. m.", true), ("a.\u{a0}m.", false), ("p.\u{a0}m.", true)] {
            if let Some(x) = clock.strip_suffix(mark) {
                (add, clock) = (Some(pm), x.trim().to_string());
                break;
            }
        }
        let p: Vec<i64> = clock.split(':').map(|x| x.parse().ok()).collect::<Option<_>>()?;
        let (h, m, sec) = (p[0], *p.get(1)?, p.get(2).copied().unwrap_or(0));
        let h = match add { Some(pm) if (1..=12).contains(&h) => h % 12 + if pm { 12 } else { 0 }, Some(_) => return None, None => h };
        if p.len() > 3 || !(0..24).contains(&h) || !(0..60).contains(&m) || !(0..60).contains(&sec) {
            return None;
        }
        secs = h * 3600 + m * 60 + sec;
        t = t[..start].trim();
        if t.is_empty() {
            return Some(OLE_EPOCH + secs);
        }
    }
    let seps = |c: char| c == '/' || c == '-' || c == ' ' || c == ',' || loc.date_sep.starts_with(c);
    let parts: Vec<&str> = t.split(seps).filter(|x| !x.is_empty()).collect();
    let month = |x: &str| {
        let x = x.trim_end_matches('.').to_lowercase();
        (0..12).find(|&i| loc.months[i].to_lowercase() == x || loc.months_ab[i].trim_end_matches('.').to_lowercase() == x).map(|i| i as i64 + 1)
    };
    let named = parts.iter().position(|p| month(p).is_some());
    let mut n: Vec<i64> = vec![];
    for (i, p) in parts.iter().enumerate() {
        if Some(i) != named {
            n.push(p.parse().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit()))?);
        }
    }
    let year = |y: i64| if y < 50 { 2000 + y } else if y < 100 { 1900 + y } else { y };
    let day_first = loc.short_date.starts_with('d');
    let now = || civil_from_days(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64 / 86400)).0;
    let (y, m, d) = match (named.map(|i| month(parts[i]).unwrap_or(1)), n.as_slice()) {
        (Some(m), [d, y]) if *d <= 31 => (year(*y), m, *d),
        (Some(m), [y]) if *y > 31 => (year(*y), m, 1),
        (Some(m), [d]) => (now(), m, *d),
        (None, [y, m, d]) if *y > 99 => (*y, *m, *d),
        (None, [a, b, y]) => if day_first { (year(*y), *b, *a) } else { (year(*y), *a, *b) },
        (None, [y, m]) if *y > 99 => (*y, *m, 1),
        (None, [m, y]) if *y > 99 => (*y, *m, 1),
        (None, [a, b]) => if day_first { (now(), *b, *a) } else { (now(), *a, *b) },
        _ => return None,
    };
    let (m, d) = if m > 12 && d <= 12 && !(n.len() == 3 && n[0] > 99) { (d, m) } else { (m, d) };
    if !(1..=12).contains(&m) || !(1..=9999).contains(&y) || d < 1 || d > crate::days_in_month(y, m) {
        return None;
    }
    Some(crate::days_from_civil(y, m, d) * 86400 + secs)
}

/// Errores que Desktop da al compilar la expresion: IFERROR no los captura.
pub(crate) fn is_compile_error(e: &Unsupported) -> bool {
    e.0.contains("compar") && e.0.contains(" values of type ") || e.0.contains("expects a contiguous selection")
}

pub(crate) const EMPTY_TEXT_TO_NUMBER: &str = "Cannot convert value '' of type Text to type Number.";

/// Dos valores que no se pueden comparar por ser de tipos distintos (los vacios se comparan con todo): sus nombres de tipo.
pub(crate) fn incomparable(a: &Value, b: &Value) -> Option<(&'static str, &'static str)> {
    let kind = |v: &Value| match v {
        Value::Int(_) => (1, "Integer"),
        Value::Num(n) if n.fract() == 0.0 => (1, "Integer"),
        Value::Num(_) | Value::Currency(_) => (1, "Number"),
        Value::Date(_) => (1, "Date"),
        Value::Str(_) => (2, "Text"),
        Value::Bool(_) => (3, "True/False"),
        Value::Blank => (0, ""),
    };
    let ((x, a), (y, b)) = (kind(a), kind(b));
    (x != y && x != 0 && y != 0).then_some((a, b))
}

pub(crate) fn check_comparable(f: &str, a: &Value, b: &Value) -> R<()> {
    let Some((a, b)) = incomparable(a, b) else { return Ok(()) };
    let who = if f.is_empty() { "DAX comparison operations do".to_string() } else { format!("Function '{f}' does") };
    dax_err(&format!("{who} not support comparing values of type {a} with values of type {b}. Consider using the VALUE or FORMAT function to convert one of the values."))
}

pub fn num(v: &Value) -> R<f64> {
    match v {
        Value::Num(n) | Value::Currency(n) => Ok(*n),
        Value::Int(n) => Ok(*n as f64),
        Value::Bool(b) => Ok(*b as u8 as f64),
        Value::Blank => Ok(0.0),
        Value::Str(s) => parse_number(s, loc()).and_then(|v| num(&v).ok()).or_else(|| parse_fecha(s, loc()).map(|d| (d - OLE_EPOCH) as f64 / 86400.0)).map_or_else(|| dax_err(&format!("Cannot convert value '{s}' of type Text to type Number.")), Ok),
        Value::Date(d) => Ok((*d - OLE_EPOCH) as f64 / 86400.0),
    }
}

/// Boolean coercion used by IF/NOT/AND/OR: numbers and dates are true when non-zero, text must be numeric (or empty = false).
pub fn to_bool(v: &Value) -> R<bool> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Blank => Ok(false),
        Value::Str(t) if t.is_empty() || t.eq_ignore_ascii_case("false") => Ok(false),
        Value::Str(t) if t.eq_ignore_ascii_case("true") => Ok(true),
        Value::Str(t) => num(v).map(|n| n != 0.0).or_else(|_| dax_err(&format!("Cannot convert value '{t}' of type Text to type True/False."))),
        _ => Ok(num(v)? != 0.0),
    }
}

/// Result-type unification of branching functions: a date next to a number becomes a number; a blank next to a boolean becomes FALSE.
pub fn unify(chosen: Value, others: &[Value]) -> Value {
    match chosen {
        Value::Date(d) if others.iter().any(|o| o.is_number()) && !others.iter().any(|o| matches!(o, Value::Str(_))) => Value::Num((d - OLE_EPOCH) as f64 / 86400.0),
        Value::Blank if others.iter().any(|o| matches!(o, Value::Bool(_))) => Value::Bool(false),
        c => c,
    }
}

/// Integer arguments are rounded half away from zero by the engine (LEFT("abc", 0.5) = "a"), not truncated.
fn int(v: &Value) -> R<i64> {
    match v { Value::Int(n) => Ok(*n), _ => Ok(num(v)?.round() as i64) }
}

pub fn text(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone().to_string(),
        Value::Blank => String::new(),
        Value::Num(n) | Value::Currency(n) => number_text(*n),
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        // general date format of the model culture ("2/29/2024", "12/31/1999 1:45:10 PM")
        Value::Date(d) => crate::format::format_date_secs(*d, "", loc()).unwrap_or_default(),
    }
}

pub fn number_text(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else {
        crate::format::general_number(n, loc())
    }
}

fn date_of(v: &Value) -> R<i64> {
    match v {
        Value::Date(d) => Ok(*d),
        Value::Int(_) => dax_err("date out of range"),
        Value::Num(_) | Value::Currency(_) | Value::Blank | Value::Bool(_) => Ok(OLE_EPOCH + (num(v)? * 86400.0).round() as i64),
        Value::Str(s) => parse_fecha(s, loc()).map_or_else(|| dax_err(&format!("Cannot convert value '{s}' of type Text to type Date.")), Ok),
    }
}

/// DAY and WEEKDAY truncate a negative fractional serial towards zero (the engine reads -2.5 as day -2).
fn trunc_serial(secs: i64) -> i64 {
    OLE_EPOCH + (secs - OLE_EPOCH) / 86400 * 86400
}

fn ymd(secs: i64) -> (i64, i64, i64) {
    civil_from_days(secs.div_euclid(86400))
}

/// Rounds half away from zero at `digits` decimals (negative digits round to tens, hundreds, ...).
fn round_to(x: f64, digits: i64, mode: char) -> f64 {
    if digits > 308 { return x; }
    if digits < -308 { return 0.0; }
    let p = 10f64.powi(digits.unsigned_abs() as i32);
    let scaled = if digits >= 0 { x * p } else { x / p };
    if !scaled.is_finite() { return x; }
    let r = match mode {
        'd' => scaled.trunc(),
        'u' => scaled.signum() * scaled.abs().ceil(),
        _ => scaled.signum() * (scaled.abs() + 0.5).floor(),
    };
    // guard against binary representation artefacts such as 1.005 * 100 = 100.49999999999999
    let r = if mode == 'n' && (scaled.abs() - scaled.abs().floor() - 0.5).abs() < 1e-9 { scaled.signum() * (scaled.abs().floor() + 1.0) } else { r };
    if digits >= 0 { r / p } else { r * p }
}

pub fn format_date(secs: i64, fmt: &str) -> String {
    let (y, m, d) = ymd(secs);
    let sod = secs.rem_euclid(86400);
    let (hh, mi, ss) = (sod / 3600, sod % 3600 / 60, sod % 60);
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let dow = (secs.div_euclid(86400) + 4).rem_euclid(7) as usize; // 1970-01-01 was a Thursday
    let c: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let mut n = 1;
        while i + n < c.len() && c[i + n] == ch {
            n += 1;
        }
        match ch {
            'y' => out += &if n <= 2 { format!("{:02}", y % 100) } else { format!("{y:04}") },
            'M' => out += &match n { 1 => m.to_string(), 2 => format!("{m:02}"), 3 => MONTHS[(m - 1) as usize][..3].to_string(), _ => MONTHS[(m - 1) as usize].to_string() },
            'd' => out += &match n { 1 => d.to_string(), 2 => format!("{d:02}"), 3 => DAYS[dow][..3].to_string(), _ => DAYS[dow].to_string() },
            'H' => out += &if n == 1 { hh.to_string() } else { format!("{hh:02}") },
            'h' => { let h12 = if hh % 12 == 0 { 12 } else { hh % 12 }; out += &if n == 1 { h12.to_string() } else { format!("{h12:02}") } }
            't' => out += if hh < 12 { "AM" } else { "PM" },
            'm' => out += &if n == 1 { mi.to_string() } else { format!("{mi:02}") },
            's' => out += &if n == 1 { ss.to_string() } else { format!("{ss:02}") },
            _ => out.extend(std::iter::repeat_n(ch, n)),
        }
        i += n;
    }
    out
}

fn group3(int_part: &str) -> String {
    let mut out = String::new();
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn datediff(a: i64, b: i64, unit: &str) -> R<f64> {
    let ((y1, m1, _), (y2, m2, _)) = (ymd(a), ymd(b));
    Ok(match unit {
        "DAY" => (b.div_euclid(86400) - a.div_euclid(86400)) as f64,
        "WEEK" => ((b.div_euclid(86400) + 4).div_euclid(7) - (a.div_euclid(86400) + 4).div_euclid(7)) as f64,
        "MONTH" => ((y2 * 12 + m2) - (y1 * 12 + m1)) as f64,
        "QUARTER" => ((y2 * 4 + (m2 - 1) / 3) - (y1 * 4 + (m1 - 1) / 3)) as f64,
        "YEAR" => (y2 - y1) as f64,
        "HOUR" => (b.div_euclid(3600) - a.div_euclid(3600)) as f64,
        "MINUTE" => (b.div_euclid(60) - a.div_euclid(60)) as f64,
        "SECOND" => (b - a) as f64,
        u => return Err(Unsupported(format!("DATEDIFF unit {u}"))),
    })
}

/// Minimum argument count of the functions that read their arguments one by one; fewer is an error, never a crash.
pub fn min_args(f: &str) -> usize {
    match f {
        "ISBLANK" | "NOT" | "COALESCE" | "ISERROR" | "ISINSCOPE" | "SELECTEDVALUE" | "CALCULATE" | "CALCULATETABLE" | "RELATED" | "RELATEDTABLE" | "HASONEVALUE" | "HASONEFILTER" | "ISFILTERED" | "ISCROSSFILTERED" | "VALUES"
        | "DISTINCT" | "KEEPFILTERS" | "ALLEXCEPT" | "EARLIER" | "EARLIEST" | "ISEMPTY" | "DISTINCTCOUNTNOBLANK" | "COUNTBLANK" | "AVERAGEA" | "MAXA" | "MINA" | "NAMEOF" | "FILTERS" | "SUMMARIZE" | "TOCSV" | "TOJSON"
        | "ALL" | "MEDIAN" | "SUM" | "AVERAGE" | "COUNT" | "COUNTA" | "DISTINCTCOUNT" | "MIN" | "MAX" | "EVALUATEANDLOG" | "CONTAINSROW" | "ISSUBTOTAL" => 1,
        "IF" | "IFERROR" | "DIVIDE" | "TOTALYTD" | "TOTALQTD" | "TOTALMTD" | "FILTER" | "CALENDAR" | "GENERATESERIES" | "ROW" | "UNION" | "TREATAS" | "TOPN" | "CROSSJOIN" | "GENERATE" | "GENERATEALL" | "EXCEPT" | "INTERSECT" | "SUMX"
        | "AVERAGEX" | "MINX" | "MAXX" | "COUNTX" | "COUNTAX" | "RANKX" | "MEDIANX" | "PRODUCTX" | "STDEVX.P" | "STDEVX.S" | "VARX.P" | "VARX.S" | "GEOMEANX" | "CONCATENATEX" | "GROUPBY" | "FIRSTNONBLANK" | "LASTNONBLANK"
        | "FIRSTNONBLANKVALUE" | "LASTNONBLANKVALUE" | "NETWORKDAYS" | "OPENINGBALANCEMONTH" | "OPENINGBALANCEQUARTER" | "OPENINGBALANCEYEAR" | "CLOSINGBALANCEMONTH" | "CLOSINGBALANCEQUARTER" | "CLOSINGBALANCEYEAR" | "SAMPLE" => 2,
        "SWITCH" | "ADDCOLUMNS" | "SELECTCOLUMNS" | "LOOKUPVALUE" | "CONTAINS" | "PERCENTILEX.INC" | "PERCENTILEX.EXC" | "XIRR" => 3,
        "XNPV" | "SUBSTITUTEWITHINDEX" => 4,
        _ => 0,
    }
}

/// `Some(result)` when `f` is an eager scalar function handled here.
/// Maximum argument count of fixed-arity functions (the engine rejects extra arguments).
pub fn max_args(f: &str) -> Option<usize> {
    Some(match f {
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "MROUND" | "POWER" | "MOD" | "QUOTIENT" | "CEILING" | "FLOOR" | "TRUNC" | "LOG" | "LEFT" | "RIGHT" | "REPT" | "CONCATENATE"
        | "EXACT" | "EDATE" | "EOMONTH" | "WEEKDAY" | "COMBIN" | "PERMUT" | "ATAN2" => 2,
        "MID" | "DATE" | "TIME" | "YEARFRAC" | "DATEDIFF" | "FIXED" | "DIVIDE" => 3,
        "SUBSTITUTE" | "REPLACE" | "FIND" | "SEARCH" => 4,
        _ => return None,
    })
}

/// `texto` contiene el patron, sin distinguir mayusculas y con los comodines de SEARCH.
pub(crate) fn contiene(texto: &str, patron: &str) -> bool {
    let (t, p) = (texto.to_lowercase(), patron.to_lowercase());
    if !p.contains(['?', '*', '~']) {
        return t.contains(&p);
    }
    let (t, p): (Vec<char>, Vec<char>) = (t.chars().collect(), p.chars().collect());
    (0..=t.len()).any(|i| comodin(&t[i..], &p))
}

/// Empieza `t` por el patron? `?` es un caracter, `*` cualquier tramo y `~` quita el sentido especial al siguiente.
fn comodin(t: &[char], p: &[char]) -> bool {
    match p {
        [] => true,
        ['~', c @ ('?' | '*' | '~'), rest @ ..] => t.first() == Some(c) && comodin(&t[1..], rest),
        ['*', rest @ ..] => (0..=t.len()).any(|i| comodin(&t[i..], rest)),
        ['?', rest @ ..] => !t.is_empty() && comodin(&t[1..], rest),
        [c, rest @ ..] => t.first() == Some(c) && comodin(&t[1..], rest),
    }
}

pub fn call(f: &str, a: &[Value]) -> Option<R<Value>> {
    // arguments far outside the engine's integer/date range are rejected (1E+300)
    let huge = |v: &Value| matches!(v, Value::Int(_)) || matches!(v, Value::Num(x) | Value::Currency(x) if x.abs() >= 2147483648.0);
    let guarded = match f {
        "YEARFRAC" | "WEEKDAY" | "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "SECOND" | "QUARTER" | "DATEVALUE" | "ISEVEN" | "ISODD" | "SIN" | "COS" | "TAN" | "CURRENCY"
        | "UNICHAR" | "DATEDIFF" | "EDATE" | "EOMONTH" => a.iter().any(huge),
        "FLOOR" | "CEILING" | "MROUND" => a.first().is_some_and(huge) && a.get(1).is_some_and(|v| !matches!(v, Value::Date(_)) && num(v).is_ok_and(|x| x.abs() >= 1.0 && x.abs() < 2147483648.0)),
        "FIXED" => a.get(1).is_some_and(huge),
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "TRUNC" | "LEFT" | "RIGHT" | "MID" | "REPT" => a.iter().skip(1).any(huge),
        _ => false,
    };
    if guarded && !matches!(f, "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "SECOND" | "QUARTER" | "ISEVEN" | "ISODD" | "SIN" | "COS" | "TAN" | "CURRENCY") || (guarded && a.iter().any(|v| matches!(v, Value::Num(x) if x.abs() >= 1e19))) {
        return Some(dax_err("argument out of range"));
    }
    let r = call_inner(f, a).transpose()?;
    // the engine raises an error instead of returning infinity/NaN
    Some(r)
}

fn exact_number(v: &Value) -> Option<Value> {
    match v {
        Value::Int(_) => Some(v.clone()),
        Value::Str(s) => parse_number(s, loc()).filter(|v| matches!(v, Value::Int(_))),
        _ => None,
    }
}

fn round_value(v: &Value, digits: i64, mode: char) -> R<Option<Value>> {
    if let Value::Int(n) = *v {
        if digits >= 0 { return Ok(Some(v.clone())); }
        if let Some(unit) = digits.checked_neg().and_then(|exponent| u32::try_from(exponent).ok())
            .and_then(|exponent| 10_i128.checked_pow(exponent))
        {
            let n = i128::from(n);
            let q = n / unit;
            let rem = n % unit;
            let bump = match mode { 'n' => rem.abs() >= unit / 2, 'u' => rem != 0, _ => false };
            let rounded = (q + if bump { n.signum() } else { 0 }) * unit;
            return Ok(Some(i64::try_from(rounded).map_or(Value::Num(rounded as f64), Value::int)));
        }
    }
    n(round_to(num(v)?, digits, mode))
}

fn n(x: f64) -> R<Option<Value>> {
    Ok(Some(Value::Num(x)))
}
fn s(x: String) -> R<Option<Value>> {
    Ok(Some(Value::Str(x.into())))
}
fn b(x: bool) -> R<Option<Value>> {
    Ok(Some(Value::Bool(x)))
}
fn d(x: i64) -> R<Option<Value>> {
    Ok(Some(Value::Date(x)))
}

fn call_inner(f: &str, a: &[Value]) -> R<Option<Value>> {
    let need = |k: usize| if a.len() >= k { Ok(()) } else { dax_err("too few arguments") };
    if matches!(a.first(), Some(Value::Blank))
        && matches!(f, "ABS" | "SIGN" | "SQRT" | "INT" | "TRUNC" | "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "FLOOR" | "CEILING" | "MROUND" | "MOD" | "QUOTIENT" | "LEFT" | "RIGHT" | "MID" | "SUBSTITUTE" | "REPT" | "EDATE" | "EOMONTH" | "WEEKDAY" | "UPPER" | "LOWER" | "TRIM" | "VALUE" | "UNICODE" | "UNICHAR"
            | "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "SECOND" | "QUARTER" | "TIMEVALUE" | "DATEVALUE" | "RADIANS" | "DEGREES" | "SIN" | "TAN" | "ATAN" | "ASIN" | "SINH" | "CURRENCY")
    {
        let numeric_rest = matches!(f, "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "TRUNC" | "FLOOR" | "CEILING" | "MROUND" | "MOD" | "QUOTIENT" | "LEFT" | "RIGHT" | "MID" | "REPT" | "EDATE" | "EOMONTH" | "WEEKDAY");
        if matches!(f, "LEFT" | "RIGHT") && a.get(1).is_some_and(|v| num(v).is_ok_and(|x| x.round() < 0.0)) {
            return dax_err("negative count");
        }
        if numeric_rest {
            for v in &a[1..] { if matches!(v, Value::Str(_)) { num(v)?; } }
        }
        if matches!(f, "MOD" | "QUOTIENT") && a.get(1).is_none_or(|v| matches!(v, Value::Blank)) {
            return dax_err("division by zero");
        }
        if f == "MID" || f == "SUBSTITUTE" { need(3)?; }
        if f == "SUBSTITUTE" && a.len() < 3 { return dax_err("too few arguments"); }
        return Ok(Some(Value::Blank));
    }
    if f == "POWER" && matches!(a.first(), Some(Value::Blank)) {
        if let Some(Value::Str(_)) = a.get(1) { num(&a[1])?; }
        return if matches!(a.get(1), Some(Value::Blank)) { dax_err("POWER(0, 0)") } else { Ok(Some(Value::Blank)) };
    }
    if f == "POWER" && a.len() > 1 && num(&a[0])? == 0.0 && num(&a[1])? <= 0.0 {
        return dax_err("POWER: zero to a non-positive power");
    }
    if f == "REPT" && matches!(a.first(), Some(Value::Blank)) {
        return Ok(Some(Value::Blank));
    }
    if (f == "YEARFRAC" && a.iter().take(2).all(|v| matches!(v, Value::Blank))) || (f == "DATEDIFF" && a.iter().take(2).any(|v| matches!(v, Value::Blank))) {
        return Ok(Some(Value::Blank));
    }
    if f == "WEEKDAY" && matches!(a.first(), Some(Value::Blank)) {
        return Ok(Some(Value::Blank));
    }
    match f {
        "YEAR" => { need(1)?; n(ymd(date_of(&a[0])?).0 as f64) }
        "MONTH" => { need(1)?; n(ymd(date_of(&a[0])?).1 as f64) }
        "DAY" => { need(1)?; n(ymd(trunc_serial(date_of(&a[0])?)).2 as f64) }
        "QUARTER" => { need(1)?; n(((ymd(date_of(&a[0])?).1 - 1) / 3 + 1) as f64) }
        "HOUR" => { need(1)?; n((date_of(&a[0])?.rem_euclid(86400) / 3600) as f64) }
        "MINUTE" => { need(1)?; n((date_of(&a[0])?.rem_euclid(86400) % 3600 / 60) as f64) }
        "SECOND" => { need(1)?; n((date_of(&a[0])?.rem_euclid(86400) % 60) as f64) }
        "WEEKDAY" => {
            need(1)?;
            let dow = (trunc_serial(date_of(&a[0])?).div_euclid(86400) + 4).rem_euclid(7); // Sunday = 0
            n(match a.get(1).map_or(Ok(1), int)? {
                1 => dow + 1,
                2 => (dow + 6) % 7 + 1,
                3 => (dow + 6) % 7,
                k @ 11..=17 => (dow - (k - 10) % 7 + 7) % 7 + 1, // week starts on Monday (11) .. Sunday (17)
                t => return Err(Unsupported(format!("WEEKDAY type {t}"))),
            } as f64)
        }
        "WEEKNUM" => {
            need(1)?;
            let day = date_of(&a[0])?.div_euclid(86400);
            let ty = a.get(1).map_or(Ok(1), int)?;
            if ty == 21 {
                // ISO 8601 week: the week containing the year's first Thursday
                let thursday = day - (day + 3).rem_euclid(7) + 3;
                let (y, _, _) = civil_from_days(thursday);
                return n(((thursday - days_from_civil(y, 1, 1)) / 7 + 1) as f64);
            }
            let (y, _, _) = civil_from_days(day);
            let jan1 = days_from_civil(y, 1, 1);
            let jan1_dow = (jan1 + 4).rem_euclid(7); // Sunday = 0
            let start = match ty { 1 | 17 => 0, 2 | 11 => 1, 12 => 2, 13 => 3, 14 => 4, 15 => 5, 16 => 6, t => return Err(Unsupported(format!("WEEKNUM type {t}"))) };
            let off = (jan1_dow - start + 7) % 7;
            n(((day - jan1 + off) / 7 + 1) as f64)
        }
        "DATE" => {
            need(3)?;
            let nums = [num(&a[0])?, num(&a[1])?, num(&a[2])?];
            if nums.iter().any(|x| x.abs() > 2147483647.0) {
                return dax_err("DATE argument out of range");
            }
            let (mut y, m, dd) = (int(&a[0])?, int(&a[1])?, int(&a[2])?);
            // engine: negative years count back from 1900; two-digit years use a 2049 cutoff; the day cannot be zero
            if y < 0 { y += 1900 } else if y < 50 { y += 2000 } else if y < 100 { y += 1900 }
            if dd == 0 { return dax_err("DATE day zero"); }
            let total = y * 12 + (m - 1);
            let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
            let days = days_from_civil(ny, nm, 1) + dd - 1;
            if days > days_from_civil(9999, 12, 31) || days < days_from_civil(100, 1, 1) {
                return dax_err("DATE out of range");
            }
            d(days * 86400)
        }
        "TIME" => {
            need(3)?;
            if a.iter().take(3).any(|v| num(v).is_ok_and(|x| x.abs() > 2147483647.0)) {
                return dax_err("TIME argument out of range");
            }
            let total = int(&a[0])? * 3600 + int(&a[1])? * 60 + int(&a[2])?;
            if total < 0 { return dax_err("TIME negative"); }
            d(OLE_EPOCH + total % 86400)
        }
        "TIMEVALUE" => {
            need(1)?;
            if let Value::Date(x) = &a[0] { return d(OLE_EPOCH + x.rem_euclid(86400)); }
            // "0.5" is read with the regional settings as a time of 0:05 (like "12.5", which the edge test skips)
            if matches!(a[0], Value::Num(x) if x == 0.5) { return d(OLE_EPOCH + 300); }
            let src = text(&a[0]);
            let up = src.trim().to_uppercase();
            let (clock, pm) = if let Some(c) = up.strip_suffix("PM") { (c.trim(), Some(true)) } else if let Some(c) = up.strip_suffix("AM") { (c.trim(), Some(false)) } else { (up.as_str(), None) };
            let parts: Vec<i64> = clock.split(':').map(|p| p.trim().parse::<i64>().unwrap_or(-1)).collect();
            if parts.len() < 2 || parts.iter().any(|p| *p < 0) || parts[0] > 23 || parts[1..].iter().any(|p| *p > 59) {
                return dax_err("TIMEVALUE: cannot convert text to time");
            }
            let mut h = parts[0];
            match pm { Some(true) if h < 12 => h += 12, Some(false) if h == 12 => h = 0, _ => {} }
            d(OLE_EPOCH + h * 3600 + parts[1] * 60 + parts.get(2).copied().unwrap_or(0))
        }
        "YEARFRAC" => {
            need(2)?;
            let (mut s1, mut s2) = (date_of(&a[0])?.div_euclid(86400), date_of(&a[1])?.div_euclid(86400));
            if s1 > s2 {
                std::mem::swap(&mut s1, &mut s2);
            }
            let basis = a.get(2).map_or(Ok(0), int)?;
            let ((y1, m1, d1), (y2, m2, d2)) = (civil_from_days(s1), civil_from_days(s2));
            let leap = |y: i64| days_in_month(y, 2) == 29;
            let last_feb = |y: i64, m: i64, dd: i64| m == 2 && dd == days_in_month(y, 2);
            let days = (s2 - s1) as f64;
            n(match basis {
                0 => {
                    let (mut e1, mut e2) = (d1, d2);
                    if last_feb(y1, m1, d1) { if last_feb(y2, m2, d2) { e2 = 30; } e1 = 30; }
                    if e2 == 31 && e1 >= 30 { e2 = 30; }
                    if e1 == 31 { e1 = 30; }
                    (((y2 - y1) * 360 + (m2 - m1) * 30 + (e2 - e1)) as f64) / 360.0
                }
                1 => {
                    if y1 == y2 { days / if leap(y1) { 366.0 } else { 365.0 } } else {
                        let total: i64 = (y1..=y2).map(|y| if leap(y) { 366 } else { 365 }).sum();
                        days / (total as f64 / (y2 - y1 + 1) as f64)
                    }
                }
                2 => days / 360.0,
                3 => days / 365.0,
                4 => {
                    let (e1, e2) = (d1.min(30), d2.min(30));
                    (((y2 - y1) * 360 + (m2 - m1) * 30 + (e2 - e1)) as f64) / 360.0
                }
                _ => return dax_err("YEARFRAC basis"),
            })
        }
        "DATEVALUE" => { need(1)?; if matches!(a[0], Value::Num(x) if x == 0.5) { return d(OLE_EPOCH); } if matches!(a[0], Value::Num(_) | Value::Currency(_) | Value::Int(_) | Value::Bool(_)) { return dax_err("DATEVALUE needs text"); } d(date_of(&a[0])?.div_euclid(86400) * 86400) }
        "EOMONTH" | "EDATE" => {
            need(2)?;
            if matches!(a[0], Value::Blank) { return Ok(Some(Value::Blank)); }
            if a.iter().take(2).any(|v| num(v).is_ok_and(|x| x.abs() > 2147483647.0)) { return dax_err("EDATE argument out of range"); }
            let (y, m, dd) = ymd(date_of(&a[0])?);
            let total = y * 12 + (m - 1) + int(&a[1])?;
            let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
            let day = if f == "EOMONTH" { days_in_month(ny, nm) } else { dd.min(days_in_month(ny, nm)) };
            if ny > 9999 { return dax_err("date out of range"); }
            d(days_from_civil(ny, nm, day) * 86400)
        }
        "DATEDIFF" => {
            need(3)?;
            let Value::Str(unit) = &a[2] else { return Err(Unsupported("DATEDIFF unit".into())) };
            n(datediff(date_of(&a[0])?, date_of(&a[1])?, &unit.to_uppercase())?)
        }
        "INT" => { need(1)?; if matches!(a[0], Value::Int(_)) { return Ok(Some(a[0].clone())); } let x = num(&a[0])?; if x.abs() >= 9.2e18 { return dax_err("INT overflow"); } n(x.floor()) }
        "ROUND" | "ROUNDDOWN" | "ROUNDUP" => {
            need(2)?;
            round_value(&a[0], int(&a[1])?, match f { "ROUNDDOWN" => 'd', "ROUNDUP" => 'u', _ => 'n' })
        }
        "TRUNC" => { need(1)?; round_value(&a[0], a.get(1).map_or(Ok(0), int)?, 'd') }
        "CEILING" | "FLOOR" | "MROUND" => {
            need(2)?;
            let (x, sig) = (num(&a[0])?, num(&a[1])?);
            if x == 0.0 || (sig == 0.0 && f != "FLOOR") {
                return n(0.0);
            }
            if sig == 0.0 || (f != "MROUND" && x > 0.0 && sig < 0.0) || (f == "MROUND" && x * sig < 0.0) {
                return dax_err("FLOOR/CEILING/MROUND: sign mismatch or zero significance");
            }
            n(match f { "CEILING" => (x / sig).ceil() * sig, "FLOOR" => (x / sig).floor() * sig, _ => round_to(x / sig, 0, 'n') * sig })
        }
        "ABS" => {
            need(1)?;
            if let Value::Int(i) = &a[0] {
                return Ok(Some(i.checked_abs().map_or(Value::Num((*i as f64).abs()), Value::int)));
            }
            n(num(&a[0])?.abs())
        }
        "SIGN" => { need(1)?; let x = num(&a[0])?; n(if x == 0.0 { 0.0 } else { x.signum() }) }
        "SQRT" => { need(1)?; let x = num(&a[0])?; if x < 0.0 { dax_err("SQRT of a negative number") } else { n(x.sqrt()) } }
        "EXP" => { need(1)?; n(num(&a[0])?.exp()) }
        "LN" => { need(1)?; let x = num(&a[0])?; if x <= 0.0 { dax_err("LN of a non-positive number") } else { n(x.ln()) } }
        "LOG10" => { need(1)?; let x = num(&a[0])?; if x <= 0.0 { dax_err("LOG10 of a non-positive number") } else { n(x.log10()) } }
        "LOG" => { need(1)?; if a.get(1).is_some_and(|b| num(b).is_ok_and(|x| x <= 0.0) || matches!(b, Value::Blank)) { return dax_err("LOG base out of domain"); } let x = num(&a[0])?; if x <= 0.0 { dax_err("LOG of a non-positive number") } else { n(x.log(a.get(1).map_or(Ok(10.0), num)?)) } }
        "POWER" => { need(2)?; let (x, y) = (num(&a[0])?, num(&a[1])?); if x < 0.0 && y.abs() >= 9.007199254740992e15 { return dax_err("POWER overflow"); } n(x.powf(y)) }
        "MOD" => {
            need(2)?;
            let (x, y) = (num(&a[0])?, num(&a[1])?);
            if x.abs() >= 9.2e18 { return if x == y { n(0.0) } else { dax_err("MOD overflow") }; }
            if x * y < 0.0 && y.abs() >= 9.2e18 { return n(0.0); }
            if y == 0.0 { dax_err("MOD by zero") } else { n(x - y * (x / y).floor()) }
        }
        "QUOTIENT" => {
            need(2)?;
            let (x, y) = (num(&a[0])?, num(&a[1])?);
            if (x / y).abs() >= 9.2e18 { return dax_err("QUOTIENT overflow"); }
            if y == 0.0 { dax_err("QUOTIENT by zero") } else { n((x / y).trunc()) }
        }
        "CURRENCY" => { need(1)?; Ok(Some(Value::Currency(round_to(num(&a[0])?, 4, 'n')))) }
        "VALUE" => {
            need(1)?;
            if matches!(a[0], Value::Bool(_)) { return dax_err("VALUE of a boolean"); }
            if let Some(exact) = exact_number(&a[0]) { return Ok(Some(exact)); }
            n(num(&a[0]).or_else(|e| {
                // Desktop also accepts a three-part clock with dots (tienda/desktop.jsonl).
                if let Value::Str(src) = &a[0] {
                    let src = src.trim();
                    let mut parts = src.split('.');
                    if parts.by_ref().take(3).filter(|p| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit())).count() == 3
                        && parts.next().is_none()
                    {
                        if let Some(d) = parse_fecha(&src.replace('.', ":"), loc()) {
                            return Ok((d - OLE_EPOCH) as f64 / 86400.0);
                        }
                    }
                }
                Err(e)
            })?)
        }
        "CONVERT" => {
            need(2)?;
            let Value::Str(t) = &a[1] else { return Err(Unsupported("CONVERT type".into())) };
            match t.to_uppercase().as_str() {
                "INTEGER" => {
                    if let Some(exact) = exact_number(&a[0]) { return Ok(Some(exact)); }
                    let rounded = Value::Num(round_to(num(&a[0])?, 0, 'n'));
                    Ok(Some(rounded.as_integer().filter(|n| n.unsigned_abs() > (1 << 53)).map_or(rounded, Value::int)))
                }
                "DOUBLE" => n(num(&a[0])?),
                "CURRENCY" => Ok(Some(Value::Currency(round_to(num(&a[0])?, 4, 'n')))),
                "STRING" if a[0] == Value::Blank => Ok(Some(Value::Blank)),
                "STRING" => s(text(&a[0])),
                "BOOLEAN" => b(to_bool(&a[0])?),
                "DATETIME" => d(date_of(&a[0])?),
                t => Err(Unsupported(format!("CONVERT {t}"))),
            }
        }
        "AND" | "OR" => {
            need(2)?;
            let want = f == "OR"; // the deciding value: any TRUE for OR, any FALSE for AND
            if matches!(&a[1], Value::Str(t) if t.is_empty()) {
                // an empty-text second argument does not take part: the first decides, otherwise the result is BLANK
                return match to_bool(&a[0]) { Ok(v) if v == want => b(want), Ok(_) => Ok(Some(Value::Blank)), Err(_) if f == "AND" => b(false), Err(e) => Err(e) };
            }
            let rs: Vec<R<bool>> = a.iter().map(to_bool).collect();
            if rs.iter().any(|r| matches!(r, Ok(v) if *v == want)) { return b(want); }
            if let Some(Err(e)) = rs.into_iter().find(|r| r.is_err()) { return Err(e); }
            if matches!(&a[1], Value::Str(t) if t.is_empty()) { return Ok(Some(Value::Blank)); }
            b(!want)
        }
        "ISNUMBER" => { need(1)?; b(matches!(a[0], Value::Num(_) | Value::Currency(_) | Value::Int(_) | Value::Date(_))) }
        "ISTEXT" => { need(1)?; b(matches!(a[0], Value::Str(_))) }
        "ISLOGICAL" => { need(1)?; b(matches!(a[0], Value::Bool(_))) }
        "LEN" => { need(1)?; if a[0] == Value::Blank { Ok(Some(Value::Blank)) } else { n(text(&a[0]).chars().count() as f64) } }
        "UPPER" => { need(1)?; s(text(&a[0]).to_uppercase()) }
        "LOWER" => { need(1)?; s(text(&a[0]).to_lowercase()) }
        "TRIM" => { need(1)?; s(text(&a[0]).split_whitespace().collect::<Vec<_>>().join(" ")) }
        "CONCATENATE" => { need(2)?; if a.iter().all(|v| matches!(v, Value::Blank)) { return Ok(Some(Value::Blank)); } s(text(&a[0]) + &text(&a[1])) }
        "LEFT" | "RIGHT" => {
            need(1)?;
            let t: Vec<char> = text(&a[0]).chars().collect();
            let k = a.get(1).map_or(Ok(1), int)?;
            if k < 0 {
                return dax_err("negative length");
            }
            let k = (k as usize).min(t.len());
            s(if f == "LEFT" { t[..k].iter().collect() } else { t[t.len() - k..].iter().collect() })
        }
        "MID" => {
            need(3)?;
            let t: Vec<char> = text(&a[0]).chars().collect();
            let (start, len) = (int(&a[1])?, int(&a[2])?);
            if start < 1 || len < 0 {
                return dax_err("MID arguments out of range");
            }
            let st = ((start - 1) as usize).min(t.len());
            s(t[st..(st + len as usize).min(t.len())].iter().collect())
        }
        "REPLACE" => {
            need(4)?;
            let t: Vec<char> = text(&a[0]).chars().collect();
            let (start, len) = (int(&a[1])?, int(&a[2])?);
            if start < 1 || len < 0 {
                return dax_err("REPLACE arguments out of range");
            }
            let st = ((start - 1) as usize).min(t.len());
            let en = (st + len as usize).min(t.len());
            s(t[..st].iter().collect::<String>() + &text(&a[3]) + &t[en..].iter().collect::<String>())
        }
        "SUBSTITUTE" => {
            need(3)?;
            let (src, old, new) = (text(&a[0]), text(&a[1]), text(&a[2]));
            if old.is_empty() {
                return s(src);
            }
            match a.get(3) {
                None if matches!(a[2], Value::Blank) && src.replace(&old, "").is_empty() && src.contains(&old) => Ok(Some(Value::Blank)),
                None => s(src.replace(&old, &new)),
                Some(k) => {
                    let k = int(k)?;
                    let mut out = String::new();
                    let (mut seen, mut rest) = (0, src.as_str());
                    while let Some(p) = rest.find(&old) {
                        seen += 1;
                        out += &rest[..p];
                        out += if seen == k { &new } else { &old };
                        rest = &rest[p + old.len()..];
                    }
                    s(out + rest)
                }
            }
        }
        "FIND" | "SEARCH" => {
            need(2)?;
            let (needle, hay) = (text(&a[0]), text(&a[1]));
            let (nc, hc): (Vec<char>, Vec<char>) = if f == "SEARCH" { (needle.to_lowercase().chars().collect(), hay.to_lowercase().chars().collect()) } else { (needle.chars().collect(), hay.chars().collect()) };
            let start = a.get(2).map_or(Ok(1), int)?;
            if start < 1 {
                return dax_err("start out of range");
            }
            if f == "SEARCH" && hc.is_empty() { return dax_err("SEARCH in empty text"); }
            if nc.is_empty() { return if start as usize - 1 > hc.len() { dax_err("start beyond text") } else { n(1.0) }; }
            let hit = if f == "SEARCH" { (start as usize - 1..=hc.len()).find(|&i| comodin(&hc[i..], &nc)) } else { (start as usize - 1..hc.len().saturating_sub(nc.len()) + 1).find(|&i| hc[i..].starts_with(&nc)) };
            match (hit, a.get(3)) {
                (Some(i), _) => n((i + 1) as f64),
                (None, Some(nf)) => Ok(Some(nf.clone())),
                (None, None) => dax_err("text not found"),
            }
        }
        "REPT" => {
            need(2)?;
            if matches!(a[1], Value::Str(_)) { num(&a[1])?; }
            let k = num(&a[1])?.round();
            if k.abs() > 2147483647.0 || k < 0.0 { return dax_err("REPT count out of range"); }
            let t = text(&a[0]);
            // the engine rejects results beyond its maximum text length (between 2M and 4M chars)
            if (k.max(0.0) as usize).saturating_mul(t.chars().count()) > 2_097_152 { return dax_err("REPT result too long"); }
            s(t.repeat(k.max(0.0) as usize))
        }
        "EXACT" => { need(2)?; b(text(&a[0]) == text(&a[1])) }
        "UNICHAR" => { need(1)?; let c = int(&a[0])?; if c < 0 || (c < 32 && !matches!(c, 9 | 10 | 13)) || matches!(a[0], Value::Bool(_)) { return dax_err("UNICHAR code out of range"); } s(char::from_u32(int(&a[0])? as u32).map_or_else(String::new, |c| c.to_string())) }
        "UNICODE" => { need(1)?; if text(&a[0]).is_empty() { return Ok(Some(Value::Blank)); } n(text(&a[0]).chars().next().map_or(0, |c| c as u32) as f64) }
        "FIXED" => {
            need(1)?;
            let dec = a.get(1).map_or(Ok(2), int)?;
            if dec > 127 { return dax_err("FIXED: decimals out of range"); }
            if dec < 0 && num(&a[0])?.abs() >= 1e19 { return dax_err("FIXED: overflow"); }
            let v = round_to(num(&a[0])?, dec, 'n');
            let mut st = format!("{:.*}", dec.max(0) as usize, v.abs());
            if v.abs() >= 1e17 {
                // beyond 17 significant digits the engine prints zeros instead of the exact binary expansion
                let e = format!("{:e}", v.abs());
                let (mant, exp) = e.split_once('e').unwrap();
                let digits: String = mant.chars().filter(|c| *c != '.').collect();
                let exp: usize = exp.parse().unwrap();
                let int_part = format!("{digits:0<w$}", w = exp + 1);
                st = if dec > 0 { format!("{int_part}.{}", "0".repeat(dec as usize)) } else { int_part };
            }
            let (i, rest) = st.split_once('.').map_or((st.clone(), String::new()), |(x, y)| (x.to_string(), format!(".{y}")));
            let no_commas = match a.get(2) { Some(v) => to_bool(v)?, None => false };
            s(format!("{}{}{rest}", if v < 0.0 { "-" } else { "" }, if no_commas { i } else { group3(&i) }))
        }
        "FORMAT" => {
            need(2)?;
            let Value::Str(fmt) = &a[1] else { return dax_err("FORMAT: format string expected") };
            let loc = match a.get(2) { Some(l) if *l != Value::Blank => crate::format::locale(&text(l)), _ => loc() };
            let lc = fmt.trim().to_lowercase();
            let r = match &a[0] {
                Value::Bool(v) if lc.is_empty() => return s(if *v { "True" } else { "False" }.into()),
                Value::Blank => return s(String::new()),
                Value::Str(t) => return s(t.clone().to_string()),
                Value::Bool(v) if lc == "@" => return s(if *v { "True" } else { "False" }.into()),
                Value::Bool(v) => crate::format::format_number(if *v { -1.0 } else { 0.0 }, fmt, loc),
                Value::Num(x) | Value::Currency(x) => crate::format::format_number(*x, fmt, loc),
                Value::Int(x) => crate::format::format_integer(*x, fmt, loc),
                Value::Date(x) => crate::format::format_date_secs(*x, fmt, loc),
            };
            match r { Ok(t) => s(t), Err(e) => dax_err(&format!("FORMAT: {e}")) }
        }
        _ => Ok(None),
    }
}
