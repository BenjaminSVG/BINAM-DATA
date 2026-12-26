//! Escritor de columnas VertiPaq: `ColumnData` -> `.dictionary` + `.idf` + `.idfmeta` con la misma disposicion que escribe Desktop
//! en las muestras (notes/37 seccion 5 y 10). Sin RLE: un unico tramo bit-packed por segmento (valido para el lector propio y
//! para pbixray; la aceptacion por Desktop esta pendiente, peticiones D2/D3).

use super::{vertipaq::XM_DATA_ID_NULL, ColumnData, DmError, Value};
use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};

/// Filas por segmento (como `SegmentMapStorage.RecordsPerSegment` de Desktop: 8 388 608).
pub const SEGMENT_ROWS: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct EncodedColumn {
    pub dictionary: Vec<u8>,
    pub idf: Vec<u8>,
    pub idfmeta: Vec<u8>,
    pub distinct: u64,
    pub rows: u64,
    pub min_id: u32,
    pub max_id: u32,
    pub has_nulls: bool,
    /// Tipo de diccionario: 0 largo, 1 real, 2 cadena.
    pub dict_type: i32,
    /// Codificacion por valor (sin diccionario): (BaseId, Magnitude). Solo moneda; medido en Desktop: id = entero/g - BaseId con g = potencia de 10 comun, Magnitude = 1/g.
    pub value: Option<(i64, f64)>,
    /// Entradas RLE reales por segmento (perfil Desktop); 0 con el perfil basico.
    pub rle_runs: u64,
    /// Bloques bit-packed por segmento (perfil Desktop).
    pub packed_blocks: u64,
    /// `first_run_value` del primer segmento de `.idfmeta`.
    pub first_run: u32,
    /// Minimo/Maximo lexicografico del diccionario de cadenas y longitud maxima (para `AttributeHierarchyStorage`).
    pub str_stats: Option<(String, String, u64)>,
    /// Id de dato de cada fila (2 = nulo): con ellos se construye el almacenamiento U$ de las jerarquias.
    pub ids: Vec<u32>,
}

/// Anchos de bit disponibles como clase de compresion (clase = 703030 + ancho para 1..=10; el resto fijo).
const CLASSES: [(u32, u32); 14] =
    [(1, 703031), (2, 703032), (3, 703033), (4, 703034), (5, 703035), (6, 703036), (7, 703037), (8, 703038), (9, 703039), (10, 703040), (12, 703042), (16, 703046), (21, 703051), (32, 703062)];

pub(super) fn width_class(need: u32) -> (u32, u32) {
    let need = need.max(1);
    *CLASSES.iter().find(|(w, _)| *w >= need).unwrap_or(&CLASSES[13])
}

pub(super) fn bits_for(v: u64) -> u32 {
    64 - v.leading_zeros()
}

fn put_u32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(o: &mut Vec<u8>, v: u64) {
    o.extend_from_slice(&v.to_le_bytes());
}

fn hash_head(o: &mut Vec<u8>, ty: i32, h: [i32; 6]) {
    o.extend_from_slice(&ty.to_le_bytes());
    for x in h {
        o.extend_from_slice(&x.to_le_bytes());
    }
}

