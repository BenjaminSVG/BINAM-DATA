//! Date, DateTime, DateTimeZone, Time and Duration values and their functions.

use crate::value::*;

pub const NAMES: &[&str] = &[
    "Date.Year", "Date.Month", "Date.Day", "Date.DayOfWeek", "Date.DayOfYear", "Date.WeekOfYear", "Date.WeekOfMonth", "Date.QuarterOfYear", "Date.AddDays", "Date.AddWeeks", "Date.AddMonths", "Date.AddQuarters", "Date.AddYears",
    "Date.StartOfDay", "Date.EndOfDay", "Date.StartOfWeek", "Date.EndOfWeek", "Date.StartOfMonth", "Date.EndOfMonth", "Date.StartOfQuarter", "Date.EndOfQuarter", "Date.StartOfYear", "Date.EndOfYear",
    "Date.From", "Date.FromText", "Date.ToText", "Date.IsLeapYear", "Date.DaysInMonth", "Date.MonthName", "Date.DayOfWeekName", "Date.Date", "Date.AddDays",
    "DateTime.Date", "DateTime.Time", "DateTime.From", "DateTime.FromText", "DateTime.ToText", "DateTime.AddZone", "DateTime.FixedLocalNow",
    "DateTimeZone.From", "DateTimeZone.FromText", "DateTimeZone.ToText", "DateTimeZone.RemoveZone", "DateTimeZone.ZoneHours", "DateTimeZone.ZoneMinutes", "DateTimeZone.SwitchZone", "DateTimeZone.ToUtc", "DateTimeZone.ToLocal", "DateTime.FromFileTime", "DateTimeZone.FromFileTime",
    "Time.Hour", "Time.Minute", "Time.Second", "Time.From", "Time.FromText", "Time.ToText", "Time.StartOfHour", "Time.EndOfHour", "Time.Time",
    "Duration.Days", "Duration.Hours", "Duration.Minutes", "Duration.Seconds", "Duration.TotalDays", "Duration.TotalHours", "Duration.TotalMinutes", "Duration.TotalSeconds", "Duration.From", "Duration.FromText", "Duration.ToText",
    "Date.IsInCurrentDay", "Date.IsInCurrentWeek", "Date.IsInCurrentMonth", "Date.IsInCurrentQuarter", "Date.IsInCurrentYear", "Date.IsInNextDay", "Date.IsInNextWeek", "Date.IsInNextMonth", "Date.IsInNextQuarter", "Date.IsInNextYear", "Date.IsInPreviousDay", "Date.IsInPreviousWeek", "Date.IsInPreviousMonth", "Date.IsInPreviousQuarter", "Date.IsInPreviousYear", "Date.IsInNextNDays", "Date.IsInNextNWeeks", "Date.IsInNextNMonths", "Date.IsInNextNQuarters", "Date.IsInNextNYears", "Date.IsInPreviousNDays", "Date.IsInPreviousNWeeks", "Date.IsInPreviousNMonths", "Date.IsInPreviousNQuarters", "Date.IsInPreviousNYears", "Date.IsInYearToDate", "DateTime.IsInCurrentHour", "DateTime.IsInCurrentMinute", "DateTime.IsInCurrentSecond", "DateTime.IsInNextHour", "DateTime.IsInNextMinute", "DateTime.IsInNextSecond", "DateTime.IsInPreviousHour", "DateTime.IsInPreviousMinute", "DateTime.IsInPreviousSecond", "DateTime.IsInNextNHours", "DateTime.IsInNextNMinutes", "DateTime.IsInNextNSeconds", "DateTime.IsInPreviousNHours", "DateTime.IsInPreviousNMinutes", "DateTime.IsInPreviousNSeconds", "DateTime.LocalNow", "DateTimeZone.UtcNow", "DateTimeZone.LocalNow", "DateTimeZone.FixedUtcNow", "DateTimeZone.FixedLocalNow",
    "Day.Sunday", "Day.Monday", "Day.Tuesday", "Day.Wednesday", "Day.Thursday", "Day.Friday", "Day.Saturday",
];

const MONTHS_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS_EN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

thread_local! {
    /// (fixed offset in minutes, America/Asuncion rules) set by a host or a test; None = the zone of Windows.
    static LOCAL: std::cell::Cell<Option<(i32, bool)>> = const { std::cell::Cell::new(None) };
}

/// Time zone used by `DateTimeZone.From(datetime)`, `ToLocal` and `FromFileTime`.
pub fn set_local_zone(minutes: i32, asuncion: bool) {
    LOCAL.with(|l| l.set(Some((minutes, asuncion))));
}

/// Offset in minutes of the local zone at a UTC instant (ticks since the epoch).
fn local_at(utc: i64) -> i32 {
    let Some((fixed, asu)) = LOCAL.with(|l| l.get()) else {
        return ((crate::lib_conn::local_wall(utc) - utc) / TMIN) as i32;
    };
    if !asu {
        return fixed;
    }
    let (y, _, _) = civil_from_days(utc.div_euclid(TDAY));
    // Paraguay: DST from the first Sunday of October to the fourth Sunday of March (00:00 local); permanent -03 from 2024-10-06
    let nth_sun = |y: i64, m: i64, n: i64| {
        let first = days_from_civil(y, m, 1);
        first + (7 - weekday(first)) % 7 + 7 * (n - 1)
    };
    let on = |days: i64, h: i64| days * TDAY + h * 36_000_000_000;
    if utc >= on(days_from_civil(2024, 10, 6), 4) {
        return -180;
    }
    let dst = utc >= on(nth_sun(y, 10, 1), 4) || utc < on(nth_sun(y, 3, 4), 3);
    if dst { -180 } else { -240 }
}

const TMIN: i64 = 600_000_000;

