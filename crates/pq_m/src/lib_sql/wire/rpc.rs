//! TDS RPC request (`sp_executesql`) with typed parameters.
//!
//! The statement text and every value travel in separate fields: values are
//! never spliced into the SQL text. Encoding follows the public TDS
//! specification (MS-TDS), written from scratch.

use std::io;

/// Procedure id of `sp_executesql` in an RPC request.
const SP_EXECUTESQL: u16 = 10;
/// ALL_HEADERS with an empty transaction descriptor (TDS 7.2+).
pub(super) const ALL_HEADERS: [u8; 22] = [
    22, 0, 0, 0, 18, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0,
];
/// SQL Server accepts at most 2100 parameters per request.
pub(super) const MAX_PARAMS: usize = 2100;
/// Largest statement text (UTF-16 units) this client will send.
pub(super) const MAX_STATEMENT: usize = 1 << 20;
/// Longest text parameter declared as `nvarchar(n)`; longer uses `nvarchar(max)`.
const SHORT_TEXT: usize = 4000;
/// Largest text parameter (UTF-16 units) this client will send.
pub(super) const MAX_TEXT: usize = 1 << 24;
/// Latin1_General_CI_AS: the collation most drivers declare for text parameters.
const COLLATION: [u8; 5] = [0x09, 0x04, 0xd0, 0x00, 0x34];

/// A typed value bound to a statement parameter.
#[allow(dead_code)] // built by lib_sql::dq once it integrates
#[derive(Clone, Debug, PartialEq)]
pub enum SqlParam {
    /// SQL `NULL` (declared `nvarchar`).
    Null,
    Text(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    /// `decimal(precision, scale)`; the value is `unscaled / 10^scale`.
    Decimal {
        unscaled: i128,
        precision: u8,
        scale: u8,
    },
    /// `date`: days since 0001-01-01.
    Date(u32),
    /// `datetime2(7)`: days since 0001-01-01 and 100 ns ticks within the day.
    DateTime2 { days: u32, ticks: u64 },
}

fn bad() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

fn utf16(out: &mut Vec<u8>, text: &str) {
    out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn decimal_len(precision: u8) -> u8 {
    match precision {
        0..=9 => 5,
        10..=19 => 9,
        20..=28 => 13,
        _ => 17,
    }
}

impl SqlParam {
    fn declaration(&self) -> io::Result<String> {
        Ok(match self {
            Self::Null => format!("nvarchar({SHORT_TEXT})"),
            Self::Text(text) => match units(text) {
                n if n > MAX_TEXT => return Err(bad()),
                n if n > SHORT_TEXT => "nvarchar(max)".into(),
                _ => format!("nvarchar({SHORT_TEXT})"),
            },
            Self::Int(_) => "bigint".into(),
            Self::Float(f) if f.is_finite() => "float".into(),
            Self::Float(_) => return Err(bad()),
            Self::Bool(_) => "bit".into(),
            Self::Decimal {
                unscaled,
                precision,
                scale,
            } => {
                if !(1..=38).contains(precision)
                    || scale > precision
                    || unscaled.unsigned_abs() >= 10u128.pow(u32::from(*precision))
                {
                    return Err(bad());
                }
                format!("decimal({precision},{scale})")
            }
            Self::Date(days) if *days <= 3_652_058 => "date".into(),
            Self::DateTime2 { days, ticks } if *days <= 3_652_058 && *ticks < 864_000_000_000 => {
                "datetime2(7)".into()
            }
            Self::Date(_) | Self::DateTime2 { .. } => return Err(bad()),
        })
    }

    /// TYPE_INFO followed by the value, for a parameter that is not `NULL`.
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Null => {
                out.push(0xe7);
                out.extend(((SHORT_TEXT * 2) as u16).to_le_bytes());
                out.extend(COLLATION);
                out.extend(0xffffu16.to_le_bytes());
            }
            Self::Text(text) => {
                let len = units(text);
                out.push(0xe7);
                if len > SHORT_TEXT {
                    out.extend(0xffffu16.to_le_bytes());
                    out.extend(COLLATION);
                    out.extend(((len * 2) as u64).to_le_bytes());
                    out.extend(((len * 2) as u32).to_le_bytes());
                    utf16(out, text);
                    out.extend(0u32.to_le_bytes());
                } else {
                    out.extend(((SHORT_TEXT * 2) as u16).to_le_bytes());
                    out.extend(COLLATION);
                    out.extend(((len * 2) as u16).to_le_bytes());
                    utf16(out, text);
                }
            }
            Self::Int(n) => {
                out.extend([0x26, 8, 8]);
                out.extend(n.to_le_bytes());
            }
            Self::Float(f) => {
                out.extend([0x6d, 8, 8]);
                out.extend(f.to_le_bytes());
            }
            Self::Bool(b) => out.extend([0x68, 1, 1, u8::from(*b)]),
            Self::Decimal {
                unscaled,
                precision,
                scale,
            } => {
                let len = decimal_len(*precision);
                out.extend([0x6a, len, *precision, *scale, len, u8::from(*unscaled >= 0)]);
                out.extend(&unscaled.unsigned_abs().to_le_bytes()[..usize::from(len) - 1]);
            }
            Self::Date(days) => {
                out.extend([0x28, 3]);
                out.extend(&days.to_le_bytes()[..3]);
            }
            Self::DateTime2 { days, ticks } => {
                out.extend([0x2a, 7, 8]);
                out.extend(&ticks.to_le_bytes()[..5]);
                out.extend(&days.to_le_bytes()[..3]);
            }
        }
    }
}

/// Build the body of an RPC request (TDS packet type 0x03) running `stmt` with
/// `params` bound as `@p1`, `@p2`, ... through `sp_executesql`.
pub(super) fn request(stmt: &str, params: &[SqlParam]) -> io::Result<Vec<u8>> {
    if params.len() > MAX_PARAMS || stmt.is_empty() || units(stmt) > MAX_STATEMENT {
        return Err(bad());
    }
    let declared = params
        .iter()
        .enumerate()
        .map(|(i, p)| Ok(format!("@p{} {}", i + 1, p.declaration()?)))
        .collect::<io::Result<Vec<_>>>()?
        .join(", ");
    let mut out = ALL_HEADERS.to_vec();
    out.extend(0xffffu16.to_le_bytes());
    out.extend(SP_EXECUTESQL.to_le_bytes());
    out.extend(0u16.to_le_bytes()); // option flags
    // @stmt and @params are positional (empty name).
    let head: &[&str] = if params.is_empty() {
        &[stmt]
    } else {
        &[stmt, declared.as_str()]
    };
    for text in head {
        out.extend([0, 0]); // name length, status flags
        SqlParam::Text((*text).to_owned()).encode(&mut out);
    }
    for (i, param) in params.iter().enumerate() {
        let name = format!("@p{}", i + 1);
        out.push(name.len() as u8);
        utf16(&mut out, &name);
        out.push(0);
        param.encode(&mut out);
    }
    Ok(out)
}