/// Una página Huffman 703121, con símbolos Latin-1 y manejadores en bits (notes/37 §5.1).
fn latin1_page(strings: &[String], out: &mut Vec<u8>, offsets: &mut Vec<u32>) -> bool {
    let mut weights = [0usize; 256];
    for string in strings {
        for ch in string.chars() {
            let Some(weight) = weights.get_mut(ch as usize) else {
                return false;
            };
            *weight += 1;
        }
    }
    let mut heap: BinaryHeap<_> = weights.iter().enumerate().filter(|(_, w)| **w > 0)
        .map(|(s, &w)| Reverse((w, s))).collect();
    if heap.len() < 2 {
        return false;
    }
    let mut parents = vec![0usize; 256];
    while heap.len() > 1 {
        let Reverse((wl, l)) = heap.pop().unwrap();
        let Reverse((wr, r)) = heap.pop().unwrap();
        let parent = parents.len();
        parents[l] = parent;
        parents[r] = parent;
        parents.push(0);
        heap.push(Reverse((wl + wr, parent)));
    }
    let mut depths = vec![0u8; parents.len()];
    for (id, &parent) in parents.iter().enumerate().rev() {
        if parent != 0 {
            depths[id] = depths[parent] + 1;
        }
    }
    let lengths = &depths[..256];
    let longest_code = lengths.iter().copied().max().unwrap_or(0);
    if longest_code > 15 {
        return false;
    }
    let mut codes = [0u16; 256];
    let mut code = 0u32;
    for length in 1..=longest_code {
        code <<= 1;
        for (symbol, _) in lengths.iter().enumerate().filter(|(_, l)| **l == length) {
            codes[symbol] = code as u16;
            code += 1;
        }
    }
    let total_bits: usize = weights.iter().zip(lengths).map(|(&w, &l)| w * usize::from(l)).sum();
    let Ok(bit_count) = u32::try_from(total_bits) else {
        return false;
    };
    let mut units = vec![0u16; total_bits.div_ceil(16) + 1];
    let mut pos = 0usize;
    for string in strings {
        offsets.push(pos as u32);
        for ch in string.chars() {
            let symbol = ch as usize;
            for shift in (0..lengths[symbol]).rev() {
                units[pos / 16] |= ((codes[symbol] >> shift) & 1) << (15 - pos % 16);
                pos += 1;
            }
        }
    }
    put_u32(out, bit_count);
    put_u32(out, 703121);
    put_u64(out, units.len() as u64 * 2);
    out.push(0); // Latin-1
    // Anchura de la tabla rápida medida en SVGIcon: 10 con códigos de hasta 15 bits.
    put_u32(out, u32::from(longest_code.min(10)));
    out.extend(lengths.chunks_exact(2).map(|pair| pair[0] | (pair[1] << 4)));
    put_u64(out, units.len() as u64 * 2);
    out.extend(units.into_iter().flat_map(u16::to_le_bytes));
    true
}

pub(crate) fn compare_text(a: &str, b: &str, lcid: u32) -> Ordering {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CompareStringW(locale: u32, flags: u32, a: *const u16, na: i32, b: *const u16, nb: i32) -> i32;
        }
        if !a.is_empty() && !b.is_empty() {
            let left: Vec<u16> = a.encode_utf16().collect();
            let right: Vec<u16> = b.encode_utf16().collect();
            // Las dos cadenas tienen longitud explicita y viven durante toda la llamada.
            match unsafe { CompareStringW(lcid, 1, left.as_ptr(), left.len() as i32, right.as_ptr(), right.len() as i32) } {
                1 => return Ordering::Less,
                2 => return a.cmp(b),
                3 => return Ordering::Greater,
                _ => {}
            }
        }
    }
    let _ = lcid;
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

fn sort_dictionary<T>(list: Vec<T>, ids: &mut [u32], mut compare: impl FnMut(&T, &T) -> Ordering) -> Vec<T> {
    let mut entries: Vec<_> = list.into_iter().enumerate().collect();
    entries.sort_unstable_by(|(_, a), (_, b)| compare(a, b));
    let mut remap = vec![0; entries.len()];
    for (new, &(old, _)) in entries.iter().enumerate() {
        remap[old] = new as u32 + 3;
    }
    for id in ids.iter_mut().filter(|id| **id >= 3) {
        *id = remap[(*id - 3) as usize];
    }
    entries.into_iter().map(|(_, value)| value).collect()
}

