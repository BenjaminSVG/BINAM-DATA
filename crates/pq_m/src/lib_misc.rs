//! Small library pieces: Uri.*, Guid, Lines.ToBinary, Binary.* helpers, Value.* introspection stubs, extra constants.

use crate::eval::apply;
use crate::ty::{self, Ty};
use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "Expression.Constant", "Expression.Identifier",
    "Occurrence.Optional", "Occurrence.Required", "Occurrence.Repeating", "TextEncoding.Unicode", "TextEncoding.BigEndianUnicode", "Guid.From", "Text.NewGuid", "Lines.ToBinary", "Text.InferNumberType", "Uri.EscapeDataString", "Uri.BuildQueryString",
    "Uri.Combine", "Uri.Parts", "Function.IsDataSource", "Function.InvokeAfter", "Function.InvokeWithErrorContext", "Value.VersionIdentity", "Value.Lineage", "Value.Traits", "Value.Expression", "Value.Optimize",
    "Value.Alternates", "Binary.Combine", "Binary.Split", "Binary.ToList", "Binary.View", "Binary.ViewFunction", "Binary.ViewError", "Binary.InferContentType", "Binary.Compress",
    "Binary.Decompress", "Number.Random", "Number.RandomBetween", "List.Random", "Table.View", "Table.ViewFunction", "Table.ViewError", "Table.ConformToPageReader", "List.ConformToPageReader", "Table.ReplaceRelationshipIdentity",
];

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).map(|v| v.strip()).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn bytes(v: &Value) -> R<Vec<u8>> {
    match v.strip() {
        Value::Binary(b) => Ok(b.as_ref().clone()),
        o => err("Expression.Error", format!("We cannot convert a value of type {} to type Binary.", o.type_name())),
    }
}

pub fn pct_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn split_uri(u: &str) -> (Option<String>, Option<String>, String, Option<String>, Option<String>) {
    // scheme, authority, path, query, fragment
    let (rest, frag) = match u.split_once('#') {
        Some((a, f)) => (a, Some(f.to_string())),
        None => (u, None),
    };
    let (rest, query) = match rest.split_once('?') {
        Some((a, q)) => (a, Some(q.to_string())),
        None => (rest, None),
    };
    let (scheme, rest) = match rest.split_once("://") {
        Some((s, r)) if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) => (Some(s.to_string()), r),
        _ => (None, rest),
    };
    if scheme.is_some() {
        let (auth, path) = match rest.find('/') {
            Some(p) => (&rest[..p], &rest[p..]),
            None => (rest, ""),
        };
        return (scheme, Some(auth.to_string()), path.to_string(), query, frag);
    }
    (None, None, rest.to_string(), query, frag)
}

fn resolve(base_path: &str, rel: &str) -> String {
    let merged = if rel.starts_with('/') {
        rel.to_string()
    } else {
        let dir = &base_path[..base_path.rfind('/').map_or(0, |i| i + 1)];
        format!("{}{}", if dir.is_empty() { "/" } else { dir }, rel)
    };
    let mut out: Vec<&str> = vec![];
    for part in merged.split('/').skip(1) {
        match part {
            "." => {}
            ".." => {
                out.pop();
            }
            p => out.push(p),
        }
    }
    format!("/{}", out.join("/"))
}

