//! Parquet.Metadata: the footer of a Parquet file as an M record (shape measured in Power BI Desktop 2.160, notes/44-medicion-dax-m.md):
//! `Version`, `Schema` (table), `NumRows`, `RowGroups` (table with a nested `Columns` table), `KeyValueMetadata` (record), `CreatedBy`,
//! `ColumnOrders` (list of records). Enumerations are written with their names from the public Apache Parquet format specification.

use super::{f, fi, fl, fs, Rd, T};
use crate::value::*;
use std::rc::Rc;

const SORRY: &str = "We're sorry, an error occurred during evaluation.";
const NOT_PARQUET: &str = "This does not appear to be a valid Parquet file.";

fn name(n: Option<i64>, names: &[&str]) -> Value {
    n.and_then(|i| usize::try_from(i).ok()).and_then(|i| names.get(i)).map_or(Value::Null, |s| Value::text(*s))
}

fn int(t: &T, id: i16) -> Value {
    fi(t, id).map_or(Value::Null, |i| Value::Num(i as f64))
}

fn text(t: &T, id: i16) -> Value {
    fs(t, id).map_or(Value::Null, Value::text)
}

fn bin(t: &T, id: i16) -> Value {
    match f(t, id) {
        Some(T::Bin(b)) => Value::Binary(Rc::new(b.clone())),
        _ => Value::Null,
    }
}

fn unit(t: Option<&T>) -> Value {
    let n = t.map_or(Value::Null, |u| match u {
        T::S(v) => match v.first().map(|x| x.0) {
            Some(1) => Value::text("MILLIS"),
            Some(2) => Value::text("MICROS"),
            Some(3) => Value::text("NANOS"),
            _ => Value::Null,
        },
        _ => Value::Null,
    });
    Value::record(vec![("TimeUnit".into(), n)])
}

fn logical(t: &T) -> Value {
    let Some(T::S(v)) = f(t, 10) else { return Value::Null };
    let Some((id, body)) = v.first() else { return Value::Null };
    let n = |s: &str| ("LogicalType".to_string(), Value::text(s));
    let utc = || ("IsAdjustedToUTC".to_string(), Value::Bool(fi(body, 1) == Some(1)));
    Value::record(match id {
        1 => vec![n("STRING")],
        2 => vec![n("MAP")],
        3 => vec![n("LIST")],
        4 => vec![n("ENUM")],
        5 => vec![n("DECIMAL"), ("Scale".into(), int(body, 1)), ("Precision".into(), int(body, 2))],
        6 => vec![n("DATE")],
        7 => vec![n("TIME"), ("Unit".into(), unit(f(body, 2))), utc()],
        8 => vec![n("TIMESTAMP"), ("Unit".into(), unit(f(body, 2))), utc()],
        10 => vec![n("INTEGER"), ("BitWidth".into(), int(body, 1)), ("IsSigned".into(), Value::Bool(fi(body, 2) == Some(1)))],
        11 => vec![n("UNKNOWN")],
        12 => vec![n("JSON")],
        13 => vec![n("BSON")],
        14 => vec![n("UUID")],
        _ => return Value::Null,
    })
}

const TYPES: &[&str] = &["BOOLEAN", "INT32", "INT64", "INT96", "FLOAT", "DOUBLE", "BYTE_ARRAY", "FIXED_LEN_BYTE_ARRAY"];
const REP: &[&str] = &["REQUIRED", "OPTIONAL", "REPEATED"];
const CONVERTED: &[&str] = &[
    "UTF8", "MAP", "MAP_KEY_VALUE", "LIST", "ENUM", "DECIMAL", "DATE", "TIME_MILLIS", "TIME_MICROS", "TIMESTAMP_MILLIS", "TIMESTAMP_MICROS", "UINT_8", "UINT_16", "UINT_32", "UINT_64", "INT_8", "INT_16", "INT_32", "INT_64", "JSON", "BSON", "INTERVAL",
];
const ENCODINGS: &[&str] = &["PLAIN", "", "PLAIN_DICTIONARY", "RLE", "BIT_PACKED", "DELTA_BINARY_PACKED", "DELTA_LENGTH_BYTE_ARRAY", "DELTA_BYTE_ARRAY", "RLE_DICTIONARY", "BYTE_STREAM_SPLIT"];
const CODECS: &[&str] = &["UNCOMPRESSED", "SNAPPY", "GZIP", "LZO", "BROTLI", "LZ4", "ZSTD", "LZ4_RAW"];
const PAGES: &[&str] = &["DATA_PAGE", "INDEX_PAGE", "DICTIONARY_PAGE", "DATA_PAGE_V2"];

fn strings(t: &T, id: i16) -> Value {
    Value::list(fl(t, id).iter().map(|x| if let T::Bin(b) = x { Value::text(String::from_utf8_lossy(b)) } else { Value::Null }).collect())
}

fn kv(t: &T, id: i16) -> Value {
    Value::record(fl(t, id).iter().filter_map(|e| Some((fs(e, 1)?, text(e, 2)))).collect())
}

fn statistics(t: &T) -> Value {
    match f(t, 12) {
        Some(s) => Value::record(vec![
            ("Max".into(), bin(s, 1)),
            ("Min".into(), bin(s, 2)),
            ("NullCount".into(), int(s, 3)),
            ("DistinctCount".into(), int(s, 4)),
            ("MaxValue".into(), bin(s, 5)),
            ("MinValue".into(), bin(s, 6)),
        ]),
        None => Value::Null,
    }
}