/// Diccionario + ids por fila (2 = nulo, 3.. = posicion en el diccionario + 3).
pub(super) fn build_dictionary(col: &ColumnData, lcid: u32) -> Result<(Vec<u8>, Vec<u32>, i32, u64), DmError> {
    let mut ids: Vec<u32> = Vec::with_capacity(col.values.len());
    let mut o = Vec::new();
    match col.data_type {
        2 | 17 => {
            let mut map: HashMap<String, u32> = HashMap::new();
            let mut list: Vec<String> = Vec::new();
            for v in &col.values {
                let s: Option<String> = match v {
                    Value::Null => None,
                    Value::Str(s) => Some(s.clone()),
                    Value::Binary(b) => Some(base64(b)),
                    other => return Err(DmError::Format(format!("valor {other:?} en columna de texto"))),
                };
                match s {
                    None => ids.push(2),
                    Some(s) => {
                        let n = list.len() as u32;
                        let id = *map.entry(s.clone()).or_insert_with(|| {
                            list.push(s);
                            n
                        });
                        ids.push(id + 3);
                    }
                }
            }
            let list = sort_dictionary(list, &mut ids, |a, b| {
                if col.data_type == 17 { a.cmp(b) } else { compare_text(a, b, lcid) }
            });
            let mut chars: Vec<u16> = Vec::new();
            let mut offs: Vec<u32> = Vec::new();
            let mut longest = 0u64;
            for s in &list {
                offs.push(chars.len() as u32);
                let u: Vec<u16> = s.encode_utf16().collect();
                longest = longest.max(u.len() as u64);
                chars.extend(u);
                chars.push(0);
            }
            // Desktop comprimió DateKey y SVGIcon (26 y 77 KiB descomprimidos) en las
            // muestras RLS/OLS. Conserva el formato plano para los almacenes pequeños.
            let mut compressed = Vec::new();
            // Con "" la página Huffman no carga en Desktop (medido); la plana sí.
            if chars.len() > 8192 && !list.iter().any(String::is_empty) {
                let mut bit_offsets = Vec::with_capacity(list.len());
                if latin1_page(&list, &mut compressed, &mut bit_offsets) {
                    offs = bit_offsets;
                }
            }
            let huffman = !compressed.is_empty();
            hash_head(&mut o, 2, [0, 8, 64, 6, -1, -1]);
            put_u64(&mut o, list.len() as u64);
            o.push(1);
            put_u64(&mut o, longest);
            // Medido en Desktop 2.161: sin cadenas no hay página (R151) y un "" exige el byte de página en 1,
            // o falla el DBCC del almacén de cadenas (R153).
            let pages = !list.is_empty();
            put_u64(&mut o, u64::from(pages)); // paginas
            if pages {
                put_u64(&mut o, u64::from(huffman)); // mascara
                o.push(u8::from(list.iter().any(String::is_empty)));
                put_u64(&mut o, 0); // indice inicial
                put_u64(&mut o, list.len() as u64);
                o.push(u8::from(huffman));
                o.extend_from_slice(&[0xDD, 0xCC, 0xBB, 0xAA]);
                if huffman {
                    o.extend(compressed);
                } else {
                    put_u64(&mut o, 0); // espacio libre
                    put_u64(&mut o, chars.len() as u64);
                    put_u64(&mut o, chars.len() as u64 * 2);
                    for c in &chars {
                        o.extend_from_slice(&c.to_le_bytes());
                    }
                }
                o.extend_from_slice(&[0xCD, 0xAB, 0xCD, 0xAB]);
            }
            put_u64(&mut o, offs.len() as u64);
            put_u32(&mut o, 8);
            for off in &offs {
                put_u32(&mut o, *off);
                put_u32(&mut o, 0);
            }
            Ok((o, ids, 2, list.len() as u64))
        }
        6 | 10 | 11 => {
            let mut map: HashMap<i64, u32> = HashMap::new();
            let mut list: Vec<i64> = Vec::new();
            for v in &col.values {
                let x = match v {
                    Value::Null => {
                        ids.push(2);
                        continue;
                    }
                    Value::Int(i) | Value::Currency(i) => *i,
                    Value::Bool(b) => *b as i64,
                    other => return Err(DmError::Format(format!("valor {other:?} en columna entera"))),
                };
                let n = list.len() as u32;
                let id = *map.entry(x).or_insert_with(|| {
                    list.push(x);
                    n
                });
                ids.push(id + 3);
            }
            let list = sort_dictionary(list, &mut ids, i64::cmp);
            let wide = list.iter().any(|&x| x < i32::MIN as i64 || x > i32::MAX as i64);
            let es = if wide { 8u32 } else { 4 };
            hash_head(&mut o, 0, [-1, 8, 64, 6, -1, -1]);
            put_u64(&mut o, list.len() as u64);
            put_u32(&mut o, es);
            for x in &list {
                if wide {
                    o.extend_from_slice(&x.to_le_bytes());
                } else {
                    o.extend_from_slice(&(*x as i32).to_le_bytes());
                }
            }
            Ok((o, ids, 0, list.len() as u64))
        }
        8 | 9 => {
            let mut map: HashMap<u64, u32> = HashMap::new();
            let mut list: Vec<f64> = Vec::new();
            for v in &col.values {
                let x = match v {
                    Value::Null => {
                        ids.push(2);
                        continue;
                    }
                    Value::Float(f) | Value::Date(f) => *f,
                    Value::Int(i) => *i as f64,
                    other => return Err(DmError::Format(format!("valor {other:?} en columna decimal/fecha"))),
                };
                let key = if x == 0.0 { 0.0f64.to_bits() } else { x.to_bits() };
                let n = list.len() as u32;
                let id = *map.entry(key).or_insert_with(|| {
                    list.push(x);
                    n
                });
                ids.push(id + 3);
            }
            let list = sort_dictionary(list, &mut ids, f64::total_cmp);
            hash_head(&mut o, 1, [-1, 16, 64, 3, -1, -1]);
            put_u64(&mut o, list.len() as u64);
            put_u32(&mut o, 8);
            for x in &list {
                o.extend_from_slice(&x.to_le_bytes());
            }
            Ok((o, ids, 1, list.len() as u64))
        }
        t => Err(DmError::Format(format!("tipo de dato TOM {t} sin escritor"))),
    }
}

