//! Almacenamiento de índices de relaciones de importación (tablas R$).
use super::{i, ins, r, t, Ids};
use crate::datamodel::vertipaq_write::{bits_for, build_dictionary, width_class};
use crate::datamodel::{ColumnData, DmError, Value};
use rusqlite::Connection;
use std::collections::HashMap;

#[derive(PartialEq, Eq, Hash)]
enum Key {
    Blank,
    Integer(i64),
    Number(u64),
    Text(String),
    Boolean(bool),
}

fn key(value: &Value) -> Result<Key, DmError> {
    match value {
        Value::Null => Ok(Key::Blank),
        Value::Int(v) => Ok(Key::Integer(*v)),
        Value::Float(v) | Value::Date(v) if v.is_finite() => {
            Ok(Key::Number(if *v == 0.0 { 0 } else { v.to_bits() }))
        }
        Value::Str(v) if v.is_ascii() => Ok(Key::Text(v.to_ascii_uppercase())),
        Value::Bool(v) => Ok(Key::Boolean(*v)),
        Value::Str(_) => Err(DmError::Unsupported("clave de texto fuera de ASCII")),
        _ => Err(DmError::Unsupported("valor de clave sin equivalencia probada")),
    }
}

/// Numero canonico para relaciones de tipos distintos (medido en el indice R$ de Desktop,
/// notes/61 causa 9): entero, decimal, moneda (unidades de 1/10000), fecha y booleano como f64;
/// el texto que parsea como numero tambien entra en el mismo espacio (`"50"` = `50`).
fn num_key(v: &Value) -> Result<Option<u64>, DmError> {
    let f = match v {
        Value::Int(i) => *i as f64,
        Value::Currency(i) => *i as f64 / 10000.0,
        Value::Float(f) | Value::Date(f) if f.is_finite() => *f,
        Value::Str(s) => match s.trim().parse::<f64>() {
            Ok(f) if f.is_finite() => f,
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some(if f == 0.0 { 0 } else { f.to_bits() }))
}

/// Clave entre tipos distintos: numeros y texto-numerico en un solo espacio; el resto como `key`.
fn key_cross(value: &Value) -> Result<Key, DmError> {
    match value {
        Value::Null => Ok(Key::Blank),
        Value::Bool(v) => Ok(Key::Boolean(*v)),
        Value::Str(v) if v.is_ascii() => match num_key(value)? {
            Some(bits) => Ok(Key::Number(bits)),
            None => Ok(Key::Text(v.to_ascii_uppercase())),
        },
        _ => match num_key(value)? {
            Some(bits) => Ok(Key::Number(bits)),
            None => key(value),
        },
    }
}

/// Cada posición es un ID de datos del lado muchos. El contenido se interpreta
/// como la posición física del lado uno con base 1. Cero señala falta de destino.
/// El indice y si alguna fila del lado muchos queda sin destino (vacio incluido): es el
/// `RelationshipIndexStorage.Flags` de Desktop; sin el, `VALUES` omite la fila en blanco (R123).
pub(super) fn build(from: &ColumnData, to: &ColumnData, one_to_one: bool, lcid: u32) -> Result<(Vec<u32>, bool), DmError> {
    let cross = from.data_type != to.data_type;
    if !matches!(from.data_type, 2 | 6 | 8 | 9 | 10 | 11) || !matches!(to.data_type, 2 | 6 | 8 | 9 | 10 | 11) {
        return Err(DmError::Unsupported("tipo de clave fuera del alcance del índice"));
    }
    if one_to_one {
        unique_rows(from, cross)?;
    }
    let targets = unique_rows(to, cross)?;

    let (_, ids, _, distinct) = build_dictionary(from, lcid)?;
    let mut index = vec![0; distinct as usize + 3];
    let mut violations = false;
    for (&id, value) in ids.iter().zip(&from.values) {
        let k = if cross { key_cross(value)? } else { key(value)? };
        let target = targets.get(&k).copied();
        violations |= target.is_none();
        index[id as usize] = target.unwrap_or(0);
    }
    Ok((index, violations))
}

fn unique_rows(column: &ColumnData, cross: bool) -> Result<HashMap<Key, u32>, DmError> {
    let mut rows = HashMap::new();
    for (row, value) in column.values.iter().enumerate() {
        // los nulos nunca casan con la otra lado; en modo cruzado tampoco reservan clave
        if cross && matches!(value, Value::Null) {
            continue;
        }
        let k = if cross { key_cross(value)? } else { key(value)? };
        if rows.insert(k, row as u32 + 1).is_some() {
            return Err(DmError::Format("clave duplicada en el lado uno".into()));
        }
    }
    Ok(rows)
}

fn files_of(index: &[u32], target_rows: u32, statistics: bool) -> (Vec<u8>, Vec<u8>) {
    let (width, class) = width_class(bits_for(u64::from(target_rows)));
    let per_word = (64 / width) as usize;
    let words = index.len().div_ceil(per_word);
    let mut idf = Vec::with_capacity((words + 1) * 8);
    idf.extend((words as u64).to_le_bytes());
    for chunk in index.chunks(per_word) {
        let mut word = 0u64;
        for (slot, &value) in chunk.iter().enumerate() {
            word |= u64::from(value) << (slot * width as usize);
        }
        idf.extend(word.to_le_bytes());
    }

    let mut meta = Vec::new();
    meta.extend(b"<1:CP\0");
    meta.extend(1u64.to_le_bytes());
    meta.extend(b"<1:CS\0");
    meta.extend((index.len() as u64).to_le_bytes());
    meta.extend(0u64.to_le_bytes());
    meta.extend(class.to_le_bytes());
    meta.extend(1u32.to_le_bytes());
    meta.extend(u32::MAX.to_le_bytes());
    meta.extend(b"<1:SS\0");
    if statistics {
        // Corporate Spend y Store Sales documentan estas estadísticas con
        // mínimo -1 y máximo igual al último ordinal del destino en base 0.
        meta.extend((u64::from(target_rows) + 1).to_le_bytes());
        meta.extend(u32::MAX.to_le_bytes());
        meta.extend(target_rows.wrapping_sub(1).to_le_bytes());
    } else {
        // D3d y Regional Sales: estadísticas vacías para el índice.
        meta.extend(0u64.to_le_bytes());
        meta.extend(2u32.to_le_bytes());
        meta.extend(2u32.to_le_bytes());
    }
    meta.extend(2u32.to_le_bytes());
    meta.extend((-1i64).to_le_bytes());
    meta.extend((if statistics { index.len() as u64 } else { 0 }).to_le_bytes());
    meta.extend([0; 17]);
    meta.extend(b"SS:1>\0\0CS:1>\0CP:1>\0<1:SDOs\0<1:CSDOs\0");
    meta.extend(0u64.to_le_bytes());
    meta.extend((words as u64).to_le_bytes());
    meta.extend(b"CSDOs:1>\0SDOs:1>\0");
    (idf, meta)
}

const EMPTY_TIME: i64 = 31_240_512_000_000_000;

pub(super) fn write(
    c: &Connection,
    ids: &mut Ids,
    storage_file: &mut impl FnMut(i64, i64, i64, &str) -> Result<i64, DmError>,
    files: &mut Vec<(String, Vec<u8>)>,
    name: &str,
    now: i64,
    index: &[u32],
    target_rows: u32,
    statistics: bool,
) -> Result<(i64, i64), DmError> {
    let table = ids.next();
    let ts = ids.next();
    let tf = ids.next();
    let partition = ids.next();
    let ps = ids.next();
    let pf = ids.next();
    let sm = ids.next();
    let col = ids.next();
    let cs = ids.next();
    let ds = ids.next();
    let cps = ids.next();
    let ss = ids.next();
    let table_path = format!("{name}$({table}).tbl");
    let partition_path = format!("{table_path}\\{partition}.prt");
    let idf_name = format!("0.{name}.INDEX.0.idf");
    let meta_name = format!("{idf_name}meta");
    let idf_file = storage_file(cps, 23, pf, &idf_name)?;
    let meta_file = storage_file(ss, 24, pf, &meta_name)?;
    let records = index.len() as i64;

    ins(
        c,
        "Table",
        vec![
            ("ID", i(table)),
            ("ModelID", i(0)),
            ("Name", t(name)),
            ("IsHidden", i(1)),
            ("TableStorageID", i(ts)),
            ("ModifiedTime", i(now)),
            ("StructureModifiedTime", i(now)),
            ("SystemFlags", i(1)),
            ("ShowAsVariationsOnly", i(0)),
            ("IsPrivate", i(0)),
            ("DefaultDetailRowsDefinitionID", i(0)),
            ("AlternateSourcePrecedence", i(0)),
            ("RefreshPolicyID", i(0)),
            ("CalculationGroupID", i(0)),
            ("ExcludeFromModelRefresh", i(0)),
            ("SystemManaged", i(0)),
            ("ExcludeFromAutomaticAggregations", i(0)),
            ("DirectLakeIndexingBehavior", i(3)),
        ],
    )?;
    ins(
        c,
        "TableStorage",
        vec![
            ("ID", i(ts)),
            ("TableID", i(table)),
            ("Name", t(name)),
            ("Version", i(0)),
            ("Settings", i(2)),
            ("RIViolationCount", i(0)),
            ("StorageFolderID", i(tf)),
        ],
    )?;
    ins(
        c,
        "StorageFolder",
        vec![
            ("ID", i(tf)),
            ("OwnerID", i(ts)),
            ("OwnerType", i(18)),
            ("Path", t(&table_path)),
        ],
    )?;
    ins(
        c,
        "Partition",
        vec![
            ("ID", i(partition)),
            ("TableID", i(table)),
            ("Name", t(name)),
            ("DataSourceID", i(0)),
            ("State", i(1)),
            ("Type", i(3)),
            ("PartitionStorageID", i(ps)),
            ("Mode", i(2)),
            ("DataView", i(3)),
            ("ModifiedTime", i(now)),
            ("RefreshedTime", i(EMPTY_TIME)),
            ("SystemFlags", i(1)),
            ("RetainDataTillForceCalculate", i(0)),
            ("RangeStart", r(0.0)),
            ("RangeEnd", r(0.0)),
            ("RangeGranularity", i(-1)),
            ("QueryGroupID", i(0)),
            ("ExpressionSourceID", i(0)),
            ("DataCoverageDefinitionID", i(0)),
        ],
    )?;
    ins(
        c,
        "PartitionStorage",
        vec![
            ("ID", i(ps)),
            ("PartitionID", i(partition)),
            ("Name", t(name)),
            ("StoragePosition", i(0)),
            ("SegmentMapStorageID", i(sm)),
            ("DataObjectId", i(0)),
            ("StorageFolderID", i(pf)),
            ("DeltaTableMetadataStorageID", i(0)),
        ],
    )?;
    ins(
        c,
        "StorageFolder",
        vec![
            ("ID", i(pf)),
            ("OwnerID", i(ps)),
            ("OwnerType", i(20)),
            ("Path", t(&partition_path)),
        ],
    )?;
    ins(
        c,
        "SegmentMapStorage",
        vec![
            ("ID", i(sm)),
            ("PartitionStorageID", i(ps)),
            ("Type", i(3)),
            ("RecordCount", i(records)),
            ("SegmentCount", i(1)),
            ("RecordsPerSegment", i(records)),
        ],
    )?;
    ins(
        c,
        "Column",
        vec![
            ("ID", i(col)),
            ("TableID", i(table)),
            ("ExplicitName", t("INDEX")),
            ("ExplicitDataType", i(6)),
            ("InferredDataType", i(19)),
            ("IsHidden", i(0)),
            ("State", i(1)),
            ("IsUnique", i(0)),
            ("IsKey", i(0)),
            ("IsNullable", i(1)),
            ("Alignment", i(1)),
            ("TableDetailPosition", i(-1)),
            ("IsDefaultLabel", i(0)),
            ("IsDefaultImage", i(0)),
            ("SummarizeBy", i(1)),
            ("ColumnStorageID", i(cs)),
            ("Type", i(1)),
            ("ColumnOriginID", i(0)),
            ("IsAvailableInMDX", i(1)),
            ("SortByColumnID", i(0)),
            ("AttributeHierarchyID", i(0)),
            ("ModifiedTime", i(now)),
            ("StructureModifiedTime", i(now)),
            ("RefreshedTime", i(EMPTY_TIME)),
            ("SystemFlags", i(1)),
            ("KeepUniqueRows", i(0)),
            ("DisplayOrdinal", i(0)),
            ("EncodingHint", i(0)),
            ("RelatedColumnDetailsID", i(0)),
            ("AlternateOfID", i(0)),
            ("EvaluationBehavior", i(1)),
            ("ExpressionContext", i(1)),
            ("StringIndexingBehavior", i(1)),
            ("FullTextIndexingBehavior", i(0)),
        ],
    )?;
    ins(
        c,
        "ColumnStorage",
        vec![
            ("ID", i(cs)),
            ("ColumnID", i(col)),
            ("Name", t("INDEX")),
            ("StoragePosition", i(0)),
            ("DictionaryStorageID", i(ds)),
            ("Settings", i(3)),
            ("ColumnFlags", i(0)),
            ("Locale", i(0)),
            ("BinaryCharacters", i(0)),
            (
                "Statistics_DistinctStates",
                i(if statistics {
                    i64::from(target_rows) + 1
                } else {
                    1
                }),
            ),
            ("Statistics_MinDataID", i(if statistics { -1 } else { 2 })),
            (
                "Statistics_MaxDataID",
                i(if statistics {
                    i64::from(target_rows) - 1
                } else {
                    2
                }),
            ),
            ("Statistics_OriginalMinSegmentDataID", i(2)),
            ("Statistics_RLESortOrder", i(-1)),
            (
                "Statistics_RowCount",
                i(if statistics { records } else { 0 }),
            ),
            ("Statistics_HasNulls", i(0)),
            ("Statistics_RLERuns", i(0)),
            ("Statistics_OthersRLERuns", i(0)),
            ("Statistics_Usage", i(3)),
            ("Statistics_DBType", i(0)),
            ("Statistics_XMType", i(0)),
            ("Statistics_CompressionType", i(0)),
            ("Statistics_CompressionParam", i(0)),
            ("Statistics_EncodingHint", i(0)),
            ("IsDeltaPartitionColumn", i(0)),
            ("DeltaColumnMappingId", i(-1)),
            ("DeltaColumnPrimitiveType", i(0)),
            ("DeltaTableColumnStorageID", i(0)),
            ("StringIndexStorageID", i(0)),
            ("ColumnIndexStorageID", i(0)),
        ],
    )?;
    ins(
        c,
        "DictionaryStorage",
        vec![
            ("ID", i(ds)),
            ("ColumnStorageID", i(cs)),
            ("Type", i(0)),
            ("DataType", i(19)),
            ("DataVersion", i(0)),
            ("BaseId", i(0)),
            ("Magnitude", r(0.0)),
            ("LastId", i(0)),
            ("IsNullable", i(0)),
            ("IsUnique", i(0)),
            ("IsOperatingOn32", i(0)),
            ("DictionaryFlags", i(0)),
            ("StorageFileID", i(0)),
            ("Size", i(0)),
        ],
    )?;
    ins(
        c,
        "ColumnPartitionStorage",
        vec![
            ("ID", i(cps)),
            ("ColumnStorageID", i(cs)),
            ("PartitionStorageID", i(ps)),
            ("DataVersion", i(0)),
            ("State", i(3)),
            ("SegmentStorageID", i(ss)),
            ("StorageFileID", i(idf_file)),
        ],
    )?;
    ins(
        c,
        "SegmentStorage",
        vec![
            ("ID", i(ss)),
            ("ColumnPartitionStorageID", i(cps)),
            ("SegmentCount", i(1)),
            ("StorageFileID", i(meta_file)),
        ],
    )?;
    let (idf, meta) = files_of(index, target_rows, statistics);
    files.push((format!("{partition_path}\\{idf_name}"), idf));
    files.push((format!("{partition_path}\\{meta_name}"), meta));
    Ok((table, records))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indice_de_texto_usa_equivalencia_ascii() {
        let col = |values: &[&str]| ColumnData {
            name: "Clave".into(),
            data_type: 2,
            values: values.iter().map(|s| Value::Str((*s).into())).collect(),
        };
        let from = col(&["ab", "cd", "AB", "sin destino"]);
        let to = col(&["CD", "Ab"]);
        let (index, violations) = build(&from, &to, false, 1033).unwrap();
        assert!(violations, "huerfano sin vacio");
        assert!(!build(&col(&["ab", "cd"]), &to, false, 1033).unwrap().1);
        let mut with_null = col(&["ab"]);
        with_null.values.push(Value::Null);
        assert!(build(&with_null, &to, false, 1033).unwrap().1, "vacio");
        let (_, ids, _, _) = build_dictionary(&from, 1033).unwrap();
        let targets: Vec<_> = ids.iter().map(|&id| index[id as usize]).collect();
        assert_eq!(targets, [2, 1, 2, 0]);
        assert!(build(&from, &to, true, 1033).is_err());
        assert!(build(&from, &col(&["Áb"]), false, 1033).is_err());
        assert!(build(&from, &col(&["AB", "ab"]), false, 1033).is_err());
    }
}
