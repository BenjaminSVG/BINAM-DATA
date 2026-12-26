//! Parte `DataModel` de un `.pbix`: cabecera de firma + bloques XPress9 -> ABF descomprimido.
//!
//! Marco (medido en 15 muestras, notes/37 seccion 3): tras la firma UTF-16LE de 102 bytes
//! (`This backup was created using XPress9 compression.` + espacio... o `...multithreaded XPrs9.`):
//!   una sola hebra: repetido { u32 tamano_descomprimido, u32 tamano_comprimido, bloque };
//!   multihebra: 5 u64 (bloques por hebra principal, bloques por hebra de prefijo, hebras de prefijo, hebras principales,
//!   tamano de bloque) y despues los grupos de bloques (prefijo primero).
//! Cada bloque comienza con la cabecera de 32 bytes de XPress9 (magia 0x4E86D72A, CRC32C de los 28 primeros bytes).
//! **Escritor**: bloques solo de literales con codigo plano de 9 bits (validados con el descompresor de referencia).
//! **Lector**: `xpress9_dec` (porte a Rust del descompresor MIT de Microsoft) decodifica todos los bloques, incluidos
//! los que escribe Desktop (tablas Huffman, coincidencias y MTF); ver notes/37 secciones 2 y 7.

use super::{abf::is_abf, DmError};

pub const SIG_SINGLE: &str = "This backup was created using XPress9 compression.";
pub const SIG_MULTI: &str = "This backup was created using multithreaded XPrs9.";
pub const SIG_LEN: usize = 102;
pub const MAGIC: u32 = 0x4E86_D72A;
/// Limites de seguridad.
pub const MAX_OUT: usize = 3 << 30;
pub const MAX_BLOCKS: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Abf,
    Single,
    Multi,
}

fn sig_text(b: &[u8]) -> String {
    let n = b.len().min(SIG_LEN) / 2;
    let u: Vec<u16> = b[..n * 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&u)
}

pub fn detect(b: &[u8]) -> Option<Kind> {
    if is_abf(b) {
        return Some(Kind::Abf);
    }
    let s = sig_text(b);
    if s.contains(SIG_SINGLE) {
        Some(Kind::Single)
    } else if s.contains(SIG_MULTI) {
        Some(Kind::Multi)
    } else {
        None
    }
}

/// Cabecera de 32 bytes de un bloque XPress9 (campos medidos; los marcados "?" son hipotesis).
#[derive(Debug, Clone, Copy)]
pub struct BlockHeader {
    pub orig_size: u32,
    /// Bits totales del bloque (cabecera incluida): bytes = ceil(bits/8).
    pub total_bits: u32,
    pub params: u32,
    /// Identificador de flujo (igual en todos los bloques de un flujo).
    pub stream_id: u32,
    /// Indice de bloque dentro del flujo (0, 1, 2...).
    pub block_index: u32,
    /// Suma de comprobacion de los datos descomprimidos (?).
    pub checksum: u32,
}

pub fn parse_block_header(b: &[u8]) -> Result<BlockHeader, DmError> {
    if b.len() < 32 {
        return Err(DmError::Format("bloque XPress9 truncado".into()));
    }
    let w = |i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    if w(0) != MAGIC {
        return Err(DmError::Format("magia de bloque XPress9 incorrecta".into()));
    }
    Ok(BlockHeader { orig_size: w(1), total_bits: w(2), params: w(3), stream_id: w(5), block_index: w(6), checksum: w(7) })
}

fn rd32(b: &[u8], p: usize) -> Result<usize, DmError> {
    b.get(p..p + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()) as usize).ok_or_else(|| DmError::Format("DataModel truncado".into()))
}

fn take_block<'a>(b: &'a [u8], pos: &mut usize, out: &mut Vec<(usize, &'a [u8])>) -> Result<(), DmError> {
    if out.len() >= MAX_BLOCKS {
        return Err(DmError::Limit("demasiados bloques"));
    }
    let u = rd32(b, *pos)?;
    let c = rd32(b, *pos + 4)?;
    let end = (*pos + 8).checked_add(c).ok_or_else(|| DmError::Format("desbordamiento".into()))?;
    let s = b.get(*pos + 8..end).ok_or_else(|| DmError::Format("bloque fuera de rango".into()))?;
    *pos = end;
    out.push((u, s));
    Ok(())
}

