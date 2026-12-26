//! Descompresor XPress9 (Huffman + LZ77 con MTF) para los bloques que escribe Power BI Desktop.
//!
//! PORTE A RUST de codigo de Microsoft publicado con licencia MIT, por decision expresa del usuario (2026-12-01).
//! Origen consultado: <https://github.com/Hugoberry/xpress9-python> (commit ff81bd9f93601650243a2695d1ad5940c7fbadd0),
//! ficheros `src/Xpress9DecHuffman.c`, `src/Xpress9DecLz77.c` e `include/Xpress9Lz77Dec.i`, todos con la cabecera
//! `// Copyright (c) Microsoft Corporation. // Licensed under the MIT License.`
//!
//! ```text
//! MIT License
//!
//! Copyright (c) Microsoft Corporation.
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
//! documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
//! rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
//! persons to whom the Software is furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
//! Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
//! WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
//! COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
//! OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//! ```
//!
//! Esta version es una reescritura segura (sin `unsafe`, sin `panic`, bucles acotados por el tamano del bloque) que
//! decodifica el Huffman canonico bit a bit en vez de con las tablas de busqueda de dos niveles del original; el formato
//! es el mismo. Los bloques de un flujo comparten ventana: las coincidencias pueden apuntar a bloques anteriores.

use super::DmError;

const SHORT_ALPHABET: usize = 256 + ((24 + 4) << 4); // 704
const LONG_ALPHABET: usize = 256;
const MAX_CODE_LEN: usize = 27;
const SMALL_ALPHABET: usize = MAX_CODE_LEN + 6;
const MAX_SHORT_LENGTH: usize = 16;
const MAX_LONG_LENGTH: usize = LONG_ALPHABET - 24; // 232
/// Tamano maximo (sin comprimir) de un bloque.
pub const MAX_BLOCK: usize = 0x20_0000;

fn bad(m: &str) -> DmError {
    DmError::Format(format!("XPress9: {m}"))
}

/// Lector de bits: el primer bit es el menos significativo del primer byte.
struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    end: usize,
}

impl<'a> Bits<'a> {
    fn bit(&mut self) -> Result<u32, DmError> {
        if self.pos >= self.end {
            return Err(bad("flujo de bits agotado"));
        }
        let b = (self.d[self.pos >> 3] >> (self.pos & 7)) & 1;
        self.pos += 1;
        Ok(b as u32)
    }
    /// Lee `n` (<= 32) bits, el primero es el menos significativo del valor.
    fn load(&mut self, n: usize) -> Result<u32, DmError> {
        if n > 32 || self.pos + n > self.end {
            return Err(bad("flujo de bits agotado"));
        }
        let mut v = 0u64;
        for i in 0..n {
            let p = self.pos + i;
            v |= (((self.d[p >> 3] >> (p & 7)) & 1) as u64) << i;
        }
        self.pos += n;
        Ok(v as u32)
    }
}

/// Huffman canonico (como Deflate: longitudes cortas primero, a igual longitud por simbolo ascendente).
struct Huff {
    count: [u32; MAX_CODE_LEN + 1],
    first: [u32; MAX_CODE_LEN + 1],
    index: [u32; MAX_CODE_LEN + 1],
    symbols: Vec<u16>,
    /// Caso de un unico simbolo: (simbolo, bits que consume).
    single: Option<(u16, usize)>,
}