thread_local! {
    /// Clock reading shared by the `Fixed*` functions (and the relative `IsIn*` tests) of one evaluation.
    static FIXED: std::cell::Cell<Option<(std::time::Instant, i64)>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// Test hook: when set, every clock reading of this thread returns this UTC instant (ticks since the epoch).
    static PINNED: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

/// Pins the clock of the current thread to a UTC instant so that corpus cases measured relative to "now" reproduce on any day.
pub fn pin_clock_utc(y: i64, m: i64, d: i64, h: i64) {
    PINNED.with(|p| p.set(Some(days_from_civil(y, m, d) * TDAY + h * 36_000_000_000)));
}

fn utc_ticks_now() -> i64 {
    if let Some(p) = PINNED.with(|p| p.get()) {
        return p;
    }
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (d.as_nanos() / 100) as i64
}

/// (wall ticks, offset minutes) of the local zone "now"; `fixed` reuses one reading for a few seconds.
fn now_local(fixed: bool) -> (i64, i32) {
    let utc = if fixed {
        FIXED.with(|c| match c.get() {
            Some((t, u)) if t.elapsed().as_secs() < 30 => u,
            _ => {
                let u = utc_ticks_now();
                c.set(Some((std::time::Instant::now(), u)));
                u
            }
        })
    } else {
        utc_ticks_now()
    };
    let off = local_at(utc);
    (utc + off as i64 * TMIN, off)
}

fn clock(kind: &str, f: &str) -> Option<Value> {
    Some(match (kind, f) {
        ("DateTime", "LocalNow") => Value::DateTime(now_local(false).0),
        ("DateTimeZone", "LocalNow") | ("DateTimeZone", "FixedLocalNow") => {
            let (w, o) = now_local(f == "FixedLocalNow");
            Value::DateTimeZone(w, o)
        }
        ("DateTimeZone", "UtcNow") => Value::DateTimeZone(utc_ticks_now(), 0),
        ("DateTimeZone", "FixedUtcNow") => {
            let (w, o) = now_local(true);
            Value::DateTimeZone(w - o as i64 * TMIN, 0)
        }
        ("DateTime", "FixedLocalNow") => Value::DateTime(now_local(true).0),
        _ => return None,
    })
}

/// Wall-clock ticks (in the local zone) of a value tested by the `IsIn*` functions; None when it is not a date-like value.
fn local_wall(v: &Value) -> Option<i64> {
    match v {
        Value::Date(d) => Some(*d * TDAY),
        Value::DateTime(s) => Some(*s),
        Value::DateTimeZone(s, z) => {
            let utc = *s - *z as i64 * TMIN;
            Some(utc + local_at(utc) as i64 * TMIN)
        }
        _ => None,
    }
}

/// Date.IsIn* (day .. year, YearToDate) and DateTime.IsIn* (hour .. second): current / next / previous period, optionally N periods.
fn is_in(kind: &str, f: &str, v: &Value, a: &[Value]) -> R<Value> {
    let rest = &f[4..];
    let (dir, rest) = if let Some(r) = rest.strip_prefix("Current") {
        ("c", r)
    } else if let Some(r) = rest.strip_prefix("Next") {
        ("n", r)
    } else if let Some(r) = rest.strip_prefix("Previous") {
        ("p", r)
    } else {
        ("y", rest) // YearToDate
    };
    let many = dir != "c" && dir != "y" && rest.starts_with('N') && rest.ends_with('s');
    let unit = if many { &rest[1..rest.len() - 1] } else { rest };
    let wall = match local_wall(v) {
        Some(w) => w,
        None => {
            return match v {
                Value::Time(_) if kind == "Date" => err("DataFormat.Error", "We couldn't convert to Date."),
                Value::Text(_) if kind == "DateTime" || dir == "y" => err("DataFormat.Error", "We couldn't parse the input provided as a DateTime value."),
                _ => Ok(Value::Bool(false)),
            }
        }
    };
    let k = if many {
        match arg(a, 1)? {
            Value::Num(x) if dir == "p" && x.fract() != 0.0 && unit != "Second" => return err("Expression.Error", "The number is out of range of an integer."),
            Value::Num(x) => Some(x.trunc()),
            o => return err("Expression.Error", format!("We cannot convert the value {} to type Number.", o.show())),
        }
    } else {
        None
    };
    let now = now_local(true).0;
    if dir == "y" {
        let (yv, _, _) = civil_from_days(wall.div_euclid(TDAY));
        let (yn, _, _) = civil_from_days(now.div_euclid(TDAY));
        return Ok(Value::Bool(yv == yn && wall.div_euclid(TDAY) <= now.div_euclid(TDAY)));
    }
    let idx = |t: i64| -> i64 {
        let d = t.div_euclid(TDAY);
        let (y, m, _) = civil_from_days(d);
        match unit {
            "Day" => d,
            "Week" => (d - weekday(d)).div_euclid(7),
            "Month" => y * 12 + m - 1,
            "Quarter" => (y * 12 + m - 1).div_euclid(3),
            "Year" => y,
            "Hour" => t.div_euclid(3600 * 10_000_000),
            "Minute" => t.div_euclid(60 * 10_000_000),
            _ => t.div_euclid(10_000_000),
        }
    };
    let diff = idx(wall) - idx(now);
    Ok(Value::Bool(match (dir, k) {
        ("c", _) => diff == 0,
        ("n", None) => diff == 1,
        ("p", None) => diff == -1,
        ("n", Some(k)) => diff >= 1 && (diff as f64) <= k,
        (_, Some(k)) => diff <= -1 && (-diff as f64) <= k,
        _ => false,
    }))
}

fn local_for_wall(wall: i64) -> i32 {
    local_at(wall + 4 * 36_000_000_000)
}

/// 100 ns ticks per day.
pub const TDAY: i64 = 864_000_000_000;
pub fn ticks(s: f64) -> i64 {
    (s * 1e7).round() as i64
}
/// Ticks of a day number plus seconds of day.
pub fn mk(days: i64, tod: f64) -> i64 {
    days * TDAY + ticks(tod)
}

pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn dim(y: i64, m: i64) -> i64 {
    [31, if leap(y) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][(m - 1) as usize]
}

pub fn make_date(y: f64, m: f64, d: f64) -> R<Value> {
    let (y, m, d) = (y as i64, m as i64, d as i64);
    if !(1..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > dim(y, m) {
        return err("Expression.Error", "The Date operation resulted in a value that is not in range.");
    }
    Ok(Value::Date(days_from_civil(y, m, d)))
}

pub fn make_time(h: f64, mi: f64, s: f64) -> R<f64> {
    if !(0.0..=24.0).contains(&h) || !(0.0..60.0).contains(&mi) || !(0.0..60.0).contains(&s) {
        return err("Expression.Error", "The Time operation resulted in a value that is not in range.");
    }
    Ok(h * 3600.0 + mi * 60.0 + s)
}

/// Seconds since the epoch of a date or datetime value.
fn tks(v: &Value) -> Option<i64> {
    match v {
        Value::Date(d) => Some(*d * TDAY),
        Value::DateTime(s) | Value::DateTimeZone(s, _) => Some(*s),
        _ => None,
    }
}

fn parts(v: &Value) -> R<(i64, i64, i64)> {
    match v {
        Value::Date(d) => Ok(civil_from_days(*d)),
        Value::DateTime(_) | Value::DateTimeZone(..) => Ok(civil_from_days(day_part(v).0)),
        o => err("Expression.Error", format!("We cannot convert a value of type {} to type Date.", o.type_name())),
    }
}

fn same_kind(like: &Value, days: i64, tod: f64) -> Value {
    match like {
        Value::Date(_) => Value::Date(days),
        Value::DateTimeZone(_, z) => Value::DateTimeZone(mk(days, tod), *z),
        _ => Value::DateTime(mk(days, tod)),
    }
}

fn day_part(v: &Value) -> (i64, f64) {
    match v {
        Value::Date(d) => (*d, 0.0),
        Value::DateTime(s) | Value::DateTimeZone(s, _) => {
            (s.div_euclid(TDAY), s.rem_euclid(TDAY) as f64 / 1e7)
        }
        _ => (0, 0.0),
    }
}

fn add_months(v: &Value, k: i64) -> R<Value> {
    let (y, m, d) = parts(v)?;
    let total = y * 12 + (m - 1) + k;
    let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    if !(1..=9999).contains(&ny) {
        return err("Expression.Error", "The Date operation resulted in a value that is not in range.");
    }
    let nd = d.min(dim(ny, nm));
    Ok(same_kind(v, days_from_civil(ny, nm, nd), day_part(v).1))
}

fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7) // 1970-01-01 was a Thursday
}