fn kdef(name: &str, v: Value) -> (String, Value) {
    (name.to_string(), v)
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    match name {
        "Expression.Constant" => {
            let v = arg(a, 0)?;
            let n = crate::value::fmt_num;
            Ok(Value::text(match v {
                Value::Null => "null".to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Num(x) => n(*x),
                Value::Text(s) => format!("\"{}\"", s.replace('"', "\"\"")),
                Value::Date(_) => v.show(),
                Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_) => {
                    let iso = crate::lib_date::iso(v);
                    let num = |s: &str| s.trim_start_matches('0').to_string().chars().next().map_or("0".to_string(), |_| s.trim_start_matches('0').to_string());
                    let _ = num;
                    let (d, t) = iso.split_once('T').map_or(("", iso.as_str()), |(d, t)| (d, t));
                    let ymd: Vec<String> = if d.is_empty() { vec![] } else { d.split('-').map(|x| x.parse::<i64>().unwrap_or(0).to_string()).collect() };
                    let (tpart, zone) = match t.find(['+', 'Z']).or_else(|| t.rfind('-')) {
                        Some(p) if matches!(v, Value::DateTimeZone(..)) => (&t[..p], Some(&t[p..])),
                        _ => (t, None),
                    };
                    let hms: Vec<String> = tpart.split(':').map(|x| if x.contains('.') { x.trim_start_matches('0').to_string() } else { x.parse::<i64>().unwrap_or(0).to_string() }).map(|x| if x.starts_with('.') { format!("0{x}") } else { x }).collect();
                    let mut all: Vec<String> = ymd;
                    all.extend(hms);
                    if let Some(z) = zone {
                        let (sg, zz) = if z == "Z" { (1, "00:00".to_string()) } else { (if z.starts_with('-') { -1 } else { 1 }, z[1..].to_string()) };
                        let (zh, zm) = zz.split_once(':').unwrap_or((&zz, "0"));
                        all.push((sg * zh.parse::<i64>().unwrap_or(0)).to_string());
                        all.push((sg * zm.parse::<i64>().unwrap_or(0)).to_string());
                    }
                    format!("#{}({})", v.type_name(), all.join(", "))
                }
                Value::Duration(s) => {
                    let neg = *s < 0.0;
                    let s = s.abs();
                    let (d, r) = ((s / 86400.0).floor(), s % 86400.0);
                    let (h, r) = ((r / 3600.0).floor(), r % 3600.0);
                    let (m, sec) = ((r / 60.0).floor(), r % 60.0);
                    let sg = if neg { "-" } else { "" };
                    format!("#duration({sg}{}, {sg}{}, {sg}{}, {sg}{})", n(d), n(h), n(m), n(sec))
                }
                o => return err("Expression.Error", format!("Expected a constant value. {} is not a constant.", match o { Value::List(_) => "List", Value::Record(_) => "Record", Value::Table(_) => "Table", Value::Func(_) => "Function", Value::Binary(_) => "Binary", _ => "Value" })),
            }))
        }
        "Expression.Identifier" => {
            let s = arg(a, 0)?.as_text()?;
            const KW: &[&str] = &["and", "as", "each", "else", "error", "false", "if", "in", "is", "let", "meta", "not", "null", "or", "otherwise", "section", "shared", "then", "true", "try", "type", "#binary", "#date", "#datetime", "#datetimezone", "#duration", "#infinity", "#nan", "#sections", "#shared", "#table", "#time"];
            let ok_seg = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_') && !p.chars().next().unwrap().is_ascii_digit();
            let ok = s.split('.').all(ok_seg) && !KW.contains(&s);
            Ok(Value::text(if ok { s.to_string() } else { format!("#\"{}\"", s.replace('"', "\"\"")) }))
        }
        "Occurrence.Optional" => Ok(Value::Num(0.0)),
        "Occurrence.Required" => Ok(Value::Num(1.0)),
        "Occurrence.Repeating" => Ok(Value::Num(2.0)),
        "TextEncoding.Unicode" => Ok(Value::Num(1200.0)),
        "TextEncoding.BigEndianUnicode" => Ok(Value::Num(1201.0)),
        "Guid.From" | "Text.NewGuid" => {
            if name == "Text.NewGuid" {
                let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
                let mut x = (t as u64) ^ 0x9E37_79B9_7F4A_7C15;
                let mut hex = String::new();
                for _ in 0..32 {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    hex.push(char::from_digit((x % 16) as u32, 16).unwrap());
                }
                return Ok(Value::text(format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])));
            }
            let s = arg(a, 0)?.as_text()?;
            let t = s.trim().trim_matches(|c| c == '{' || c == '}' || c == '(' || c == ')');
            let hex: String = t.chars().filter(|c| *c != '-').collect();
            let dashes_ok = !t.contains('-') || (t.len() == 36 && t.matches('-').count() == 4);
            if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) || !dashes_ok {
                return err("DataFormat.Error", "We couldn't convert to Guid.");
            }
            let h = hex.to_lowercase();
            Ok(Value::text(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])))
        }
        "Lines.ToBinary" => {
            let lines = arg(a, 0)?.as_list()?;
            let sep = match a.get(1).map(|v| v.strip()) {
                Some(Value::Text(s)) => s.clone(),
                _ => "\r\n".to_string(),
            };
            let enc = match a.get(2).map(|v| v.strip()) {
                Some(Value::Num(n)) => *n as u32,
                _ => 65001,
            };
            if let Some(x @ (Value::Num(_) | Value::Text(_))) = a.get(3).map(|v| v.strip()) {
                return err("Expression.Error", format!("We cannot convert the value {} to type Logical.", x.show()));
            }
            let bom = matches!(a.get(3).map(|v| v.strip()), Some(Value::Bool(true)));
            let mut text = String::new();
            for l in lines.iter() {
                text.push_str(l.as_text()?);
                text.push_str(&sep);
            }
            let out = crate::encoding::encode(&text, Some(enc), bom)?;
            Ok(Value::Binary(Rc::new(out)))
        }
        "Text.InferNumberType" => {
            // the narrowest number type the engine would give the text (oracle/m/14_inferencia_tipos.txt)
            let s = arg(a, 0)?.as_text()?.trim();
            let c = crate::culture::arg(a.get(1).and_then(|v| v.as_text().ok()));
            let Some(n) = crate::culture::parse_number_ext(s, c) else {
                return err("DataFormat.Error", format!("We couldn't match \"{s}\" to any known number pattern."));
            };
            let int = n.v.fract() == 0.0 && (n.v.abs() < 9.2e18 || s.trim_start_matches(['+', '-']).parse::<i64>().is_ok());
            let t = if n.pct {
                "Percentage"
            } else if n.cur {
                "Currency"
            } else if !int {
                "Double"
            } else if n.v >= -128.0 && n.v <= 127.0 {
                "Int8"
            } else if n.v >= -32768.0 && n.v <= 32767.0 {
                "Int16"
            } else if n.v >= -2147483648.0 && n.v <= 2147483647.0 {
                "Int32"
            } else {
                "Int64"
            };
            Ok(Value::Type(Rc::new(Ty::P(t))))
        }
        "Uri.EscapeDataString" => Ok(Value::text(pct_encode(arg(a, 0)?.as_text()?))),
        "Uri.BuildQueryString" => {
            let Value::Record(r) = arg(a, 0)? else { return err("Expression.Error", "We cannot convert the value to type Record.") };
            let mut parts = vec![];
            for (k, v) in r.iter() {
                let vs = match v.strip() {
                    Value::Text(s) => s.clone(),
                    o => return err("Expression.Error", format!("We cannot convert the value {} to type Text.", o.show())),
                };
                parts.push(format!("{}={}", pct_encode(k), pct_encode(&vs)));
            }
            Ok(Value::text(parts.join("&")))
        }
        "Uri.Combine" => {
            let (base, rel) = (arg(a, 0)?.as_text()?, arg(a, 1)?.as_text()?);
            if rel.contains("://") {
                return err("DataFormat.Error", "A relative URI cannot be created because the 'uriString' parameter represents an absolute URI.");
            }
            let (scheme, auth, path, _, _) = split_uri(base);
            let (Some(s), Some(au)) = (scheme, auth) else { return err("DataFormat.Error", "Invalid base URI.") };
            let (rp, rq) = match rel.split_once('?') {
                Some((p, q)) => (p, Some(q)),
                None => (rel, None),
            };
            let p = resolve(if path.is_empty() { "/" } else { &path }, rp);
            Ok(Value::text(format!("{s}://{au}{p}{}", rq.map(|q| format!("?{q}")).unwrap_or_default())))
        }
        "Uri.Parts" => {
            let u = arg(a, 0)?.as_text()?;
            let (scheme, auth, path, query, frag) = if u.contains("://") {
                split_uri(u)
            } else {
                let (s, au, p, q, f) = split_uri(&format!("http://{u}"));
                (s, au, p, q, f)
            };
            let scheme = scheme.unwrap_or_else(|| "http".into());
            let auth = auth.unwrap_or_default();
            let (userinfo, hostport) = match auth.rsplit_once('@') {
                Some((u, h)) => (Some(u.to_string()), h.to_string()),
                None => (None, auth.clone()),
            };
            let (user, pw) = match &userinfo {
                Some(ui) => match ui.split_once(':') {
                    Some((u, p)) => (u.to_string(), p.to_string()),
                    None => (ui.clone(), String::new()),
                },
                None => (String::new(), String::new()),
            };
            let (host, port) = match hostport.rsplit_once(':') {
                Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => (h.to_string(), p.parse::<f64>().unwrap_or(0.0)),
                _ => (
                    hostport.clone(),
                    match scheme.as_str() {
                        "https" => 443.0,
                        "ftp" => 21.0,
                        _ => 80.0,
                    },
                ),
            };
            let q: Vec<(String, Value)> = query
                .unwrap_or_default()
                .split('&')
                .filter(|p| !p.is_empty())
                .map(|p| match p.split_once('=') {
                    Some((k, v)) => (pct_decode(&k.replace('+', " ")), Value::text(pct_decode(&v.replace('+', " ")))),
                    None => (pct_decode(p), Value::text("")),
                })
                .collect();
            Ok(Value::record(vec![
                kdef("Scheme", Value::text(scheme)),
                kdef("Host", Value::text(host)),
                kdef("Port", Value::Num(port)),
                kdef("Path", Value::text(if path.is_empty() { "/".to_string() } else { path })),
                kdef("Query", Value::record(q)),
                kdef("Fragment", Value::text(frag.unwrap_or_default())),
                kdef("UserName", Value::text(user)),
                kdef("Password", Value::text(pw)),
            ]))
        }
        "Function.IsDataSource" => Ok(Value::Bool(false)),
        "Function.InvokeAfter" | "Function.InvokeWithErrorContext" => apply(arg(a, 0)?, &[]),
        "Value.VersionIdentity" => Ok(Value::Null),
        "Value.Lineage" => Ok(Value::record(vec![kdef("Name", Value::text("")), kdef("Value", Value::Null), kdef("To", Value::list(vec![]))])),
        "Value.Traits" => Ok(Value::list(vec![])),
        "Value.Optimize" => Ok(a[0].clone()),
        "Value.Expression" => {
            let v = arg(a, 0)?;
            Ok(Value::record(vec![kdef("Kind", Value::text("Constant")), kdef("Value", v.clone())]))
        }
        "Value.Alternates" => err("Expression.Error", "The function does not support invocation."),
        "Table.View" | "Table.ViewFunction" | "Table.ViewError" | "Table.ConformToPageReader" | "List.ConformToPageReader" | "Table.ReplaceRelationshipIdentity" | "Binary.ViewFunction" | "Binary.ViewError" => Ok(a.first().cloned().unwrap_or(Value::Null)),
        "Binary.Combine" => {
            let mut out = vec![];
            for b in arg(a, 0)?.as_list()?.iter() {
                out.extend(bytes(b)?);
            }
            Ok(Value::Binary(Rc::new(out)))
        }
        "Binary.Split" => {
            let b = bytes(arg(a, 0)?)?;
            let n = arg(a, 1)?.as_num()? as usize;
            if n == 0 {
                return err("Expression.Error", "The page size must be greater than zero.");
            }
            Ok(Value::list(b.chunks(n).map(|c| Value::Binary(Rc::new(c.to_vec()))).collect()))
        }
        "Binary.ToList" => Ok(Value::list(bytes(arg(a, 0)?)?.into_iter().map(|b| Value::Num(b as f64)).collect())),
        "Binary.View" => {
            let h = arg(a, 1)?;
            let gs = match h {
                Value::Record(r) => r.iter().find(|(k, _)| k == "GetStream").map(|x| x.1.clone()),
                _ => None,
            };
            match gs {
                Some(f) => apply(&f, &[]),
                None => Ok(Value::Binary(Rc::new(vec![]))),
            }
        }
        "Binary.InferContentType" => {
            let b = bytes(arg(a, 0)?)?;
            let text_like = std::str::from_utf8(&b).is_ok();
            let (ct, delim) = if b.starts_with(b"{") || b.starts_with(b"[") { ("application/json", Value::Null) } else if text_like { ("text/csv", Value::text(",")) } else { ("application/octet-stream", Value::Null) };
            Ok(Value::record(vec![kdef("Content.Type", Value::text(ct)), kdef("Csv.PotentialDelimiter", delim), kdef("Csv.PotentialEncoding", Value::Num(65001.0)), kdef("Csv.PotentialQuoteStyle", Value::Num(1.0))]))
        }
        "Binary.Compress" | "Binary.Decompress" => crate::lib_binfmt::compress(name, a),
        "Number.Random" | "Number.RandomBetween" | "List.Random" => {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1) as u64;
            let mut x = t ^ 0x2545_F491_4F6C_DD1D;
            let mut next = move || {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 11) as f64 / (1u64 << 53) as f64
            };
            match name {
                "Number.Random" => Ok(Value::Num(next())),
                "Number.RandomBetween" => {
                    let (lo, hi) = (arg(a, 0)?.as_num()?, arg(a, 1)?.as_num()?);
                    Ok(Value::Num(lo + next() * (hi - lo)))
                }
                _ => {
                    crate::lib_data::cap_items(arg(a, 0)?.as_num()? as usize as u128)?;
                    Ok(Value::list((0..arg(a, 0)?.as_num()? as usize).map(|_| Value::Num(next())).collect()))
                }
            }
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}

#[allow(dead_code)]
fn _unused(_: &Ty) {
    let _ = ty::any();
}