/// Base64 estandar con relleno (texto de las columnas binarias).
pub fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len() / 3 * 4 + 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

/// Longitud minima de una racha para codificarla como RLE en el perfil Desktop (hipotesis: las muestras muestran
/// rachas RLE de 84+ y bloques bit-packed para el resto).
const RLE_MIN: usize = 8;

/// Segmento codificado: entradas `(valor, repeticiones)` o marcador bit-packed `(0xFFFFFFFF - ya_empacado, cuantas)`.
struct Seg {
    rows: u64,
    min_id: u32,
    max_id: u32,
    has_nulls: bool,
    class: u32,
    entries: Vec<(u32, u32)>,
    packed_vals: Vec<u32>,
    words: Vec<u64>,
    rle_runs: u64,
    packed_blocks: u64,
}

fn pack_words(vals: &[u32], base: u32, w: u32) -> Vec<u64> {
    let per = (64 / w) as usize;
    let mut words = vec![0u64; (vals.len() + per - 1) / per];
    for (i, &v) in vals.iter().enumerate() {
        words[i / per] |= ((v - base) as u64) << ((i % per) as u32 * w);
    }
    words
}

fn seg_stats(ids: &[u32]) -> (bool, u32, u32) {
    let has_nulls = ids.iter().any(|&i| i == 2);
    let nn = ids.iter().copied().filter(|&i| i != 2);
    let (min_id, max_id) = nn.fold((u32::MAX, 0u32), |(a, b), i| (a.min(i), b.max(i)));
    let (min_id, max_id) = if min_id == u32::MAX { (2, 2) } else { (min_id, max_id) };
    (has_nulls, min_id, max_id)
}

/// Con varios segmentos todos se empaquetan sobre la base de la columna: Desktop no usa la minima de
/// cada segmento y leia `K - 8388608` en el segundo (R161, medido en 2.161).
fn column_base((has_nulls, min_id, max_id): (bool, u32, u32), floor: Option<u32>) -> (bool, u32, u32) {
    (has_nulls, floor.unwrap_or(min_id), max_id)
}

