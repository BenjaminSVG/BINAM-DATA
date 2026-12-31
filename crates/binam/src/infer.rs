//! Column type inference for CSV text, following what the M engine of Power BI Desktop measured (notes/13-inferencia-tipos.md,
//! oracle/m/14_inferencia_tipos.txt): the culture decides decimal/group separators, day/month order and the currency symbol.
use dax_eval::Value;
use pq_m::culture::{self, Culture};

/// Column types Desktop offers when loading text. `legacy()` is the 4-type view the rest of the app still uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColType {
    Int64,
    Decimal,
    Currency,
    Percentage,
    Date,
    DateTime,
    Time,
    DateTimeZone,
    Bool,
    Text,
}

impl ColType {
    pub fn id(self) -> &'static str {
        match self {
            ColType::Int64 => "int64",
            ColType::Decimal => "decimal",
            ColType::Currency => "currency",
            ColType::Percentage => "percentage",
            ColType::Date => "date",
            ColType::DateTime => "datetime",
            ColType::Time => "time",
            ColType::DateTimeZone => "datetimezone",
            ColType::Bool => "bool",
            ColType::Text => "text",
        }
    }
    pub fn from_id(s: &str) -> Option<ColType> {
        [ColType::Int64, ColType::Decimal, ColType::Currency, ColType::Percentage, ColType::Date, ColType::DateTime, ColType::Time, ColType::DateTimeZone, ColType::Bool, ColType::Text].into_iter().find(|t| t.id() == s)
    }
    /// number / date / bool / text, the type names the web app and `/api/model` always had.
    pub fn legacy(self) -> &'static str {
        match self {
            ColType::Int64 | ColType::Decimal | ColType::Currency | ColType::Percentage => "number",
            ColType::Date | ColType::DateTime | ColType::Time | ColType::DateTimeZone => "date",
            ColType::Bool => "bool",
            ColType::Text => "text",
        }
    }
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Time-only values live on 1899-12-30, as Desktop's model stores them.
const TIME_EPOCH_DAYS: i64 = -25569;

#[derive(Debug, PartialEq)]
struct Temporal {
    date: Option<(i64, i64, i64)>,
    /// seconds into the day
    time: Option<f64>,
    /// zone offset in minutes
    zone: Option<i64>,
}

fn all_digits(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

/// `H:mm[:ss[.f]] [AM|PM]`; hours 0-23 (1-12 with a designator). `24:00` is not a time.
fn parse_clock(t: &str) -> Option<f64> {
    let up = t.trim().to_uppercase();
    let (body, pm) = match up.strip_suffix("PM") {
        Some(b) => (b.trim_end(), Some(true)),
        None => match up.strip_suffix("AM") {
            Some(b) => (b.trim_end(), Some(false)),
            None => (up.as_str(), None),
        },
    };
    let parts: Vec<&str> = body.split(':').collect();
    if !(2..=3).contains(&parts.len()) || !all_digits(parts[0], 1, 2) || !all_digits(parts[1], 1, 2) {
        return None;
    }
    let (mut h, mi): (i64, i64) = (parts[0].parse().ok()?, parts[1].parse().ok()?);
    let sec: f64 = match parts.get(2) {
        None => 0.0,
        Some(p) => {
            let (whole, frac) = p.split_once('.').unwrap_or((p, ""));
            if !all_digits(whole, 1, 2) || !(frac.is_empty() || all_digits(frac, 1, 7)) {
                return None;
            }
            format!("{whole}.{}", if frac.is_empty() { "0" } else { frac }).parse().ok()?
        }
    };
    match pm {
        Some(p) => {
            if !(1..=12).contains(&h) {
                return None;
            }
            h = h % 12 + if p { 12 } else { 0 };
        }
        None => {
            if h > 23 {
                return None;
            }
        }
    }
    if mi > 59 || sec >= 60.0 {
        return None;
    }
    Some((h * 3600 + mi * 60) as f64 + sec)
}

fn valid_ymd(y: i64, m: i64, d: i64) -> Option<(i64, i64, i64)> {
    ((1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)).then_some((y, m, d))
}

fn two_digit_year(y: i64, digits: usize) -> i64 {
    if digits <= 2 {
        if y <= 29 { 2000 + y } else { 1900 + y }
    } else {
        y
    }
}

/// Date text in the culture's own order: `y-M-d`, `y/M/d`, `a/b/y` (also `-` and, with a four-digit year, `.`) and month names
/// (`2 Jan 2024` only with English abbreviations: `2 ene 2024` is not a date in es-ES; `2 de enero de 2024` is). The day/month order is never guessed: `13/01/2024` is not a date in en-US.
fn parse_date(s: &str, c: &Culture) -> Option<(i64, i64, i64)> {
    let s = s.trim();
    let month_first = c.short_date.starts_with('M');
    for sep in ['-', '/', '.'] {
        let p: Vec<&str> = s.split(sep).collect();
        if p.len() != 3 {
            continue;
        }
        if all_digits(p[0], 4, 4) && all_digits(p[1], 1, 2) && all_digits(p[2], 1, 2) && sep != '.' {
            return valid_ymd(p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?);
        }
        if all_digits(p[0], 1, 2) && all_digits(p[1], 1, 2) && (all_digits(p[2], 4, 4) || (sep != '.' && all_digits(p[2], 2, 2))) {
            let (a, b): (i64, i64) = (p[0].parse().ok()?, p[1].parse().ok()?);
            let y = two_digit_year(p[2].parse().ok()?, p[2].len());
            return if month_first { valid_ymd(y, a, b) } else { valid_ymd(y, b, a) };
        }
    }
    // month names: day, month name and four-digit year in any order, "de"/commas ignored
    let (mut day, mut month, mut year) = (None, None, None);
    for tok in s.split(|ch: char| ch.is_whitespace() || ch == ',').filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("de")) {
        if all_digits(tok, 1, 2) && day.is_none() {
            day = tok.parse::<i64>().ok();
        } else if all_digits(tok, 4, 4) && year.is_none() {
            year = tok.parse::<i64>().ok();
        } else if month.is_none() && tok.chars().all(|ch| ch.is_alphabetic() || ch == '.') {
            let low = tok.to_lowercase();
            let low = low.trim_end_matches('.');
            month = (0..12).find(|&k| c.months[k].to_lowercase() == low || (c.name.starts_with("en") && c.months_abbr[k].to_lowercase() == low)).map(|k| k as i64 + 1);
            month?;
        } else {
            return None;
        }
    }
    valid_ymd(year?, month?, day?)
}