pub fn fmt_custom(v: &Value, f: &str, culture: &str) -> R<String> {
    let is_time = matches!(v, Value::Time(_));
    let (y, m, d) = if is_time { (1970, 1, 1) } else { parts(v)? };
    let (days, tod) = day_part(v);
    let (days, tod) = if let Value::Time(t) = v { (0, *t) } else { (days, tod) };
    let (y, m, d) = if is_time { (1970, 1, 1) } else { (y, m, d) };
    let (hh, mm, ss) = ((tod / 3600.0).floor() as i64, ((tod % 3600.0) / 60.0).floor() as i64, (tod % 60.0).floor() as i64);
    let frac = tod - tod.floor();
    let cu = crate::culture::arg(Some(culture));
    let o_fmt = if matches!(v, Value::Date(_)) { "yyyy-MM-dd" } else if matches!(v, Value::DateTimeZone(..)) { "yyyy-MM-dd'T'HH:mm:ss.fffffffzzz" } else { "yyyy-MM-dd'T'HH:mm:ss.fffffff" };
    let f = std_pattern(f, cu, o_fmt);
    let zone = if let Value::DateTimeZone(_, z) = v { *z } else { 0 };
    let c: Vec<char> = f.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let run = |i: usize, ch: char| c[i..].iter().take_while(|x| **x == ch).count();
    while i < c.len() {
        let ch = c[i];
        match ch {
            'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's' | 'f' | 't' | 'z' => {
                let n = run(i, ch);
                let start = i;
                i += n;
                let wd = weekday(days) as usize;
                out.push_str(&match (ch, n) {
                    ('y', 1) => format!("{}", y % 100),
                    ('y', 2) => format!("{:02}", y % 100),
                    ('y', 3) | ('y', 4) | ('y', _) => format!("{:0>w$}", y, w = n.max(4).min(5)),
                    ('M', 1) => m.to_string(),
                    ('M', 2) => format!("{m:02}"),
                    ('M', 3) => cu.months_abbr[(m - 1) as usize].to_string(),
                    ('M', _) => (if use_genitive(&c, start, n) { cu.months_gen() } else { cu.months })[(m - 1) as usize].to_string(),
                    ('d', 1) => d.to_string(),
                    ('d', 2) => format!("{d:02}"),
                    ('d', 3) => cu.days_abbr[wd].to_string(),
                    ('d', _) => cu.days[wd].to_string(),
                    ('H', 1) => hh.to_string(),
                    ('H', _) => format!("{hh:02}"),
                    ('h', 1) => (if hh % 12 == 0 { 12 } else { hh % 12 }).to_string(),
                    ('h', _) => format!("{:02}", if hh % 12 == 0 { 12 } else { hh % 12 }),
                    ('m', 1) => mm.to_string(),
                    ('m', _) => format!("{mm:02}"),
                    ('s', 1) => ss.to_string(),
                    ('s', _) => format!("{ss:02}"),
                    ('f', k) => {
                        let ticks = (frac * 1e7).round() as u64;
                        format!("{ticks:07}").chars().chain(std::iter::repeat('0')).take(k).collect::<String>()
                    }
                    ('z', 1) => format!("{}{}", if zone < 0 { "-" } else { "+" }, zone.abs() / 60),
                    ('z', 2) => format!("{}{:02}", if zone < 0 { "-" } else { "+" }, zone.abs() / 60),
                    ('z', _) => format!("{}{:02}:{:02}", if zone < 0 { "-" } else { "+" }, zone.abs() / 60, zone.abs() % 60),
                    ('t', 1) => (if hh < 12 { cu.am } else { cu.pm }).chars().take(1).collect(),
                    _ => (if hh < 12 { cu.am } else { cu.pm }).to_string(),
                });
            }
            '\'' | '"' => {
                i += 1;
                while i < c.len() && c[i] != ch {
                    out.push(c[i]);
                    i += 1;
                }
                i += 1;
            }
            '\\' => {
                if let Some(x) = c.get(i + 1) {
                    out.push(*x);
                }
                i += 2;
            }
            '/' => {
                out.push_str(cu.date_sep);
                i += 1;
            }
            ':' => {
                out.push_str(cu.time_sep);
                i += 1;
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
    Ok(out)
}

/// .NET picks genitive month names when a day token (d or dd) is anywhere before or after MMMM, quoted text included.
fn use_genitive(f: &[char], idx: usize, len: usize) -> bool {
    let run_after = |mut i: usize| {
        let mut rep = 0;
        while i < f.len() && f[i] == 'd' {
            rep += 1;
            i += 1;
        }
        rep
    };
    if let Some(p) = f[..idx].iter().rposition(|x| *x == 'd') {
        let mut rep = 0;
        let mut q = p;
        while q > 0 && f[q - 1] == 'd' {
            rep += 1;
            q -= 1;
        }
        if rep <= 1 {
            return true;
        }
    }
    if let Some(p) = f[idx + len..].iter().position(|x| *x == 'd') {
        if run_after(idx + len + p) <= 2 {
            return true;
        }
    }
    false
}

/// Expand a .NET standard format letter into the culture's pattern.
fn std_pattern(f: &str, c: &crate::culture::Culture, o_fmt: &str) -> String {
    match f {
        "d" => c.short_date.into(),
        "D" => c.long_date.into(),
        "f" => format!("{} {}", c.long_date, c.short_time),
        "F" => format!("{} {}", c.long_date, c.long_time),
        "g" => format!("{} {}", c.short_date, c.short_time),
        "G" => format!("{} {}", c.short_date, c.long_time),
        "m" | "M" => c.month_day.into(),
        "y" | "Y" => c.year_month.into(),
        "t" => c.short_time.into(),
        "T" => c.long_time.into(),
        "O" | "o" => o_fmt.into(),
        "s" => "yyyy-MM-dd'T'HH:mm:ss".into(),
        "u" => "yyyy-MM-dd HH:mm:ss'Z'".into(),
        o => o.into(),
    }
}

/// Text of a date/time value with its default format in culture `cult` (what Text.From and the *.ToText functions give).
pub fn default_text(v: &Value, cult: &str) -> R<String> {
    let f = match v {
        Value::Date(_) => "d",
        Value::Time(_) => "t",
        Value::DateTimeZone(..) => "G zzz",
        _ => "G",
    };
    let c = crate::culture::arg(Some(cult));
    let f = if f == "G zzz" { format!("{} zzz", std_pattern("G", c, "")) } else { std_pattern(f, c, "") };
    fmt_custom(v, &f, cult)
}

pub fn duration_text(s: f64) -> String {
    let neg = s < 0.0;
    let s = s.abs();
    let (d, rest) = ((s / 86400.0).floor(), s % 86400.0);
    let (h, rest) = ((rest / 3600.0).floor(), rest % 3600.0);
    let (m, sec) = ((rest / 60.0).floor(), rest % 60.0);
    let sec_s = if sec == sec.floor() { format!("{:02}", sec as i64) } else { format!("{:010.7}", sec) };
    format!("{}{}{:02}:{:02}:{}", if neg { "-" } else { "" }, if d > 0.0 { format!("{}.", d as i64) } else { String::new() }, h as i64, m as i64, sec_s)
}

pub fn iso(v: &Value) -> String {
    let pad = |s: f64| -> String {
        let t = s - s.floor();
        let base = format!("{:02}:{:02}:{:02}", (s / 3600.0).floor() as i64, ((s % 3600.0) / 60.0).floor() as i64, (s % 60.0).floor() as i64);
        if t > 1e-9 { format!("{base}.{}", format!("{:.7}", t)[2..].trim_end_matches('0')) } else { base }
    };
    match v {
        Value::Date(d) => {
            let (y, m, dd) = civil_from_days(*d);
            format!("{y:04}-{m:02}-{dd:02}")
        }
        Value::DateTime(s) | Value::DateTimeZone(s, _) => {
            let (days, tod) = day_part(&Value::DateTime(*s));
            let (y, m, dd) = civil_from_days(days);
            let zone = match v {
                Value::DateTimeZone(_, 0) => "Z".to_string(),
                Value::DateTimeZone(_, z) => format!("{}{:02}:{:02}", if *z < 0 { "-" } else { "+" }, z.abs() / 60, z.abs() % 60),
                _ => String::new(),
            };
            format!("{y:04}-{m:02}-{dd:02}T{}{zone}", pad(tod))
        }
        Value::Time(t) => pad(*t),
        _ => String::new(),
    }
}

fn parse_iso(s: &str) -> Option<Value> {
    let s = s.trim();
    // trailing zone: Z or +hh:mm / -hh:mm after a time
    if let Some((body, z)) = split_zone(s) {
        return match parse_iso(body)? {
            Value::DateTime(t) => Some(Value::DateTimeZone(t, z)),
            _ => None,
        };
    }
    if let Some(v) = parse_loose_time(s) {
        return Some(v);
    }
    let (dpart, tpart) = match s.split_once(['T', ' ']) {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let ds: Vec<&str> = dpart.split('-').collect();
    let date = if ds.len() == 3 { Some(make_date(ds[0].parse().ok()?, ds[1].parse().ok()?, ds[2].parse().ok()?).ok()?) } else { None };
    let time = |t: &str| -> Option<f64> {
        let p: Vec<&str> = t.split(':').collect();
        match p.len() {
            2 => make_time(p[0].parse().ok()?, p[1].parse().ok()?, 0.0).ok(),
            3 => make_time(p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?).ok(),
            _ => None,
        }
    };
    match (date, tpart) {
        (Some(Value::Date(d)), None) => Some(Value::Date(d)),
        (Some(Value::Date(d)), Some(t)) => Some(Value::DateTime(mk(d, time(t)?))),
        (None, None) => time(dpart).map(Value::Time),
        _ => None,
    }
}

fn split_zone(s: &str) -> Option<(&str, i32)> {
    let t = s.find(['T', ' '])?;
    let tail = &s[t + 1..];
    if let Some(b) = s.strip_suffix('Z') {
        return Some((b, 0));
    }
    let p = tail.rfind(['+', '-'])?;
    let (zs, body) = (&tail[p..], &s[..t + 1 + p]);
    let sign = if zs.starts_with('-') { -1 } else { 1 };
    let mut it = zs[1..].split(':');
    let (h, m): (i32, i32) = (it.next()?.parse().ok()?, it.next().map_or(Some(0), |x| x.parse().ok())?);
    Some((body.trim_end(), sign * (h * 60 + m)))
}

/// "10", "1012", "10:12", "10:12:31am" as a time of day.
fn parse_loose_time(s: &str) -> Option<Value> {
    let lower = s.trim().to_lowercase();
    let (body, pm) = match (lower.strip_suffix("am"), lower.strip_suffix("pm")) {
        (Some(b), _) => (b.trim(), Some(false)),
        (_, Some(b)) => (b.trim(), Some(true)),
        _ => (lower.as_str(), None),
    };
    let (h, m, sec): (f64, f64, f64) = if body.chars().all(|c| c.is_ascii_digit()) && matches!(body.len(), 1 | 2 | 4 | 6) {
        match body.len() {
            1 | 2 => (body.parse().ok()?, 0.0, 0.0),
            4 => (body[..2].parse().ok()?, body[2..].parse().ok()?, 0.0),
            _ => (body[..2].parse().ok()?, body[2..4].parse().ok()?, body[4..].parse().ok()?),
        }
    } else if pm.is_some() && body.contains(':') {
        let p: Vec<&str> = body.split(':').collect();
        (p[0].parse().ok()?, p.get(1)?.parse().ok()?, p.get(2).map_or(Some(0.0), |x| x.parse().ok())?)
    } else {
        return None;
    };
    let h = match pm {
        Some(true) if h < 12.0 => h + 12.0,
        Some(false) if h == 12.0 => 0.0,
        _ => h,
    };
    make_time(h, m, sec).ok().map(Value::Time)
}

/// Parse `s` with a .NET-style format; returns (days, seconds of day, zone minutes if present).
fn parse_fmt(s: &str, f: &str, culture: &str) -> Option<(i64, f64, Option<i32>)> {
    parse_fmt_e(s, f, culture, false)
}

fn parse_fmt_e(s: &str, f: &str, culture: &str, fallback_en: bool) -> Option<(i64, f64, Option<i32>)> {
    let (sc, fc): (Vec<char>, Vec<char>) = (s.chars().collect(), f.chars().collect());
    let (mut i, mut j) = (0, 0);
    let (mut y, mut mo, mut d, mut h, mut mi, mut se, mut frac) = (1970i64, 1i64, 1i64, 0i64, 0i64, 0i64, 0.0f64);
    let (mut pm, mut zone): (Option<bool>, Option<i32>) = (None, None);
    let cu = crate::culture::arg(Some(culture));
    let digits = |i: &mut usize, min: usize, max: usize| -> Option<i64> {
        let st = *i;
        while *i < sc.len() && *i - st < max && sc[*i].is_ascii_digit() {
            *i += 1;
        }
        (*i - st >= min).then(|| sc[st..*i].iter().collect::<String>().parse().ok()).flatten()
    };
    while j < fc.len() {
        let ch = fc[j];
        let run = fc[j..].iter().take_while(|c| **c == ch).count();
        match ch {
            'y' => {
                let v = digits(&mut i, if run >= 3 { 4 } else { run }, if run >= 3 { 4 } else { run.max(2) })?;
                y = if run <= 2 && v < 100 { if v < 30 { 2000 + v } else { 1900 + v } } else { v };
                j += run;
            }
            'M' if run >= 3 => {
                let rest: String = sc[i..].iter().collect::<String>().to_lowercase();
                let (k, len) = (0..12)
                    .find_map(|k| {
                        let (full, gen, ab) = (cu.months[k].to_lowercase(), cu.months_gen()[k].to_lowercase(), cu.months_abbr[k].to_lowercase());
                        if rest.starts_with(&full) && (run >= 4 || ab != full) { Some((k, full.chars().count())) } else if rest.starts_with(&gen) && (run >= 4 || ab != gen) { Some((k, gen.chars().count())) } else if run < 4 && rest.starts_with(&ab) { Some((k, ab.chars().count())) } else { None }
                    })
                    .or_else(|| if !fallback_en { None } else { (0..12).find_map(|k| rest.starts_with(&EN_MONTHS[k].to_lowercase()).then(|| (k, EN_MONTHS[k].len())).or_else(|| (cu.name != "es-PE" && rest.starts_with(&EN_MONTHS[k][..3].to_lowercase())).then(|| (k, 3))))})?;
                mo = k as i64 + 1;
                i += len;
                if sc.get(i) == Some(&'.') && !cu.months_abbr[k].ends_with('.') {
                    i += 1;
                }
                j += run;
            }
            'M' => {
                mo = digits(&mut i, 1, 2)?;
                j += run;
            }
            'd' if run >= 3 => {
                let rest: String = sc[i..].iter().collect::<String>().to_lowercase();
                let name = (0..7).find_map(|k| [cu.days[k], cu.days_abbr[k], DAYS_EN[k]].iter().map(|x| x.to_lowercase()).filter(|x| rest.starts_with(x.as_str())).map(|x| x.chars().count()).max())?;
                i += name;
                j += run;
            }
            'd' => {
                d = digits(&mut i, 1, 2)?;
                j += run;
            }
            'H' | 'h' => {
                h = digits(&mut i, 1, 2)?;
                j += run;
            }
            'm' => {
                mi = digits(&mut i, 1, 2)?;
                j += run;
            }
            's' => {
                se = digits(&mut i, 1, 2)?;
                j += run;
            }
            'f' => {
                let st = i;
                while i < sc.len() && i - st < run && sc[i].is_ascii_digit() {
                    i += 1;
                }
                frac = format!("0.{}", sc[st..i].iter().collect::<String>()).parse().ok()?;
                j += run;
            }
            't' => {
                let rest: String = sc[i..].iter().collect::<String>().to_lowercase();
                let cands = [(cu.pm.to_lowercase(), true), (cu.am.to_lowercase(), false), ("pm".to_string(), true), ("am".to_string(), false), (String::new(), true)];
                let (len, p) = cands.iter().enumerate().find_map(|(k, (x, p))| {
                    let x: String = if run == 1 { x.chars().take(1).collect() } else { x.clone() };
                    (k == 4 || !x.is_empty()).then_some(())?;
                    rest.starts_with(&x).then(|| (x.chars().count(), *p))
                })?;
                pm = Some(p);
                i += len;
                j += run;
            }
            'z' => {
                let sign = match sc.get(i)? {
                    '+' => 1,
                    '-' => -1,
                    _ => return None,
                };
                i += 1;
                let zh = digits(&mut i, 1, 2)?;
                let mut zm = 0;
                if run >= 3 && sc.get(i) == Some(&':') {
                    i += 1;
                    zm = digits(&mut i, 2, 2)?;
                }
                zone = Some(sign * (zh * 60 + zm) as i32);
                j += run;
            }
            '\'' | '"' => {
                j += 1;
                while j < fc.len() && fc[j] != ch {
                    if sc.get(i) != Some(&fc[j]) {
                        return None;
                    }
                    i += 1;
                    j += 1;
                }
                j += 1;
            }
            _ => {
                let ok = sc.get(i) == Some(&ch) || (ch == '/' && cu.date_sep.starts_with(sc.get(i).copied().unwrap_or(' '))) || (ch == ':' && cu.time_sep.starts_with(sc.get(i).copied().unwrap_or(' ')));
                if !ok {
                    return None;
                }
                i += 1;
                j += 1;
            }
        }
    }
    if i != sc.len() {
        return None;
    }
    if let Some(p) = pm {
        h = (h % 12) + if p { 12 } else { 0 };
    }
    let Value::Date(days) = make_date(y as f64, mo as f64, d as f64).ok()? else { return None };
    Some((days, make_time(h as f64, mi as f64, se as f64 + frac).ok()?, zone))
}

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn n(x: f64) -> Value {
    Value::Num(x)
}

fn first_day(a: &[Value], i: usize) -> i64 {
    match a.get(i) {
        Some(Value::Num(d)) => *d as i64,
        _ => 0,
    }
}

/// (format, culture) from `(value, format, culture)` or `(value, [Format=..., Culture=...])`.
fn options(a: &[Value], i: usize) -> (Option<String>, String) {
    options_e(a, i).0
}

fn options_e(a: &[Value], i: usize) -> ((Option<String>, String), bool) {
    let explicit = match a.get(i) {
        Some(Value::Record(r)) => r.iter().any(|(k, v)| k == "Culture" && matches!(v, Value::Text(_))),
        Some(Value::Text(_)) => matches!(a.get(i + 1), Some(Value::Text(_))),
        _ => matches!(a.get(i + 1), Some(Value::Text(_))),
    };
    (options_i(a, i), explicit)
}

fn options_i(a: &[Value], i: usize) -> (Option<String>, String) {
    match a.get(i) {
        Some(Value::Record(r)) => (
            r.iter().find(|(k, _)| k == "Format").and_then(|x| x.1.as_text().ok().map(str::to_string)),
            r.iter().find(|(k, _)| k == "Culture").and_then(|x| x.1.as_text().ok().map(str::to_string)).unwrap_or_else(crate::culture::default_name),
        ),
        Some(Value::Text(t)) => (Some(t.clone()), culture(a, i + 1)),
        _ => (None, culture(a, i + 1)),
    }
}

fn culture(a: &[Value], i: usize) -> String {
    match a.get(i) {
        Some(Value::Text(c)) => c.clone(),
        _ => crate::culture::default_name(),
    }
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    if let Some(d) = name.strip_prefix("Day.") {
        return Ok(n(DAYS_EN.iter().position(|x| *x == d).unwrap() as f64));
    }
    let (kind, f) = name.split_once('.').unwrap();
    if let Some(r) = clock(kind, f) {
        return Ok(r);
    }
    let v = arg(a, 0)?;
    if matches!(v, Value::Null) && !matches!(f, "From" | "FromText" | "FixedLocalNow") {
        return Ok(Value::Null);
    }
    match (kind, f) {
        ("Date" | "DateTime" | "Time" | "DateTimeZone", "ToText") => {
            let (opt_fmt, opt_cult) = options(a, 1);
            match opt_fmt {
                Some(t) if !t.is_empty() => Ok(Value::text(fmt_custom(v, &t, &opt_cult)?)),
                _ => Ok(Value::text(default_text(v, &opt_cult)?)),
            }
        }
        _ => run2(kind, f, v, a),
    }
}

fn run2(kind: &str, f: &str, v: &Value, a: &[Value]) -> R<Value> {
    if f.starts_with("IsIn") {
        return is_in(kind, f, v, a);
    }
    match (kind, f) {
        ("Date", "Year") => Ok(n(parts(v)?.0 as f64)),
        ("Date", "Month") => Ok(n(parts(v)?.1 as f64)),
        ("Date", "Day") => Ok(n(parts(v)?.2 as f64)),
        ("Date", "DayOfWeek") => Ok(n((weekday(day_part(v).0) - first_day(a, 1)).rem_euclid(7) as f64)),
        ("Date", "DayOfYear") => {
            let (y, _, _) = parts(v)?;
            Ok(n((day_part(v).0 - days_from_civil(y, 1, 1) + 1) as f64))
        }
        ("Date", "WeekOfYear") => {
            let (y, _, _) = parts(v)?;
            let doy = day_part(v).0 - days_from_civil(y, 1, 1);
            let off = (weekday(days_from_civil(y, 1, 1)) - first_day(a, 1)).rem_euclid(7);
            Ok(n(((doy + off) / 7 + 1) as f64))
        }
        ("Date", "WeekOfMonth") => {
            let (y, m, _) = parts(v)?;
            let doy = day_part(v).0 - days_from_civil(y, m, 1);
            let off = (weekday(days_from_civil(y, m, 1)) - first_day(a, 1)).rem_euclid(7);
            Ok(n(((doy + off) / 7 + 1) as f64))
        }
        ("Date", "QuarterOfYear") => Ok(n(((parts(v)?.1 - 1) / 3 + 1) as f64)),
        ("Date", "AddDays") => {
            let k = arg(a, 1)?.as_num()?;
            if k.fract() != 0.0 {
                return err("Expression.Error", "The number is out of range of a 32 bit integer value.");
            }
            Ok(shift_secs(v, k))
        }
        ("Date", "AddWeeks") => Ok(shift_secs(v, arg(a, 1)?.as_num()? * 7.0)),
        ("Date", "AddMonths") => add_months(v, arg(a, 1)?.as_num()? as i64),
        ("Date", "AddQuarters") => add_months(v, arg(a, 1)?.as_num()? as i64 * 3),
        ("Date", "AddYears") => add_months(v, arg(a, 1)?.as_num()? as i64 * 12),
        ("Date", "StartOfDay") => Ok(same_kind(v, day_part(v).0, 0.0)),
        ("Date", "EndOfDay") => Ok(match v {
            Value::Date(_) => v.clone(),
            _ => same_kind(v, day_part(v).0, 86400.0 - 1e-7),
        }),
        ("Date", "StartOfWeek") => {
            let back = (weekday(day_part(v).0) - first_day(a, 1)).rem_euclid(7);
            Ok(same_kind(v, day_part(v).0 - back, 0.0))
        }
        ("Date", "EndOfWeek") => {
            let back = (weekday(day_part(v).0) - first_day(a, 1)).rem_euclid(7);
            Ok(match v {
                Value::Date(_) => same_kind(v, day_part(v).0 - back + 6, 0.0),
                _ => same_kind(v, day_part(v).0 - back + 6, 86400.0 - 1e-7),
            })
        }
        ("Date", "StartOfMonth") | ("Date", "EndOfMonth") | ("Date", "StartOfQuarter") | ("Date", "EndOfQuarter") | ("Date", "StartOfYear") | ("Date", "EndOfYear") => {
            let (y, m, _) = parts(v)?;
            let (sm, em) = if f.ends_with("Month") { (m, m) } else if f.ends_with("Quarter") { (((m - 1) / 3) * 3 + 1, ((m - 1) / 3) * 3 + 3) } else { (1, 12) };
            let end = f.starts_with("End");
            let days = if end { days_from_civil(y, em, dim(y, em)) } else { days_from_civil(y, sm, 1) };
            Ok(match (v, end) {
                (Value::Date(_), _) => Value::Date(days),
                (_, true) => same_kind(v, days, 86400.0 - 1e-7),
                _ => same_kind(v, days, 0.0),
            })
        }
        ("Date", "IsLeapYear") => Ok(Value::Bool(leap(parts(v)?.0))),
        ("Date", "DaysInMonth") => {
            let (y, m, _) = parts(v)?;
            Ok(n(dim(y, m) as f64))
        }
        ("Date", "MonthName") => {
            let m = parts(v)?.1 as usize - 1;
            Ok(Value::text(crate::culture::arg(Some(&culture(a, 1))).months[m]))
        }
        ("Date", "DayOfWeekName") => {
            let w = weekday(day_part(v).0) as usize;
            Ok(Value::text(crate::culture::arg(Some(&culture(a, 1))).days[w]))
        }
        ("Date", "Date") | ("DateTime", "Date") => Ok(Value::Date(day_part(v).0)),
        ("DateTime", "Time") => Ok(Value::Time(day_part(v).1)),
        ("Date", "From") | ("DateTime", "From") | ("DateTimeZone", "From") | ("Time", "From") | ("Duration", "From") => convert_c(kind, v, &culture(a, 1), !matches!(a.get(1), Some(Value::Text(_)))),
        ("Date", "FromText") | ("DateTime", "FromText") | ("Time", "FromText") | ("Duration", "FromText") | ("DateTimeZone", "FromText") => {
            let ((fmt, cult), explicit) = match (kind, a.get(1)) {
                ("Date" | "DateTime" | "DateTimeZone" | "Time", Some(Value::Text(c))) => {
                    if !c.is_empty() && (!matches!(c.split('-').next().unwrap_or("").len(), 2 | 3)
                        || !c.split('-').all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))) {
                        return err("DataFormat.Error", "No se admite la referencia cultural especificada.");
                    }
                    ((None, c.clone()), true)
                }
                _ => options_e(a, 1),
            };
            if let Some(fm) = fmt {
                let timey = |s: &str| { let mut q = false; s.chars().any(|c| { if c == '\'' || c == '"' { q = !q; } !q && matches!(c, 'H' | 'h' | 'm' | 's' | 'f' | 't') }) };
                if kind == "Date" && (timey(&fm) || matches!(fm.as_str(), "T" | "G" | "g" | "f" | "F" | "s" | "u" | "o" | "O")) {
                    return err("Parameter.Error", "The specified format includes a time component.");
                }
                let o = if kind == "DateTimeZone" { "yyyy-MM-dd'T'HH:mm:ss.fffffffzzz" } else if kind == "Date" { "yyyy-MM-dd" } else { "yyyy-MM-dd'T'HH:mm:ss.fffffff" };
                let fm = std_pattern(&fm, crate::culture::arg(Some(&cult)), o);
                let (days, t, z) = parse_fmt(v.as_text()?, &fm, &cult).ok_or_else(|| MError::new("DataFormat.Error", format!("We couldn't parse the input provided as a {kind} value.")))?;
                let dt = Value::DateTime(mk(days, t));
                return convert(kind, &match z {
                    Some(z) => Value::DateTimeZone(mk(days, t), z),
                    None if kind == "Time" => Value::Time(t),
                    None => dt,
                });
            }
            convert_c(kind, &Value::text(v.as_text()?), &cult, !explicit)
        }
        ("DateTime", "AddZone") => {
            let z = (arg(a, 1)?.as_num()? * 60.0 + a.get(2).map(|m| m.as_num()).transpose()?.unwrap_or(0.0)) as i32;
            Ok(Value::DateTimeZone(tks(v).ok_or_else(|| MError::new("Expression.Error", "Not a datetime"))?, z))
        }
        ("DateTimeZone", "RemoveZone") => Ok(Value::DateTime(tks(v).unwrap_or(0))),
        ("DateTimeZone", "ZoneHours") => Ok(n(match v { Value::DateTimeZone(_, z) => (*z / 60) as f64, _ => 0.0 })),
        ("DateTimeZone", "ZoneMinutes") => Ok(n(match v { Value::DateTimeZone(_, z) => (*z % 60) as f64, _ => 0.0 })),
        ("DateTimeZone", "ToUtc") => Ok(match v { Value::DateTimeZone(s, z) => Value::DateTimeZone(s - *z as i64 * 600_000_000, 0), o => o.clone() }),
        ("DateTimeZone", "ToLocal") => Ok(match v {
            Value::DateTimeZone(s, z) => {
                let utc = s - *z as i64 * 600_000_000;
                let l = local_at(utc);
                Value::DateTimeZone(utc + l as i64 * 600_000_000, l)
            }
            o => o.clone(),
        }),
        ("DateTime" | "DateTimeZone", "FromFileTime") => {
            let utc = (v.as_num()? as i64) - 116_444_736_000_000_000;
            let l = local_at(utc);
            let wall = utc + l as i64 * 600_000_000;
            Ok(if kind == "DateTime" { Value::DateTime(wall) } else { Value::DateTimeZone(wall, l) })
        }
        ("DateTimeZone", "SwitchZone") => {
            let z = (arg(a, 1)?.as_num()? * 60.0 + a.get(2).map(|m| m.as_num()).transpose()?.unwrap_or(0.0)) as i32;
            Ok(match v { Value::DateTimeZone(s, old) => Value::DateTimeZone(s + (z - *old) as i64 * 600_000_000, z), o => o.clone() })
        }
        ("Time", "Hour") => Ok(n((tod(v) / 3600.0).floor())),
        ("Time", "Minute") => Ok(n(((tod(v) % 3600.0) / 60.0).floor())),
        ("Time", "Second") => Ok(n(tod(v) % 60.0)),
        ("Time", "StartOfHour") | ("Time", "EndOfHour") => {
            let h = (tod(v) / 3600.0).floor() * 3600.0 + if f == "EndOfHour" { 3599.9999999 } else { 0.0 };
            Ok(match v {
                Value::Time(_) => Value::Time(h),
                _ => same_kind(v, day_part(v).0, h),
            })
        }
        ("Time", "Time") => Ok(Value::Time(tod(v))),
        ("Duration", "Days") => Ok(n(dur(v)?.abs().div_euclid(86400.0).copysign(dur(v)?).trunc())),
        ("Duration", "Hours") => Ok(n(((dur(v)?.abs() % 86400.0) / 3600.0).floor().copysign(dur(v)?))),
        ("Duration", "Minutes") => Ok(n(((dur(v)?.abs() % 3600.0) / 60.0).floor().copysign(dur(v)?))),
        ("Duration", "Seconds") => Ok(n((dur(v)?.abs() % 60.0).copysign(dur(v)?))),
        ("Duration", "TotalDays") => Ok(n(dur(v)? / 86400.0)),
        ("Duration", "TotalHours") => Ok(n(dur(v)? / 3600.0)),
        ("Duration", "TotalMinutes") => Ok(n(dur(v)? / 60.0)),
        ("Duration", "TotalSeconds") => Ok(n(dur(v)?)),
        ("Duration", "ToText") => Ok(Value::text(duration_text(dur(v)?))),
        ("DateTime", "FixedLocalNow") => Ok(Value::DateTime(now_local(true).0)),
        _ => err("Expression.Error", format!("{kind}.{f} is not implemented")),
    }
}

fn shift_secs(v: &Value, days: f64) -> Value {
    match v {
        Value::Date(d) => Value::Date(d + days.trunc() as i64),
        Value::DateTime(s) => Value::DateTime(s + (days * TDAY as f64).round() as i64),
        Value::DateTimeZone(s, z) => Value::DateTimeZone(s + (days * TDAY as f64).round() as i64, *z),
        o => o.clone(),
    }
}

fn tod(v: &Value) -> f64 {
    match v {
        Value::Time(t) => *t,
        o => day_part(o).1,
    }
}

fn dur(v: &Value) -> R<f64> {
    match v {
        Value::Duration(s) => Ok(*s),
        o => err("Expression.Error", format!("We cannot convert a value of type {} to type Duration.", o.type_name())),
    }
}

fn parse_duration(s: &str) -> Option<Value> {
    let s = s.trim();
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |t| (true, t));
    let (d, rest) = match s.split_once('.') {
        Some((d, r)) if r.contains(':') => (d.parse::<f64>().ok()?, r),
        _ => (0.0, s),
    };
    let p: Vec<&str> = rest.split(':').collect();
    if p.len() != 3 {
        return None;
    }
    let t = d * 86400.0 + p[0].parse::<f64>().ok()? * 3600.0 + p[1].parse::<f64>().ok()? * 60.0 + p[2].parse::<f64>().ok()?;
    Some(Value::Duration(if neg { -t } else { t }))
}