impl Huff {
    fn build(lengths: &[u8]) -> Result<Huff, DmError> {
        let mut count = [0u32; MAX_CODE_LEN + 1];
        let mut present = 0usize;
        let mut last = (0u16, 0usize);
        for (s, &l) in lengths.iter().enumerate() {
            if l as usize > MAX_CODE_LEN {
                return Err(bad("longitud de codigo excesiva"));
            }
            if l != 0 {
                count[l as usize] += 1;
                present += 1;
                last = (s as u16, l as usize);
            }
        }
        if present == 0 {
            return Err(bad("tabla Huffman vacia"));
        }
        if present == 1 {
            return Ok(Huff { count, first: [0; MAX_CODE_LEN + 1], index: [0; MAX_CODE_LEN + 1], symbols: Vec::new(), single: Some(last) });
        }
        // el arbol debe ser completo (cada nodo con 0 o 2 hijos)
        let mut n = 0u64;
        for l in (1..=MAX_CODE_LEN).rev() {
            n += count[l] as u64;
            if n & 1 != 0 {
                return Err(bad("arbol Huffman incompleto"));
            }
            n >>= 1;
        }
        if n != 1 {
            return Err(bad("arbol Huffman incompleto"));
        }
        let mut first = [0u32; MAX_CODE_LEN + 1];
        let mut index = [0u32; MAX_CODE_LEN + 1];
        let (mut code, mut idx) = (0u32, 0u32);
        for l in 1..=MAX_CODE_LEN {
            code = (code + if l > 1 { count[l - 1] } else { 0 }) << 1;
            first[l] = code;
            index[l] = idx;
            idx += count[l];
        }
        let mut symbols = vec![0u16; present];
        let mut next = index;
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                let k = next[l as usize] as usize;
                *symbols.get_mut(k).ok_or_else(|| bad("tabla Huffman inconsistente"))? = s as u16;
                next[l as usize] += 1;
            }
        }
        Ok(Huff { count, first, index, symbols, single: None })
    }

    fn decode(&self, br: &mut Bits) -> Result<usize, DmError> {
        if let Some((s, bits)) = self.single {
            br.load(bits)?;
            return Ok(s as usize);
        }
        let mut code = 0u32;
        for l in 1..=MAX_CODE_LEN {
            code = (code << 1) | br.bit()?;
            let c = self.count[l];
            if c != 0 && code >= self.first[l] && code - self.first[l] < c {
                let k = (self.index[l] + (code - self.first[l])) as usize;
                return self.symbols.get(k).map(|&s| s as usize).ok_or_else(|| bad("simbolo fuera de tabla"));
            }
        }
        Err(bad("codigo Huffman invalido"))
    }
}

/// Lee una tabla de longitudes de codigo (`HuffmanDecodeLengthTable` del original).
fn read_lengths(br: &mut Bits, alphabet: usize, boundary: usize) -> Result<Vec<u8>, DmError> {
    let mut t = vec![0u8; alphabet];
    let k = br.load(3)?;
    if k == 0 {
        // "almacenado": los k primeros simbolos con M bits y el resto con M+1
        let m = usize::BITS as usize - 1 - alphabet.leading_zeros() as usize;
        let kk = (1usize << (m + 1)) - alphabet;
        for (i, v) in t.iter_mut().enumerate() {
            *v = if i < kk { m as u8 } else { (m + 1) as u8 };
        }
        return Ok(t);
    }
    if k != 1 {
        return Err(bad("codificacion de tabla Huffman desconocida"));
    }
    let mut small = [0u8; SMALL_ALPHABET];
    let mut prev = 4u32;
    for v in small.iter_mut() {
        if br.bit()? == 0 {
            *v = prev as u8;
        } else {
            let mut k = br.load(3)?;
            if k >= prev {
                k += 1;
                if k > 8 {
                    return Err(bad("tabla pequena corrupta"));
                }
            }
            *v = k as u8;
            prev = k;
        }
    }
    let sh = Huff::build(&small)?;
    let mut prev = 8u8;
    let mut i = 0usize;
    while i < alphabet {
        let s = sh.decode(br)?;
        match s {
            0..=MAX_CODE_LEN => {
                t[i] = s as u8;
                i += 1;
                if s != 0 {
                    prev = s as u8;
                }
            }
            28 => {
                // FILL: ceros hasta el limite de fila
                loop {
                    t[i] = 0;
                    i += 1;
                    if (i & (boundary - 1)) == 0 || i >= alphabet {
                        break;
                    }
                }
            }
            29 => {
                // ZERO_REPT
                let k = br.load(2)? as usize;
                let mut cnt = k + 5;
                if k == 3 {
                    loop {
                        let k2 = br.load(3)? as usize;
                        cnt += k2;
                        if i + cnt > alphabet || (i ^ (i + cnt)) >= boundary {
                            return Err(bad("repeticion de ceros fuera de rango"));
                        }
                        if k2 != 7 {
                            break;
                        }
                    }
                }
                if i + cnt > alphabet || (i ^ (i + cnt)) >= boundary {
                    return Err(bad("repeticion de ceros fuera de rango"));
                }
                while i < alphabet && cnt != 0 {
                    t[i] = 0;
                    i += 1;
                    cnt -= 1;
                }
            }
            30 => {
                t[i] = prev;
                i += 1;
            }
            31 | 32 => {
                if i < boundary {
                    return Err(bad("referencia a fila previa invalida"));
                }
                let mut v = t[i - boundary] as usize;
                if s == 32 {
                    v += 1;
                }
                if v == 0 || v > MAX_CODE_LEN {
                    return Err(bad("longitud derivada invalida"));
                }
                t[i] = v as u8;
                prev = v as u8;
                i += 1;
            }
            _ => return Err(bad("simbolo de tabla invalido")),
        }
    }
    Ok(t)
}

