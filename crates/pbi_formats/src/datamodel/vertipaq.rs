//! Almacen columnar de VertiPaq: `.idfmeta`, `.idf` (RLE + bit-packing hibrido) y `.dictionary`.
//! Procedencia: campos y ordenes medidos sobre los archivos de 6 muestras de Microsoft y contrastados con la salida de
//! pbixray 0.15.5 (MIT) y con MS-XLDM (especificacion publica de Microsoft); ver notes/37, seccion 5.

use super::DmError;

pub const XM_DATA_ID_NULL: i64 = 2;
pub const XM_FIRST_DATA_ID: i64 = 3;
/// Limites de seguridad.
pub const MAX_ROWS: u64 = 400_000_000;
pub const MAX_SEGMENTS: u64 = 1_000_000;

pub(crate) struct Rd<'a> {
    pub b: &'a [u8],
    pub p: usize,
}
impl<'a> Rd<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Rd { b, p: 0 }
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DmError> {
        let e = self.p.checked_add(n).ok_or_else(|| DmError::Format("desbordamiento".into()))?;
        let s = self.b.get(self.p..e).ok_or_else(|| DmError::Format("fin de datos inesperado".into()))?;
        self.p = e;
        Ok(s)
    }
    pub fn u8(&mut self) -> Result<u8, DmError> {
        Ok(self.take(1)?[0])
    }
    pub fn u32(&mut self) -> Result<u32, DmError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn i32(&mut self) -> Result<i32, DmError> {
        Ok(self.u32()? as i32)
    }
    pub fn u64(&mut self) -> Result<u64, DmError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub fn expect(&mut self, tag: &[u8]) -> Result<(), DmError> {
        if self.take(tag.len())? == tag {
            Ok(())
        } else {
            Err(DmError::Format(format!("marca esperada {:?}", String::from_utf8_lossy(tag))))
        }
    }
    pub fn left(&self) -> usize {
        self.b.len() - self.p
    }
}

/// Metadatos de un segmento (una entrada `<1:CS` de `.idfmeta`).
#[derive(Debug, Clone, Default)]
pub struct SegMeta {
    pub records: u64,
    pub first_run_value: u32,
    pub min_data_id: u32,
    pub has_nulls: bool,
    /// Valores en el sub-segmento bit-packed (0 si no hay).
    pub count_bit_packed: u64,
    pub bit_width: u32,
}

fn bit_width_of(c: u32) -> u32 {
    match c {
        703031..=703040 => c - 703030,
        703042 => 12,
        703046 => 16,
        703051 => 21,
        703062 => 32,
        _ => 0,
    }
}

pub fn parse_idfmeta(b: &[u8]) -> Result<Vec<SegMeta>, DmError> {
    let mut r = Rd::new(b);
    r.expect(b"<1:CP\0")?;
    let n = r.u64()?;
    if n > MAX_SEGMENTS {
        return Err(DmError::Limit("demasiados segmentos"));
    }
    let mut out = Vec::new();
    for _ in 0..n {
        r.expect(b"<1:CS\0")?;
        let records = r.u64()?;
        let _base_id = r.u64()?;
        let cc = r.u32()?;
        let sub_cc = r.u32()?;
        if cc == 703066 {
            r.take(8 + 8 + 8 + 1)?; // bookmark_bits, storage_alloc_size, storage_used_size, needs_resizing
        }
        let first_run_value = r.u32()?;
        r.expect(b"<1:SS\0")?;
        let _distinct = r.u64()?;
        let min_data_id = r.u32()?;
        let _max = r.u32()?;
        let _orig_min = r.u32()?;
        let _sort = r.u64()?;
        let _rows = r.u64()?;
        let has_nulls = r.u8()? != 0;
        let _runs = r.u64()?;
        let _others = r.u64()?;
        r.expect(b"SS:1>\0")?;
        let has_sub = r.u8()? != 0;
        let mut count_bit_packed = 0;
        if has_sub {
            r.expect(b"<1:CS\0")?;
            count_bit_packed = r.u64()?;
            let _base = r.u64()?;
            if r.u8()? != 0 {
                return Err(DmError::Format("subsegmento anidado".into()));
            }
            r.expect(b"CS:1>\0")?;
        }
        r.expect(b"CS:1>\0")?;
        let bit_width = if cc == 703066 { bit_width_of(sub_cc) } else { bit_width_of(cc) };
        out.push(SegMeta { records, first_run_value, min_data_id, has_nulls, count_bit_packed, bit_width });
    }
    r.expect(b"CP:1>\0")?;
    Ok(out)
}

