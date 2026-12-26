//! Text encodings as the engine exposes them (code page numbers). Behavior measured against the real engine
//! (oracle/m/15_encodings.txt): invalid code pages raise Expression.Error, unmappable characters become '?', the
//! single-byte encoders apply best-fit mapping for 1252/28591/28605 (tables in encoding_tables.rs), Unicode BOMs are
//! stripped and checked on decoding, UTF-32 is written with a BOM. Multi-byte East Asian pages and UTF-7 are not covered.
use crate::encoding_tables::{BEST_FIT_EXC, BEST_FIT_PAGES, CP1252, L1, L9, SBCS};
use crate::value::{err, MError, Value, R};

fn bad() -> MError {
    MError::new("Expression.Error", "The text encoding is not valid.")
}

/// Code page of an optional argument: absent/null -> None; non-integers are rejected like the engine does.
pub fn code_of(v: Option<&Value>) -> R<Option<u32>> {
    match v.map(|v| v.strip()) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Num(n)) => {
            if n.fract() != 0.0 || n.abs() > 2147483647.0 {
                return err("Expression.Error", "The number is out of range of a 32-bit integer value.");
            }
            if *n < 0.0 {
                return Err(bad());
            }
            Ok(Some(*n as u32))
        }
        Some(o) => err("Expression.Error", format!("We cannot convert the value {} to type Number.", o.show())),
    }
}

fn sbcs(cp: u32) -> Option<&'static [u16; 256]> {
    let cp = if cp == 0 { 1252 } else { cp };
    SBCS.iter().find(|t| t.0 == cp).map(|t| &t.1)
}

fn check(cp: u32) -> R<()> {
    if matches!(cp, 28591 | 20127 | 65001 | 1200 | 1201 | 12000 | 12001) || sbcs(cp).is_some() {
        Ok(())
    } else if (1..=99999).contains(&cp) && cp != 20 {
        err("Expression.Error", format!("The text encoding {cp} is not supported by this build."))
    } else {
        Err(bad())
    }
}

fn single(u: u16, table: &[(u16, u8)]) -> u8 {
    if u < 0x80 {
        return u as u8;
    }
    table.binary_search_by_key(&u, |p| p.0).map(|i| table[i].1).unwrap_or(b'?')
}

