use super::invalid;
use crate::value::{Table, Value};
use std::{io, rc::Rc};

const MAX_COLUMNS: usize = 1024;
// Imported tables are read whole; these bound memory, as in DirectQuery.
const MAX_ROWS: usize = 1_000_000;
const MAX_CELLS: usize = 20_000_000;

/// Marks an io error caused by a result-size limit (rows, cells or bytes).
#[derive(Debug)]
pub(super) struct Exceeded(pub(super) &'static str);

impl std::fmt::Display for Exceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "result exceeded the {} limit", self.0)
    }
}

impl std::error::Error for Exceeded {}

pub(super) fn exceeded(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, Exceeded(what))
}

pub(super) fn exceeded_limit(error: &io::Error) -> Option<&'static str> {
    error.get_ref()?.downcast_ref::<Exceeded>().map(|e| e.0)
}

struct Tokens<'a>(&'a [u8]);

impl<'a> Tokens<'a> {
    fn bytes(&mut self, count: usize) -> io::Result<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(count).ok_or_else(invalid)?;
        self.0 = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        Ok(self.bytes(N)?.try_into().unwrap())
    }

    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    fn short(&mut self) -> io::Result<usize> {
        Ok(u16::from_le_bytes(self.array()?) as usize)
    }

    fn text(&mut self, len: usize) -> io::Result<String> {
        unicode(self.bytes(len.checked_mul(2).ok_or_else(invalid)?)?)
    }

    fn payload(&mut self) -> io::Result<&'a [u8]> {
        let len = self.short()?;
        self.bytes(len)
    }

    fn done(&mut self) -> io::Result<bool> {
        let flags = self.short()?;
        self.bytes(10)?;
        if flags & 0x122 != 0 {
            return Err(invalid());
        }
        Ok(flags & 1 == 0)
    }
}

fn unicode(bytes: &[u8]) -> io::Result<String> {
    if bytes.len() % 2 != 0 {
        return Err(invalid());
    }
    char::decode_utf16(
        bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]])),
    )
    .collect::<Result<String, _>>()
    .map_err(|_| invalid())
}

pub(super) fn login(bytes: &[u8]) -> io::Result<()> {
    match login_reply(bytes)? {
        (true, None) => Ok(()),
        _ => Err(invalid()),
    }
}

pub(super) fn login_reply(bytes: &[u8]) -> io::Result<(bool, Option<&[u8]>)> {
    let mut tokens = Tokens(bytes);
    let mut ack = false;
    let mut sspi = None;
    while !tokens.0.is_empty() {
        match tokens.byte()? {
            0xad if !ack => {
                let payload = tokens.payload()?;
                if !matches!(payload.get(1), Some(0x74)) || payload.len() < 10 {
                    return Err(invalid());
                }
                ack = true;
            }
            0xe3 => {
                // Routing must be approved independently. This client never follows it.
                if !matches!(tokens.payload()?.first(), Some(1..=7 | 13 | 18)) {
                    return Err(invalid());
                }
            }
            0xab => {
                tokens.payload()?;
            }
            0xed if sspi.is_none() => sspi = Some(tokens.payload()?),
            0xfd if tokens.done()? && ack && tokens.0.is_empty() => return Ok((true, sspi)),
            _ => return Err(invalid()),
        }
    }
    match sspi {
        Some(token) if !ack => Ok((false, Some(token))),
        _ => Err(invalid()),
    }
}

#[derive(Clone, Copy)]
enum Column {
    Fixed(u8, usize),
    Nullable(u8, usize),
    Variable(u8, bool),
    Decimal(usize, u8),
    Temporal(u8, u8),
}