fn column_meta(t: &T) -> Value {
    let enc = Value::list(fl(t, 2).iter().map(|e| if let T::I(i) = e { name(Some(*i), ENCODINGS) } else { Value::Null }).collect());
    let stats = Table::new(
        vec!["PageType".into(), "Encoding".into(), "Count".into()],
        fl(t, 13).iter().map(|e| vec![name(fi(e, 1), PAGES), name(fi(e, 2), ENCODINGS), int(e, 3)]).collect(),
    );
    Value::record(vec![
        ("Type".into(), name(fi(t, 1), TYPES)),
        ("Encodings".into(), enc),
        ("PathInSchema".into(), strings(t, 3)),
        ("Codec".into(), name(fi(t, 4), CODECS)),
        ("NumValues".into(), int(t, 5)),
        ("TotalUncompressedSize".into(), int(t, 6)),
        ("TotalCompressedSize".into(), int(t, 7)),
        ("KeyValueMetadata".into(), kv(t, 8)),
        ("DataPageOffset".into(), int(t, 9)),
        ("IndexPageOffset".into(), int(t, 10)),
        ("DictionaryPageOffset".into(), int(t, 11)),
        ("Statistics".into(), statistics(t)),
        ("EncodingStats".into(), Value::Table(Rc::new(stats))),
        ("BloomFilterOffset".into(), int(t, 14)),
        ("BloomFilterLength".into(), int(t, 15)),
    ])
}

fn chunks(rg: &T) -> Value {
    let rows = fl(rg, 1)
        .iter()
        .map(|c| vec![text(c, 1), int(c, 2), f(c, 3).map_or(Value::Null, column_meta), int(c, 4), int(c, 5), int(c, 6), int(c, 7)])
        .collect();
    let cols = ["FilePath", "FileOffset", "MetaData", "OffsetIndexOffset", "OffsetIndexLength", "ColumnIndexOffset", "ColumnIndexLength"];
    Value::Table(Rc::new(Table::new(cols.iter().map(|s| s.to_string()).collect(), rows)))
}

fn sorting(rg: &T) -> Value {
    match f(rg, 4) {
        Some(T::L(l)) => Value::list(
            l.iter()
                .map(|s| Value::record(vec![("ColumnIdx".into(), int(s, 1)), ("Descending".into(), Value::Bool(fi(s, 2) == Some(1))), ("NullsFirst".into(), Value::Bool(fi(s, 3) == Some(1)))]))
                .collect(),
        ),
        _ => Value::Null,
    }
}

pub fn metadata(a: &[Value]) -> R<Value> {
    if a.len() != 1 {
        return err("Expression.Error", format!("{} arguments were passed to a function which expects 1.", a.len()));
    }
    let bytes = match a[0].strip() {
        Value::Binary(b) => b.clone(),
        Value::Err(e) => return Err((**e).clone()),
        o => return err("Expression.Error", crate::lib_measured::conv_msg(o, "Binary")),
    };
    if bytes.len() <= 4 {
        // measured: the engine aborts the whole query (not an error value)
        return err("Expression.Error", SORRY);
    }
    let bad = |reason: &str| MError { reason: reason.into(), message: NOT_PARQUET.into(), detail: if reason == "DataSource.Error" { a[0].clone() } else { Value::Null }, extra: None };
    if &bytes[..4] != b"PAR1" || &bytes[bytes.len() - 4..] != b"PAR1" {
        return Err(bad("DataSource.Error"));
    }
    let n = bytes.len();
    let flen = u32::from_le_bytes(bytes[n.saturating_sub(8)..n - 4].try_into().map_err(|_| bad("DataFormat.Error"))?) as usize;
    let start = (n - 8).checked_sub(flen).ok_or_else(|| bad("DataFormat.Error"))?;
    let meta = Rd { d: &bytes[start..n - 8], p: 0 }.strukt().map_err(|_| bad("DataFormat.Error"))?;
    let schema = Table::new(
        ["Type", "TypeLength", "RepetitionType", "Name", "NumChildren", "ConvertedType", "Scale", "Precision", "FieldId", "LogicalType"].iter().map(|s| s.to_string()).collect(),
        fl(&meta, 2)
            .iter()
            .map(|e| vec![name(fi(e, 1), TYPES), int(e, 2), name(fi(e, 3), REP), text(e, 4), int(e, 5), name(fi(e, 6), CONVERTED), int(e, 7), int(e, 8), int(e, 9), logical(e)])
            .collect(),
    );
    let groups = Table::new(
        ["Columns", "TotalByteSize", "NumRows", "SortingColumns", "FileOffset", "TotalCompressedSize", "Ordinal"].iter().map(|s| s.to_string()).collect(),
        fl(&meta, 4).iter().map(|g| vec![chunks(g), int(g, 2), int(g, 3), sorting(g), int(g, 5), int(g, 6), int(g, 7)]).collect(),
    );
    let orders = Value::list(fl(&meta, 7).iter().map(|_| Value::record(vec![("ColumnOrder".into(), Value::text("TYPE_ORDER"))])).collect());
    Ok(Value::record(vec![
        ("Version".into(), int(&meta, 1)),
        ("Schema".into(), Value::Table(Rc::new(schema))),
        ("NumRows".into(), int(&meta, 3)),
        ("RowGroups".into(), Value::Table(Rc::new(groups))),
        ("KeyValueMetadata".into(), kv(&meta, 5)),
        ("CreatedBy".into(), text(&meta, 6)),
        ("ColumnOrders".into(), orders),
    ]))
}