fn crc32c(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
        }
    }
    !c
}

/// Estado de un flujo (sesion) XPress9: bloques consecutivos que comparten ventana.
#[derive(Default)]
pub struct Session {
    start: usize,
    next_index: u32,
    signature: u32,
    window_log2: u32,
    mtf: u32,
    ptr_min: usize,
    mtf_min: usize,
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    /// Decodifica un bloque anadiendo `expect` bytes a `out`. `out` contiene todo lo anterior (ventana).
    pub fn decode_block(&mut self, b: &[u8], expect: usize, out: &mut Vec<u8>) -> Result<(), DmError> {
        if b.len() < 32 {
            return Err(bad("bloque truncado"));
        }
        let w = |i: usize| u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]);
        if w(0) != super::xpress9::MAGIC {
            return Err(bad("magia de bloque incorrecta"));
        }
        if w(4) != 0 || crc32c(&b[..28]) != w(7) {
            return Err(bad("cabecera de bloque corrupta"));
        }
        let (orig, total_bits, flags, sig, index) = (w(1) as usize, w(2) as usize, w(3), w(5), w(6));
        let first = index == 0;
        if first {
            self.start = out.len();
            self.next_index = 0;
            self.signature = sig;
            self.window_log2 = ((flags >> 13) & 7) + 16;
            self.mtf = ((flags >> 16) & 3) << 1;
            self.ptr_min = (((flags >> 18) & 1) + 3) as usize;
            self.mtf_min = (((flags >> 19) & 1) + 2) as usize;
            if self.mtf > 4 {
                return Err(bad("numero de entradas MTF invalido"));
            }
        } else if index != self.next_index || sig != self.signature {
            return Err(bad("bloque fuera de secuencia"));
        } else if self.window_log2 != ((flags >> 13) & 7) + 16
            || self.mtf != ((flags >> 16) & 3) << 1
            || self.ptr_min != (((flags >> 18) & 1) + 3) as usize
            || self.mtf_min != (((flags >> 19) & 1) + 2) as usize
        {
            return Err(bad("parametros de bloque distintos de los de la sesion"));
        }
        if flags >> 20 != 0 {
            return Err(bad("reservados de la cabecera no nulos"));
        }
        if orig != expect || orig > MAX_BLOCK {
            return Err(bad("tamano de bloque inconsistente"));
        }
        let table_bits = (flags & 0x1fff) as usize;
        if total_bits <= table_bits + 256 || total_bits > b.len() * 8 || total_bits.div_ceil(8) != b.len() {
            return Err(bad("bits de bloque inconsistentes"));
        }
        let mut br = Bits { d: &b[32..], pos: 0, end: total_bits - 256 };
        let mut mtf_off = [0usize; 4];
        let mut last_ptr = false;
        if self.mtf > 0 {
            last_ptr = br.bit()? == 1;
            for slot in mtf_off.iter_mut().take(self.mtf as usize) {
                let msb = br.load(5)?;
                if msb >= self.window_log2 {
                    return Err(bad("MTF fuera de ventana"));
                }
                *slot = br.load(msb as usize)? as usize + (1usize << msb);
            }
        }
        let short = Huff::build(&read_lengths(&mut br, SHORT_ALPHABET, MAX_SHORT_LENGTH)?)?;
        let long = Huff::build(&read_lengths(&mut br, LONG_ALPHABET, MAX_SHORT_LENGTH)?)?;
        if br.pos != table_bits {
            return Err(bad("bits de tablas Huffman inconsistentes"));
        }
        // la reserva esta acotada por el limite de bloque
        out.reserve(orig);
        let target = out.len() + orig;
        let mtf_n = self.mtf as usize;
        while out.len() < target {
            let s = short.decode(&mut br)?;
            if s < 256 {
                out.push(s as u8);
                last_ptr = false;
                continue;
            }
            let s = s - 256;
            let mut len = s & (MAX_SHORT_LENGTH - 1);
            let mut sym = s >> 4;
            if len == MAX_SHORT_LENGTH - 1 {
                len = long.decode(&mut br)?;
                if len >= MAX_LONG_LENGTH {
                    let bits = len - MAX_LONG_LENGTH;
                    len = br.load(bits)? as usize + (1usize << bits) + (MAX_LONG_LENGTH - 1);
                }
                len += MAX_SHORT_LENGTH - 1;
            }
            let off;
            if sym < mtf_n {
                len += self.mtf_min;
                if last_ptr {
                    off = match (mtf_n, sym) {
                        (_, 0) => mtf_off[1],
                        (4, 1) => {
                            let o = mtf_off[2];
                            mtf_off[2] = mtf_off[1];
                            o
                        }
                        (4, 2) => {
                            let o = mtf_off[3];
                            mtf_off[3] = mtf_off[2];
                            mtf_off[2] = mtf_off[1];
                            o
                        }
                        _ => return Err(bad("simbolo MTF invalido")),
                    };
                    mtf_off[1] = mtf_off[0];
                    mtf_off[0] = off;
                } else if sym == 0 {
                    off = mtf_off[0];
                } else {
                    off = mtf_off[sym];
                    for k in (1..=sym).rev() {
                        mtf_off[k] = mtf_off[k - 1];
                    }
                    mtf_off[0] = off;
                }
            } else {
                len += self.ptr_min;
                sym -= mtf_n;
                off = br.load(sym)? as usize + (1usize << sym);
                if mtf_n > 2 {
                    mtf_off[3] = mtf_off[2];
                    mtf_off[2] = mtf_off[1];
                }
                if mtf_n > 0 {
                    mtf_off[1] = mtf_off[0];
                    mtf_off[0] = off;
                }
            }
            if off == 0 || off > out.len() - self.start || out.len() + len > target {
                return Err(bad("coincidencia fuera de rango"));
            }
            last_ptr = true;
            let from = out.len() - off;
            for k in 0..len {
                let v = out[from + k];
                out.push(v);
            }
        }
        if br.pos != br.end {
            return Err(bad("bits sobrantes tras decodificar el bloque"));
        }
        self.next_index = index.wrapping_add(1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datamodel::xpress9::compress_block;

    #[test]
    fn bloque_plano_del_escritor_propio() {
        let data: Vec<u8> = (0..5000u32).map(|i| (i * 31 + i / 7) as u8).collect();
        let blk = compress_block(&data, 9, 0);
        let mut out = Vec::new();
        Session::new().decode_block(&blk, data.len(), &mut out).unwrap();
        assert_eq!(out, data);
    }

    #[test]
    fn corrupcion_y_truncado_sin_panico() {
        let data: Vec<u8> = (0..300u32).map(|i| (i % 13) as u8).collect();
        let blk = compress_block(&data, 9, 0);
        for i in 0..blk.len() {
            let mut q = blk.clone();
            q[i] ^= 0xA5;
            let mut out = Vec::new();
            let _ = Session::new().decode_block(&q, data.len(), &mut out);
        }
        for n in 0..blk.len() {
            let mut out = Vec::new();
            let _ = Session::new().decode_block(&blk[..n], data.len(), &mut out);
        }
    }
}