impl Column {
    fn parse(tokens: &mut Tokens<'_>) -> io::Result<Self> {
        tokens.bytes(6)?; // user type and flags
        let code = tokens.byte()?;
        let column = match code {
            0x30 | 0x32 => Self::Fixed(code, 1), // tinyint, bit
            0x34 => Self::Fixed(code, 2),
            0x38 | 0x3b | 0x3a | 0x7a => Self::Fixed(code, 4),
            0x7f | 0x3e | 0x3d | 0x3c => Self::Fixed(code, 8),
            0x24 | 0x26 | 0x68 | 0x6d | 0x6e | 0x6f => {
                Self::Nullable(code, tokens.byte()? as usize)
            }
            0x28 => Self::Nullable(code, 3), // date
            0x29..=0x2b => {
                let scale = tokens.byte()?;
                if scale > 7 {
                    return Err(invalid());
                }
                Self::Temporal(code, scale)
            }
            0x6a | 0x6c => {
                let max = tokens.byte()? as usize;
                let precision = tokens.byte()?;
                let scale = tokens.byte()?;
                if !matches!(max, 5 | 9 | 13 | 17) || precision > 38 || scale > precision {
                    return Err(invalid());
                }
                Self::Decimal(max, scale)
            }
            0xa5 | 0xad | 0xa7 | 0xaf | 0xe7 | 0xef => {
                let max = tokens.short()?;
                if matches!(code, 0xa7 | 0xaf | 0xe7 | 0xef) {
                    let collation = tokens.bytes(5)?;
                    // Legacy varchar code pages require a collation-aware decoder.
                    // Accept ASCII (or UTF-8 if explicitly declared by the collation).
                    if matches!(code, 0xa7 | 0xaf) {
                        if collation[3] & 4 != 0 {
                            return Ok(Self::Variable(0xf0, max == 0xffff));
                        }
                        if windows_1252(collation) {
                            return Ok(Self::Variable(0xf1, max == 0xffff));
                        }
                    }
                }
                Self::Variable(code, max == 0xffff)
            }
            _ => return Err(invalid()),
        };
        Ok(column)
    }

    fn value(self, tokens: &mut Tokens<'_>) -> io::Result<Value> {
        match self {
            Self::Fixed(code, size) => scalar(code, tokens.bytes(size)?),
            Self::Nullable(code, max) => {
                let len = tokens.byte()? as usize;
                if len == 0 {
                    return Ok(Value::Null);
                }
                if len > max {
                    return Err(invalid());
                }
                scalar(code, tokens.bytes(len)?)
            }
            Self::Decimal(size, scale) => {
                let len = tokens.byte()? as usize;
                if len == 0 {
                    return Ok(Value::Null);
                }
                // The server may use fewer bytes than the column maximum.
                if !matches!(len, 5 | 9 | 13 | 17) || len > size {
                    return Err(invalid());
                }
                let sign = match tokens.byte()? {
                    0 => -1.0,
                    1 => 1.0,
                    _ => return Err(invalid()),
                };
                let bytes = tokens.bytes(len - 1)?;
                let mut magnitude = [0; 16];
                magnitude[..bytes.len()].copy_from_slice(bytes);
                Ok(Value::Num(
                    sign * (u128::from_le_bytes(magnitude) as f64) / 10f64.powi(scale.into()),
                ))
            }
            Self::Temporal(code, scale) => {
                let len = tokens.byte()? as usize;
                if len == 0 {
                    return Ok(Value::Null);
                }
                temporal(code, scale, tokens.bytes(len)?)
            }
            Self::Variable(code, false) => {
                let len = tokens.short()?;
                if len == 0xffff {
                    Ok(Value::Null)
                } else {
                    variable(code, tokens.bytes(len)?)
                }
            }
            Self::Variable(code, true) => {
                let total = u64::from_le_bytes(tokens.array()?);
                if total == u64::MAX {
                    return Ok(Value::Null);
                }
                let mut data = Vec::new();
                loop {
                    let len = u32::from_le_bytes(tokens.array()?) as usize;
                    if len == 0 {
                        break;
                    }
                    data.extend_from_slice(tokens.bytes(len)?);
                }
                if total != u64::MAX - 1 && total != data.len() as u64 {
                    return Err(invalid());
                }
                variable(code, &data)
            }
        }
    }
}

fn date_days(bytes: [u8; 3]) -> io::Result<i64> {
    let [a, b, c] = bytes;
    let days = u32::from_le_bytes([a, b, c, 0]);
    if days > 3_652_058 {
        return Err(invalid());
    }
    Ok(i64::from(days) - 719_162)
}

fn temporal(code: u8, scale: u8, bytes: &[u8]) -> io::Result<Value> {
    use crate::lib_date::TDAY;
    let time_len = match scale {
        0..=2 => 3,
        3..=4 => 4,
        _ => 5,
    };
    let len = match code {
        0x29 => time_len,
        0x2a => time_len + 3,
        _ => time_len + 5,
    };
    if bytes.len() != len {
        return Err(invalid());
    }
    let mut time = [0; 8];
    time[..time_len].copy_from_slice(&bytes[..time_len]);
    let ticks = i64::from_le_bytes(time) * 10i64.pow(u32::from(7 - scale));
    if ticks >= TDAY {
        return Err(invalid());
    }
    if code == 0x29 {
        return Ok(Value::Time(ticks as f64 / 1e7));
    }
    let timestamp = date_days(bytes[time_len..time_len + 3].try_into().unwrap())? * TDAY + ticks;
    if code == 0x2a {
        return Ok(Value::DateTime(timestamp));
    }
    let offset = i16::from_le_bytes(bytes[time_len + 3..].try_into().unwrap());
    if !(-840..=840).contains(&offset) {
        return Err(invalid());
    }
    Ok(Value::DateTimeZone(
        timestamp + i64::from(offset) * 600_000_000,
        i32::from(offset),
    ))
}

