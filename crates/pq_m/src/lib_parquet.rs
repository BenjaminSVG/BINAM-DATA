//! Parquet.Document: a minimal Parquet reader written from the public Apache Parquet format specification (Thrift compact metadata,
//! data pages v1/v2, PLAIN / dictionary / RLE / delta / byte-stream-split encodings, snappy / gzip / brotli / zstd / lz4 pages).
//! Shapes and column types follow what the engine returns (oracle/m_formats.txt): ints keep their width (Int8/Int16/Int32/Int64/Byte), unsigned 32-bit
//! becomes Int64, unsigned 64-bit and decimals up to 28 digits become Decimal, wider decimals Number, TIMESTAMP(adjusted to UTC) a DateTimeZone,
//! lists become lists, structs records, maps a Key/Value table. Not supported: LZO pages, nested lists of structs (clear error).

mod brotli;
pub(crate) mod meta;

use crate::lib_date::TDAY;
use crate::ty;
use crate::value::*;
use std::io::Read;
use std::rc::Rc;

fn bad(msg: impl Into<String>) -> MError {
    MError::new("DataFormat.Error", format!("Parquet: {}", msg.into()))
}

pub fn call(a: &[Value]) -> R<Value> {
    let bytes = match a.first().map(|v| v.strip()) {
        Some(Value::Binary(b)) => b.clone(),
        Some(o) => return err("Expression.Error", format!("We cannot convert a value of type {} to type Binary.", o.type_name())),
        None => return err("Expression.Error", "Invalid number of arguments."),
    };
    if let Some(Value::Record(o)) = a.get(1).map(|v| v.strip()) {
        for (k, v) in o.iter() {
            if k != "LegacyColumnNameEncoding" {
                return err("Expression.Error", format!("This function does not support the query option \"{k}\" with value \"{}\".", v.show()));
            }
        }
    }
    read(&bytes)
}

// ---------------------------------------------------------------- thrift compact

#[derive(Debug, Clone)]
enum T {
    I(i64),
    D(f64),
    Bin(Vec<u8>),
    L(Vec<T>),
    S(Vec<(i16, T)>),
}

struct Rd<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn byte(&mut self) -> R<u8> {
        let b = *self.d.get(self.p).ok_or_else(|| bad("unexpected end of metadata"))?;
        self.p += 1;
        Ok(b)
    }
    fn varint(&mut self) -> R<u64> {
        let (mut v, mut s) = (0u64, 0);
        loop {
            let b = self.byte()?;
            v |= ((b & 0x7f) as u64) << s;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            s += 7;
            if s > 63 {
                return Err(bad("bad varint"));
            }
        }
    }
    fn zigzag(&mut self) -> R<i64> {
        let v = self.varint()?;
        Ok(((v >> 1) as i64) ^ -((v & 1) as i64))
    }
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let s = self.d.get(self.p..self.p + n).ok_or_else(|| bad("unexpected end of data"))?;
        self.p += n;
        Ok(s)
    }
    fn value(&mut self, ty: u8) -> R<T> {
        Ok(match ty {
            1 => T::I(1),
            2 => T::I(0),
            3 => T::I(self.byte()? as i8 as i64),
            4..=6 => T::I(self.zigzag()?),
            7 => T::D(f64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            8 => {
                let n = self.varint()? as usize;
                T::Bin(self.take(n)?.to_vec())
            }
            9 | 10 => {
                let h = self.byte()?;
                let n = if h >> 4 == 15 { self.varint()? as usize } else { (h >> 4) as usize };
                let et = h & 15;
                let mut v = vec![];
                for _ in 0..n {
                    v.push(if et == 1 || et == 2 { T::I((self.byte()? == 1) as i64) } else { self.value(et)? });
                }
                T::L(v)
            }
            12 => self.strukt()?,
            _ => return Err(bad("unsupported metadata type")),
        })
    }
    fn strukt(&mut self) -> R<T> {
        let (mut last, mut out) = (0i16, vec![]);
        loop {
            let b = self.byte()?;
            if b == 0 {
                return Ok(T::S(out));
            }
            let id = if b >> 4 == 0 { self.zigzag()? as i16 } else { last + (b >> 4) as i16 };
            last = id;
            let v = self.value(b & 15)?;
            out.push((id, v));
        }
    }
}

fn f(t: &T, id: i16) -> Option<&T> {
    match t {
        T::S(v) => v.iter().find(|x| x.0 == id).map(|x| &x.1),
        _ => None,
    }
}
fn fi(t: &T, id: i16) -> Option<i64> {
    match f(t, id) {
        Some(T::I(i)) => Some(*i),
        _ => None,
    }
}
fn fl(t: &T, id: i16) -> &[T] {
    match f(t, id) {
        Some(T::L(l)) => l,
        _ => &[],
    }
}
fn fs(t: &T, id: i16) -> Option<String> {
    match f(t, id) {
        Some(T::Bin(b)) => Some(String::from_utf8_lossy(b).to_string()),
        _ => None,
    }
}