/// Perfil 0 (historico): un unico marcador bit-packed con todas las filas.
fn encode_segment(ids: &[u32], floor: Option<u32>) -> Seg {
    let (has_nulls, min_id, max_id) = column_base(seg_stats(ids), floor);
    let base = if has_nulls { 2 } else { min_id };
    let need = bits_for(max_id.saturating_sub(base) as u64);
    let (w, class) = width_class(need);
    let words = pack_words(ids, base, w);
    let mut entries = vec![(0xFFFF_FFFF, ids.len() as u32)];
    entries.resize(16, (0, 0));
    Seg {
        rows: ids.len() as u64,
        min_id,
        max_id,
        has_nulls,
        class,
        entries,
        packed_vals: ids.to_vec(),
        words,
        rle_runs: 0,
        packed_blocks: 1,
    }
}

/// Perfil Desktop: rachas de `>= RLE_MIN` valores iguales como entradas RLE; el resto en bloques bit-packed
/// (un marcador `0xFFFFFFFF - ya_empacado` por bloque), todo en orden de fila. Entradas con relleno `(0,0)` a multiplo de 16.
fn encode_segment_desktop(ids: &[u32], floor: Option<u32>) -> Seg {
    let (has_nulls, min_id, max_id) = column_base(seg_stats(ids), floor);
    let base = if has_nulls { 2 } else { min_id };
    let mut entries: Vec<(u32, u32)> = Vec::new();
    let mut all_packed: Vec<u32> = Vec::new();
    let mut pending = 0usize;
    let mut packed_done = 0u64;
    let mut i = 0;
    while i < ids.len() {
        let mut j = i + 1;
        while j < ids.len() && ids[j] == ids[i] {
            j += 1;
        }
        let run = j - i;
        if run >= RLE_MIN {
            if pending > 0 {
                entries.push((((0xFFFF_FFFFu64).wrapping_sub(packed_done)) as u32, pending as u32));
                packed_done += pending as u64;
                pending = 0;
            }
            entries.push((ids[i], run as u32));
        } else {
            all_packed.extend_from_slice(&ids[i..j]);
            pending += run;
        }
        i = j;
    }
    if pending > 0 {
        entries.push((((0xFFFF_FFFFu64).wrapping_sub(packed_done)) as u64 as u32, pending as u32));
    }
    // cuenta de marcadores/bloques y rachas: un marcador cumple dv + consumidas == 0xFFFFFFFF
    let mut markers = 0u64;
    let mut pd = 0u64;
    let mut runs = 0u64;
    for &(dv, rep) in &entries {
        if dv as u64 + pd == 0xFFFF_FFFF {
            markers += 1;
            pd += rep as u64;
        } else {
            runs += 1;
        }
    }
    // ancho sobre los valores empaquetados (id - base); si no hay ninguno, sobre todos los ids
    let src: &[u32] = if all_packed.is_empty() { ids } else { &all_packed };
    let need = bits_for(src.iter().fold(0u64, |a, &v| a.max(v.saturating_sub(base) as u64)).max(1));
    let (w, class) = width_class(need);
    // relleno a multiplo de 16 (minimo 16 entradas)
    while entries.len() < 16 || entries.len() % 16 != 0 {
        entries.push((0, 0));
    }
    Seg {
        rows: ids.len() as u64,
        min_id,
        max_id,
        has_nulls,
        class,
        entries,
        packed_vals: all_packed.clone(),
        words: pack_words(&all_packed, base, w),
        rle_runs: runs,
        packed_blocks: markers,
    }
}