fn convert(kind: &str, v: &Value) -> R<Value> {
    convert_c(kind, v, &crate::culture::default_name(), true)
}

const EN_MONTHS: [&str; 12] = MONTHS_EN;

/// Text in the culture's own date patterns (then the English ones, as the engine falls back on them).
fn parse_loose(s: &str, cult: &str, fallback: bool) -> Option<Value> {
    let s = s.trim();
    let mut cults = vec![cult.to_string()];
    if crate::culture::get(cult).name != "en-US" {
        cults.push("en-US".into());
    }
    for cn in &cults {
        let c = crate::culture::get(cn);
        let slash = c.short_date.replace(c.date_sep, "/");
        let dot = c.short_date.replace(c.date_sep, ".");
        let de = if c.long_date.contains("'de'") { "d 'de' MMMM 'de' yyyy" } else { "d MMMM yyyy" };
        let dates = [c.short_date, slash.as_str(), c.long_date, "d MMMM yyyy", "d MMM yyyy", "MMMM d, yyyy", "MMM d, yyyy", "d MMMM, yyyy", "d MMM, yyyy", de, "M/d/yyyy", "yyyy/M/d", dot.as_str()];
        let times = ["", " HH:mm:ss", " HH:mm", " h:mm:ss tt", " h:mm tt", " HH:mm:ss.FFFFFFF"];
        for d in dates {
            if !fallback && cn == "en-US" && !cult.eq_ignore_ascii_case("en-US") && (cult.eq_ignore_ascii_case("es-PE") || s.contains(". "))  && d.contains("MMM") && !d.contains("MMMM") {
                continue;
            }
            for t in times {
                for z in ["", " zzz"] {
                    let fmt = format!("{d}{t}{z}").replace(".FFFFFFF", ".fffffff");
                    if let Some((days, tod, zone)) = parse_fmt_e(s, &fmt, cn, false) {
                        return Some(match zone {
                            Some(z) => Value::DateTimeZone(mk(days, tod), z),
                            None if t.is_empty() => Value::Date(days),
                            None => Value::DateTime(mk(days, tod)),
                        });
                    }
                }
            }
        }
    }
    None
}

