//! `.pbix` con datos: `DataModel` = (XPress9) + ABF + metadatos SQLite + almacenes columnares VertiPaq.
//! Especificacion propia y procedencia de cada dato del formato: `notes/37-pbix-datamodel.md`.
//! Todos los lectores aplican limites (tamano, filas, segmentos, archivos) y no entran en panico con datos corruptos.

pub mod abf;
pub mod abf_write;
pub mod hierarchy_write;
pub mod meta;
pub mod model_read;
pub mod model_write;
pub mod tmsl_enrich;
pub mod vertipaq;
pub mod vertipaq_write;
pub mod xpress8;
pub mod xpress9;
pub mod xpress9_dec;

use abf::Abf;
use vertipaq::{Dict, XM_DATA_ID_NULL, XM_FIRST_DATA_ID};

#[derive(Debug)]
pub enum DmError {
    Format(String),
    Limit(&'static str),
    Unsupported(&'static str),
    Sqlite(String),
}
impl std::fmt::Display for DmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DmError::Format(s) => write!(f, "formato invalido: {s}"),
            DmError::Limit(s) => write!(f, "limite de seguridad: {s}"),
            DmError::Unsupported(s) => write!(f, "no soportado: {s}"),
            DmError::Sqlite(s) => write!(f, "metadatos SQLite: {s}"),
        }
    }
}
impl std::error::Error for DmError {}

/// Valor de una celda ya tipado segun el tipo de dato TOM de la columna.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Binary(Vec<u8>),
    /// Dias desde 1899-12-30 (fecha OLE), con fraccion.
    Date(f64),
    /// Moneda fija: unidades de 1/10000.
    Currency(i64),
}