/// Un segmento de `.idf`: entradas (valor, repeticiones) y palabras bit-packed.
#[derive(Debug, Clone, Default)]
pub struct IdfSegment {
    pub entries: Vec<(u32, u32)>,
    pub packed: Vec<u64>,
}

pub fn parse_idf(b: &[u8]) -> Result<Vec<IdfSegment>, DmError> {
    let mut r = Rd::new(b);
    let mut out = Vec::new();
    while r.left() > 0 {
        if out.len() as u64 >= MAX_SEGMENTS {
            return Err(DmError::Limit("demasiados segmentos"));
        }
        let n = r.u64()? as usize;
        if n.checked_mul(8).map_or(true, |x| x > r.left()) {
            return Err(DmError::Format("idf: entradas fuera de rango".into()));
        }
        let mut entries = Vec::with_capacity(n);
        for _ in 0..n {
            entries.push((r.u32()?, r.u32()?));
        }
        let m = r.u64()? as usize;
        if m.checked_mul(8).map_or(true, |x| x > r.left()) {
            return Err(DmError::Format("idf: palabras fuera de rango".into()));
        }
        let packed = r.take(m * 8)?.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect();
        out.push(IdfSegment { entries, packed });
    }
    Ok(out)
}

/// Descodifica un segmento a ids de datos. `base` es el id base ya resuelto (2 si el segmento tiene nulos, si no min_data_id).
pub fn decode_segment(seg: &IdfSegment, m: &SegMeta, base: i64) -> Result<Vec<i64>, DmError> {
    decode_segment_max(seg, m, base, MAX_ROWS)
}

/// Como `decode_segment`, con un tope de filas del llamador (presupuesto comun de celdas): todo se comprueba ANTES de reservar.
pub fn decode_segment_max(seg: &IdfSegment, m: &SegMeta, base: i64, max_rows: u64) -> Result<Vec<i64>, DmError> {
    let max_rows = max_rows.min(MAX_ROWS);
    let cap = m.records;
    if cap > max_rows {
        return Err(DmError::Limit("demasiadas filas en un segmento"));
    }
    // repeticiones efectivas por entrada, recortadas a `records`
    let mut acc = 0u64;
    let mut per = Vec::with_capacity(seg.entries.len());
    for &(_, rep) in &seg.entries {
        let mut rv = rep as u64;
        if cap != 0 && acc >= cap {
            per.push(0);
            continue;
        }
        if cap != 0 && acc + rv > cap {
            rv = cap - acc;
        }
        per.push(rv);
        acc += rv;
    }
    if acc > max_rows {
        return Err(DmError::Limit("demasiadas filas en un segmento"));
    }
    let mut packed: Vec<i64> = Vec::new();
    if m.count_bit_packed > 0 && m.bit_width > 0 {
        if m.bit_width > 32 {
            return Err(DmError::Format("ancho de bits no soportado".into()));
        }
        if seg.packed.len() == 1 && seg.packed[0] == 0 {
            if m.count_bit_packed > max_rows {
                return Err(DmError::Limit("demasiadas filas en un segmento"));
            }
            packed = vec![base; m.count_bit_packed as usize];
        } else {
            let bw = m.bit_width as u64;
            let per_word = 64 / bw;
            let mask = (1u64 << bw) - 1;
            if (seg.packed.len() as u64).saturating_mul(per_word) > max_rows.saturating_add(per_word) {
                return Err(DmError::Limit("demasiadas filas en un segmento"));
            }
            packed.reserve(seg.packed.len() * per_word as usize);
            for &w in &seg.packed {
                for i in 0..per_word {
                    packed.push(((w >> (i * bw)) & mask) as i64 + base);
                }
            }
        }
    }
    let mut out = Vec::with_capacity(acc as usize);
    let mut off = 0usize;
    for (&(dv, _), &cnt) in seg.entries.iter().zip(&per) {
        if cnt == 0 {
            continue;
        }
        let cnt = cnt as usize;
        if dv as u64 + off as u64 == 0xFFFF_FFFF {
            let s = packed.get(off..off + cnt).ok_or_else(|| DmError::Format("idf: bit-packed fuera de rango".into()))?;
            out.extend_from_slice(s);
            off += cnt;
        } else {
            out.extend(std::iter::repeat(dv as i64).take(cnt));
        }
    }
    Ok(out)
}

