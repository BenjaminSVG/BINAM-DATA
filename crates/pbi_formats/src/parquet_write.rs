//! Flat, nullable Parquet tables with uncompressed PLAIN data pages.
//! Layout and field numbers follow https://parquet.apache.org/docs/file-format/.

use std::collections::HashSet;
use std::io::{self, Write};

const ROWS_PER_GROUP: usize = 8192;
const MAX_PAGE_BYTES: usize = 64 << 20;
const PLAIN: i64 = 0;
const RLE: i64 = 3;
const UNCOMPRESSED: i64 = 0;
const DATA_PAGE: i64 = 0;

/// Columns carry their types even when all cells are null or the table is empty.
pub enum ParquetValues<'a> {
    Text(&'a [Option<&'a str>]),
    Integer(&'a [Option<i64>]),
    /// The model's Decimal Number type, represented as IEEE-754 binary64.
    Decimal(&'a [Option<f64>]),
    Boolean(&'a [Option<bool>]),
    /// Days since 1970-01-01.
    Date(&'a [Option<i32>]),
    /// Microseconds since 1970-01-01 00:00:00 on the local timeline (no time zone).
    DateTime(&'a [Option<i64>]),
}

pub struct ParquetColumn<'a> {
    pub name: &'a str,
    pub values: ParquetValues<'a>,
}

impl ParquetValues<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Text(v) => v.len(),
            Self::Integer(v) | Self::DateTime(v) => v.len(),
            Self::Decimal(v) => v.len(),
            Self::Boolean(v) => v.len(),
            Self::Date(v) => v.len(),
        }
    }

    fn physical_type(&self) -> i64 {
        match self {
            Self::Boolean(_) => 0,                     // BOOLEAN
            Self::Date(_) => 1,                        // INT32
            Self::Integer(_) | Self::DateTime(_) => 2, // INT64
            Self::Decimal(_) => 5,                     // DOUBLE
            Self::Text(_) => 6,                        // BYTE_ARRAY
        }
    }

    fn present(&self, row: usize) -> bool {
        match self {
            Self::Text(v) => v[row].is_some(),
            Self::Integer(v) | Self::DateTime(v) => v[row].is_some(),
            Self::Decimal(v) => v[row].is_some(),
            Self::Boolean(v) => v[row].is_some(),
            Self::Date(v) => v[row].is_some(),
        }
    }

    fn page_end(&self, start: usize, end: usize) -> io::Result<usize> {
        let Self::Text(values) = self else {
            return Ok(end);
        };
        // Reserve the maximum definition-level overhead for this batch.
        let mut remaining = MAX_PAGE_BYTES - (end - start).div_ceil(8) - 8;
        for (index, cell) in values[start..end].iter().enumerate() {
            if let Some(text) = cell {
                if remaining < 4 || text.len() > remaining - 4 {
                    if index == 0 {
                        return Err(invalid("Parquet text exceeds the page size limit"));
                    }
                    return Ok(start + index);
                }
                remaining -= 4 + text.len();
            }
        }
        Ok(end)
    }

    fn schema(&self, name: &str, s: &mut Compact<'_>) {
        s.i32(1, self.physical_type());
        s.i32(3, 1); // OPTIONAL
        s.string(4, name);
        match self {
            Self::Text(_) => {
                s.i32(6, 0); // legacy UTF8
                s.structure(10, |logical| logical.structure(1, |_| {})); // STRING
            }
            Self::Date(_) => {
                s.i32(6, 6); // legacy DATE
                s.structure(10, |logical| logical.structure(6, |_| {})); // DATE
            }
            Self::DateTime(_) => {
                s.i32(6, 10); // legacy TIMESTAMP_MICROS
                s.structure(10, |logical| {
                    logical.structure(8, |timestamp| {
                        timestamp.field(1, 2); // isAdjustedToUTC = false
                        timestamp.structure(2, |unit| unit.structure(2, |_| {}));
                        // MICROS
                    });
                });
            }
            Self::Integer(_) | Self::Decimal(_) | Self::Boolean(_) => {}
        }
    }

    fn page(&self, start: usize, end: usize) -> (Vec<u8>, usize) {
        // V1 levels are length-prefixed. One bit per definition level, padded to eight.
        let mut levels = vec![];
        varint(&mut levels, ((end - start).div_ceil(8) as u64) << 1 | 1);
        let mut present = 0;
        for i in (start..end).step_by(8) {
            let mut byte = 0;
            for row in i..(i + 8).min(end) {
                let defined = self.present(row);
                present += usize::from(defined);
                byte |= u8::from(defined) << (row - i);
            }
            levels.push(byte);
        }
        let mut body = Vec::from((levels.len() as u32).to_le_bytes());
        body.extend(levels);
        match self {
            Self::Text(v) => {
                for text in v[start..end].iter().flatten() {
                    body.extend((text.len() as u32).to_le_bytes());
                    body.extend(text.as_bytes());
                }
            }
            Self::Integer(v) | Self::DateTime(v) => {
                for value in v[start..end].iter().flatten() {
                    body.extend(value.to_le_bytes());
                }
            }
            Self::Decimal(v) => {
                for value in v[start..end].iter().flatten() {
                    body.extend(value.to_le_bytes());
                }
            }
            Self::Boolean(v) => {
                let offset = body.len();
                body.resize(offset + present.div_ceil(8), 0);
                for (index, value) in v[start..end].iter().flatten().enumerate() {
                    body[offset + index / 8] |= u8::from(*value) << (index % 8);
                }
            }
            Self::Date(v) => {
                for value in v[start..end].iter().flatten() {
                    body.extend(value.to_le_bytes());
                }
            }
        }
        (body, end - start - present)
    }
}