fn parse_temporal(s: &str, c: &Culture) -> Option<Temporal> {
    let mut t = s.trim();
    if t.is_empty() {
        return None;
    }
    let mut zone = None;
    if let Some(i) = t.find(':') {
        let (head, tail) = (&t[..i], &t[i..]);
        if let Some(b) = tail.strip_suffix('Z').or_else(|| tail.strip_suffix('z')) {
            zone = Some(0);
            t = &t[..head.len() + b.len()];
        } else if let Some(p) = tail.rfind(['+', '-']) {
            let zs = &tail[p..];
            let mut it = zs[1..].split(':');
            if let (Some(h), Some(m), None) = (it.next(), it.next().or(Some("0")), it.next()) {
                if all_digits(h, 1, 2) && all_digits(m, 1, 2) {
                    let sign = if zs.starts_with('-') { -1 } else { 1 };
                    zone = Some(sign * (h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?));
                    t = t[..head.len() + p].trim_end();
                }
            }
        }
    }
    match t.find(':') {
        None => Some(Temporal { date: Some(parse_date(t, c)?), time: None, zone: None }).filter(|_| zone.is_none()),
        Some(i) => {
            let start = t[..i].rfind(|ch: char| !ch.is_ascii_digit()).map_or(0, |k| k + 1);
            let time = parse_clock(&t[start..])?;
            let head = t[..start].trim_end_matches(['T', 't', ' ']);
            let date = if head.is_empty() { None } else { Some(parse_date(head, c)?) };
            Some(Temporal { date, time: Some(time), zone })
        }
    }
}

fn temporal_secs(t: &Temporal) -> i64 {
    let tod = t.time.unwrap_or(0.0).round() as i64;
    let days = match t.date {
        Some((y, m, d)) => days_from_civil(y, m, d),
        None => TIME_EPOCH_DAYS,
    };
    days * 86400 + tod - t.zone.unwrap_or(0) * 60
}

/// Number kind of one text cell (what `Text.InferNumberType` decides) and its value.
#[derive(Clone, Copy, PartialEq)]
enum Num {
    Int(f64),
    Dec(f64),
    Cur(f64),
    Pct(f64),
}

