//! BinaryFormat.* (binary parsers as first-class functions) and Binary.Compress/Decompress.

use crate::eval::apply;
use crate::value::*;
use std::io::{Read, Write};
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "BinaryFormat.Byte", "BinaryFormat.SignedInteger16", "BinaryFormat.SignedInteger32", "BinaryFormat.SignedInteger64", "BinaryFormat.UnsignedInteger16", "BinaryFormat.UnsignedInteger32", "BinaryFormat.UnsignedInteger64",
    "BinaryFormat.Single", "BinaryFormat.Double", "BinaryFormat.Decimal", "BinaryFormat.7BitEncodedUnsignedInteger", "BinaryFormat.7BitEncodedSignedInteger", "BinaryFormat.Binary", "BinaryFormat.Null", "BinaryFormat.Record",
    "BinaryFormat.List", "BinaryFormat.Text", "BinaryFormat.Transform", "BinaryFormat.Length", "BinaryFormat.Choice", "BinaryFormat.ByteOrder", "BinaryFormat.Group",
];

/// A parser: (data, big endian) -> (value, bytes consumed).
pub type Fmt = Rc<dyn Fn(&[u8], bool) -> R<(Value, usize)>>;

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).map(|v| v.strip()).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn short() -> MError {
    MError::new("Expression.Error", "There weren't enough bytes available to complete the operation.")
}

fn fmt_val(f: Fmt) -> Value {
    Value::Func(Func::Format(f))
}

fn as_fmt(v: &Value) -> R<Fmt> {
    match v.strip() {
        Value::Func(Func::Format(f)) => Ok(f.clone()),
        o => err("Expression.Error", format!("We cannot convert the value {} to type Function.", o.show())),
    }
}

/// Run a binary format on a binary value (what calling the format as a function does).
pub fn run_format(f: &Fmt, args: &[Value]) -> R<Value> {
    match args.first().map(|v| v.strip()) {
        Some(Value::Binary(b)) => Ok(f(b, true)?.0),
        Some(o) => err("Expression.Error", format!("We cannot convert a value of type {} to type Binary.", o.type_name())),
        None => err("Expression.Error", "Invalid number of arguments."),
    }
}

fn int_fmt(width: usize, signed: bool) -> Fmt {
    Rc::new(move |d, big| {
        if d.len() < width {
            return Err(short());
        }
        let mut buf = [0u8; 8];
        let src = &d[..width];
        if big {
            for (i, b) in src.iter().rev().enumerate() {
                buf[i] = *b;
            }
        } else {
            buf[..width].copy_from_slice(src);
        }
        let u = u64::from_le_bytes(buf);
        let v = if signed {
            let shift = 64 - 8 * width as u32;
            (((u << shift) as i64) >> shift) as f64
        } else {
            u as f64
        };
        Ok((Value::Num(v), width))
    })
}

fn len_of(v: &Value, d: &[u8], big: bool) -> R<(usize, usize)> {
    match v.strip() {
        Value::Num(n) => Ok((*n as usize, 0)),
        Value::Func(Func::Format(f)) => {
            let (x, used) = f(d, big)?;
            Ok((x.as_num()? as usize, used))
        }
        o => err("Expression.Error", format!("We cannot convert the value {} to type Number.", o.show())),
    }
}