/// Recorre los bloques de una parte `DataModel` y devuelve (tamano_descomprimido, bytes_del_bloque) en orden de salida.
pub fn blocks(b: &[u8]) -> Result<Vec<(usize, &[u8])>, DmError> {
    let kind = detect(b).ok_or_else(|| DmError::Format("firma de DataModel desconocida".into()))?;
    let mut out = Vec::new();
    let mut pos = SIG_LEN;
    match kind {
        Kind::Abf => return Err(DmError::Format("ya es un ABF sin comprimir".into())),
        Kind::Single => {
            while pos < b.len() {
                take_block(b, &mut pos, &mut out)?;
            }
        }
        Kind::Multi => {
            let h: Vec<u64> = (0..5)
                .map(|i| b.get(pos + i * 8..pos + i * 8 + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap())).ok_or_else(|| DmError::Format("DataModel truncado".into())))
                .collect::<Result<_, _>>()?;
            pos += 40;
            let (main_cpt, prefix_cpt, prefix_n, main_n) = (h[0], h[1], h[2], h[3]);
            let total = prefix_cpt.checked_mul(prefix_n).and_then(|x| main_cpt.checked_mul(main_n).and_then(|y| x.checked_add(y)));
            if total.map_or(true, |t| t > MAX_BLOCKS as u64) {
                return Err(DmError::Limit("demasiados bloques"));
            }
            for _ in 0..total.unwrap() {
                take_block(b, &mut pos, &mut out)?;
            }
        }
    }
    Ok(out)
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

/// Tamano maximo (sin comprimir) de un bloque, como los que escribe Desktop.
pub const BLOCK_SIZE: usize = 0x20_0000;
/// Palabra de parametros de un bloque "plano": nibble `6` + 27 bits de seccion de tablas (todos a cero).
const FLAT_PARAMS: u32 = 0x0006_001B;
const FLAT_TABLE_BITS: usize = 27;

/// Escribe un bloque XPress9 de solo literales (cada byte = 9 bits: un 0 y el byte, bit alto primero; bits empaquetados con
/// el menos significativo primero). Medido: el descompresor de referencia lo acepta de 1 byte a 2 MiB.
pub fn compress_block(data: &[u8], stream_id: u32, block_index: u32) -> Vec<u8> {
    let nbits = FLAT_TABLE_BITS + data.len() * 9;
    let mut out = vec![0u8; 32 + (nbits + 7) / 8];
    let mut pos = FLAT_TABLE_BITS;
    for &b in data {
        // codigo de 9 bits MSB-first: bit 8 = 0 (literal), luego los 8 bits del byte
        let code = b as u32;
        for k in (0..9).rev() {
            if (code >> k) & 1 != 0 {
                out[32 + pos / 8] |= 1 << (pos % 8);
            }
            pos += 1;
        }
    }
    let words = [MAGIC, data.len() as u32, (256 + nbits) as u32, FLAT_PARAMS, 0, stream_id, block_index];
    for (i, w) in words.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let crc = crc32c(&out[..28]);
    out[28..32].copy_from_slice(&crc.to_le_bytes());
    out
}

/// Empaqueta un ABF como parte `DataModel` de una hebra (firma + bloques de 2 MiB). Sin compresion real (ver `compress_block`).
pub fn pack(abf: &[u8], stream_id: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(SIG_LEN + abf.len() / 8 * 9 + 1024);
    for u in SIG_SINGLE.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out.resize(SIG_LEN, 0);
    for (i, chunk) in abf.chunks(BLOCK_SIZE).enumerate() {
        let blk = compress_block(chunk, stream_id, i as u32);
        out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&(blk.len() as u32).to_le_bytes());
        out.extend_from_slice(&blk);
    }
    out
}

/// Descodifica un bloque. Soporta el bloque "plano" (tabla de 27 bits a cero y solo literales); cualquier otro
/// (tablas Huffman, coincidencias) devuelve `Unsupported`. Valida magia, CRC32C, tamano y bits.
pub fn decompress_block(b: &[u8], expect_size: usize) -> Result<Vec<u8>, DmError> {
    let h = parse_block_header(b)?;
    let crc = u32::from_le_bytes(b[28..32].try_into().unwrap());
    if crc32c(&b[..28]) != crc {
        return Err(DmError::Format("CRC32C de cabecera de bloque XPress9 incorrecto".into()));
    }
    let n = h.orig_size as usize;
    if n != expect_size || n > BLOCK_SIZE * 2 {
        return Err(DmError::Format("tamano de bloque XPress9 inconsistente".into()));
    }
    if h.total_bits as usize > b.len() * 8 || (h.total_bits as usize + 7) / 8 != b.len() {
        return Err(DmError::Format("bits de bloque XPress9 inconsistentes".into()));
    }
    let table_bits = (h.params & 0xFFFF) as usize;
    if h.params != FLAT_PARAMS {
        return Err(DmError::Unsupported("bloque XPress9 con tablas Huffman/coincidencias (aun sin descifrar, notes/37 seccion 7)"));
    }
    let stream = &b[32..];
    let total = (h.total_bits as usize).checked_sub(256).ok_or_else(|| DmError::Format("bits de bloque XPress9 inferiores a la cabecera".into()))?;
    if n.checked_mul(9).and_then(|x| x.checked_add(table_bits)) != Some(total) {
        return Err(DmError::Unsupported("bloque XPress9 plano con simbolos que no son literales"));
    }
    let bit = |i: usize| (stream[i / 8] >> (i % 8)) & 1;
    if (0..table_bits).any(|i| bit(i) != 0) {
        return Err(DmError::Unsupported("tabla XPress9 plana no nula"));
    }
    let mut out = Vec::with_capacity(n);
    let mut pos = table_bits;
    for _ in 0..n {
        let mut code = 0u32;
        for _ in 0..9 {
            code = (code << 1) | bit(pos) as u32;
            pos += 1;
        }
        if code > 255 {
            return Err(DmError::Unsupported("simbolo de coincidencia en bloque plano"));
        }
        out.push(code as u8);
    }
    Ok(out)
}