fn convert_c(kind: &str, v: &Value, cult: &str, fallback: bool) -> R<Value> {
    if let Value::Text(s) = v {
        let parsed = if kind == "Duration" { parse_duration(s) } else { parse_iso(s).or_else(|| parse_loose(s, cult, fallback)) };
        let reason = if kind == "Duration" { "Expression.Error" } else { "DataFormat.Error" };
        let r = parsed.ok_or_else(|| MError::new(reason, format!("We couldn't parse the input provided as a {kind} value.")))?;
        if (kind == "Date" && !matches!(r, Value::Date(_))) || (kind == "Time" && !matches!(r, Value::Time(_))) {
            return Err(MError::new(reason, format!("We couldn't parse the input provided as a {kind} value.")));
        }
        return convert(kind, &r);
    }
    let bad = || MError::new("Expression.Error", format!("We cannot convert the value {} to type {kind}.", v.show()));
    // a datetimezone becomes a date/datetime/time in the machine's local zone
    let lw;
    let v = match (kind, v) {
        ("Date" | "DateTime" | "Time", Value::DateTimeZone(..)) => {
            lw = Value::DateTime(local_wall(v).unwrap_or(0));
            &lw
        }
        _ => v,
    };
    Ok(match (kind, v) {
        ("Date", Value::Date(_)) => v.clone(),
        ("Date", Value::DateTime(_) | Value::DateTimeZone(..)) => Value::Date(day_part(v).0),
        ("Date", Value::Num(x)) => Value::Date(x.floor() as i64 - 25569),
        ("DateTime", Value::DateTime(_)) => v.clone(),
        ("DateTime", Value::Date(d)) => Value::DateTime(*d * TDAY),
        ("DateTime", Value::DateTimeZone(s, _)) => Value::DateTime(*s),
        ("DateTime", Value::Time(t)) => Value::DateTime(-25569 * TDAY + ticks(*t)),
        ("DateTime", Value::Num(x)) => Value::DateTime(ticks((x - 25569.0) * 86400.0)),
        ("DateTimeZone", Value::DateTimeZone(..)) => v.clone(),
        ("Date", Value::Time(_)) | ("DateTimeZone", Value::Time(_)) => return Err(bad()),
        ("DateTimeZone", Value::DateTime(s)) => Value::DateTimeZone(*s, local_for_wall(*s)),
        ("DateTimeZone", Value::Date(d)) => Value::DateTimeZone(*d * TDAY, local_for_wall(*d * TDAY)),
        ("DateTimeZone", Value::Num(x)) => {
            let t = ticks((x - 25569.0) * 86400.0);
            Value::DateTimeZone(t, local_for_wall(t))
        }
        ("Time", Value::Time(_)) => v.clone(),
        ("Time", Value::DateTime(_) | Value::DateTimeZone(..)) => Value::Time(day_part(v).1),
        ("Time", Value::Num(x)) => Value::Time((((x - x.floor()) * 86400.0) * 1e7).round() / 1e7),
        ("Duration", Value::Duration(_)) => v.clone(),
        ("Duration", Value::Num(x)) => Value::Duration(x * 86400.0),
        _ => return Err(bad()),
    })
}

