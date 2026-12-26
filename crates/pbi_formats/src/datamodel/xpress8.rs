//! Descompresor XPress8 (LZ77 "direct2" de Microsoft) de los archivos de un ABF con `ApplyCompression` (los `.pbix` de
//! versiones antiguas de Power BI Desktop y las copias de seguridad de Analysis Services).
//!
//! PORTE A RUST de codigo de Microsoft publicado con licencia MIT, por decision expresa del usuario (2026-12-01).
//! Origen consultado: <https://github.com/Hugoberry/xpress8-python> (commit 32f3e8e7e9cee0563e68948ec7568d26cf19e4b9),
//! ficheros `src/xdecode.c` y `src/xdecode.i` (rama `CODING_DIRECT2`) y el troceado de `xpress8.pyx::decompress_chunked`.
//! `xdecode.c`/`xdecode.i` llevan la cabecera `// Copyright (c) Microsoft Corporation. // Licensed under the MIT License.`;
//! el empaquetado de Python es `Copyright (c) 2026 Igor Cotruta` (MIT).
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
//! Reescritura segura (sin `unsafe`, sin `panic`): una sola ruta con comprobaciones de limites en vez de las dos copias
//! (rapida/cuidadosa) del original. Formato: trozos `{u16 tam_descomprimido, u16 tam_comprimido, datos}`; si ambos tamanos
//! coinciden el trozo esta almacenado. Dentro de un trozo: palabras de 32 flags (bit alto primero; 0 = literal, 1 = coincidencia),
//! coincidencia = `u16` (13 bits de desplazamiento - 1, 3 bits de longitud - 3) con longitud ampliada por nibbles/bytes.

use super::DmError;

const MIN_MATCH: usize = 3;
const MAX_LEN_SHORT: usize = 7; // DIRECT2_MAX_LEN
const MIN_SIZE: usize = 8;
const BUFF_SIZE: usize = 1 << 16;

fn bad(m: &str) -> DmError {
    DmError::Format(format!("XPress8: {m}"))
}

/// Descodifica un trozo comprimido de `orig` bytes y lo anade a `out` (los desplazamientos son relativos al inicio del trozo).
pub fn decode_chunk(comp: &[u8], orig: usize, out: &mut Vec<u8>) -> Result<(), DmError> {
    if comp.len() == orig {
        out.extend_from_slice(comp);
        return Ok(());
    }
    if orig == 0 {
        return Ok(());
    }
    if orig < comp.len() || orig <= MIN_SIZE || comp.len() < MIN_SIZE || orig > BUFF_SIZE {
        return Err(bad("tamanos de trozo invalidos"));
    }
    let base = out.len();
    let end = base + orig;
    out.reserve(orig);
    let mut src = 0usize;
    let mut flags = 0u32;
    let mut left = 0u32; // flags que quedan en `flags`
    let mut nib: Option<usize> = None; // posicion del byte cuyo nibble alto queda por usar
    while out.len() < end {
        if left == 0 {
            let w = comp.get(src..src + 4).ok_or_else(|| bad("entrada truncada (flags)"))?;
            flags = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
            src += 4;
            left = 32;
        }
        let is_match = flags >> 31 != 0;
        flags <<= 1;
        left -= 1;
        if !is_match {
            out.push(*comp.get(src).ok_or_else(|| bad("entrada truncada (literal)"))?);
            src += 1;
            continue;
        }
        let w = comp.get(src..src + 2).ok_or_else(|| bad("entrada truncada (coincidencia)"))?;
        let ofs_len = u16::from_le_bytes([w[0], w[1]]) as usize;
        src += 2;
        let dist = (ofs_len >> 3) + 1;
        let mut len = ofs_len & MAX_LEN_SHORT;
        if len == MAX_LEN_SHORT {
            len = match nib.take() {
                Some(p) => (comp[p] >> 4) as usize,
                None => {
                    let b = *comp.get(src).ok_or_else(|| bad("entrada truncada (longitud)"))?;
                    nib = Some(src);
                    src += 1;
                    (b & 15) as usize
                }
            };
            if len == 15 {
                len = *comp.get(src).ok_or_else(|| bad("entrada truncada (longitud)"))? as usize;
                src += 1;
                if len == 255 {
                    let w = comp.get(src..src + 2).ok_or_else(|| bad("entrada truncada (longitud larga)"))?;
                    len = u16::from_le_bytes([w[0], w[1]]) as usize;
                    src += 2;
                    if len < 255 + 15 + MAX_LEN_SHORT {
                        return Err(bad("longitud larga invalida"));
                    }
                    len += MIN_MATCH;
                } else {
                    len += 15 + MAX_LEN_SHORT + MIN_MATCH;
                }
            } else {
                len += MAX_LEN_SHORT + MIN_MATCH;
            }
        } else {
            len += MIN_MATCH;
        }
        if dist > out.len() - base {
            return Err(bad("desplazamiento fuera del trozo"));
        }
        let len = len.min(end - out.len());
        let from = out.len() - dist;
        for i in 0..len {
            let b = out[from + i];
            out.push(b);
        }
    }
    Ok(())
}

