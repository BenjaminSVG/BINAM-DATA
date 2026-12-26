//! DAX `FORMAT` (VBA-style format strings, locale aware). Checked against the live engine:
//! oracle/format_cases.py -> corpus/eval/format_cases.json (tests/format.rs).
//! Known gaps: engine integers above 1e15 print in full (we cannot tell Int64 from double), `?` fraction formats.

use crate::scalar::OLE_EPOCH;

pub struct Loc {
    pub name: &'static str,
    pub dec: &'static str,
    pub grp: &'static str,
    /// Currency pattern for positive / negative values; `#` is the number.
    pub cur: (&'static str, &'static str),
    pub cur_dec: usize,
    pub date_sep: &'static str,
    pub months: [&'static str; 12],
    pub months_ab: [&'static str; 12],
    /// Sunday first.
    pub days: [&'static str; 7],
    pub days_ab: [&'static str; 7],
    /// 0 = Sunday, 1 = Monday.
    pub first_dow: i64,
    pub short_date: &'static str,
    pub long_date: &'static str,
    pub medium_date: &'static str,
    /// `\u{1}` is the locale AM/PM designator.
    pub long_time: &'static str,
    pub medium_time: &'static str,
    pub am: &'static str,
    pub pm: &'static str,
}

const EN_M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const EN_MA: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const EN_D: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const EN_DA: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const ES_M: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
const ES_MA: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
const ES_D: [&str; 7] = ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"];

const EN_US: Loc = Loc {
    name: "en-US", dec: ".", grp: ",", cur: ("$#", "($#)"), cur_dec: 2, date_sep: "/", months: EN_M, months_ab: EN_MA, days: EN_D, days_ab: EN_DA, first_dow: 0,
    short_date: "M/d/yyyy", long_date: "dddd, MMMM d, yyyy", medium_date: "dd-MMM-yy", long_time: "h:mm:ss \u{1}", medium_time: "hh:mm \u{1}", am: "AM", pm: "PM",
};

static LOCALES: [Loc; 10] = [
    EN_US,
    Loc { name: "en-GB", cur: ("£#", "-£#"), first_dow: 1, short_date: "dd/MM/yyyy", long_date: "dd MMMM yyyy", long_time: "HH:mm:ss", ..EN_US },
    Loc {
        name: "es-ES", dec: ",", grp: ".", cur: ("# €", "-# €"), months: ES_M, months_ab: ES_MA, days: ES_D, days_ab: ["do.", "lu.", "ma.", "mi.", "ju.", "vi.", "sá."], first_dow: 1,
        short_date: "dd/MM/yyyy", long_date: "dddd, d \"de\" MMMM \"de\" yyyy", long_time: "H:mm:ss", medium_time: "hh:mm \u{1}", am: "", pm: "", ..EN_US
    },
    Loc {
        name: "es-MX", cur: ("$#", "-$#"), months: ES_M, months_ab: ES_MA, days: ES_D, days_ab: ["dom.", "lun.", "mar.", "mié.", "jue.", "vie.", "sáb."],
        short_date: "dd/MM/yyyy", long_date: "dddd, d \"de\" MMMM \"de\" yyyy", long_time: "hh:mm:ss \u{1}", am: "a. m.", pm: "p. m.", ..EN_US
    },
    Loc {
        name: "de-DE", dec: ",", grp: ".", cur: ("# €", "-# €"), date_sep: ".",
        months: ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
        months_ab: ["Jan", "Feb", "Mrz", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"],
        days: ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"], days_ab: ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"], first_dow: 1,
        short_date: "dd.MM.yyyy", long_date: "dddd, d. MMMM yyyy", medium_date: "dd. MMM. yy", long_time: "HH:mm:ss", am: "", pm: "", ..EN_US
    },
    Loc {
        name: "fr-FR", dec: ",", grp: "\u{202f}", cur: ("# €", "-# €"),
        months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
        months_ab: ["janv", "févr", "mars", "avr", "mai", "juin", "juil", "août", "sept", "oct", "nov", "déc"],
        days: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"], days_ab: ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."], first_dow: 1,
        short_date: "dd/MM/yyyy", long_date: "dddd d MMMM yyyy", medium_date: "dd-MMM-yy", long_time: "HH:mm:ss", am: "", pm: "", ..EN_US
    },
    Loc {
        name: "pt-BR", dec: ",", grp: ".", cur: ("R$ #", "-R$ #"),
        months: ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
        months_ab: ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"],
        days: ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"], days_ab: ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"],
        short_date: "dd/MM/yyyy", long_date: "dddd, d \"de\" MMMM \"de\" yyyy", medium_date: "dd/MMM/yy", long_time: "HH:mm:ss", am: "", pm: "", ..EN_US
    },
    Loc {
        name: "it-IT", dec: ",", grp: ".", cur: ("# €", "-# €"),
        months: ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"],
        months_ab: ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"],
        days: ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"], days_ab: ["dom", "lun", "mar", "mer", "gio", "ven", "sab"], first_dow: 1,
        short_date: "dd/MM/yyyy", long_date: "dddd d MMMM yyyy", medium_date: "dd-MMM-yy", long_time: "HH:mm:ss", am: "", pm: "", ..EN_US
    },
    Loc {
        name: "ja-JP", cur: ("¥#", "-¥#"), cur_dec: 0, short_date: "yyyy/MM/dd", long_date: "yyyy\"年\"M\"月\"d\"日\"", medium_date: "yy-MM-dd", long_time: "H:mm:ss", am: "午前", pm: "午後", ..EN_US
    },
    Loc {
        name: "nl-NL", dec: ",", grp: ".", cur: ("€ #", "€ -#"), date_sep: "-",
        months: ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"],
        months_ab: ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec"],
        days: ["zondag", "maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag"], days_ab: ["zo", "ma", "di", "wo", "do", "vr", "za"], first_dow: 1,
        short_date: "d-M-yyyy", long_date: "dddd d MMMM yyyy", medium_date: "dd-MMM-yy", long_time: "HH:mm:ss", am: "", pm: "", ..EN_US
    },
];

/// Exact culture name, else first locale of the same language, else en-US (what the engine does for unsupported cultures).
pub fn locale(name: &str) -> &'static Loc {
    let n = name.trim();
    LOCALES.iter().find(|l| l.name.eq_ignore_ascii_case(n)).or_else(|| {
        let lang = n.split(['-', '_']).next().unwrap_or("").to_lowercase();
        LOCALES.iter().find(|l| l.name[..2] == lang)
    }).unwrap_or(&LOCALES[0])
}

// ---------- numbers ----------

/// value = 0.DIGITS x 10^exp, at most 15 significant digits (the engine rounds to 15 before formatting).
fn decompose(x: f64) -> (Vec<u8>, i32) {
    if x == 0.0 || !x.is_finite() {
        return (vec![], 0);
    }
    let s = format!("{:.14e}", x.abs());
    let (m, e) = s.split_once('e').unwrap();
    let mut d: Vec<u8> = m.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    while d.last() == Some(&0) {
        d.pop();
    }
    (d, e.parse::<i32>().unwrap() + 1)
}

/// Keeps `keep` digits (half away from zero). Returns the digits and the (possibly carried) exponent.
fn round_dec(mut d: Vec<u8>, mut e: i32, decimals: i32) -> (Vec<u8>, i32) {
    let keep = e + decimals;
    if keep < 0 {
        return (vec![], 0);
    }
    let keep = keep as usize;
    if keep < d.len() {
        let up = d[keep] >= 5;
        d.truncate(keep);
        if up {
            let mut i = keep;
            loop {
                if i == 0 {
                    d.insert(0, 1);
                    e += 1;
                    break;
                }
                i -= 1;
                if d[i] == 9 { d[i] = 0 } else { d[i] += 1; break }
            }
        }
    }
    while d.last() == Some(&0) {
        d.pop();
    }
    if d.is_empty() { e = 0 }
    (d, e)
}

#[derive(Debug, Clone)]
enum It {
    Lit(String),
    Digit(char),
    Dec,
    Pct,
    Sci { plus: bool, width: usize, lower: bool },
}

struct Sec {
    int: Vec<It>,
    frac: Vec<It>,
    sci: Option<(bool, usize, bool)>,
    tail: Vec<It>,
    has_dec: bool,
    group: bool,
    scale: i32,
    pct: i32,
    digits: bool,
}

fn parse_section(f: &str) -> Sec {
    let c: Vec<char> = f.chars().collect();
    let mut items: Vec<It> = vec![];
    let mut seen_digit = false;
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '"' => {
                let mut s = String::new();
                i += 1;
                while i < c.len() && c[i] != '"' { s.push(c[i]); i += 1 }
                items.push(It::Lit(s));
            }
            '\\' if i + 1 < c.len() => { i += 1; items.push(It::Lit(c[i].to_string())) }
            '[' => { while i < c.len() && c[i] != ']' { i += 1 } }
            '*' => i += 1,
            '0' | '#' => { seen_digit = true; items.push(It::Digit(c[i])) }
            '.' if !items.iter().any(|t| matches!(t, It::Dec)) => items.push(It::Dec),
            ',' => items.push(It::Lit(",".into())),
            '%' if seen_digit => items.push(It::Pct),
            '%' => items.push(It::Lit("%".into())),
            'E' | 'e' if seen_digit && matches!(c.get(i + 1), Some('+' | '-')) && !items.iter().any(|t| matches!(t, It::Sci { .. })) => {
                let plus = c[i + 1] == '+';
                let mut w = 0;
                i += 2;
                while i < c.len() && c[i] == '0' { w += 1; i += 1 }
                i -= 1;
                items.push(It::Sci { plus, width: w, lower: c[i - w - 1 + 1 - 1] == 'e' });
            }
            ch => items.push(It::Lit(ch.to_string())),
        }
        i += 1;
    }
    // split around the decimal point / exponent; classify commas
    let mut s = Sec { int: vec![], frac: vec![], sci: None, tail: vec![], has_dec: false, group: false, scale: 0, pct: 0, digits: seen_digit };
    let mut stage = 0; // 0 int, 1 frac, 2 tail
    let last_int_digit = items.iter().take_while(|t| !matches!(t, It::Dec | It::Sci { .. })).rposition_digit();
    for (k, t) in items.into_iter().enumerate() {
        match t {
            It::Dec if stage == 0 => { s.has_dec = true; stage = 1 }
            It::Sci { plus, width, lower } => { s.sci = Some((plus, width, lower)); stage = 2 }
            It::Pct => { s.pct += 1; match stage { 0 => s.int.push(It::Pct), 1 => s.frac.push(It::Pct), _ => s.tail.push(It::Pct) } }
            It::Lit(ref l) if l == "," && stage == 0 && s.int.iter().any(|x| matches!(x, It::Digit(_))) => {
                if last_int_digit.is_some_and(|ld| k < ld) { s.group = true } else { s.scale += 1 }
            }
            It::Lit(ref l) if l == "," && stage == 1 && s.frac.iter().any(|x| matches!(x, It::Digit(_))) => {}
            It::Digit(_) if stage == 2 => s.tail.push(t),
            t => match stage { 0 => s.int.push(t), 1 => s.frac.push(t), _ => s.tail.push(t) },
        }
    }
    s
}