/// Codificacion por valor de una columna de moneda (como Desktop): enteros internos (valor x 10^4) divididos por la mayor potencia de 10
/// (hasta 10^4) comun a todos; BaseId = minimo - 3 (el menor id de datos es 3); nulos = id 2.
fn value_encode_currency(col: &ColumnData) -> Result<(Vec<u32>, i64, f64, u64), DmError> {
    let mut vals: Vec<Option<i64>> = Vec::with_capacity(col.values.len());
    for v in &col.values {
        vals.push(match v {
            Value::Null => None,
            Value::Currency(i) | Value::Int(i) => Some(*i),
            other => return Err(DmError::Format(format!("valor {other:?} en columna de moneda"))),
        });
    }
    let mut g = 10_000i64;
    while g > 1 && vals.iter().flatten().any(|x| x % g != 0) {
        g /= 10;
    }
    let ints: Vec<Option<i64>> = vals.iter().map(|v| v.map(|x| x / g)).collect();
    let min = ints.iter().flatten().copied().min().unwrap_or(3);
    let base = min - 3;
    let mut seen = std::collections::HashSet::new();
    let ids = ints
        .iter()
        .map(|v| match v {
            None => 2u32,
            Some(x) => {
                seen.insert(*x);
                (*x - base) as u32
            }
        })
        .collect();
    Ok((ids, base, 1.0 / g as f64, seen.len() as u64))
}

/// `profile` 0 = disposicion historica; 1 = la medida en los `.pbix` de Desktop (RLE + bit-packed, estadisticas reales).
pub fn encode_column(col: &ColumnData, profile: u8) -> Result<EncodedColumn, DmError> {
    encode_column_with_locale(col, profile, 1033)
}