/// Descomprime un flujo troceado como el de los archivos de un ABF. `expect` = tamano descomprimido esperado (tope de salida).
pub fn decompress_chunked(data: &[u8], expect: usize) -> Result<Vec<u8>, DmError> {
    let mut out: Vec<u8> = Vec::with_capacity(expect.min(1 << 28));
    let mut pos = 0usize;
    while pos + 4 <= data.len() {
        let u = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        let c = u16::from_le_bytes([data[pos + 2], data[pos + 3]]) as usize;
        pos += 4;
        let Some(chunk) = data.get(pos..pos + c) else { break };
        if out.len().saturating_add(u) > expect {
            return Err(DmError::Limit("XPress8: salida mayor que la declarada"));
        }
        decode_chunk(chunk, u, &mut out)?;
        pos += c;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "ab" + dos coincidencias de distancia 2 con longitud ampliada: la primera lee un byte de nibbles (bajo = 15 -> byte siguiente 10 ->
    /// 10 + 15 + 7 + 3 = 35); la segunda usa el nibble alto del mismo byte (2 -> 2 + 7 + 3 = 12).
    fn chunk_ab() -> (Vec<u8>, Vec<u8>) {
        let mut c = Vec::new();
        c.extend_from_slice(&0x3000_0000u32.to_le_bytes()); // flags 0,0,1,1
        c.extend_from_slice(b"ab");
        c.extend_from_slice(&((1u16 << 3) | 7).to_le_bytes());
        c.push(0x2F);
        c.push(10);
        c.extend_from_slice(&((1u16 << 3) | 7).to_le_bytes());
        let want: Vec<u8> = (0..49).map(|i| if i % 2 == 0 { b'a' } else { b'b' }).collect();
        (c, want)
    }

    #[test]
    fn coincidencias_con_longitud_ampliada_y_nibble_compartido() {
        let (c, want) = chunk_ab();
        let mut out = Vec::new();
        decode_chunk(&c, want.len(), &mut out).unwrap();
        assert_eq!(out, want);
    }

    #[test]
    fn longitud_de_16_bits_y_trozos_almacenados() {
        // "a" + coincidencia de distancia 1: nibble bajo 15, byte 255, u16 = 300 -> 300 + 3 = 303 bytes
        let mut c = Vec::new();
        c.extend_from_slice(&0x4000_0000u32.to_le_bytes()); // flags 0,1
        c.push(b'a');
        c.extend_from_slice(&7u16.to_le_bytes());
        c.push(0x0F);
        c.push(255);
        c.extend_from_slice(&300u16.to_le_bytes());
        let mut out = Vec::new();
        decode_chunk(&c, 304, &mut out).unwrap();
        assert_eq!(out, vec![b'a'; 304]);
        // flujo troceado: trozo almacenado (tamanos iguales) + trozo comprimido, cabecera de 4 bytes
        let (c2, want) = chunk_ab();
        let mut s = Vec::new();
        s.extend_from_slice(&5u16.to_le_bytes());
        s.extend_from_slice(&5u16.to_le_bytes());
        s.extend_from_slice(b"hello");
        s.extend_from_slice(&(want.len() as u16).to_le_bytes());
        s.extend_from_slice(&(c2.len() as u16).to_le_bytes());
        s.extend_from_slice(&c2);
        let got = decompress_chunked(&s, 5 + want.len()).unwrap();
        assert_eq!(&got[..5], b"hello");
        assert_eq!(&got[5..], &want[..]);
        // la salida no puede superar lo declarado
        assert!(decompress_chunked(&s, 10).is_err());
    }

    #[test]
    fn corrupto_no_entra_en_panico() {
        let (c, want) = chunk_ab();
        for i in 0..c.len() {
            for x in [0x01u8, 0xA5, 0xFF] {
                let mut q = c.clone();
                q[i] ^= x;
                let mut o = Vec::new();
                let _ = decode_chunk(&q, want.len(), &mut o);
            }
        }
        let mut o = Vec::new();
        assert!(decode_chunk(&c[..c.len() - 3], want.len(), &mut o).is_err());
        // desplazamiento mayor que lo ya escrito
        let mut c2 = Vec::new();
        c2.extend_from_slice(&0x8000_0000u32.to_le_bytes());
        c2.extend_from_slice(&(100u16 << 3).to_le_bytes());
        c2.extend_from_slice(&[0; 8]);
        assert!(decode_chunk(&c2, 20, &mut Vec::new()).is_err());
    }
}