#[derive(Debug, Clone)]
pub struct ColumnData {
    pub name: String,
    /// Codigo `ExplicitDataType` de TOM: 2 texto, 6 entero, 8 decimal, 9 fecha, 10 moneda, 11 booleano, 17 binario.
    pub data_type: u32,
    pub values: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct TableData {
    pub name: String,
    pub columns: Vec<ColumnData>,
}
impl TableData {
    pub fn rows(&self) -> usize {
        self.columns.first().map_or(0, |c| c.values.len())
    }
}

/// Presupuesto comun de lectura: celdas materializadas (todas las columnas) y bytes de texto clonado. Se comprueba ANTES de reservar o clonar.
pub const MAX_CELLS: u64 = 100_000_000;
pub const MAX_STR_BYTES: u64 = 2 << 30;

struct Budget {
    cells: u64,
    str_bytes: u64,
}

/// Lee todas las tablas con datos de un ABF ya descomprimido.
pub fn read_tables(abf: &Abf) -> Result<Vec<TableData>, DmError> {
    read_tables_with_limits(abf, MAX_CELLS, MAX_STR_BYTES)
}

/// `read_tables` con topes explicitos de celdas totales y de bytes de texto (suma de todas las columnas).
pub fn read_tables_with_limits(abf: &Abf, max_cells: u64, max_str_bytes: u64) -> Result<Vec<TableData>, DmError> {
    read_tables_impl(abf, max_cells, max_str_bytes, false)
}

/// Reads binary dictionary entries as their original base64 text.
pub fn read_tables_with_encoded_binary(abf: &Abf) -> Result<Vec<TableData>, DmError> {
    read_tables_impl(abf, MAX_CELLS, MAX_STR_BYTES, true)
}

fn read_tables_impl(abf: &Abf, max_cells: u64, max_str_bytes: u64, encoded_binary: bool) -> Result<Vec<TableData>, DmError> {
    let cols = meta::read_columns(abf)?;
    let mut budget = Budget { cells: max_cells, str_bytes: max_str_bytes };
    let mut tables: Vec<TableData> = Vec::new();
    for c in cols {
        let values = read_column(abf, &c, &mut budget, encoded_binary)?;
        let col = ColumnData { name: c.column.clone(), data_type: c.data_type, values };
        match tables.iter_mut().find(|t| t.name == c.table) {
            Some(t) => t.columns.push(col),
            None => tables.push(TableData { name: c.table.clone(), columns: vec![col] }),
        }
    }
    Ok(tables)
}

fn read_column(abf: &Abf, c: &meta::ColMeta, budget: &mut Budget, encoded_binary: bool) -> Result<Vec<Value>, DmError> {
    let dict = match &c.dictionary {
        Some(f) => Some(vertipaq::parse_dictionary(abf.by_name(f).ok_or_else(|| DmError::Format(format!("falta {f}")))?)?),
        None => None,
    };
    let mut out = Vec::new();
    for idf in &c.idfs {
        let mbytes = abf.by_name(&format!("{idf}meta")).ok_or_else(|| DmError::Format(format!("falta {idf}meta")))?;
        let metas = vertipaq::parse_idfmeta(mbytes)?;
        let segs = vertipaq::parse_idf(abf.by_name(idf).ok_or_else(|| DmError::Format(format!("falta {idf}")))?)?;
        if segs.len() < metas.len() {
            return Err(DmError::Format("idf tiene menos segmentos que idfmeta".into()));
        }
        for (seg, m) in segs.iter().zip(&metas) {
            if c.dictionary.is_none() && c.hidx.is_none() && c.idfs.is_empty() {
                // columna sin almacenamiento propio: solo cuenta filas
                if m.records > budget.cells {
                    return Err(DmError::Limit("demasiadas celdas en el modelo"));
                }
                budget.cells -= m.records;
                out.extend(std::iter::repeat(Value::Null).take(m.records as usize));
                continue;
            }
            let base = if m.has_nulls { XM_DATA_ID_NULL } else { m.min_data_id as i64 };
            let ids = vertipaq::decode_segment_max(seg, m, base, budget.cells)?;
            if out.len() as u64 + ids.len() as u64 > vertipaq::MAX_ROWS {
                return Err(DmError::Limit("demasiadas filas"));
            }
            budget.cells -= ids.len() as u64;
            out.reserve(ids.len());
            for id in ids {
                let v = match &dict {
                    Some(d) => dict_value(d, id, c.data_type, encoded_binary),
                    None => hidx_value(id, m.has_nulls, c),
                };
                if let Value::Str(s) = &v {
                    let n = s.len() as u64;
                    if n > budget.str_bytes {
                        return Err(DmError::Limit("demasiado texto en el modelo"));
                    }
                    budget.str_bytes -= n;
                }
                out.push(v);
            }
        }
    }
    Ok(out)
}

fn dict_value(d: &Dict, id: i64, ty: u32, encoded_binary: bool) -> Value {
    let code = id - XM_FIRST_DATA_ID;
    if code < 0 || code as usize >= d.len() {
        return Value::Null;
    }
    let i = code as usize;
    match d {
        Dict::Str(v) if ty == 17 && !encoded_binary => base64(&v[i]).map_or_else(|| Value::Str(v[i].clone()), Value::Binary),
        Dict::Str(v) => Value::Str(v[i].clone()),
        Dict::Long(v) => typed_num(v[i] as f64, Some(v[i]), ty),
        Dict::Real(v) => typed_num(v[i], None, ty),
    }
}

fn hidx_value(id: i64, has_nulls: bool, c: &meta::ColMeta) -> Value {
    if has_nulls && id == XM_DATA_ID_NULL {
        return Value::Null;
    }
    let mag = if c.magnitude == 0.0 { 1.0 } else { c.magnitude };
    let x = (id as f64 + c.base_id) / mag;
    typed_num(x, None, c.data_type)
}

fn typed_num(x: f64, exact: Option<i64>, ty: u32) -> Value {
    match ty {
        6 => Value::Int(exact.unwrap_or(x.round() as i64)),
        9 => Value::Date(x),
        10 => Value::Currency(exact.unwrap_or(x.round() as i64)),
        11 => Value::Bool(x != 0.0),
        _ => match exact {
            Some(i) if ty != 8 => Value::Int(i),
            _ => Value::Float(x),
        },
    }
}

/// Base64 estandar tolerante a espacios y saltos de linea (las columnas binarias se guardan como texto base64).
fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut n) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | 13 | 10 | 9 => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
            acc &= (1 << n) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_binary_round_trip_keeps_line_breaks() {
        let text = "QUJD\r\nREVG\nRw==";
        let tables = [TableData {
            name: "District".into(),
            columns: vec![ColumnData {
                name: "Image".into(),
                data_type: 17,
                values: vec![Value::Str(text.into())],
            }],
        }];
        let bytes = model_write::write_abf(&tables, &Default::default()).unwrap();
        let abf = Abf::parse(&bytes).unwrap();
        assert_eq!(read_tables_with_encoded_binary(&abf).unwrap()[0].columns[0].values, [Value::Str(text.into())]);
        assert_eq!(read_tables(&abf).unwrap()[0].columns[0].values, [Value::Binary(b"ABCDEFG".to_vec())]);
    }
}