/// Diccionario ya descodificado, indexado por (id - XM_FIRST_DATA_ID).
#[derive(Debug, Clone)]
pub enum Dict {
    Long(Vec<i64>),
    Real(Vec<f64>),
    Str(Vec<String>),
}
impl Dict {
    pub fn len(&self) -> usize {
        match self {
            Dict::Long(v) => v.len(),
            Dict::Real(v) => v.len(),
            Dict::Str(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub fn parse_dictionary(b: &[u8]) -> Result<Dict, DmError> {
    let mut r = Rd::new(b);
    let ty = r.i32()?;
    for _ in 0..6 {
        r.i32()?; // HashInfo: 6 enteros
    }
    match ty {
        0 | 1 => {
            let n = r.u64()? as usize;
            let es = r.u32()?;
            if n.checked_mul(es as usize).map_or(true, |x| x > r.left()) {
                return Err(DmError::Format("diccionario numerico fuera de rango".into()));
            }
            match (ty, es) {
                (0, 4) => Ok(Dict::Long((0..n).map(|_| r.i32().map(|v| v as i64)).collect::<Result<_, _>>()?)),
                (0, 8) => Ok(Dict::Long((0..n).map(|_| r.u64().map(|v| v as i64)).collect::<Result<_, _>>()?)),
                (1, 8) => Ok(Dict::Real((0..n).map(|_| r.u64().map(f64::from_bits)).collect::<Result<_, _>>()?)),
                (1, 4) => Ok(Dict::Real((0..n).map(|_| r.i32().map(|v| v as f64)).collect::<Result<_, _>>()?)),
                _ => Err(DmError::Format(format!("diccionario numerico: tipo {ty} tamano {es}"))),
            }
        }
        2 => {
            let _string_count = r.u64()?;
            let _compressed = r.u8()?;
            let _longest = r.u64()?;
            let pages = r.u64()?;
            if pages > 100_000_000 {
                return Err(DmError::Limit("demasiadas paginas de diccionario"));
            }
            // Cada pagina: o cadenas UTF-16 terminadas en NUL, o un bloque Huffman cuyas cadenas se localizan con el vector
            // de manejadores (desplazamiento en bits, pagina) que va detras de todas las paginas.
            enum Pg {
                Plain(Vec<String>),
                Huff { total_bits: u32, table: HuffTable, buf: Vec<u8>, general: bool, charset: u8 },
            }
            let mut pgs: Vec<Pg> = Vec::new();
            for _ in 0..pages {
                let _mask = r.u64()?;
                let _nulls = r.u8()?;
                let _start = r.u64()?;
                let _count = r.u64()?;
                let compressed = r.u8()?;
                r.expect(&[0xDD, 0xCC, 0xBB, 0xAA])?;
                if compressed != 0 {
                    let total_bits = r.u32()?;
                    let class = r.u32()?;
                    let len = r.u64()? as usize;
                    // 703121 = Huffman con juego de caracteres de un byte (medido, charset 0 = Latin-1);
                    // 703122 = Huffman general sobre bytes UTF-16LE (sin byte de juego de caracteres; descrito por pbixray).
                    let general = match class {
                        703121 => false,
                        703122 => true,
                        _ => return Err(DmError::Unsupported("pagina Huffman de clase desconocida (sin muestra)")),
                    };
                    // clase 703121: byte de juego de caracteres. 0 = Latin-1; otro valor c = el simbolo s es la unidad UTF-16 `s | c << 8`
                    // (porte de pbixray `_decode_compressed_page` + xmhuffman `charset_mode='single'`, MIT, Igor Cotruta; ver notes/54).
                    let charset = if general { 0 } else { r.u8()? };
                    let _decode_bits = r.u32()?;
                    let enc = r.take(128)?;
                    let _buf64 = r.u64()?;
                    let buf = r.take(len)?.to_vec();
                    r.expect(&[0xCD, 0xAB, 0xCD, 0xAB])?;
                    pgs.push(Pg::Huff { total_bits, table: HuffTable::from_nibbles(enc)?, buf, general, charset });
                    continue;
                }
                let _remaining = r.u64()?;
                let used = r.u64()? as usize;
                let alloc = r.u64()? as usize;
                let nbytes = used.checked_mul(2).ok_or_else(|| DmError::Format("desbordamiento".into()))?;
                if nbytes > alloc {
                    return Err(DmError::Format("pagina de diccionario inconsistente".into()));
                }
                let raw = r.take(nbytes)?;
                r.take(alloc - nbytes)?;
                r.expect(&[0xCD, 0xAB, 0xCD, 0xAB])?;
                let u: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                // cadenas terminadas en NUL; el ultimo fragmento vacio no es una cadena
                let mut v = Vec::new();
                let mut start = 0;
                for (i, &c) in u.iter().enumerate() {
                    if c == 0 {
                        v.push(String::from_utf16_lossy(&u[start..i]));
                        start = i + 1;
                    }
                }
                pgs.push(Pg::Plain(v));
            }
            // vector de manejadores
            let nh = r.u64()? as usize;
            r.expect(&[8, 0, 0, 0])?;
            if nh.checked_mul(8).map_or(true, |x| x > r.left()) {
                return Err(DmError::Format("manejadores fuera de rango".into()));
            }
            let mut handles: Vec<Vec<u32>> = vec![Vec::new(); pgs.len()];
            for _ in 0..nh {
                let off = r.u32()?;
                let pid = r.u32()? as usize;
                if let Some(h) = handles.get_mut(pid) {
                    h.push(off);
                }
            }
            let mut strings = Vec::new();
            for (i, pg) in pgs.iter().enumerate() {
                match pg {
                    Pg::Plain(v) => strings.extend(v.iter().cloned()),
                    Pg::Huff { total_bits, table, buf, general, charset } => {
                        let offs = &handles[i];
                        for (k, &a) in offs.iter().enumerate() {
                            let b = offs.get(k + 1).copied().unwrap_or(*total_bits);
                            let bytes = table.decode(buf, a, b)?;
                            if *general {
                                let u: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                                strings.push(String::from_utf16_lossy(&u));
                            } else if *charset != 0 {
                                let u: Vec<u16> = bytes.iter().map(|&c| c as u16 | (*charset as u16) << 8).collect();
                                strings.push(String::from_utf16_lossy(&u));
                            } else {
                                strings.push(bytes.iter().map(|&c| c as char).collect());
                            }
                        }
                    }
                }
            }
            Ok(Dict::Str(strings))
        }
        t => Err(DmError::Format(format!("tipo de diccionario {t}"))),
    }
}

/// Tabla Huffman canonica de una pagina de diccionario. `encode_array` = 128 bytes con 256 longitudes de codigo de 4 bits
/// (nibble bajo primero, simbolo = byte). Codigos canonicos por (longitud, simbolo). El flujo se lee en unidades de
/// 16 bits little-endian, bit mas significativo primero. Medido: 300 cadenas de una muestra, 0 diferencias frente a pbixray.
pub struct HuffTable {
    /// por longitud 1..=15: (primer codigo, indice del primer simbolo, cantidad)
    first: [(u32, u32, u32); 16],
    syms: Vec<u8>,
}
impl HuffTable {
    pub fn from_nibbles(enc: &[u8]) -> Result<HuffTable, DmError> {
        if enc.len() != 128 {
            return Err(DmError::Format("encode_array debe medir 128 bytes".into()));
        }
        let mut lens = [0u8; 256];
        for (i, &b) in enc.iter().enumerate() {
            lens[2 * i] = b & 15;
            lens[2 * i + 1] = b >> 4;
        }
        let mut syms = Vec::new();
        let mut first = [(0u32, 0u32, 0u32); 16];
        let mut code = 0u32;
        for l in 1..16usize {
            code <<= 1;
            let start = syms.len() as u32;
            first[l] = (code, start, 0);
            for s in 0..256usize {
                if lens[s] as usize == l {
                    syms.push(s as u8);
                    code += 1;
                }
            }
            first[l].2 = syms.len() as u32 - start;
            if code > (1u32 << l) {
                return Err(DmError::Format("tabla Huffman sobresuscrita".into()));
            }
        }
        Ok(HuffTable { first, syms })
    }

    fn bit(buf: &[u8], i: u64) -> Option<u32> {
        let unit = (i / 16) as usize * 2;
        let k = (i % 16) as usize;
        // unidad little-endian de 16 bits: los bits 15..8 viven en el byte unit+1
        let byte = if k < 8 { *buf.get(unit + 1)? } else { *buf.get(unit)? };
        Some(((byte >> (7 - (k % 8))) & 1) as u32)
    }

    pub fn decode(&self, buf: &[u8], from: u32, to: u32) -> Result<Vec<u8>, DmError> {
        let (mut pos, end) = (from as u64, to as u64);
        if end < pos || end > buf.len() as u64 * 8 + 16 {
            return Err(DmError::Format("rango de bits Huffman invalido".into()));
        }
        let mut out = Vec::new();
        let (mut cur, mut l) = (0u32, 0usize);
        while pos < end {
            cur = (cur << 1) | Self::bit(buf, pos).ok_or_else(|| DmError::Format("Huffman fuera de rango".into()))?;
            l += 1;
            pos += 1;
            let (fc, idx, n) = self.first[l];
            if cur >= fc && cur - fc < n {
                out.push(self.syms[(idx + cur - fc) as usize]);
                cur = 0;
                l = 0;
            } else if l >= 15 {
                return Err(DmError::Format("codigo Huffman invalido".into()));
            }
            if out.len() > 1 << 24 {
                return Err(DmError::Limit("cadena demasiado larga"));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Diccionario de cadenas con una pagina Huffman de `class`; `charset` solo existe en la clase 703121 (byte de juego de caracteres).
    /// Dos simbolos con codigos de 1 bit (canonicos por simbolo: el menor = 0).
    fn dict_with_page(class: u32, charset: Option<u8>, syms: [u8; 2], strings: &[&[u8]]) -> Vec<u8> {
        let mut enc = [0u8; 128];
        for s in syms {
            enc[(s / 2) as usize] |= 1 << (4 * (s % 2));
        }
        let code = |b: u8| if b == syms[0] { 0u8 } else { 1 };
        let (mut bits, mut offs): (Vec<u8>, Vec<u32>) = (vec![], vec![]);
        for st in strings {
            offs.push(bits.len() as u32);
            bits.extend(st.iter().map(|&b| code(b)));
        }
        let total = bits.len() as u32;
        let mut buf = vec![0u8; (bits.len() + 15) / 16 * 2];
        for (i, &b) in bits.iter().enumerate() {
            if b != 0 {
                // unidades de 16 bits little-endian, bit mas significativo primero
                let (unit, k) = (i / 16 * 2, i % 16);
                if k < 8 {
                    buf[unit + 1] |= 1 << (7 - k)
                } else {
                    buf[unit] |= 1 << (7 - (k - 8))
                }
            }
        }
        let mut d = Vec::new();
        d.extend_from_slice(&2i32.to_le_bytes());
        for _ in 0..6 {
            d.extend_from_slice(&0i32.to_le_bytes());
        }
        d.extend_from_slice(&(strings.len() as u64).to_le_bytes()); // string_count
        d.push(1); // comprimido
        d.extend_from_slice(&8u64.to_le_bytes()); // longest
        d.extend_from_slice(&1u64.to_le_bytes()); // paginas
        d.extend_from_slice(&0u64.to_le_bytes()); // mask
        d.push(0); // nulls
        d.extend_from_slice(&0u64.to_le_bytes()); // start
        d.extend_from_slice(&(strings.len() as u64).to_le_bytes()); // count
        d.push(1); // page_compressed
        d.extend_from_slice(&[0xDD, 0xCC, 0xBB, 0xAA]);
        d.extend_from_slice(&total.to_le_bytes());
        d.extend_from_slice(&class.to_le_bytes());
        d.extend_from_slice(&(buf.len() as u64).to_le_bytes());
        if let Some(c) = charset {
            d.push(c);
        }
        d.extend_from_slice(&0u32.to_le_bytes()); // decode bits
        d.extend_from_slice(&enc);
        d.extend_from_slice(&(buf.len() as u64).to_le_bytes());
        d.extend_from_slice(&buf);
        d.extend_from_slice(&[0xCD, 0xAB, 0xCD, 0xAB]);
        d.extend_from_slice(&(strings.len() as u64).to_le_bytes()); // manejadores
        d.extend_from_slice(&[8, 0, 0, 0]);
        for o in offs {
            d.extend_from_slice(&o.to_le_bytes());
            d.extend_from_slice(&0u32.to_le_bytes());
        }
        d
    }

    #[test]
    fn huffman_con_juego_de_caracteres_distinto_de_cero() {
        // juego 4: el simbolo s es la unidad UTF-16 `s | 4 << 8` (0x30 -> U+0430, 0x31 -> U+0431, cirilico)
        let d = dict_with_page(703121, Some(4), [0x30, 0x31], &[&[0x30, 0x31, 0x30], &[0x31, 0x31]]);
        match parse_dictionary(&d).unwrap() {
            Dict::Str(v) => assert_eq!(v, vec!["\u{430}\u{431}\u{430}".to_string(), "\u{431}\u{431}".to_string()]),
            _ => panic!("se esperaba un diccionario de cadenas"),
        }
        // juego 0 = Latin-1 (comportamiento previo)
        let d = dict_with_page(703121, Some(0), [0x30, 0x31], &[&[0x30, 0x31]]);
        assert!(matches!(parse_dictionary(&d).unwrap(), Dict::Str(v) if v == vec!["01".to_string()]));
        // clase general 703122: bytes UTF-16LE (0x41 0x00 -> "A")
        let d = dict_with_page(703122, None, [0x00, 0x41], &[&[0x41, 0x00]]);
        assert!(matches!(parse_dictionary(&d).unwrap(), Dict::Str(v) if v == vec!["A".to_string()]));
        // clase desconocida: error, no panico
        let d = dict_with_page(703199, None, [0x30, 0x31], &[&[0x30]]);
        assert!(parse_dictionary(&d).is_err());
    }
}