// ---------------------------------------------------------------- schema

#[derive(Clone, Debug)]
struct Elem {
    name: String,
    rep: i64, // 0 required, 1 optional, 2 repeated
    nchild: usize,
    pt: i64,
    tlen: usize,
    conv: Option<i64>,
    // logical type: (kind id as in the spec union, a, b, c)
    logical: Option<(i16, i64, i64, bool)>,
    scale: i64,
    precision: i64,
}

#[derive(Debug)]
struct Node {
    e: Elem,
    kids: Vec<Node>,
    leaf: usize,
    def: u32,
    rep_lv: u32,
}

fn parse_elem(t: &T) -> Elem {
    let mut logical = None;
    if let Some(lt @ T::S(fields)) = f(t, 10) {
        if let Some((id, v)) = fields.first() {
            logical = Some(match *id {
                5 => (5, fi(v, 1).unwrap_or(0), fi(v, 2).unwrap_or(0), false), // scale, precision
                7 | 8 => {
                    let unit = match f(v, 2) {
                        Some(T::S(u)) => u.first().map_or(0, |x| x.0 as i64),
                        _ => 1,
                    };
                    (*id, unit, 0, fi(v, 1) == Some(1))
                }
                10 => (10, fi(v, 1).unwrap_or(0), 0, fi(v, 2) == Some(1)), // bit width, signed
                k => (k, 0, 0, false),
            });
        }
        let _ = lt;
    }
    Elem {
        name: fs(t, 4).unwrap_or_default(),
        rep: fi(t, 3).unwrap_or(0),
        nchild: fi(t, 5).unwrap_or(0) as usize,
        pt: fi(t, 1).unwrap_or(-1),
        tlen: fi(t, 2).unwrap_or(0) as usize,
        conv: fi(t, 6),
        logical,
        scale: fi(t, 7).unwrap_or(0),
        precision: fi(t, 8).unwrap_or(0),
    }
}

fn build_node(el: &[Elem], i: &mut usize, def: u32, rep: u32, leaves: &mut usize) -> R<Node> {
    let e = el.get(*i).ok_or_else(|| bad("bad schema"))?.clone();
    *i += 1;
    let d = def + (e.rep != 0) as u32;
    let r = rep + (e.rep == 2) as u32;
    let mut kids = vec![];
    let mut leaf = usize::MAX;
    if e.nchild == 0 {
        leaf = *leaves;
        *leaves += 1;
    } else {
        for _ in 0..e.nchild {
            kids.push(build_node(el, i, d, r, leaves)?);
        }
    }
    Ok(Node { e, kids, leaf, def: d, rep_lv: r })
}

// ---------------------------------------------------------------- decompression

fn snappy(src: &[u8], expect: usize) -> R<Vec<u8>> {
    let mut r = Rd { d: src, p: 0 };
    let n = r.varint()? as usize;
    if n != expect && expect != 0 {
        return Err(bad("snappy length mismatch"));
    }
    if n > MAX_PAGE {
        return Err(bad("page larger than the limit"));
    }
    let mut out: Vec<u8> = Vec::with_capacity(n.min(1 << 20));
    let e = || bad("corrupt snappy data");
    while out.len() < n {
        let tag = r.byte()?;
        match tag & 3 {
            0 => {
                let mut len = (tag >> 2) as usize;
                if len >= 60 {
                    let nb = len - 59;
                    len = 0;
                    for k in 0..nb {
                        len |= (r.byte()? as usize) << (8 * k);
                    }
                }
                out.extend_from_slice(r.take(len + 1)?);
            }
            k => {
                let (len, off) = match k {
                    1 => (4 + ((tag >> 2) & 7) as usize, (((tag >> 5) as usize) << 8) | r.byte()? as usize),
                    2 => (1 + (tag >> 2) as usize, u16::from_le_bytes(r.take(2)?.try_into().unwrap()) as usize),
                    _ => (1 + (tag >> 2) as usize, u32::from_le_bytes(r.take(4)?.try_into().unwrap()) as usize),
                };
                if off == 0 || off > out.len() {
                    return Err(e());
                }
                for _ in 0..len {
                    let b = out[out.len() - off];
                    out.push(b);
                }
            }
        }
    }
    Ok(out)
}