/// Whether a `varchar` collation uses code page 1252: the SQL_Latin1_General_CP1
/// sort orders, or a Windows collation of a western European language.
fn windows_1252(collation: &[u8]) -> bool {
    match collation[4] {
        51..=54 => true,
        // English, German, Spanish, French, Italian, Dutch, Portuguese, Catalan,
        // Danish, Norwegian, Swedish and Finnish.
        0 => matches!(
            u16::from_le_bytes([collation[0], collation[1]]) & 0x3ff,
            0x03 | 0x06 | 0x07 | 0x09 | 0x0a | 0x0b | 0x0c | 0x10 | 0x13 | 0x14 | 0x16 | 0x1d
        ),
        _ => false,
    }
}

fn variable(code: u8, bytes: &[u8]) -> io::Result<Value> {
    match code {
        0xe7 | 0xef => Ok(Value::Text(unicode(bytes)?)),
        0xa7 | 0xaf if bytes.is_ascii() => Ok(Value::Text(
            String::from_utf8(bytes.to_vec()).map_err(|_| invalid())?,
        )),
        0xf0 => Ok(Value::Text(
            String::from_utf8(bytes.to_vec()).map_err(|_| invalid())?,
        )),
        0xf1 => crate::encoding::decode(bytes, Some(1252))
            .map(|text| Value::Text(text.into()))
            .map_err(|_| invalid()),
        0xa5 | 0xad => Ok(Value::Binary(Rc::new(bytes.to_vec()))),
        _ => Err(invalid()),
    }
}

fn scalar(code: u8, bytes: &[u8]) -> io::Result<Value> {
    fn array<const N: usize>(bytes: &[u8]) -> io::Result<[u8; N]> {
        bytes.try_into().map_err(|_| invalid())
    }
    let number = match (code, bytes.len()) {
        (0x32 | 0x68, 1) if bytes[0] <= 1 => return Ok(Value::Bool(bytes[0] == 1)),
        (0x30 | 0x26, 1) => bytes[0] as f64,
        (0x34 | 0x26, 2) => i16::from_le_bytes(array(bytes)?) as f64,
        (0x38 | 0x26, 4) => i32::from_le_bytes(array(bytes)?) as f64,
        (0x7f | 0x26, 8) => i64::from_le_bytes(array(bytes)?) as f64,
        (0x3b | 0x6d, 4) => f32::from_le_bytes(array(bytes)?) as f64,
        (0x3e | 0x6d, 8) => f64::from_le_bytes(array(bytes)?),
        (0x7a | 0x6e, 4) => i32::from_le_bytes(array(bytes)?) as f64 / 10000.0,
        (0x3c | 0x6e, 8) => {
            let high = i32::from_le_bytes(array(&bytes[..4])?) as i64;
            let low = u32::from_le_bytes(array(&bytes[4..])?) as i64;
            ((high << 32) | low) as f64 / 10000.0
        }
        (0x28, 3) => {
            return Ok(Value::Date(date_days(array(bytes)?)?));
        }
        (0x3d | 0x6f, 8) => {
            let days = i32::from_le_bytes(array(&bytes[..4])?) as i64 - 25567;
            let part = u32::from_le_bytes(array(&bytes[4..])?) as i64;
            let ticks = days
                .checked_mul(crate::lib_date::TDAY)
                .ok_or_else(invalid)?;
            return Ok(Value::DateTime(
                ticks.checked_add(part * 100_000 / 3).ok_or_else(invalid)?,
            ));
        }
        (0x3a | 0x6f, 4) => {
            let days = u16::from_le_bytes(array(&bytes[..2])?) as i64 - 25567;
            let minutes = u16::from_le_bytes(array(&bytes[2..])?) as i64;
            return Ok(Value::DateTime(
                days * crate::lib_date::TDAY + minutes * 600_000_000,
            ));
        }
        (0x24, 16) => {
            let a = u32::from_le_bytes(array(&bytes[..4])?);
            let b = u16::from_le_bytes(array(&bytes[4..6])?);
            let c = u16::from_le_bytes(array(&bytes[6..8])?);
            let d = u16::from_be_bytes(array(&bytes[8..10])?);
            let e = bytes[10..]
                .iter()
                .fold(0u64, |n, b| (n << 8) | u64::from(*b));
            return Ok(Value::Text(format!(
                "{a:08x}-{b:04x}-{c:04x}-{d:04x}-{e:012x}"
            )));
        }
        _ => return Err(invalid()),
    };
    Ok(Value::Num(number))
}

