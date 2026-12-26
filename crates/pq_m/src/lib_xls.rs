//! Excel.Workbook over a legacy .xls (BIFF8 inside an OLE2 compound file), written from the public [MS-XLS] / [MS-CFB] formats.
//! The engine reads these through the Access database engine (ACE), whose shape differs from the .xlsx reader (measured, oracle/m_formats.txt):
//! the navigation table has only Name and Data (sheet names without the `$`, sorted), a column keeps one type only when every non-empty cell has it
//! (number -> Double, date format -> DateTime even for whole days, boolean) and is otherwise text with the cells shown through their number format.

use crate::lib_conn::{is_date_fmt, make_table};
use crate::ty;
use crate::value::*;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

pub fn is_xls(d: &[u8]) -> bool {
    d.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
}

fn bad() -> MError {
    MError::new("DataFormat.Error", "External table is not in the expected format.")
}

fn u16at(d: &[u8], i: usize) -> usize {
    d.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize)
}
fn u32at(d: &[u8], i: usize) -> usize {
    d.get(i..i + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

// ---------------------------------------------------------------- OLE2 container

fn chain(fat: &[u32], start: usize, limit: usize) -> Vec<usize> {
    let mut out = vec![];
    let mut s = start;
    while s < 0xFFFF_FFF0 && out.len() <= limit {
        out.push(s);
        match fat.get(s) {
            Some(n) => s = *n as usize,
            None => break,
        }
    }
    out
}

/// The "Workbook" (or "Book") stream of a compound file.
fn workbook_stream(d: &[u8]) -> R<Vec<u8>> {
    if d.len() < 512 {
        return Err(bad());
    }
    let ss = 1usize << u16at(d, 30).min(20);
    let mss = 1usize << u16at(d, 32).min(20);
    let sector = |i: usize| -> &[u8] { d.get((i + 1) * ss..((i + 2) * ss).min(d.len())).unwrap_or(&[]) };
    // FAT sector list: 109 in the header, the rest through the DIFAT chain
    let mut fat_secs: Vec<usize> = (0..109).map(|i| u32at(d, 76 + i * 4)).filter(|s| *s < 0xFFFF_FFF0).collect();
    let (mut dif, mut left) = (u32at(d, 68), u32at(d, 72));
    while left > 0 && dif < 0xFFFF_FFF0 {
        let s = sector(dif);
        for i in 0..ss / 4 - 1 {
            let v = u32at(s, i * 4);
            if v < 0xFFFF_FFF0 {
                fat_secs.push(v);
            }
        }
        dif = u32at(s, ss - 4);
        left -= 1;
    }
    let mut fat: Vec<u32> = vec![];
    for s in fat_secs {
        let b = sector(s);
        fat.extend((0..b.len() / 4).map(|i| u32at(b, i * 4) as u32));
    }
    let read_chain = |start: usize, size: Option<usize>| -> Vec<u8> {
        let mut o: Vec<u8> = chain(&fat, start, d.len() / ss + 2).into_iter().flat_map(|s| sector(s).to_vec()).collect();
        if let Some(n) = size {
            o.truncate(n);
        }
        o
    };
    let dir = read_chain(u32at(d, 48), None);
    let mut entry = None;
    let mut root = (0usize, 0usize);
    for e in dir.chunks(128).filter(|e| e.len() == 128) {
        let nl = (u16at(e, 64).saturating_sub(2)) / 2;
        let name: String = char::decode_utf16((0..nl).map(|i| u16at(e, i * 2) as u16)).map(|c| c.unwrap_or('?')).collect();
        let (start, size, ty_) = (u32at(e, 116), u32at(e, 120), e[66]);
        if ty_ == 5 {
            root = (start, size);
        }
        if ty_ == 2 && (name == "Workbook" || name == "Book") {
            entry = Some((start, size));
        }
    }
    let (start, size) = entry.ok_or_else(bad)?;
    if size < u32at(d, 56).max(4096) {
        // mini stream: the root entry's data, cut in mini sectors chained through the mini FAT
        let mini = read_chain(root.0, Some(root.1));
        let minifat_raw = read_chain(u32at(d, 60), None);
        let minifat: Vec<u32> = (0..minifat_raw.len() / 4).map(|i| u32at(&minifat_raw, i * 4) as u32).collect();
        let mut o = vec![];
        for s in chain(&minifat, start, mini.len() / mss + 2) {
            o.extend_from_slice(mini.get(s * mss..((s + 1) * mss).min(mini.len())).unwrap_or(&[]));
        }
        o.truncate(size);
        Ok(o)
    } else {
        Ok(read_chain(start, Some(size)))
    }
}

// ---------------------------------------------------------------- BIFF8

fn records(d: &[u8], mut p: usize) -> Vec<(usize, usize, &[u8])> {
    let mut out = vec![];
    while p + 4 <= d.len() {
        let (id, len) = (u16at(d, p), u16at(d, p + 2));
        let body = d.get(p + 4..p + 4 + len).unwrap_or(&[]);
        out.push((id, p, body));
        p += 4 + len;
    }
    out
}

/// A unicode string of BIFF8 (cch, flags, chars) inside one record body; returns (text, bytes used).
fn ustr(b: &[u8], len_bytes: usize) -> Option<(String, usize)> {
    let cch = if len_bytes == 1 { *b.first()? as usize } else { u16at(b, 0) };
    let mut p = len_bytes;
    let flags = *b.get(p)?;
    p += 1;
    let runs = if flags & 8 != 0 {
        let r = u16at(b, p);
        p += 2;
        r
    } else {
        0
    };
    let ext = if flags & 4 != 0 {
        let r = u32at(b, p);
        p += 4;
        r
    } else {
        0
    };
    let wide = flags & 1 != 0;
    let nb = if wide { cch * 2 } else { cch };
    let raw = b.get(p..p + nb)?;
    p += nb + runs * 4 + ext;
    let s = if wide { char::decode_utf16((0..cch).map(|i| u16at(raw, i * 2) as u16)).map(|c| c.unwrap_or('?')).collect() } else { raw.iter().map(|c| *c as char).collect() };
    Some((s, p))
}

/// Shared strings: SST plus its CONTINUE records (a string may be cut anywhere; the continuation restarts with a flags byte).
fn sst(segs: &[&[u8]]) -> Vec<String> {
    let mut out = vec![];
    if segs.is_empty() || segs[0].len() < 8 {
        return out;
    }
    let total = u32at(segs[0], 4);
    let (mut si, mut p) = (0usize, 8usize);
    let get = |si: usize, p: usize| -> Option<u8> { segs.get(si).and_then(|s| s.get(p)).copied() };
    while out.len() < total && si < segs.len() {
        if p >= segs[si].len() {
            si += 1;
            p = 0;
            continue;
        }
        let rd16 = |si: &mut usize, p: &mut usize| -> Option<usize> {
            let a = get(*si, *p)?;
            let b = get(*si, *p + 1)?;
            *p += 2;
            Some(a as usize | (b as usize) << 8)
        };
        let (mut s2, mut p2) = (si, p);
        let Some(cch) = rd16(&mut s2, &mut p2) else { break };
        let Some(flags) = get(s2, p2) else { break };
        p2 += 1;
        let mut wide = flags & 1 != 0;
        let runs = if flags & 8 != 0 { rd16(&mut s2, &mut p2).unwrap_or(0) } else { 0 };
        let ext = if flags & 4 != 0 {
            let lo = rd16(&mut s2, &mut p2).unwrap_or(0);
            let hi = rd16(&mut s2, &mut p2).unwrap_or(0);
            lo | hi << 16
        } else {
            0
        };
        let mut units: Vec<u16> = vec![];
        let mut remaining = cch;
        while remaining > 0 && s2 < segs.len() {
            if p2 >= segs[s2].len() {
                s2 += 1;
                p2 = 0;
                if let Some(f) = get(s2, 0) {
                    wide = f & 1 != 0;
                    p2 = 1;
                }
                continue;
            }
            if wide {
                match (get(s2, p2), get(s2, p2 + 1)) {
                    (Some(a), Some(b)) => {
                        units.push(a as u16 | (b as u16) << 8);
                        p2 += 2;
                    }
                    _ => {
                        p2 += 1;
                    }
                }
            } else {
                units.push(get(s2, p2).unwrap() as u16);
                p2 += 1;
            }
            remaining -= 1;
        }
        // skip rich-text runs and phonetic data, which may also cross a CONTINUE boundary
        let mut skip = runs * 4 + ext;
        while skip > 0 && s2 < segs.len() {
            let avail = segs[s2].len().saturating_sub(p2);
            if avail == 0 {
                s2 += 1;
                p2 = 0;
                continue;
            }
            let k = avail.min(skip);
            p2 += k;
            skip -= k;
        }
        out.push(char::decode_utf16(units).map(|c| c.unwrap_or('?')).collect());
        si = s2;
        p = p2;
    }
    out
}

fn rk(v: u32) -> f64 {
    let x = if v & 2 != 0 { ((v as i32) >> 2) as f64 } else { f64::from_bits(((v & !3) as u64) << 32) };
    if v & 1 != 0 {
        x / 100.0
    } else {
        x
    }
}

#[derive(Clone)]
enum Cell {
    Text(String),
    Num(f64, usize), // value, xf
    Bool(bool),
    Err,
}

struct Book {
    fmts: HashMap<usize, String>,
    xf_fmt: Vec<usize>,
    sst: Vec<String>,
    sheets: Vec<(String, u8, usize)>, // name, hidden state, offset
    date1904: bool,
}

impl Book {
    fn fmt_of(&self, xf: usize) -> usize {
        self.xf_fmt.get(xf).copied().unwrap_or(0)
    }
    fn is_date(&self, xf: usize) -> bool {
        let id = self.fmt_of(xf);
        is_date_fmt(id, self.fmts.get(&id).map(|s| s.as_str()))
    }
}

fn parse_book(d: &[u8]) -> R<Book> {
    let mut b = Book { fmts: HashMap::new(), xf_fmt: vec![], sst: vec![], sheets: vec![], date1904: false };
    let recs = records(d, 0);
    if recs.first().map(|r| r.0) != Some(0x809) {
        return Err(bad());
    }
    let mut sst_segs: Vec<&[u8]> = vec![];
    let mut in_sst = false;
    for (id, _, body) in recs.iter().skip(1) {
        if *id == 0x3C && in_sst {
            sst_segs.push(body);
            continue;
        }
        in_sst = false;
        match *id {
            0x0A => break,
            0x85 if body.len() >= 8 => {
                let name = ustr(&body[6..], 1).map(|x| x.0).unwrap_or_default();
                b.sheets.push((name, body[4], u32at(body, 0)));
            }
            0xFC => {
                sst_segs.push(body);
                in_sst = true;
            }
            0x41E if body.len() >= 4 => {
                if let Some((s, _)) = ustr(&body[2..], 2) {
                    b.fmts.insert(u16at(body, 0), s);
                }
            }
            0xE0 if body.len() >= 4 => b.xf_fmt.push(u16at(body, 2)),
            0x22 if body.len() >= 2 => b.date1904 = u16at(body, 0) == 1,
            _ => {}
        }
    }
    b.sst = sst(&sst_segs);
    Ok(b)
}

fn read_sheet(d: &[u8], b: &Book, off: usize) -> BTreeMap<(usize, usize), Cell> {
    let mut g = BTreeMap::new();
    let recs = records(d, off);
    let mut depth = 0;
    let mut pending_str: Option<(usize, usize)> = None;
    for (id, _, body) in recs {
        match id {
            0x809 => depth += 1,
            0x0A => {
                depth -= 1;
                if depth <= 0 {
                    break;
                }
            }
            _ if depth != 1 => {}
            0xFD if body.len() >= 10 => {
                if let Some(s) = b.sst.get(u32at(body, 6)) {
                    g.insert((u16at(body, 0), u16at(body, 2)), Cell::Text(s.clone()));
                }
            }
            0x204 if body.len() >= 8 => {
                if let Some((s, _)) = ustr(&body[6..], 2) {
                    g.insert((u16at(body, 0), u16at(body, 2)), Cell::Text(s));
                }
            }
            0x203 if body.len() >= 14 => {
                g.insert((u16at(body, 0), u16at(body, 2)), Cell::Num(f64::from_le_bytes(body[6..14].try_into().unwrap()), u16at(body, 4)));
            }
            0x27E if body.len() >= 10 => {
                g.insert((u16at(body, 0), u16at(body, 2)), Cell::Num(rk(u32at(body, 6) as u32), u16at(body, 4)));
            }
            0xBD if body.len() >= 6 => {
                let (r, c0) = (u16at(body, 0), u16at(body, 2));
                let n = (body.len() - 6) / 6;
                for i in 0..n {
                    let o = 4 + i * 6;
                    g.insert((r, c0 + i), Cell::Num(rk(u32at(body, o + 2) as u32), u16at(body, o)));
                }
            }
            0x205 if body.len() >= 8 => {
                let cell = if body[7] == 0 { Cell::Bool(body[6] != 0) } else { Cell::Err };
                g.insert((u16at(body, 0), u16at(body, 2)), cell);
            }
            0x06 if body.len() >= 14 => {
                let pos = (u16at(body, 0), u16at(body, 2));
                if u16at(body, 12) == 0xFFFF {
                    match body[6] {
                        0 => pending_str = Some(pos),
                        1 => {
                            g.insert(pos, Cell::Bool(body[8] != 0));
                        }
                        2 => {
                            g.insert(pos, Cell::Err);
                        }
                        _ => {}
                    }
                } else {
                    g.insert(pos, Cell::Num(f64::from_le_bytes(body[6..14].try_into().unwrap()), u16at(body, 4)));
                }
            }
            0x207 => {
                if let (Some(pos), Some((s, _))) = (pending_str.take(), ustr(body, 2)) {
                    g.insert(pos, Cell::Text(s));
                }
            }
            _ => {}
        }
    }
    g
}

// ---------------------------------------------------------------- display of cells

fn civil(days: i64) -> (i64, i64, i64) {
    crate::lib_date::civil_from_days(days)
}

fn serial_parts(x: f64, date1904: bool) -> (i64, f64) {
    let day = x.floor();
    let base = if date1904 {
        crate::lib_date::days_from_civil(1904, 1, 1)
    } else if x < 60.0 {
        crate::lib_date::days_from_civil(1899, 12, 31)
    } else {
        crate::lib_date::days_from_civil(1899, 12, 30)
    };
    (base + day as i64, ((x - day) * 86400.0 * 1000.0).round() / 1000.0)
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

fn builtin_code(id: usize) -> Option<&'static str> {
    Some(match id {
        14 => "m/d/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yyyy h:mm",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        _ => return None,
    })
}

fn render_date(x: f64, code: &str, date1904: bool) -> String {
    let (days, secs) = serial_parts(x, date1904);
    let (y, m, d) = civil(days);
    let wd = ((days % 7) + 11) % 7; // 1970-01-01 was a Thursday (index 4)
    let (hh, mi, ss) = ((secs / 3600.0).floor() as i64, ((secs % 3600.0) / 60.0).floor() as i64, (secs % 60.0).floor() as i64);
    let ampm = code.to_ascii_lowercase().contains("am/pm") || code.to_ascii_lowercase().contains("a/p");
    let cs: Vec<char> = code.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut last_h = false;
    while i < cs.len() {
        let c = cs[i].to_ascii_lowercase();
        let run = cs[i..].iter().take_while(|x| x.to_ascii_lowercase() == c).count();
        match c {
            '"' => {
                let end = cs[i + 1..].iter().position(|x| *x == '"').map_or(cs.len(), |p| i + 1 + p);
                out.extend(&cs[i + 1..end]);
                i = end + 1;
                continue;
            }
            '\\' => {
                if let Some(n) = cs.get(i + 1) {
                    out.push(*n);
                }
                i += 2;
                continue;
            }
            '[' => {
                let end = cs[i..].iter().position(|x| *x == ']').map_or(cs.len(), |p| i + p);
                let inner: String = cs[i + 1..end.min(cs.len())].iter().collect::<String>().to_ascii_lowercase();
                if inner == "h" {
                    out.push_str(&(days_total_hours(x)).to_string());
                }
                i = end + 1;
                continue;
            }
            'y' => out.push_str(&if run >= 3 { format!("{y:04}") } else { format!("{:02}", y.rem_euclid(100)) }),
            'm' => {
                if last_h || next_is_sec(&cs, i + run) {
                    out.push_str(&if run == 1 { mi.to_string() } else { format!("{mi:02}") });
                    last_h = false;
                } else {
                    out.push_str(&match run {
                        1 => m.to_string(),
                        2 => format!("{m:02}"),
                        3 => MONTHS[(m - 1) as usize][..3].to_string(),
                        _ => MONTHS[(m - 1) as usize].to_string(),
                    });
                }
            }
            'd' => out.push_str(&match run {
                1 => d.to_string(),
                2 => format!("{d:02}"),
                3 => DAYS[wd as usize][..3].to_string(),
                _ => DAYS[wd as usize].to_string(),
            }),
            'h' => {
                let h = if ampm { (hh + 11) % 12 + 1 } else { hh };
                out.push_str(&if run == 1 { h.to_string() } else { format!("{h:02}") });
                last_h = true;
                i += run;
                continue;
            }
            's' => out.push_str(&if run == 1 { ss.to_string() } else { format!("{ss:02}") }),
            'a' | 'p' if code[code.char_indices().nth(i).map_or(0, |x| x.0)..].to_ascii_lowercase().starts_with("am/pm") => {
                out.push_str(if hh < 12 { "AM" } else { "PM" });
                i += 5;
                continue;
            }
            '.' if cs.get(i + 1) == Some(&'0') => {
                let z = cs[i + 1..].iter().take_while(|x| **x == '0').count();
                let frac = (secs.fract() * 10f64.powi(z as i32)).round() as i64;
                out.push_str(&format!(".{:0w$}", frac, w = z));
                i += 1 + z;
                continue;
            }
            _ => {
                out.extend(std::iter::repeat(cs[i]).take(run));
            }
        }
        if matches!(c, 'd' | 'y' | 's') {
            last_h = false;
        }
        i += run;
    }
    out
}

fn days_total_hours(x: f64) -> i64 {
    (x * 24.0).floor() as i64
}

fn next_is_sec(cs: &[char], from: usize) -> bool {
    cs[from.min(cs.len())..].iter().find(|c| !matches!(c, ':' | ' ')).map_or(false, |c| c.to_ascii_lowercase() == 's') && cs.get(from) == Some(&':')
}

/// General number format: up to 15 significant digits.
fn general(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        return format!("{}", x as i64);
    }
    let r: f64 = format!("{:.14e}", x).parse().unwrap_or(x);
    format!("{r}")
}

fn render_number(x: f64, code: &str) -> String {
    let sec = code.split(';').next().unwrap_or("");
    let pct = sec.contains('%');
    let x = if pct { x * 100.0 } else { x };
    let digits: String = sec.chars().filter(|c| matches!(c, '0' | '#' | '.' | ',')).collect();
    if digits.is_empty() || !digits.contains(['0', '#']) {
        return general(x);
    }
    let dec = digits.split_once('.').map_or(0, |(_, f)| f.chars().filter(|c| matches!(c, '0' | '#')).count());
    let thousands = digits.split('.').next().unwrap_or("").contains(',');
    let mut s = format!("{:.*}", dec, x.abs());
    if sec.contains('.') {
        // '#' decimals drop trailing zeros
        let hashes = digits.split_once('.').map_or(0, |(_, f)| f.chars().rev().take_while(|c| *c == '#').count());
        for _ in 0..hashes {
            if s.ends_with('0') {
                s.pop();
            }
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if thousands {
        let (int, frac) = s.split_once('.').map_or((s.as_str(), ""), |(a, b)| (a, b));
        let mut g = String::new();
        for (i, ch) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(ch);
        }
        s = if frac.is_empty() && !s.contains('.') { g } else { format!("{g}.{frac}") };
    }
    let lead = sec.chars().take_while(|c| !matches!(c, '0' | '#' | '.' | ',')).filter(|c| !matches!(c, '"' | '\\' | '_' | '*')).collect::<String>();
    format!("{}{}{}{}", if x < 0.0 && s.chars().any(|c| c != '0' && c.is_ascii_digit()) { "-" } else { "" }, lead, s, if pct { "%" } else { "" })
}

fn shown(c: &Cell, b: &Book) -> Value {
    match c {
        Cell::Text(s) => Value::text(s.clone()),
        Cell::Bool(x) => Value::text(if *x { "TRUE" } else { "FALSE" }),
        Cell::Err => Value::Null,
        Cell::Num(x, xf) => {
            let id = b.fmt_of(*xf);
            let code = b.fmts.get(&id).map(|s| s.as_str()).or_else(|| builtin_code(id));
            Value::text(match code {
                Some(code) if b.is_date(*xf) => render_date(*x, code, b.date1904),
                Some(code) if id >= 164 || matches!(id, 1..=13 | 37..=44 | 48) => render_number(*x, code),
                _ => match id {
                    1 => render_number(*x, "0"),
                    2 => render_number(*x, "0.00"),
                    3 => render_number(*x, "#,##0"),
                    4 => render_number(*x, "#,##0.00"),
                    9 => render_number(*x, "0%"),
                    10 => render_number(*x, "0.00%"),
                    _ => general(*x),
                },
            })
        }
    }
}

fn typed(c: &Cell, b: &Book) -> Value {
    match c {
        Cell::Text(s) => Value::text(s.clone()),
        Cell::Bool(x) => Value::Bool(*x),
        Cell::Err => Value::Null,
        Cell::Num(x, xf) if b.is_date(*xf) => {
            let (days, secs) = serial_parts(*x, b.date1904);
            Value::DateTime(crate::lib_date::mk(days, secs))
        }
        Cell::Num(x, _) => Value::Num(*x),
    }
}

fn kind(c: &Cell, b: &Book) -> u8 {
    match c {
        Cell::Text(s) if s.is_empty() => 9,
        Cell::Text(_) => 0,
        Cell::Bool(_) => 1,
        Cell::Err => 9,
        Cell::Num(_, xf) => {
            if b.is_date(*xf) {
                3
            } else {
                2
            }
        }
    }
}

fn sheet_table(g: &BTreeMap<(usize, usize), Cell>, b: &Book, headers: bool) -> Value {
    let cells: Vec<(&(usize, usize), &Cell)> = g.iter().filter(|(_, c)| kind(c, b) != 9).collect();
    if cells.is_empty() {
        return make_table(vec![], false);
    }
    let (r0, r1) = (cells.iter().map(|x| x.0 .0).min().unwrap(), cells.iter().map(|x| x.0 .0).max().unwrap());
    let (c0, c1) = (cells.iter().map(|x| x.0 .1).min().unwrap(), cells.iter().map(|x| x.0 .1).max().unwrap());
    let get = |r: usize, c: usize| g.get(&(r, c)).filter(|x| kind(x, b) != 9);
    // column type: one kind for every non-empty cell below the header, otherwise text
    let first_data = r0 + headers as usize;
    let col_kind: Vec<Option<u8>> = (c0..=c1)
        .map(|c| {
            let mut k: Option<u8> = None;
            for r in first_data..=r1 {
                if let Some(x) = get(r, c) {
                    let this = kind(x, b);
                    match k {
                        None => k = Some(this),
                        Some(p) if p == this => {}
                        _ => return Some(0),
                    }
                }
            }
            k
        })
        .collect();
    let rows: Vec<Vec<Value>> = (r0..=r1)
        .map(|r| {
            (c0..=c1)
                .map(|c| match get(r, c) {
                    None => Value::Null,
                    Some(x) if headers && r == r0 => shown(x, b),
                    Some(x) => {
                        if col_kind[c - c0].map_or(true, |k| k == 0) {
                            shown(x, b)
                        } else {
                            typed(x, b)
                        }
                    }
                })
                .collect()
        })
        .collect();
    let t = make_table(rows, headers);
    // the Access engine types numbers as Double
    match t {
        Value::Table(rc) => {
            let mut tb = (*rc).clone();
            for ty_ in tb.types.iter_mut() {
                if matches!(ty_, ty::Ty::P("number")) {
                    *ty_ = ty::prim("Double").unwrap();
                }
            }
            Value::Table(Rc::new(tb))
        }
        o => o,
    }
}

pub fn workbook(bin: &[u8], use_headers: bool) -> R<Value> {
    let d = workbook_stream(bin)?;
    let b = parse_book(&d)?;
    let mut rows = vec![];
    for (name, _, off) in &b.sheets {
        let g = read_sheet(&d, &b, *off);
        rows.push(vec![Value::text(name.clone()), sheet_table(&g, &b, use_headers)]);
    }
    // the Access engine lists the sheets alphabetically
    rows.sort_by(|x, y| x[0].as_text().unwrap_or("").to_lowercase().cmp(&y[0].as_text().unwrap_or("").to_lowercase()));
    let mut t = Table::new(vec!["Name".into(), "Data".into()], rows);
    t.types = vec![ty::prim("text").unwrap(), ty::prim("table").unwrap()];
    Ok(Value::Table(Rc::new(t)))
}