/// ISO 8601 duration as the engine serializes it (`P1DT2H3M4S`, `PT0.5S`).
pub fn iso_duration(s: f64) -> String {
    let neg = s < 0.0;
    let s = s.abs();
    let (d, rest) = ((s / 86400.0).floor(), s % 86400.0);
    let (h, rest) = ((rest / 3600.0).floor(), rest % 3600.0);
    let (m, sec) = ((rest / 60.0).floor(), rest % 60.0);
    let mut out = String::from(if neg { "-P" } else { "P" });
    if d > 0.0 {
        out.push_str(&format!("{}D", d as i64));
    }
    if h > 0.0 || m > 0.0 || sec > 0.0 || d == 0.0 {
        out.push('T');
        if h > 0.0 {
            out.push_str(&format!("{}H", h as i64));
        }
        if m > 0.0 {
            out.push_str(&format!("{}M", m as i64));
        }
        if sec > 0.0 || (h == 0.0 && m == 0.0) {
            out.push_str(&format!("{}S", if sec == sec.floor() { format!("{}", sec as i64) } else { format!("{:.7}", sec).trim_end_matches('0').to_string() }));
        }
    }
    out
}

#[cfg(test)]
mod zona_tests {
    use super::*;

    #[test]
    fn local_now_usa_la_zona_de_windows() {
        pin_clock_utc(2026, 1, 15, 12);
        let Some(Value::DateTime(wall)) = clock("DateTime", "LocalNow") else { panic!("LocalNow") };
        assert_eq!(wall, crate::lib_conn::local_wall(days_from_civil(2026, 1, 15) * TDAY + 12 * 36_000_000_000));
    }
}