pub(super) fn encode_column_with_locale(col: &ColumnData, profile: u8, lcid: u32) -> Result<EncodedColumn, DmError> {
    // Moneda con vacios: por diccionario. Materializada por valor, Desktop exige un indice hash
    // (`H$….hidx`) que no escribimos, y el modelo no carga.
    let (dictionary, ids, dict_type, distinct, value) = if col.data_type == 10 && !col.values.contains(&Value::Null) {
        let (ids, base, mag, distinct) = value_encode_currency(col)?;
        (Vec::new(), ids, -1, distinct, Some((base, mag)))
    } else {
        let (d, i, t, n) = build_dictionary(col, lcid)?;
        (d, i, t, n, None)
    };
    if !dictionary.is_empty() {
        crate::validate::vertipaq_dictionary(&dictionary, col.data_type, lcid).map_err(DmError::Format)?;
    }
    let desktop = profile >= 1;
    let segs: Vec<Seg> = if ids.is_empty() {
        vec![if desktop { encode_segment_desktop(&[], None) } else { encode_segment(&[], None) }]
    } else {
        let floor = (ids.len() > SEGMENT_ROWS).then(|| {
            let (has_nulls, min_id, _) = seg_stats(&ids);
            if has_nulls { 2 } else { min_id }
        });
        ids.chunks(SEGMENT_ROWS)
            .map(|c| if desktop { encode_segment_desktop(c, floor) } else { encode_segment(c, floor) })
            .collect()
    };
    // estadisticas del diccionario de cadenas (minimo/maximo lexicografico y longitud maxima en caracteres UTF-16)
    let str_stats = if matches!(col.data_type, 2 | 17) {
        let mut set = std::collections::BTreeSet::new();
        let mut maxlen = 0u64;
        for v in &col.values {
            if let Value::Str(s) = v {
                maxlen = maxlen.max(s.encode_utf16().count() as u64);
                set.insert(s.clone());
            }
        }
        match (set.iter().next(), set.iter().next_back()) {
            (Some(a), Some(b)) => Some((a.clone(), b.clone(), maxlen)),
            _ => None,
        }
    } else {
        None
    };
    let mut idf = Vec::new();
    let mut meta = Vec::new();
    let first_run_value = |s: &Seg| {
        if s.has_nulls && s.rle_runs == 0 {
            XM_DATA_ID_NULL as u32
        } else if desktop {
            s.entries.iter().find(|e| e.0 != 0xFFFF_FFFF && e.1 != 0).map_or(s.min_id, |e| e.0)
        } else {
            3
        }
    };
    meta.extend_from_slice(b"<1:CP\0");
    put_u64(&mut meta, segs.len() as u64);
    for s in &segs {
        // .idf: entradas (la primera historica: tramo bit-packed desde 0), relleno a 16, y las palabras
        put_u64(&mut idf, s.entries.len() as u64);
        for &(dv, rep) in &s.entries {
            put_u32(&mut idf, dv);
            put_u32(&mut idf, rep);
        }
        put_u64(&mut idf, s.words.len() as u64);
        for w in &s.words {
            put_u64(&mut idf, *w);
        }
        // .idfmeta
        meta.extend_from_slice(b"<1:CS\0");
        put_u64(&mut meta, s.rows);
        put_u64(&mut meta, 1);
        put_u32(&mut meta, 703066);
        put_u32(&mut meta, s.class);
        if desktop {
            put_u64(&mut meta, 12); // bookmark_bits (medido: 12 en las muestras)
        } else {
            put_u64(&mut meta, 1);
        }
        put_u64(&mut meta, 32);
        put_u64(&mut meta, if desktop { 4 + 2 * s.rle_runs } else { 4 });
        meta.push(0);
        put_u32(&mut meta, first_run_value(s));
        meta.extend_from_slice(b"<1:SS\0");
        put_u64(&mut meta, 0);
        put_u32(&mut meta, s.min_id);
        put_u32(&mut meta, s.max_id);
        put_u32(&mut meta, 2);
        meta.extend_from_slice(&(-1i64).to_le_bytes());
        put_u64(&mut meta, s.rows);
        meta.push(s.has_nulls as u8);
        put_u64(&mut meta, if desktop { s.rle_runs } else { 0 });
        put_u64(&mut meta, if desktop { s.packed_blocks } else { 1 });
        meta.extend_from_slice(b"SS:1>\0");
        meta.push(1);
        meta.extend_from_slice(b"<1:CS\0");
        put_u64(&mut meta, s.packed_vals.len() as u64);
        put_u64(&mut meta, 0);
        meta.push(0);
        meta.extend_from_slice(b"CS:1>\0");
        meta.extend_from_slice(b"CS:1>\0");
    }
    meta.extend_from_slice(b"CP:1>\0");
    meta.extend_from_slice(b"<1:SDOs\0");
    for s in &segs {
        meta.extend_from_slice(b"<1:CSDOs\0");
        meta.extend_from_slice(&0i64.to_le_bytes());
        meta.extend_from_slice(&16i64.to_le_bytes());
        meta.extend_from_slice(b"<1:CSDOs\0");
        meta.extend_from_slice(&136i64.to_le_bytes());
        meta.extend_from_slice(&(s.words.len() as i64).to_le_bytes());
        meta.extend_from_slice(b"CSDOs:1>\0");
        meta.extend_from_slice(b"CSDOs:1>\0");
    }
    meta.extend_from_slice(b"SDOs:1>\0");
    crate::validate::vertipaq_column(&meta).map_err(DmError::Format)?;
    let (min_id, max_id) = segs.iter().fold((u32::MAX, 0), |(a, b), s| (a.min(s.min_id), b.max(s.max_id)));
    Ok(EncodedColumn {
        dictionary,
        idf,
        idfmeta: meta,
        distinct,
        rows: col.values.len() as u64,
        min_id,
        max_id,
        has_nulls: segs.iter().any(|s| s.has_nulls),
        dict_type,
        value,
        rle_runs: segs.iter().map(|s| s.rle_runs).sum(),
        packed_blocks: segs.iter().map(|s| s.packed_blocks).sum(),
        first_run: segs.first().map_or(3, first_run_value),
        str_stats,
        ids,
    })
}

#[cfg(test)]
mod segment_base_tests {
    use super::*;

    #[test]
    fn later_segments_pack_over_the_column_base() {
        for s in [encode_segment(&[11, 12], Some(3)), encode_segment_desktop(&[11, 12], Some(3))] {
            assert_eq!((s.min_id, s.max_id), (3, 12));
            assert_eq!(s.words, pack_words(&[11, 12], 3, width_class(bits_for(9)).0));
        }
    }
}