pub(super) fn table(bytes: &[u8]) -> io::Result<Table> {
    table_limited(bytes, MAX_ROWS, MAX_CELLS)
}

pub(super) fn table_limited(
    bytes: &[u8],
    max_rows: usize,
    max_cells: usize,
) -> io::Result<Table> {
    let mut tokens = Tokens(bytes);
    let mut names = Vec::new();
    let mut columns = Vec::new();
    let mut used = std::collections::HashSet::new();
    let mut rows = Vec::new();
    while !tokens.0.is_empty() {
        let kind = tokens.byte()?;
        match kind {
            0x81 if columns.is_empty() => {
                let len = tokens.short()?;
                if !(1..=MAX_COLUMNS).contains(&len) {
                    return Err(invalid());
                }
                for index in 0..len {
                    columns.push(Column::parse(&mut tokens)?);
                    let chars = tokens.byte()?;
                    let name = tokens.text(chars as usize)?;
                    let base = if name.is_empty() {
                        format!("Column{}", index + 1)
                    } else {
                        name
                    };
                    let mut name = base.clone();
                    let mut suffix = 1;
                    while !used.insert(name.clone()) {
                        name = format!("{base}.{suffix}");
                        suffix += 1;
                    }
                    names.push(name);
                }
            }
            0xd1 | 0xd2 if !columns.is_empty() => {
                if rows.len() >= max_rows {
                    return Err(exceeded("row"));
                }
                if (rows.len() + 1).saturating_mul(columns.len()) > max_cells {
                    return Err(exceeded("cell"));
                }
                let nulls = if kind == 0xd2 {
                    tokens.bytes(columns.len().div_ceil(8))?
                } else {
                    &[]
                };
                let mut row = Vec::with_capacity(columns.len());
                for (index, column) in columns.iter().enumerate() {
                    if nulls
                        .get(index / 8)
                        .is_some_and(|mask| mask & (1 << (index % 8)) != 0)
                    {
                        row.push(Value::Null);
                    } else {
                        row.push(column.value(&mut tokens)?);
                    }
                }
                rows.push(row);
            }
            0xab | 0xa4 | 0xa5 | 0xa9 => {
                tokens.payload()?;
            }
            0x79 => {
                tokens.bytes(4)?; // RETURNSTATUS of sp_executesql
            }
            0xfd | 0xfe | 0xff => {
                if tokens.done()? {
                    if columns.is_empty() || !tokens.0.is_empty() {
                        return Err(invalid());
                    }
                    return Ok(Table::new(names, rows));
                }
            }
            _ => return Err(invalid()),
        }
    }
    Err(invalid())
}

#[cfg(test)]
mod import_tests {
    use super::*;

    fn result(column: &[u8], rows: usize, row: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0x81, 1, 0, 0, 0, 0, 0, 0, 0];
        bytes.extend_from_slice(column);
        bytes.push(0); // unnamed column
        for _ in 0..rows {
            bytes.push(0xd1);
            bytes.extend_from_slice(row);
        }
        bytes.extend([0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        bytes
    }

    #[test]
    fn varchar_in_code_page_1252() {
        // SQL_Latin1_General_CP1_CI_AS (sort id 52).
        let column = [0xa7, 20, 0, 0x09, 0x04, 0xd0, 0x00, 0x34];
        let read = table(&result(&column, 1, b"\x05\x00Jos\xe9\x80")).unwrap();
        assert_eq!(read.rows[0][0], Value::text("José€"));
    }

    #[test]
    fn decimal_shorter_than_the_column_maximum() {
        // decimal(12,2) sent with 4 magnitude bytes, as SQL Server does.
        let column = [0x6a, 9, 12, 2];
        let read = table(&result(&column, 1, &[5, 1, 0x89, 0, 0, 0])).unwrap();
        assert_eq!(read.rows[0][0], Value::Num(1.37));
    }

    #[test]
    fn imports_more_than_ten_thousand_rows() {
        let read = table(&result(&[0x38], 25_000, &[1, 0, 0, 0])).unwrap();
        assert_eq!(read.rows.len(), 25_000);
    }
}