/// Encode text. `bom` writes the preamble of UTF-8/16 (UTF-32 always carries it).
pub fn encode(s: &str, cp: Option<u32>, bom: bool) -> R<Vec<u8>> {
    let cp = cp.unwrap_or(65001);
    check(cp)?;
    let utf16 = |be: bool| -> Vec<u8> {
        let mut out = vec![];
        if bom {
            out.extend(if be { [0xFE, 0xFF] } else { [0xFF, 0xFE] });
        }
        out.extend(s.encode_utf16().flat_map(|u| if be { u.to_be_bytes() } else { u.to_le_bytes() }));
        out
    };
    let utf32 = |be: bool| -> Vec<u8> {
        let mut out: Vec<u8> = if be { vec![0, 0, 0xFE, 0xFF] } else { vec![0xFF, 0xFE, 0, 0] };
        for c in s.chars() {
            out.extend(if be { (c as u32).to_be_bytes() } else { (c as u32).to_le_bytes() });
        }
        out
    };
    Ok(match cp {
        65001 => {
            let mut out = if bom { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
            out.extend(s.as_bytes());
            out
        }
        1200 => utf16(false),
        1201 => utf16(true),
        12000 => utf32(false),
        12001 => utf32(true),
        20127 => s.encode_utf16().map(|u| if u < 0x80 { u as u8 } else { b'?' }).collect(),
        28591 => s.encode_utf16().map(|u| single(u, L1)).collect(),
        _ => {
            let cp = if cp == 0 { 1252 } else { cp };
            let t = sbcs(cp).unwrap();
            let best: Option<&[(u16, u8)]> = match cp {
                1252 => Some(CP1252),
                28605 => Some(L9),
                _ => None,
            };
            let q = t.iter().position(|&u| u == b'?' as u16).unwrap_or(0x3F) as u8;
            s.encode_utf16()
                .map(|u| match best {
                    Some(tb) => single(u, tb),
                    None => t
                        .iter()
                        .position(|&x| x == u)
                        .or_else(|| BEST_FIT_EXC.iter().find(|e| e.0 == cp && e.1 == u).map(|e| e.2 as usize))
                        .or_else(|| if BEST_FIT_PAGES.contains(&cp) { base_letter(u).and_then(|b| t.iter().position(|&x| x == b as u16)) } else { None })
                        .map_or(q, |i| i as u8),
                })
                .collect()
        }
    })
}

/// ASCII letter the .NET best-fit encoders fall back to for accented Latin-1 letters.
fn base_letter(u: u16) -> Option<u8> {
    const FROM: &str = "ÀÁÂÃÄÅÇÈÉÊËÌÍÎÏÑÒÓÔÕÖØÙÚÛÜÝàáâãäåçèéêëìíîïñòóôõöøùúûüýÿ";
    const TO: &[u8] = b"AAAAAACEEEEIIIINOOOOOOUUUUYaaaaaaceeeeiiiinoooooouuuuyy";
    char::from_u32(u as u32).and_then(|c| FROM.chars().position(|f| f == c)).map(|i| TO[i])
}

fn utf16_of(b: &[u8], be: bool) -> String {
    let u: Vec<u16> = b.chunks(2).filter(|c| c.len() == 2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
    let mut s = String::from_utf16_lossy(&u);
    if b.len() % 2 == 1 {
        s.push('\u{fffd}');
    }
    s
}

fn utf32_of(b: &[u8], be: bool) -> String {
    let mut s: String = b.chunks(4).filter(|c| c.len() == 4).map(|c| char::from_u32(if be { u32::from_be_bytes([c[0], c[1], c[2], c[3]]) } else { u32::from_le_bytes([c[0], c[1], c[2], c[3]]) }).unwrap_or('\u{fffd}')).collect();
    if b.len() % 4 != 0 {
        s.push('\u{fffd}');
    }
    s
}

/// UTF-8 with U+FFFD for invalid input, split the way .NET does (an encoded surrogate ED A0..BF counts as one unit).
pub fn utf8_lossy(b: &[u8]) -> String {
    let mut out = String::new();
    let mut rest = b;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let v = e.valid_up_to();
                out.push_str(std::str::from_utf8(&rest[..v]).unwrap());
                out.push('\u{fffd}');
                match e.error_len() {
                    None => return out,
                    Some(n) => {
                        let mut skip = v + n;
                        if rest[v] == 0xED && matches!(rest.get(v + 1), Some(0xA0..=0xBF)) {
                            skip += 1;
                        }
                        rest = &rest[skip.min(rest.len())..];
                    }
                }
            }
        }
    }
}

/// Which Unicode BOM the data starts with: 8, 16 (LE), 17 (BE).
fn bom_of(b: &[u8]) -> Option<(u8, usize)> {
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        Some((8, 3))
    } else if b.starts_with(&[0xFF, 0xFE]) {
        Some((16, 2))
    } else if b.starts_with(&[0xFE, 0xFF]) {
        Some((17, 2))
    } else {
        None
    }
}

/// Decode bytes. No code page: UTF-8 unless a Unicode BOM says otherwise (the BOM is dropped).
pub fn decode(b: &[u8], cp: Option<u32>) -> R<String> {
    let Some(cp) = cp else {
        return Ok(match bom_of(b) {
            Some((8, n)) => utf8_lossy(&b[n..]),
            Some((16, n)) => utf16_of(&b[n..], false),
            Some((_, n)) => utf16_of(&b[n..], true),
            None => utf8_lossy(b),
        });
    };
    check(cp)?;
    let mut body = b;
    if matches!(cp, 65001 | 1200 | 1201) {
        if let Some((k, n)) = bom_of(b) {
            let want = match cp {
                65001 => 8,
                1200 => 16,
                _ => 17,
            };
            if k != want {
                return err("DataFormat.Error", "The Unicode byte order marks did not match the specified encoding.");
            }
            body = &b[n..];
        }
    }
    Ok(match cp {
        65001 => utf8_lossy(body),
        1200 => utf16_of(body, false),
        1201 => utf16_of(body, true),
        12000 => utf32_of(body, false),
        12001 => utf32_of(body, true),
        20127 => body.iter().map(|&c| if c < 0x80 { c as char } else { '?' }).collect(),
        28591 => body.iter().map(|&c| c as char).collect(),
        _ => {
            let t = sbcs(cp).unwrap();
            body.iter().map(|&c| char::from_u32(t[c as usize] as u32).unwrap_or('\u{fffd}')).collect()
        }
    })
}