fn decode_text(b: &[u8], enc: u32) -> String {
    crate::encoding::decode(b, Some(enc)).unwrap_or_else(|_| String::from_utf8_lossy(b).into_owned())
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    Ok(match name {
        "BinaryFormat.Byte" => fmt_val(int_fmt(1, false)),
        "BinaryFormat.SignedInteger16" => fmt_val(int_fmt(2, true)),
        "BinaryFormat.SignedInteger32" => fmt_val(int_fmt(4, true)),
        "BinaryFormat.SignedInteger64" => fmt_val(int_fmt(8, true)),
        "BinaryFormat.UnsignedInteger16" => fmt_val(int_fmt(2, false)),
        "BinaryFormat.UnsignedInteger32" => fmt_val(int_fmt(4, false)),
        "BinaryFormat.UnsignedInteger64" => fmt_val(int_fmt(8, false)),
        "BinaryFormat.Single" => fmt_val(Rc::new(|d, big| {
            if d.len() < 4 {
                return Err(short());
            }
            let mut b = [d[0], d[1], d[2], d[3]];
            if big {
                b.reverse();
            }
            Ok((Value::Num(f32::from_le_bytes(b) as f64), 4))
        })),
        "BinaryFormat.Double" => fmt_val(Rc::new(|d, big| {
            if d.len() < 8 {
                return Err(short());
            }
            let mut b = [0u8; 8];
            b.copy_from_slice(&d[..8]);
            if big {
                b.reverse();
            }
            Ok((Value::Num(f64::from_le_bytes(b)), 8))
        })),
        "BinaryFormat.Decimal" => fmt_val(Rc::new(|d, big| {
            if d.len() < 16 {
                return Err(short());
            }
            let mut b = [0u8; 16];
            b.copy_from_slice(&d[..16]);
            if big {
                b.reverse();
            }
            let w = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            let flags = w(0);
            let mant = (w(12) as u128) << 64 | (w(8) as u128) << 32 | w(4) as u128;
            let scale = (flags >> 16) & 0xFF;
            let v = mant as f64 / 10f64.powi(scale as i32);
            Ok((Value::Num(if flags >> 31 == 1 { -v } else { v }), 16))
        })),
        "BinaryFormat.7BitEncodedUnsignedInteger" | "BinaryFormat.7BitEncodedSignedInteger" => {
            let signed = name.ends_with("SignedInteger");
            fmt_val(Rc::new(move |d, _| {
                let (mut v, mut shift, mut n) = (0u64, 0u32, 0usize);
                loop {
                    let b = *d.get(n).ok_or_else(short)?;
                    n += 1;
                    if shift < 64 {
                        v |= ((b & 0x7F) as u64) << shift;
                    }
                    shift += 7;
                    if b & 0x80 == 0 {
                        break;
                    }
                    if n >= 10 {
                        return err("Expression.Error", "Invalid 7-bit encoded integer.");
                    }
                }
                let x = if signed { if n <= 5 { v as u32 as i32 as f64 } else { v as i64 as f64 } } else { v as f64 };
                Ok((Value::Num(x), n))
            }))
        }
        "BinaryFormat.Binary" => {
            let len = a.first().cloned();
            fmt_val(Rc::new(move |d, big| {
                let (n, used) = match &len {
                    Some(v) if !matches!(v.strip(), Value::Null) => {
                        let (n, used) = len_of(v, d, big)?;
                        (n, used)
                    }
                    _ => (d.len(), 0),
                };
                if d.len() < used + n {
                    return Err(short());
                }
                Ok((Value::Binary(Rc::new(d[used..used + n].to_vec())), used + n))
            }))
        }
        "BinaryFormat.Null" => fmt_val(Rc::new(|_, _| Ok((Value::Null, 0)))),
        "BinaryFormat.Record" => {
            let Value::Record(fields) = arg(a, 0)? else { return err("Expression.Error", "We cannot convert the value to type Record.") };
            let fs: Vec<(String, Fmt)> = fields
                .iter()
                .map(|(k, v)| {
                    Ok((k.clone(), match v.strip() {
                        Value::Func(Func::Format(f)) => f.clone(),
                        c => {
                            let c = c.clone();
                            Rc::new(move |_: &[u8], _: bool| Ok((c.clone(), 0usize))) as Fmt
                        }
                    }))
                })
                .collect::<R<_>>()?;
            fmt_val(Rc::new(move |d, big| {
                let mut out = vec![];
                let mut pos = 0;
                for (k, f) in &fs {
                    let (v, n) = f(&d[pos..], big)?;
                    pos += n;
                    out.push((k.clone(), v));
                }
                Ok((Value::record(out), pos))
            }))
        }
        "BinaryFormat.List" => {
            let item = as_fmt(arg(a, 0)?)?;
            let cond = a.get(1).cloned();
            fmt_val(Rc::new(move |d, big| {
                let mut out = vec![];
                let mut pos = 0;
                match cond.as_ref().map(|c| c.strip()) {
                    Some(Value::Num(n)) => {
                        for _ in 0..*n as usize {
                            let (v, k) = item(&d[pos..], big)?;
                            pos += k;
                            out.push(v);
                        }
                    }
                    Some(f @ Value::Func(_)) => loop {
                        if pos >= d.len() {
                            break;
                        }
                        let (v, k) = item(&d[pos..], big)?;
                        pos += k;
                        let go = apply(f, &[v.clone()])?.as_bool()?;
                        out.push(v);
                        if !go {
                            break;
                        }
                    },
                    _ => {
                        while pos < d.len() {
                            let (v, k) = item(&d[pos..], big)?;
                            if k == 0 {
                                break;
                            }
                            pos += k;
                            out.push(v);
                        }
                    }
                }
                Ok((Value::list(out), pos))
            }))
        }
        "BinaryFormat.Text" => {
            let len = arg(a, 0)?.clone();
            let enc = match a.get(1).map(|v| v.strip()) {
                Some(Value::Num(n)) => *n as u32,
                _ => 65001,
            };
            fmt_val(Rc::new(move |d, big| {
                let (n, used) = len_of(&len, d, big)?;
                if d.len() < used + n {
                    return Err(short());
                }
                Ok((Value::text(decode_text(&d[used..used + n], enc)), used + n))
            }))
        }
        "BinaryFormat.Transform" => {
            let (f, g) = (as_fmt(arg(a, 0)?)?, arg(a, 1)?.clone());
            fmt_val(Rc::new(move |d, big| {
                let (v, n) = f(d, big)?;
                Ok((apply(&g, &[v])?, n))
            }))
        }
        "BinaryFormat.Length" => {
            let (f, len) = (as_fmt(arg(a, 0)?)?, arg(a, 1)?.clone());
            fmt_val(Rc::new(move |d, big| {
                let (n, used) = len_of(&len, d, big)?;
                if d.len() < used + n {
                    return Err(short());
                }
                let (v, _) = f(&d[used..used + n], big)?;
                Ok((v, used + n))
            }))
        }
        "BinaryFormat.Choice" => {
            let (sel, g) = (as_fmt(arg(a, 0)?)?, arg(a, 1)?.clone());
            fmt_val(Rc::new(move |d, big| {
                let (s, n) = sel(d, big)?;
                let f = as_fmt(&apply(&g, &[s])?)?;
                let (v, m) = f(&d[n..], big)?;
                Ok((v, n + m))
            }))
        }
        "BinaryFormat.ByteOrder" => {
            let f = as_fmt(arg(a, 0)?)?;
            let big = arg(a, 1)?.as_num()? == 1.0;
            fmt_val(Rc::new(move |d, _| f(d, big)))
        }
        "BinaryFormat.Group" => {
            let sel = as_fmt(arg(a, 0)?)?;
            let specs: Vec<Vec<Value>> = arg(a, 1)?.as_list()?.iter().map(|s| s.as_list().map(|l| l.to_vec())).collect::<R<_>>()?;
            let extra = a.get(2).cloned();
            fmt_val(Rc::new(move |d, big| {
                let mut slots: Vec<Vec<Value>> = vec![vec![]; specs.len()];
                let mut pos = 0;
                while pos < d.len() {
                    let (id, n) = sel(&d[pos..], big)?;
                    let at = specs.iter().position(|s| s[0] == id);
                    match at {
                        Some(i) => {
                            let occ = specs[i].get(2).map_or(1.0, |o| o.as_num().unwrap_or(1.0));
                            if occ != 2.0 && !slots[i].is_empty() {
                                break;
                            }
                            let f = as_fmt(&specs[i][1])?;
                            let (v, m) = f(&d[pos + n..], big)?;
                            pos += n + m;
                            slots[i].push(v);
                        }
                        None => match &extra {
                            Some(g) => {
                                let f = as_fmt(&apply(g, &[id])?)?;
                                let (_, m) = f(&d[pos + n..], big)?;
                                pos += n + m;
                            }
                            None => break,
                        },
                    }
                }
                let mut out = vec![];
                for (i, s) in specs.iter().enumerate() {
                    let occ = s.get(2).map_or(1.0, |o| o.as_num().unwrap_or(1.0));
                    let default = s.get(3).cloned();
                    let mut v = match occ as u8 {
                        2 => {
                            if slots[i].is_empty() && default.is_some() {
                                default.clone().unwrap()
                            } else {
                                Value::list(slots[i].clone())
                            }
                        }
                        0 => slots[i].first().cloned().or(default.clone()).unwrap_or(Value::Null),
                        _ => match slots[i].first() {
                            Some(v) => v.clone(),
                            None => return err("Expression.Error", "A required binary group is missing."),
                        },
                    };
                    if let Some(t) = s.get(4) {
                        v = apply(t, &[v])?;
                    }
                    out.push(v);
                }
                Ok((Value::list(out), pos))
            }))
        }
        _ => return err("Expression.Error", format!("{name} is not implemented")),
    })
}