/// Writes one table to a fresh output stream positioned at byte zero.
/// The caller should discard partial output on error.
pub fn write_parquet(
    mut output: impl Write,
    table: &str,
    columns: &[ParquetColumn<'_>],
) -> io::Result<()> {
    if columns.is_empty() || columns.len() >= i32::MAX as usize {
        return Err(invalid(
            "Parquet requires at least one column and a valid schema size",
        ));
    }
    let rows = columns[0].values.len();
    let mut names = HashSet::new();
    for column in columns {
        if column.name.is_empty() || !names.insert(column.name) {
            return Err(invalid("Parquet column names must be nonempty and unique"));
        }
        if column.values.len() != rows {
            return Err(invalid("Parquet columns must have the same row count"));
        }
    }

    output.write_all(b"PAR1")?;
    let mut offset = 4i64;
    let mut groups = Vec::new();
    for start in (0..rows).step_by(ROWS_PER_GROUP) {
        let end = start + ROWS_PER_GROUP.min(rows - start);
        let count = (end - start) as i64;
        let group_start = offset;
        let mut chunks = Vec::with_capacity(columns.len());
        for column in columns {
            let chunk_start = offset;
            let mut page_start = start;
            let mut nulls = 0;
            while page_start < end {
                let page_end = column.values.page_end(page_start, end)?;
                let (body, page_nulls) = column.values.page(page_start, page_end);
                let mut header = Vec::new();
                structure(&mut header, |s| {
                    s.i32(1, DATA_PAGE);
                    s.i32(2, body.len() as i64);
                    s.i32(3, body.len() as i64);
                    s.structure(5, |page| {
                        page.i32(1, (page_end - page_start) as i64);
                        page.i32(2, PLAIN);
                        page.i32(3, RLE);
                        page.i32(4, RLE);
                    });
                });
                let size = (header.len() + body.len()) as i64;
                offset = offset
                    .checked_add(size)
                    .ok_or_else(|| invalid("Parquet file too large"))?;
                output.write_all(&header)?;
                output.write_all(&body)?;
                nulls += page_nulls;
                page_start = page_end;
            }
            chunks.push((chunk_start, offset - chunk_start, nulls));
        }
        groups.push((count, offset - group_start, chunks));
    }

    let mut footer = Vec::new();
    structure(&mut footer, |s| {
        s.i32(1, 1); // format version
        s.list(2, STRUCT, columns.len() + 1, |out| {
            structure(out, |root| {
                root.string(4, if table.is_empty() { "schema" } else { table });
                root.i32(5, columns.len() as i64);
            });
            for column in columns {
                structure(out, |leaf| column.values.schema(column.name, leaf));
            }
        });
        s.i64(3, rows as i64);
        s.list(4, STRUCT, groups.len(), |out| {
            for (count, size, chunks) in groups {
                structure(out, |group| {
                    group.list(1, STRUCT, chunks.len(), |out| {
                        for (column, (offset, size, nulls)) in columns.iter().zip(chunks) {
                            structure(out, |chunk| {
                                chunk.i64(2, 0); // deprecated file_offset
                                chunk.structure(3, |meta| {
                                    meta.i32(1, column.values.physical_type());
                                    meta.list(2, I32, 2, |out| {
                                        zigzag(out, PLAIN);
                                        zigzag(out, RLE);
                                    });
                                    meta.list(3, BINARY, 1, |out| binary(out, column.name));
                                    meta.i32(4, UNCOMPRESSED);
                                    meta.i64(5, count);
                                    meta.i64(6, size);
                                    meta.i64(7, size);
                                    meta.i64(9, offset);
                                    meta.structure(12, |stats| stats.i64(3, nulls as i64));
                                });
                            });
                        }
                    });
                    group.i64(2, size);
                    group.i64(3, count);
                });
            }
        });
        s.string(6, "Binam Data");
    });
    let footer_len =
        u32::try_from(footer.len()).map_err(|_| invalid("Parquet footer too large"))?;
    output.write_all(&footer)?;
    output.write_all(&footer_len.to_le_bytes())?;
    output.write_all(b"PAR1")
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

// Thrift Compact Protocol. This writer emits struct fields in ascending order.
const I32: u8 = 5;
const I64: u8 = 6;
const BINARY: u8 = 8;
const LIST: u8 = 9;
const STRUCT: u8 = 12;

struct Compact<'a> {
    out: &'a mut Vec<u8>,
    last: u8,
}

fn structure(out: &mut Vec<u8>, fields: impl FnOnce(&mut Compact<'_>)) {
    fields(&mut Compact { out, last: 0 });
    out.push(0);
}

impl Compact<'_> {
    fn field(&mut self, id: u8, ty: u8) {
        let delta = id - self.last;
        debug_assert!((1..=15).contains(&delta));
        self.out.push(delta << 4 | ty);
        self.last = id;
    }

    fn i32(&mut self, id: u8, value: i64) {
        debug_assert!(i32::try_from(value).is_ok());
        self.field(id, I32);
        zigzag(self.out, value);
    }

    fn i64(&mut self, id: u8, value: i64) {
        self.field(id, I64);
        zigzag(self.out, value);
    }

    fn string(&mut self, id: u8, value: &str) {
        self.field(id, BINARY);
        binary(self.out, value);
    }

    fn structure(&mut self, id: u8, fields: impl FnOnce(&mut Compact<'_>)) {
        self.field(id, STRUCT);
        structure(self.out, fields);
    }

    fn list(&mut self, id: u8, ty: u8, len: usize, entries: impl FnOnce(&mut Vec<u8>)) {
        self.field(id, LIST);
        self.out.push((len.min(15) as u8) << 4 | ty);
        if len >= 15 {
            varint(self.out, len as u64);
        }
        entries(self.out);
    }
}

fn binary(out: &mut Vec<u8>, value: &str) {
    varint(out, value.len() as u64);
    out.extend(value.as_bytes());
}

fn zigzag(out: &mut Vec<u8>, value: i64) {
    varint(out, ((value as u64) << 1) ^ ((value >> 63) as u64));
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}