fn lz4_block(src: &[u8], expect: usize) -> R<Vec<u8>> {
    let e = || bad("corrupt lz4 data");
    let (mut p, mut out) = (0usize, Vec::with_capacity(expect.min(1 << 20)));
    while p < src.len() {
        let t = src[p];
        p += 1;
        let mut lit = (t >> 4) as usize;
        if lit == 15 {
            loop {
                let b = *src.get(p).ok_or_else(e)?;
                p += 1;
                lit += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        out.extend_from_slice(src.get(p..p + lit).ok_or_else(e)?);
        p += lit;
        if p >= src.len() {
            break;
        }
        let off = u16::from_le_bytes(src.get(p..p + 2).ok_or_else(e)?.try_into().unwrap()) as usize;
        p += 2;
        let mut ml = (t & 15) as usize;
        if ml == 15 {
            loop {
                let b = *src.get(p).ok_or_else(e)?;
                p += 1;
                ml += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        ml += 4;
        if off == 0 || off > out.len() {
            return Err(e());
        }
        for _ in 0..ml {
            let b = out[out.len() - off];
            out.push(b);
        }
    }
    Ok(out)
}

/// Largest decompressed page or run a Parquet file may declare (memory guard).
const MAX_PAGE: usize = 512 << 20;
/// Largest number of values one page, run or dictionary may declare.
const MAX_VALUES: usize = 1 << 26;

fn decompress(codec: i64, src: &[u8], size: usize) -> R<Vec<u8>> {
    if size > MAX_PAGE {
        return Err(bad("page larger than the limit"));
    }
    let r = decompress_inner(codec, src, size)?;
    if r.len() > MAX_PAGE {
        return Err(bad("page larger than the limit"));
    }
    Ok(r)
}

fn decompress_inner(codec: i64, src: &[u8], size: usize) -> R<Vec<u8>> {
    Ok(match codec {
        0 => src.to_vec(),
        1 => snappy(src, size)?,
        2 => {
            let mut o = Vec::with_capacity(size.min(1 << 20));
            flate2::read::GzDecoder::new(src).take(MAX_PAGE as u64 + 1).read_to_end(&mut o).map_err(|e| bad(format!("gzip: {e}")))?;
            o
        }
        6 => {
            let mut dec = ruzstd::decoding::StreamingDecoder::new(src).map_err(|e| bad(format!("zstd: {e}")))?;
            let mut o = Vec::with_capacity(size.min(1 << 20));
            (&mut dec).take(MAX_PAGE as u64 + 1).read_to_end(&mut o).map_err(|e| bad(format!("zstd: {e}")))?;
            o
        }
        7 => lz4_block(src, size)?,
        5 => {
            // Hadoop framing (big-endian decompressed/compressed sizes before every block) or a bare block
            let mut o = vec![];
            let mut p = 0;
            let mut ok = src.len() >= 8;
            while ok && p + 8 <= src.len() {
                let du = u32::from_be_bytes(src[p..p + 4].try_into().unwrap()) as usize;
                let cs = u32::from_be_bytes(src[p + 4..p + 8].try_into().unwrap()) as usize;
                match src.get(p + 8..p + 8 + cs).map(|b| lz4_block(b, du)) {
                    Some(Ok(b)) if b.len() == du => o.extend(b),
                    _ => ok = false,
                }
                p += 8 + cs;
            }
            if ok && o.len() == size {
                o
            } else {
                lz4_block(src, size)?
            }
        }
        4 => brotli::decompress(src, size)?,
        3 => return Err(bad("the page uses LZO compression, which is not supported")),
        c => return Err(bad(format!("unknown compression codec {c}"))),
    })
}

// ---------------------------------------------------------------- encodings

fn bit_width(max: u32) -> u32 {
    32 - max.leading_zeros()
}

/// RLE / bit-packed hybrid: `n` values of `bw` bits.
fn hybrid(d: &[u8], bw: u32, n: usize) -> R<Vec<u32>> {
    let mut r = Rd { d, p: 0 };
    if n > MAX_VALUES {
        return Err(bad("too many values"));
    }
    let mut out = Vec::with_capacity(n.min(1 << 20));
    while out.len() < n {
        if r.p >= d.len() {
            if bw == 0 {
                out.resize(n, 0);
                break;
            }
            return Err(bad("truncated RLE data"));
        }
        let h = r.varint()?;
        if h & 1 == 1 {
            let groups = (h >> 1) as usize;
            let bytes = r.take(groups.checked_mul(bw as usize).ok_or_else(|| bad("bad run"))?)?;
            let mut bitpos = 0usize;
            for _ in 0..groups * 8 {
                let mut v = 0u32;
                for b in 0..bw as usize {
                    let bit = (bytes[(bitpos + b) / 8] >> ((bitpos + b) % 8)) & 1;
                    v |= (bit as u32) << b;
                }
                bitpos += bw as usize;
                out.push(v);
            }
        } else {
            let run = (h >> 1) as usize;
            let nb = (bw as usize + 7) / 8;
            let mut v = 0u32;
            for (k, b) in r.take(nb)?.iter().enumerate() {
                v |= (*b as u32) << (8 * k);
            }
            out.extend(std::iter::repeat(v).take(run.min(n - out.len())));
        }
    }
    out.truncate(n);
    Ok(out)
}

fn delta_ints(r: &mut Rd) -> R<Vec<i64>> {
    let block = r.varint()? as usize;
    let minis = r.varint()? as usize;
    let total = r.varint()? as usize;
    let mut cur = r.zigzag()?;
    if total > MAX_VALUES {
        return Err(bad("too many values"));
    }
    let mut out = Vec::with_capacity(total.min(1 << 20));
    if total == 0 {
        return Ok(out);
    }
    out.push(cur);
    if minis == 0 || block % minis != 0 {
        return Err(bad("bad delta block"));
    }
    let per = block / minis;
    while out.len() < total {
        let min = r.zigzag()?;
        let widths: Vec<u8> = r.take(minis)?.to_vec();
        for w in widths {
            if out.len() >= total {
                break;
            }
            let bytes = r.take(per.saturating_mul(w as usize) / 8)?;
            let mut bitpos = 0usize;
            for _ in 0..per {
                if out.len() >= total {
                    break;
                }
                let mut v = 0u64;
                for b in 0..w as usize {
                    v |= (((bytes[(bitpos + b) / 8] >> ((bitpos + b) % 8)) & 1) as u64) << b;
                }
                bitpos += w as usize;
                cur = cur.wrapping_add(min).wrapping_add(v as i64);
                out.push(cur);
            }
        }
    }
    Ok(out)
}

#[derive(Clone)]
enum Raw {
    B(bool),
    I(i64),
    F(f64),
    Bytes(Vec<u8>),
}

fn plain(d: &[u8], pt: i64, tlen: usize, n: usize) -> R<Vec<Raw>> {
    let mut r = Rd { d, p: 0 };
    if n > MAX_VALUES {
        return Err(bad("too many values"));
    }
    let mut out = Vec::with_capacity(n.min(1 << 20));
    match pt {
        0 => {
            for i in 0..n {
                let b = *d.get(i / 8).ok_or_else(|| bad("truncated page"))?;
                out.push(Raw::B((b >> (i % 8)) & 1 == 1));
            }
        }
        1 => {
            for _ in 0..n {
                out.push(Raw::I(i32::from_le_bytes(r.take(4)?.try_into().unwrap()) as i64));
            }
        }
        2 => {
            for _ in 0..n {
                out.push(Raw::I(i64::from_le_bytes(r.take(8)?.try_into().unwrap())));
            }
        }
        3 => {
            for _ in 0..n {
                out.push(Raw::Bytes(r.take(12)?.to_vec()));
            }
        }
        4 => {
            for _ in 0..n {
                out.push(Raw::F(f32::from_le_bytes(r.take(4)?.try_into().unwrap()) as f64));
            }
        }
        5 => {
            for _ in 0..n {
                out.push(Raw::F(f64::from_le_bytes(r.take(8)?.try_into().unwrap())));
            }
        }
        6 => {
            for _ in 0..n {
                let l = u32::from_le_bytes(r.take(4)?.try_into().unwrap()) as usize;
                out.push(Raw::Bytes(r.take(l)?.to_vec()));
            }
        }
        7 => {
            for _ in 0..n {
                out.push(Raw::Bytes(r.take(tlen)?.to_vec()));
            }
        }
        _ => return Err(bad("unknown physical type")),
    }
    Ok(out)
}

fn encoded(d: &[u8], enc: i64, pt: i64, tlen: usize, n: usize, dict: &Option<Vec<Raw>>) -> R<Vec<Raw>> {
    match enc {
        0 => plain(d, pt, tlen, n),
        2 | 8 => {
            let dict = dict.as_ref().ok_or_else(|| bad("dictionary page missing"))?;
            let bw = *d.first().ok_or_else(|| bad("truncated page"))? as u32;
            hybrid(&d[1..], bw, n)?.into_iter().map(|i| dict.get(i as usize).cloned().ok_or_else(|| bad("dictionary index out of range"))).collect()
        }
        3 if pt == 0 => {
            let len = u32::from_le_bytes(d.get(0..4).ok_or_else(|| bad("truncated page"))?.try_into().unwrap()) as usize;
            Ok(hybrid(d.get(4..4 + len).ok_or_else(|| bad("truncated page"))?, 1, n)?.into_iter().map(|v| Raw::B(v == 1)).collect())
        }
        5 => {
            let mut r = Rd { d, p: 0 };
            let v = delta_ints(&mut r)?;
            Ok(v.into_iter().take(n).map(|x| if pt == 1 { Raw::I(x as i32 as i64) } else { Raw::I(x) }).collect())
        }
        6 | 7 => {
            let mut r = Rd { d, p: 0 };
            let mut prefix = vec![];
            if enc == 7 {
                prefix = delta_ints(&mut r)?;
            }
            let lens = delta_ints(&mut r)?;
            let mut out: Vec<Vec<u8>> = vec![];
            for (i, l) in lens.iter().enumerate().take(n) {
                let suffix = r.take(*l as usize)?;
                let mut v = vec![];
                if enc == 7 {
                    let pl = prefix[i] as usize;
                    let last: &Vec<u8> = out.last().ok_or_else(|| bad("bad delta byte array"))?;
                    v.extend_from_slice(last.get(..pl).ok_or_else(|| bad("bad delta byte array"))?);
                }
                v.extend_from_slice(suffix);
                out.push(v);
            }
            Ok(out.into_iter().map(Raw::Bytes).collect())
        }
        9 => {
            let k = match pt {
                1 | 4 => 4,
                2 | 5 => 8,
                7 => tlen,
                _ => return Err(bad("byte stream split on an unsupported type")),
            };
            let mut flat = vec![];
            for i in 0..n {
                for j in 0..k {
                    flat.push(*d.get(j * n + i).ok_or_else(|| bad("truncated page"))?);
                }
            }
            plain(&flat, pt, tlen, n)
        }
        e => Err(bad(format!("unsupported encoding {e}"))),
    }
}

// ---------------------------------------------------------------- column chunks

struct Chunk {
    rep: Vec<u32>,
    def: Vec<u32>,
    vals: Vec<Raw>,
}

fn read_chunk(file: &[u8], cm: &T, max_def: u32, max_rep: u32, pt: i64, tlen: usize) -> R<Chunk> {
    let codec = fi(cm, 4).unwrap_or(0);
    let total = fi(cm, 5).unwrap_or(0) as usize;
    let data_off = fi(cm, 9).unwrap_or(0);
    let start = match fi(cm, 11) {
        Some(d) if d > 0 && d < data_off => d,
        _ => data_off,
    } as usize;
    let mut pos = start;
    let mut dict: Option<Vec<Raw>> = None;
    let mut ch = Chunk { rep: vec![], def: vec![], vals: vec![] };
    let mut seen = 0usize;
    while seen < total {
        let mut r = Rd { d: file, p: pos };
        let h = r.strukt()?;
        let (kind, usize_, csize) = (fi(&h, 1).unwrap_or(0), fi(&h, 2).unwrap_or(0) as usize, fi(&h, 3).unwrap_or(0) as usize);
        let end = r.p.checked_add(csize).ok_or_else(|| bad("truncated column chunk"))?;
        let body = file.get(r.p..end).ok_or_else(|| bad("truncated column chunk"))?;
        pos = end;
        match kind {
            2 => {
                let dh = f(&h, 7).ok_or_else(|| bad("bad dictionary page"))?;
                let data = decompress(codec, body, usize_)?;
                dict = Some(plain(&data, pt, tlen, fi(dh, 1).unwrap_or(0) as usize)?);
            }
            0 | 3 => {
                let v2 = kind == 3;
                let dh = f(&h, if v2 { 8 } else { 5 }).ok_or_else(|| bad("bad data page"))?;
                let n = fi(dh, 1).unwrap_or(0) as usize;
                if n > MAX_VALUES {
                    return Err(bad("too many values in a page"));
                }
                let enc = fi(dh, if v2 { 4 } else { 2 }).unwrap_or(0);
                let (rep, def, vdata): (Vec<u32>, Vec<u32>, Vec<u8>);
                if v2 {
                    let (dl, rl) = (fi(dh, 5).unwrap_or(0) as usize, fi(dh, 6).unwrap_or(0) as usize);
                    let compressed = !matches!(f(dh, 7), Some(T::I(0)));
                    rep = if max_rep > 0 { hybrid(body.get(..rl).ok_or_else(|| bad("truncated page"))?, bit_width(max_rep), n)? } else { vec![0; n] };
                    def = if max_def > 0 { hybrid(body.get(rl..rl.checked_add(dl).ok_or_else(|| bad("truncated page"))?).ok_or_else(|| bad("truncated page"))?, bit_width(max_def), n)? } else { vec![0; n] };
                    let rest = body.get(rl.saturating_add(dl)..).ok_or_else(|| bad("truncated page"))?;
                    vdata = if compressed { decompress(codec, rest, usize_.saturating_sub(rl).saturating_sub(dl))? } else { rest.to_vec() };
                } else {
                    let data = decompress(codec, body, usize_)?;
                    let mut p = 0usize;
                    let mut lv = |max: u32| -> R<Vec<u32>> {
                        if max == 0 {
                            return Ok(vec![0; n]);
                        }
                        let l = u32::from_le_bytes(data.get(p..p.saturating_add(4)).ok_or_else(|| bad("truncated page"))?.try_into().unwrap()) as usize;
                        let end = p.saturating_add(4).checked_add(l).ok_or_else(|| bad("truncated page"))?;
                        let v = hybrid(data.get(p + 4..end).ok_or_else(|| bad("truncated page"))?, bit_width(max), n)?;
                        p = end;
                        Ok(v)
                    };
                    rep = lv(max_rep)?;
                    def = lv(max_def)?;
                    vdata = data.get(p..).ok_or_else(|| bad("truncated page"))?.to_vec();
                }
                let present = def.iter().filter(|d| **d == max_def).count();
                ch.vals.extend(encoded(&vdata, enc, pt, tlen, present, &dict)?);
                ch.rep.extend(rep);
                ch.def.extend(def);
                seen += n;
            }
            _ => {}
        }
    }
    Ok(ch)
}

// ---------------------------------------------------------------- logical types

#[derive(Clone, Copy, PartialEq)]
enum K {
    Bool,
    I8,
    I16,
    I32,
    I64,
    Byte,
    UInt32,
    UInt64,
    F32,
    F64,
    Text,
    Bin,
    Date,
    Time(i64),
    Ts(i64, bool),
    Int96,
    Dec(i64, bool), // scale, fits Decimal
}

fn kind_of(e: &Elem) -> R<K> {
    if let Some((id, a, b, c)) = e.logical {
        match id {
            1 | 4 | 12 => return Ok(K::Text),
            5 => return Ok(K::Dec(a, b <= 28)),
            6 => return Ok(K::Date),
            7 => return Ok(K::Time(a)),
            8 => return Ok(K::Ts(a, c)),
            10 => {
                return Ok(match (a, c) {
                    (8, true) => K::I8,
                    (16, true) => K::I16,
                    (8, false) => K::Byte,
                    (16, false) => K::I32,
                    (32, true) => K::I32,
                    (32, false) => K::UInt32,
                    (64, true) => K::I64,
                    _ => K::UInt64,
                })
            }
            15 => return Err(bad("Metadata contains Thrift LogicalType that is not recognized")),
            _ => {}
        }
    }
    if let Some(c) = e.conv {
        match c {
            0 | 4 | 19 => return Ok(K::Text),
            5 => return Ok(K::Dec(e.scale, e.precision <= 28)),
            6 => return Ok(K::Date),
            7 => return Ok(K::Time(1)),
            8 => return Ok(K::Time(2)),
            9 => return Ok(K::Ts(1, true)),
            10 => return Ok(K::Ts(2, true)),
            11 => return Ok(K::Byte),
            12 => return Ok(K::I32),
            13 => return Ok(K::UInt32),
            14 => return Ok(K::UInt64),
            15 => return Ok(K::I8),
            16 => return Ok(K::I16),
            17 => return Ok(K::I32),
            18 => return Ok(K::I64),
            _ => {}
        }
    }
    Ok(match e.pt {
        0 => K::Bool,
        1 => K::I32,
        2 => K::I64,
        3 => K::Int96,
        4 => K::F32,
        5 => K::F64,
        6 => K::Bin,
        _ => K::Bin,
    })
}

fn kind_ty(k: K) -> ty::Ty {
    ty::prim(match k {
        K::Bool => "logical",
        K::I8 => "Int8",
        K::I16 => "Int16",
        K::I32 => "Int32",
        K::I64 | K::UInt32 => "Int64",
        K::Byte => "Byte",
        K::UInt64 => "Decimal",
        K::F32 => "Single",
        K::F64 => "Double",
        K::Text => "text",
        K::Bin => "binary",
        K::Date => "date",
        K::Time(_) => "time",
        K::Ts(_, true) => "datetimezone",
        K::Ts(..) | K::Int96 => "datetime",
        K::Dec(_, true) => "Decimal",
        K::Dec(_, false) => "number",
    })
    .unwrap()
}

fn be_signed(b: &[u8]) -> f64 {
    let neg = b.first().map_or(false, |x| x & 0x80 != 0);
    let mut v = 0f64;
    for x in b {
        v = v * 256.0 + (if neg { !*x } else { *x }) as f64;
    }
    if neg {
        -(v + 1.0)
    } else {
        v
    }
}

fn to_value(k: K, raw: &Raw) -> R<Value> {
    let ticks_per = |unit: i64| -> i64 {
        match unit {
            1 => 10_000,
            2 => 10,
            _ => 0,
        }
    };
    Ok(match (k, raw) {
        (K::Bool, Raw::B(b)) => Value::Bool(*b),
        (K::Date, Raw::I(d)) => Value::Date(*d),
        (K::Time(u), Raw::I(t)) => Value::Time(match u {
            1 => *t as f64 / 1e3,
            2 => *t as f64 / 1e6,
            _ => *t as f64 / 1e9,
        }),
        (K::Ts(u, utc), Raw::I(t)) => {
            let tk = match u {
                3 => t.div_euclid(100),
                _ => t.saturating_mul(ticks_per(u)),
            };
            if utc {
                Value::DateTimeZone(tk, 0)
            } else {
                Value::DateTime(tk)
            }
        }
        (K::UInt32, Raw::I(i)) => Value::Num((*i as u32) as f64),
        (K::UInt64, Raw::I(i)) => Value::Num((*i as u64) as f64),
        (K::Dec(s, _), Raw::I(i)) => Value::Num(*i as f64 / 10f64.powi(s as i32)),
        (K::Dec(s, _), Raw::Bytes(b)) => Value::Num(be_signed(b) / 10f64.powi(s as i32)),
        (_, Raw::I(i)) => Value::Num(*i as f64),
        (_, Raw::F(x)) => Value::Num(*x),
        (K::Int96, Raw::Bytes(b)) => {
            let nanos = i64::from_le_bytes(b[0..8].try_into().unwrap());
            let jd = u32::from_le_bytes(b[8..12].try_into().unwrap()) as i64;
            let days = jd - 2_440_588;
            Value::DateTime(days * TDAY + nanos / 100)
        }
        (K::Text, Raw::Bytes(b)) => Value::text(String::from_utf8_lossy(b).to_string()),
        (_, Raw::Bytes(b)) => Value::Binary(Rc::new(b.clone())),
        _ => return Err(bad("value does not match the column type")),
    })
}

// ---------------------------------------------------------------- assembling

/// Cells (one per row) of a leaf with no repetition.
fn leaf_cells(n: &Node, ch: &Chunk) -> R<Vec<Value>> {
    let k = kind_of(&n.e)?;
    let mut vi = 0;
    ch.def
        .iter()
        .map(|d| {
            if *d == n.def {
                let v = to_value(k, ch.vals.get(vi).ok_or_else(|| bad("missing values"))?)?;
                vi += 1;
                Ok(v)
            } else {
                Ok(Value::Null)
            }
        })
        .collect()
}

fn first_leaf(n: &Node) -> usize {
    if n.kids.is_empty() {
        n.leaf
    } else {
        first_leaf(&n.kids[0])
    }
}

fn node_ty(n: &Node) -> R<ty::Ty> {
    let t = if n.e.nchild == 0 {
        kind_ty(kind_of(&n.e)?)
    } else if n.e.logical.map(|l| l.0) == Some(3) || n.e.conv == Some(3) {
        ty::prim("list").unwrap()
    } else if n.e.logical.map(|l| l.0) == Some(2) || matches!(n.e.conv, Some(1 | 2)) {
        ty::prim("table").unwrap()
    } else {
        ty::prim("record").unwrap()
    };
    Ok(if n.e.rep == 0 { t } else { ty::nullable(t) })
}

fn cells(n: &Node, chunks: &[Chunk]) -> R<Vec<Value>> {
    let unsupported = || bad(format!("the nested column '{}' has a layout that is not supported", n.e.name));
    if n.e.nchild == 0 {
        if n.rep_lv != 0 {
            return Err(unsupported());
        }
        return leaf_cells(n, &chunks[n.leaf]);
    }
    let is_list = n.e.logical.map(|l| l.0) == Some(3) || n.e.conv == Some(3);
    let is_map = n.e.logical.map(|l| l.0) == Some(2) || matches!(n.e.conv, Some(1 | 2));
    if is_list || is_map {
        if n.kids.len() != 1 || n.kids[0].e.rep != 2 {
            return Err(unsupported());
        }
        let rg = &n.kids[0];
        // the element(s): a leaf directly under the repeated node (2-level), or the single child of the repeated group (3-level), or key/value
        let elems: Vec<&Node> = if is_map {
            rg.kids.iter().collect()
        } else if rg.e.nchild == 0 {
            vec![rg]
        } else if rg.kids.len() == 1 {
            vec![&rg.kids[0]]
        } else {
            return Err(unsupported());
        };
        if elems.iter().any(|e| e.e.nchild != 0 || e.rep_lv != 1) || (is_map && elems.len() != 2) {
            return Err(unsupported());
        }
        let base = &chunks[elems[0].leaf];
        let kinds: Vec<K> = elems.iter().map(|e| kind_of(&e.e)).collect::<R<_>>()?;
        let mut rows: Vec<Value> = vec![];
        let mut cur: Option<Vec<Vec<Value>>> = None;
        let mut vi = vec![0usize; elems.len()];
        let flush = |cur: &mut Option<Vec<Vec<Value>>>, rows: &mut Vec<Value>| {
            if let Some(items) = cur.take() {
                rows.push(if is_map {
                    let mut t = Table::new(vec!["Key".into(), "Value".into()], items.into_iter().map(|mut it| vec![it.remove(0), it.remove(0)]).collect());
                    t.types = vec![kind_ty(kinds[0]), ty::nullable(kind_ty(kinds[1]))];
                    Value::Table(Rc::new(t))
                } else {
                    Value::list(items.into_iter().map(|mut it| it.remove(0)).collect())
                });
            }
        };
        let mut null_row = false;
        for i in 0..base.rep.len() {
            if base.rep[i] == 0 {
                flush(&mut cur, &mut rows);
                if null_row {
                    null_row = false;
                }
                let d = base.def[i];
                if d < n.def {
                    rows.push(Value::Null);
                    null_row = true;
                    continue;
                }
                cur = Some(vec![]);
                if d == n.def {
                    continue;
                }
            } else if null_row {
                continue;
            }
            if base.def[i] <= n.def {
                continue;
            }
            let mut item = vec![];
            for (j, e) in elems.iter().enumerate() {
                let ch = &chunks[e.leaf];
                if ch.def[i] == e.def {
                    item.push(to_value(kinds[j], ch.vals.get(vi[j]).ok_or_else(|| bad("missing values"))?)?);
                    vi[j] += 1;
                } else {
                    item.push(Value::Null);
                }
            }
            if let Some(c) = cur.as_mut() {
                c.push(item);
            }
        }
        flush(&mut cur, &mut rows);
        return Ok(rows);
    }
    // a plain group (struct): every field must be repetition-free
    if n.rep_lv != 0 {
        return Err(unsupported());
    }
    let kids: Vec<Vec<Value>> = n.kids.iter().map(|k| cells(k, chunks)).collect::<R<_>>()?;
    let defs = &chunks[first_leaf(n)].def;
    Ok((0..defs.len())
        .map(|i| {
            if defs[i] < n.def {
                Value::Null
            } else {
                Value::record(n.kids.iter().zip(&kids).map(|(k, c)| (k.e.name.clone(), c[i].clone())).collect())
            }
        })
        .collect())
}

fn leaves_of<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    if n.kids.is_empty() {
        out.push(n);
    }
    for k in &n.kids {
        leaves_of(k, out);
    }
}

pub fn read(file: &[u8]) -> R<Value> {
    if file.len() < 12 {
        return Err(bad(format!("Invalid: Parquet file size is {} bytes, smaller than the minimum file footer (12 bytes)", file.len())));
    }
    if &file[file.len() - 4..] != b"PAR1" || &file[..4] != b"PAR1" {
        return Err(bad("Invalid: Parquet magic bytes not found in footer. Either the file is corrupted or this is not a parquet file."));
    }
    let flen = u32::from_le_bytes(file[file.len() - 8..file.len() - 4].try_into().unwrap()) as usize;
    let fstart = (file.len() - 8).checked_sub(flen).ok_or_else(|| bad("Invalid: Parquet file footer length is larger than the file"))?;
    let meta = Rd { d: &file[fstart..file.len() - 8], p: 0 }.strukt()?;
    let elems: Vec<Elem> = fl(&meta, 2).iter().map(parse_elem).collect();
    let root = elems.first().ok_or_else(|| bad("empty schema"))?;
    let (mut i, mut nleaves) = (1usize, 0usize);
    let mut fields = vec![];
    for _ in 0..root.nchild {
        fields.push(build_node(&elems, &mut i, 0, 0, &mut nleaves)?);
    }
    let mut leaf_nodes: Vec<&Node> = vec![];
    for f_ in &fields {
        leaves_of(f_, &mut leaf_nodes);
    }
    let mut cols: Vec<Vec<Value>> = vec![vec![]; fields.len()];
    for rg in fl(&meta, 4) {
        let cc = fl(rg, 1);
        if cc.len() != nleaves {
            return Err(bad("the row group does not match the schema"));
        }
        let mut chunks = vec![];
        for (li, c) in cc.iter().enumerate() {
            let cm = f(c, 3).ok_or_else(|| bad("column chunk without metadata"))?;
            let ln = leaf_nodes[li];
            chunks.push(read_chunk(file, cm, ln.def, ln.rep_lv, ln.e.pt, ln.e.tlen)?);
        }
        for (fi_, fld) in fields.iter().enumerate() {
            cols[fi_].extend(cells(fld, &chunks)?);
        }
    }
    let nrows = cols.first().map_or(0, |c| c.len());
    if cols.iter().any(|c| c.len() != nrows) {
        return Err(bad("columns of different length"));
    }
    let rows = (0..nrows).map(|r| cols.iter().map(|c| c[r].clone()).collect()).collect();
    let mut t = Table::new(fields.iter().map(|f_| f_.e.name.clone()).collect(), rows);
    t.types = fields.iter().map(node_ty).collect::<R<_>>()?;
    Ok(Value::Table(Rc::new(t)))
}