/// Binary.Compress / Binary.Decompress with Compression.GZip (0) or Compression.Deflate (1).
pub fn compress(name: &str, a: &[Value]) -> R<Value> {
    let data = match arg(a, 0)? {
        Value::Binary(b) => b.as_ref().clone(),
        o => return err("Expression.Error", format!("We cannot convert a value of type {} to type Binary.", o.type_name())),
    };
    let kind = arg(a, 1)?.as_num()?;
    let io = |e: std::io::Error| MError::new("Expression.Error", e.to_string());
    let mut out = vec![];
    if name == "Binary.Compress" {
        match kind as i32 {
            0 => {
                let mut e = flate2::write::GzEncoder::new(&mut out, flate2::Compression::default());
                e.write_all(&data).map_err(io)?;
                e.finish().map_err(io)?;
            }
            1 => {
                let mut e = flate2::write::DeflateEncoder::new(&mut out, flate2::Compression::default());
                e.write_all(&data).map_err(io)?;
                e.finish().map_err(io)?;
            }
            _ => return err("Expression.Error", "Unsupported compression type."),
        }
    } else {
        match kind as i32 {
            0 => {
                flate2::read::GzDecoder::new(&data[..]).take(crate::lib_data::MAX_FILE + 1).read_to_end(&mut out).map_err(|e| MError::new("Expression.Error", e.to_string()))?;
            }
            1 => {
                flate2::read::DeflateDecoder::new(&data[..]).take(crate::lib_data::MAX_FILE + 1).read_to_end(&mut out).map_err(|e| MError::new("Expression.Error", e.to_string()))?;
            }
            _ => return err("Expression.Error", "Unsupported compression type."),
        }
        if out.len() as u64 > crate::lib_data::MAX_FILE {
            return err("Expression.Error", "The decompressed data is larger than 512 MiB; it was stopped to protect memory.");
        }
    }
    Ok(Value::Binary(Rc::new(out)))
}