/// Obtiene el ABF descomprimido de una parte `DataModel`: ABF sin comprimir (copia) o bloques XPress9 (ver `decompress_block`).
pub fn unpack(b: &[u8]) -> Result<Vec<u8>, DmError> {
    if is_abf(b) {
        return Ok(b.to_vec());
    }
    let bl = blocks(b)?;
    // No se reserva por el total declarado: cada bloque se valida (tamano, CRC, bits) antes de acumular y el acumulado tiene tope.
    let mut out: Vec<u8> = Vec::new();
    let mut session = super::xpress9_dec::Session::new();
    for (u, blk) in &bl {
        if out.len().checked_add(*u).map_or(true, |t| t > MAX_OUT) {
            return Err(DmError::Limit("DataModel descomprimido demasiado grande"));
        }
        // El descompresor completo (Huffman + LZ77 + MTF, `xpress9_dec`) decodifica todos los bloques, tambien los planos propios.
        session.decode_block(blk, *u, &mut out)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32c_vector() {
        // vector estandar CRC-32C de "123456789"
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
    }

    #[test]
    fn pack_unpack_ida_y_vuelta() {
        let abf: Vec<u8> = (0..(BLOCK_SIZE * 2 + 12345)).map(|i| (i * 7 + i / 255) as u8).collect();
        let packed = pack(&abf, 0xDEAD_BEEF);
        assert_eq!(detect(&packed), Some(Kind::Single));
        assert_eq!(unpack(&packed).unwrap(), abf);
        let bl = blocks(&packed).unwrap();
        assert_eq!(bl.len(), 3);
        for (i, (_, b)) in bl.iter().enumerate() {
            let h = parse_block_header(b).unwrap();
            assert_eq!((h.block_index, h.stream_id), (i as u32, 0xDEAD_BEEF));
        }
    }

    /// Firma `multithreaded XPrs9`: grupos de prefijo y principales, cada grupo es un flujo independiente (indice de bloque y
    /// ventana reinician en 0) y la salida va en orden: primero los grupos de prefijo y luego los principales (como pbixray).
    #[test]
    fn multihebra_grupos_independientes_en_orden() {
        let part = |n: u8, len: usize| -> Vec<u8> { (0..len).map(|i| (i as u8).wrapping_mul(n).wrapping_add(n)).collect() };
        // 2 grupos de prefijo de 1 bloque + 3 grupos principales de 2 bloques
        let (prefix_cpt, prefix_n, main_cpt, main_n) = (1u64, 2u64, 2u64, 3u64);
        let mut data = Vec::new();
        for u in SIG_MULTI.encode_utf16() {
            data.extend_from_slice(&u.to_le_bytes());
        }
        data.resize(SIG_LEN, 0);
        for v in [main_cpt, prefix_cpt, prefix_n, main_n, 1000u64] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut want = Vec::new();
        let mut seq = 1u8;
        for (groups, cpt) in [(prefix_n, prefix_cpt), (main_n, main_cpt)] {
            for g in 0..groups {
                let stream = 0x1000 + seq as u32 * 7 + g as u32;
                for k in 0..cpt {
                    let chunk = part(seq, 700 + 13 * k as usize);
                    let blk = compress_block(&chunk, stream, k as u32);
                    data.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
                    data.extend_from_slice(&(blk.len() as u32).to_le_bytes());
                    data.extend_from_slice(&blk);
                    want.extend_from_slice(&chunk);
                    seq += 1;
                }
            }
        }
        assert_eq!(detect(&data), Some(Kind::Multi));
        assert_eq!(blocks(&data).unwrap().len(), 8);
        assert_eq!(unpack(&data).unwrap(), want);
    }

    #[test]
    fn corrupto_no_entra_en_panico() {
        let abf = vec![7u8; 1000];
        let mut p = pack(&abf, 1);
        for i in (0..p.len()).step_by(3) {
            let mut q = p.clone();
            q[i] ^= 0x5A;
            let _ = std::panic::catch_unwind(|| unpack(&q)).expect("sin panico");
        }
        p.truncate(p.len() - 5);
        assert!(unpack(&p).is_err());
    }
}