trait PosDigit { fn rposition_digit(self) -> Option<usize>; }
impl<'a, I: Iterator<Item = &'a It>> PosDigit for I {
    fn rposition_digit(self) -> Option<usize> {
        let mut last = None;
        for (i, t) in self.enumerate() { if matches!(t, It::Digit(_)) { last = Some(i) } }
        last
    }
}

fn split_sections(fmt: &str) -> Vec<String> {
    let (mut out, mut cur, mut q, mut esc) = (vec![], String::new(), false, false);
    for ch in fmt.chars() {
        if esc { esc = false; cur.push(ch); continue }
        match ch {
            '\\' => { esc = true; cur.push(ch) }
            '"' => { q = !q; cur.push(ch) }
            ';' if !q => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Digits of `x` for section `s`: (int digits, fractional digits, exponent, rounded value is zero).
fn digits_of(x: f64, exact: Option<i64>, s: &Sec) -> (Vec<u8>, Vec<u8>, i32, bool) {
    let (d, mut e) = match exact.filter(|n| *n != 0 && s.pct == 0 && s.sci.is_none()) {
        Some(n) => {
            let digits = n.unsigned_abs().to_string();
            (digits.bytes().map(|b| b - b'0').collect(), digits.len() as i32)
        }
        None => decompose(x),
    };
    let ndec = s.frac.iter().filter(|t| matches!(t, It::Digit(_))).count() as i32;
    e += 2 * s.pct - 3 * s.scale;
    if s.sci.is_some() {
        let nint = s.int.iter().filter(|t| matches!(t, It::Digit(_))).count().max(1) as i32;
        if d.is_empty() { return (vec![], vec![], 0, true) }
        let mut exp = e - nint;
        let (rd, re) = round_dec(d, nint, ndec);
        if re > nint { exp += re - nint }
        let ip: Vec<u8> = (0..nint as usize).map(|i| *rd.get(i).unwrap_or(&0)).collect();
        let fp: Vec<u8> = rd.iter().skip(nint as usize).copied().collect();
        return (ip, fp, exp, false);
    }
    let (rd, re) = round_dec(d, e, ndec);
    let zero = rd.is_empty();
    let mut ip = vec![];
    let mut fp = vec![];
    if re > 0 {
        for i in 0..re as usize { ip.push(*rd.get(i).unwrap_or(&0)) }
        fp = rd.iter().skip(re as usize).copied().collect();
    } else {
        fp.extend(std::iter::repeat_n(0u8, (-re) as usize));
        fp.extend(rd.iter());
    }
    (ip, fp, 0, zero)
}

fn emit_section(x: f64, exact: Option<i64>, s: &Sec, loc: &Loc, sign: &str) -> String {
    let (ip, fp, exp, zero) = digits_of(x, exact, s);
    let mut out = String::new();
    let ip = if s.digits { ip } else { vec![] };
    // integer part: fill placeholders right to left (digits spill to the left of the first placeholder)
    let first_ph = s.int.iter().position(|t| matches!(t, It::Digit(_)));
    let mut rev: Vec<String> = vec![];
    let mut avail = ip.clone();
    let mut emitted = 0usize;
    let grp = if s.group { loc.grp } else { "" };
    let mut push = |rev: &mut Vec<String>, dg: String| {
        if emitted > 0 && emitted % 3 == 0 && !grp.is_empty() { rev.push(grp.to_string()) }
        emitted += 1;
        rev.push(dg);
    };
    if first_ph.is_none() {
        while let Some(dg) = avail.pop() { push(&mut rev, dg.to_string()) }
    }
    for (k, t) in s.int.iter().enumerate().rev() {
        match t {
            It::Digit(p) => {
                if let Some(dg) = avail.pop() { push(&mut rev, dg.to_string()) } else if *p == '0' { push(&mut rev, "0".into()) }
                if Some(k) == first_ph {
                    while let Some(dg) = avail.pop() { push(&mut rev, dg.to_string()) }
                }
            }
            It::Lit(l) => rev.push(l.clone()),
            It::Pct => rev.push("%".into()),
            _ => {}
        }
    }
    out.extend(rev.iter().rev().map(|x| x.as_str()));
    // fractional part
    if s.has_dec { out.push_str(loc.dec) }
    let mut fi = 0usize;
    let last_zero_ph = s.frac.iter().rposition(|t| matches!(t, It::Digit('0')));
    let last_ph = s.frac.iter().rposition(|t| matches!(t, It::Digit(_)));
    let nz_len = fp.iter().rposition(|d| *d != 0).map_or(0, |p| p + 1);
    let mut ph_idx = 0usize;
    let ph_total = s.frac.iter().filter(|t| matches!(t, It::Digit(_))).count();
    let _ = (last_ph, ph_total);
    for (k, t) in s.frac.iter().enumerate() {
        match t {
            It::Digit(p) => {
                let d = fp.get(fi).copied().unwrap_or(0);
                let keep = *p == '0' || Some(k) <= last_zero_ph && last_zero_ph.is_some() || fi < nz_len;
                if keep { out.push((b'0' + d) as char) }
                fi += 1;
                ph_idx += 1;
            }
            It::Lit(l) => out.push_str(l),
            It::Pct => out.push('%'),
            _ => {}
        }
    }
    let _ = ph_idx;
    if let Some((plus, w, lower)) = s.sci {
        out.push(if lower { 'e' } else { 'E' });
        if exp < 0 { out.push('-') } else if plus { out.push('+') }
        out.push_str(&format!("{:0>w$}", exp.abs(), w = w));
    }
    for t in &s.tail {
        match t {
            It::Lit(l) => out.push_str(l),
            It::Pct => out.push('%'),
            It::Digit(_) => out.push('0'),
            _ => {}
        }
    }
    let _ = zero;
    format!("{sign}{out}")
}

/// Shortest text with up to 15 significant digits, locale decimal separator.
pub fn general_number(x: f64, loc: &Loc) -> String {
    if x.is_nan() { return "NaN".into() }
    if x.is_infinite() { return if x > 0.0 { "Infinity" } else { "-Infinity" }.into() }
    // Int64 in the real engine: whole numbers below 2^63 needing >15 digits print every digit (round ones like 1E15 stay doubles)
    if x.fract() == 0.0 && x.abs() >= 1e15 && format!("{x:.14e}").parse::<f64>().ok() != Some(x) && x.abs() < 9.223372036854775808e18 { return (x as i64).to_string() }
    let (d, e) = decompose(x);
    if d.is_empty() { return "0".into() }
    let sign = if x < 0.0 { "-" } else { "" };
    let ds: String = d.iter().map(|v| (b'0' + v) as char).collect();
    let body = if e > 15 || e < -20 {
        let m = if ds.len() > 1 { format!("{}{}{}", &ds[..1], loc.dec, &ds[1..]) } else { ds.clone() };
        let ex = e - 1;
        format!("{m}E{}{:02}", if ex < 0 { '-' } else { '+' }, ex.abs())
    } else if e <= 0 {
        format!("0{}{}{ds}", loc.dec, "0".repeat((-e) as usize))
    } else if ds.len() as i32 <= e {
        format!("{ds}{}", "0".repeat(e as usize - ds.len()))
    } else {
        format!("{}{}{}", &ds[..e as usize], loc.dec, &ds[e as usize..])
    };
    format!("{sign}{body}")
}

fn numeric(x: f64, exact: Option<i64>, fmt: &str, loc: &Loc) -> String {
    let secs = split_sections(fmt);
    let parsed: Vec<Sec> = secs.iter().take(3).map(|s| parse_section(s)).collect();
    let empty = |i: usize| secs.get(i).is_none_or(|s| s.is_empty());
    // rounding decides between the negative/positive and the zero section
    let probe_idx = if x < 0.0 && secs.len() > 1 && !empty(1) { 1 } else { 0 };
    let is_zero = x == 0.0 || (parsed[probe_idx].digits && digits_of(x, exact, &parsed[probe_idx]).3);
    let (idx, own_sign) = if is_zero {
        (if secs.len() >= 3 && !empty(2) { 2 } else { 0 }, false)
    } else if x < 0.0 && secs.len() > 1 && !empty(1) {
        (1, false)
    } else {
        (0, x < 0.0)
    };
    if idx == 0 && secs[0].is_empty() { return String::new() }
    let sec = &parsed[idx];
    let sign = if own_sign && !(sec.digits && is_zero) { "-" } else { "" };
    emit_section(x, exact, sec, loc, sign)
}

fn currency(x: f64, exact: Option<i64>, loc: &Loc) -> String {
    let f = format!("#,##0{}", if loc.cur_dec > 0 { ".".to_string() + &"0".repeat(loc.cur_dec) } else { String::new() });
    let sec = parse_section(&f);
    let (_, _, _, zero) = digits_of(x, exact, &sec);
    let body = emit_section(x.abs(), exact, &sec, loc, "");
    let pat = if x < 0.0 && !zero { loc.cur.1 } else { loc.cur.0 };
    pat.replacen('#', &body, 1)
}

pub enum Named {
    GeneralNumber, Currency, Fixed, Standard, Percent, Scientific, YesNo, TrueFalse, OnOff,
    Date(&'static str),
}

pub fn named(fmt: &str, loc: &Loc) -> Option<Named> {
    Some(match fmt.to_lowercase().as_str() {
        "general number" => Named::GeneralNumber,
        "currency" => Named::Currency,
        "fixed" => Named::Fixed,
        "standard" => Named::Standard,
        "percent" => Named::Percent,
        "scientific" => Named::Scientific,
        "yes/no" => Named::YesNo,
        "true/false" => Named::TrueFalse,
        "on/off" => Named::OnOff,
        "general date" => Named::Date("c"),
        "long date" => Named::Date(loc.long_date),
        "medium date" => Named::Date(loc.medium_date),
        "short date" => Named::Date(loc.short_date),
        "long time" => Named::Date(loc.long_time),
        "medium time" => Named::Date(loc.medium_time),
        "short time" => Named::Date("HH:mm"),
        _ => return None,
    })
}

/// True when the (unquoted) format contains a date/time token: such formats treat numbers as OLE dates.
fn is_date_fmt(fmt: &str) -> bool {
    let c: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '"' => { i += 1; while i < c.len() && c[i] != '"' { i += 1 } }
            '\\' | '*' => i += 1,
            '[' => { while i < c.len() && c[i] != ']' { i += 1 } }
            'd' | 'D' | 'm' | 'M' | 'y' | 'Y' | 'h' | 'H' | 'n' | 'N' | 's' | 'S' | 'w' | 'W' | 'q' | 'Q' | 'c' | 'C' => return true,
            't' | 'T' if c.get(i..i + 5).is_some_and(|s| s.iter().all(|x| x.eq_ignore_ascii_case(&'t'))) => return true,
            'a' | 'A' => {
                let rest: String = c[i..].iter().take(5).collect::<String>().to_lowercase();
                if rest.starts_with("am/pm") || rest.starts_with("a/p") { return true }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

pub fn format_number(x: f64, fmt: &str, loc: &Loc) -> Result<String, String> {
    format_numeric(x, None, fmt, loc)
}

pub fn format_integer(n: i64, fmt: &str, loc: &Loc) -> Result<String, String> {
    format_numeric(n as f64, Some(n), fmt, loc)
}

fn format_numeric(x: f64, exact: Option<i64>, fmt: &str, loc: &Loc) -> Result<String, String> {
    let general = || exact.map_or_else(|| general_number(x, loc), |n| n.to_string());
    let f = fmt.trim();
    if f.is_empty() || f == "@" {
        return Ok(general());
    }
    if let Some(n) = named(f, loc) {
        return Ok(match n {
            Named::GeneralNumber => general(),
            Named::Currency => currency(x, exact, loc),
            Named::Fixed => numeric(x, exact, "0.00", loc),
            Named::Standard => numeric(x, exact, "#,##0.00", loc),
            Named::Percent => numeric(x, exact, "0.00%", loc),
            Named::Scientific => numeric(x, exact, "0.00E+00", loc),
            Named::YesNo => if x != 0.0 { "Yes" } else { "No" }.into(),
            Named::TrueFalse => if x != 0.0 { "True" } else { "False" }.into(),
            Named::OnOff => if x != 0.0 { "On" } else { "Off" }.into(),
            Named::Date(p) => return format_date_secs(ole_secs(x)?, p, loc),
        });
    }
    if is_date_fmt(fmt) {
        return format_date_secs(ole_secs(x)?, fmt, loc);
    }
    Ok(numeric(x, exact, fmt, loc))
}

fn ole_secs(x: f64) -> Result<i64, String> {
    if !(-657_434.0..=2_958_465.99999).contains(&x) {
        return Err("date out of range".into());
    }
    // negative serials keep the time of day of the absolute fraction (VBA/engine behaviour)
    Ok(OLE_EPOCH + x.trunc() as i64 * 86400 + ((x - x.trunc()).abs() * 86400.0).round() as i64)
}

// ---------- dates ----------

fn civil(days: i64) -> (i64, i64, i64) {
    crate::civil_from_days(days)
}

pub fn format_date_secs(secs: i64, fmt: &str, loc: &Loc) -> Result<String, String> {
    let fmt = match named(fmt.trim(), loc) {
        Some(Named::Date(p)) => p,
        Some(Named::YesNo) => return Ok("Yes".into()),
        Some(Named::TrueFalse) => return Ok("True".into()),
        Some(Named::OnOff) => return Ok("On".into()),
        Some(_) => return format_number((secs - OLE_EPOCH) as f64 / 86400.0, fmt, loc),
        None if fmt.trim().is_empty() || fmt.trim() == "@" => "c",
        None if !is_date_fmt(fmt) => return format_number((secs - OLE_EPOCH) as f64 / 86400.0, fmt, loc),
        None => fmt,
    };
    let first = split_sections(fmt).swap_remove(0);
    Ok(date_pattern(secs, &first, loc))
}

fn date_pattern(secs: i64, fmt: &str, loc: &Loc) -> String {
    let days = secs.div_euclid(86400);
    let (y, m, d) = civil(days);
    let sod = secs.rem_euclid(86400);
    let (hh, mi, ss) = (sod / 3600, sod % 3600 / 60, sod % 60);
    let dow = (days + 4).rem_euclid(7);
    let doy = days - crate::days_from_civil(y, 1, 1) + 1;
    let ampm = {
        let l = fmt.to_lowercase();
        l.contains("am/pm") || l.contains("a/p") || l.contains('\u{1}')
    };
    let h = if ampm { if hh % 12 == 0 { 12 } else { hh % 12 } } else { hh };
    let c: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut prev_hour = false;
    while i < c.len() {
        let ch = c[i];
        let lc = ch.to_ascii_lowercase();
        let run = |k: usize| c[i..].iter().take_while(|x| x.to_ascii_lowercase() == lc).count().min(k);
        match lc {
            '"' => { i += 1; while i < c.len() && c[i] != '"' { out.push(c[i]); i += 1 } }
            '\\' if i + 1 < c.len() => { i += 1; out.push(c[i]) }
            '[' => { while i < c.len() && c[i] != ']' { i += 1 } }
            '*' => i += 1,
            '\u{1}' => out.push_str(if hh < 12 { loc.am } else { loc.pm }),
            '/' => out.push_str(loc.date_sep),
            'a' if c[i..].iter().take(5).collect::<String>().to_lowercase().starts_with("am/pm") => {
                let up = ch.is_uppercase();
                let t = if hh < 12 { "AM" } else { "PM" };
                out.push_str(&if up { t.to_string() } else { t.to_lowercase() });
                i += 4;
            }
            'a' if c[i..].iter().take(3).collect::<String>().to_lowercase() == "a/p" => {
                let t = if hh < 12 { 'A' } else { 'P' };
                out.push(if ch.is_uppercase() { t } else { t.to_ascii_lowercase() });
                i += 2;
            }
            'd' => {
                let n = run(6);
                match n {
                    1 => out += &d.to_string(),
                    2 => out += &format!("{d:02}"),
                    3 => out += loc.days_ab[dow as usize],
                    4 => out += loc.days[dow as usize],
                    5 => out += &date_pattern(secs, loc.short_date, loc),
                    _ => out += &date_pattern(secs, loc.long_date, loc),
                }
                i += n - 1;
            }
            'm' => {
                let n = run(4);
                if prev_hour && n <= 2 {
                    out += &if n == 1 { mi.to_string() } else { format!("{mi:02}") };
                } else {
                    match n {
                        1 => out += &m.to_string(),
                        2 => out += &format!("{m:02}"),
                        3 => out += loc.months_ab[(m - 1) as usize],
                        _ => out += loc.months[(m - 1) as usize],
                    }
                }
                i += n - 1;
                prev_hour = false;
                i += 1;
                continue;
            }
            'y' => {
                let n = run(4);
                match n {
                    1 => out += &doy.to_string(),
                    2 => out += &format!("{:02}", y % 100),
                    3 => { out += &format!("{:02}", y % 100); out += &doy.to_string() }
                    _ => out += &format!("{y:04}"),
                }
                // yyy = yy + y consumed three chars; yyyy consumed four
                i += n - 1;
            }
            'h' => {
                let n = run(2);
                out += &if n == 1 { h.to_string() } else { format!("{h:02}") };
                i += n;
                prev_hour = true;
                continue;
            }
            'n' => {
                let n = run(2);
                out += &if n == 1 { mi.to_string() } else { format!("{mi:02}") };
                i += n - 1;
            }
            's' => {
                let n = run(2);
                out += &if n == 1 { ss.to_string() } else { format!("{ss:02}") };
                i += n - 1;
            }
            'w' => {
                let n = run(2);
                if n == 1 {
                    out += &((dow - loc.first_dow + 7) % 7 + 1).to_string();
                } else {
                    let jan1 = (crate::days_from_civil(y, 1, 1) + 4).rem_euclid(7);
                    let off = (jan1 - loc.first_dow + 7) % 7;
                    out += &((doy - 1 + off) / 7 + 1).to_string();
                }
                i += n - 1;
            }
            'q' => out += &((m - 1) / 3 + 1).to_string(),
            'c' => {
                let time_only = (0..86400).contains(&(secs - OLE_EPOCH));
                if !time_only { out += &date_pattern(secs, loc.short_date, loc) }
                if sod != 0 {
                    if !time_only { out.push(' ') }
                    out += &date_pattern(secs, loc.long_time, loc);
                }
            }
            't' if c[i..].iter().take(5).collect::<String>().to_lowercase() == "ttttt" => {
                out += &date_pattern(secs, loc.long_time, loc);
                i += 4;
            }
            _ => out.push(ch),
        }
        if matches!(lc, 'd' | 'y' | 'n' | 's' | 'w' | 'q' | 'c') { prev_hour = false }
        i += 1;
    }
    out
}