fn parse_num(s: &str, c: &Culture) -> Option<Num> {
    let n = culture::parse_number_ext(s, c)?;
    let int = n.v.fract() == 0.0 && (n.v.abs() < 9.2e18 || s.trim().parse::<i64>().is_ok());
    Some(if n.pct {
        Num::Pct(n.v)
    } else if n.cur {
        Num::Cur(n.v)
    } else if int {
        Num::Int(n.v)
    } else {
        Num::Dec(n.v)
    })
}

/// A column of text cells (`""` is null; nothing is trimmed, as `Csv.Document` leaves it): its type and values. Every non-empty cell must
/// convert to the same type, otherwise the column stays text. Order: logical, number, date/time, text.
pub fn infer_typed(raw: &[&str], culture_name: &str) -> (ColType, Vec<Value>) {
    let c = culture::get(culture_name);
    let text = || {
        // los valores repetidos comparten texto desde el principio; con casi todo distinto se deja de apuntar
        let mut seen: std::collections::HashMap<&str, std::sync::Arc<str>> = Default::default();
        let values = raw.iter().map(|&s| {
            if s.is_empty() {
                return Value::Blank;
            }
            if let Some(shared) = seen.get(s) {
                return Value::Str(shared.clone());
            }
            let shared: std::sync::Arc<str> = s.into();
            if seen.len() < 1 << 16 {
                seen.insert(s, shared.clone());
            }
            Value::Str(shared)
        });
        (ColType::Text, values.collect())
    };
    let cells: Vec<&str> = raw.iter().copied().filter(|s| !s.is_empty()).collect();
    if cells.is_empty() {
        return text();
    }
    let blanks = |f: &dyn Fn(&str) -> Value| -> Vec<Value> { raw.iter().map(|s| if s.is_empty() { Value::Blank } else { f(s) }).collect() };
    if cells.iter().all(|s| s.trim().eq_ignore_ascii_case("true") || s.trim().eq_ignore_ascii_case("false")) {
        return (ColType::Bool, blanks(&|s| Value::Bool(s.trim().eq_ignore_ascii_case("true"))));
    }
    // text that is unmistakably a date (`2.1.2024` would also read as the number 212024 in es-ES) is tried as a date first
    let strong = |s: &str| {
        s.contains([':', '/']) || s.chars().any(char::is_alphabetic) || s.matches(['-', '.']).count() == 2 && s.split(['-', '.']).any(|p| p.len() == 4)
    };
    let dated_first = cells.iter().all(|s| strong(s) && parse_temporal(s, c).is_some());
    let nums: Option<Vec<Num>> = if dated_first { None } else { cells.iter().map(|s| parse_num(s, c)).collect() };
    if let Some(ns) = nums {
        let ty = if ns.iter().all(|n| matches!(n, Num::Pct(_))) {
            ColType::Percentage
        } else if ns.iter().any(|n| matches!(n, Num::Cur(_))) && ns.iter().all(|n| !matches!(n, Num::Pct(_))) {
            ColType::Currency
        } else if ns.iter().all(|n| matches!(n, Num::Int(_))) {
            ColType::Int64
        } else {
            ColType::Decimal
        };
        let vals = blanks(&|s| {
            if ty == ColType::Int64 {
                if let Ok(value) = s.trim().parse::<i64>() {
                    if value.unsigned_abs() > (1 << 53) {
                        return Value::Int(value);
                    }
                }
            }
            let v = match parse_num(s, c).unwrap() {
                Num::Int(v) | Num::Dec(v) | Num::Cur(v) | Num::Pct(v) => v,
            };
            // Currency.Type keeps four decimals (1.23456 -> 1.2346)
            Value::Num(if ty == ColType::Currency { (v * 1e4).round() / 1e4 } else { v })
        });
        return (ty, vals);
    }
    let ts: Option<Vec<Temporal>> = cells.iter().map(|s| parse_temporal(s, c)).collect();
    if let Some(ts) = ts {
        let time_only = ts.iter().filter(|t| t.date.is_none()).count();
        if time_only == 0 || time_only == ts.len() {
            let ty = if time_only == ts.len() {
                ColType::Time
            } else if ts.iter().any(|t| t.zone.is_some()) {
                ColType::DateTimeZone
            } else if ts.iter().any(|t| t.time.is_some()) {
                ColType::DateTime
            } else {
                ColType::Date
            };
            return (ty, blanks(&|s| Value::Date(temporal_secs(&parse_temporal(s, c).unwrap()))));
        }
    }
    text()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(1899, 12, 30), TIME_EPOCH_DAYS);
        assert_eq!(days_from_civil(2024, 3, 1), 19783);
    }
}
