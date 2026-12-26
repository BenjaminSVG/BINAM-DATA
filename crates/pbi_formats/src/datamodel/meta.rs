//! Metadatos del modelo: `metadata.sqlitedb` dentro del ABF (esquema del Tabular Object Model + tablas de almacenamiento).
//! Procedencia: esquema SQLite medido en una muestra (118 columnas, 53 tablas); las uniones de almacenamiento se
//! contrastaron con pbixray 0.15.5 (MIT). Ver notes/37, seccion 6.

use super::{abf::Abf, DmError};
use rusqlite::{Connection, OpenFlags};
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_SQLITE: usize = 512 << 20;
static SEQ: AtomicU64 = AtomicU64::new(0);

/// Columna con sus archivos de almacenamiento.
#[derive(Debug, Clone)]
pub struct ColMeta {
    pub table: String,
    pub column: String,
    pub dictionary: Option<String>,
    pub hidx: Option<String>,
    /// Un `.idf` por particion, en orden de almacenamiento.
    pub idfs: Vec<String>,
    pub data_type: u32,
    pub base_id: f64,
    pub magnitude: f64,
}

/// Base SQLite abierta de solo lectura sobre una copia temporal (se borra al soltar).
pub struct Meta {
    path: std::path::PathBuf,
    pub conn: Connection,
}
impl Drop for Meta {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn sq(e: rusqlite::Error) -> DmError {
    DmError::Sqlite(e.to_string())
}

pub fn open(abf: &Abf) -> Result<Meta, DmError> {
    let bytes = abf.by_name("metadata.sqlitedb").ok_or_else(|| DmError::Format("sin metadata.sqlitedb".into()))?;
    if bytes.len() > MAX_SQLITE {
        return Err(DmError::Limit("metadata.sqlitedb demasiado grande"));
    }
    let path = std::env::temp_dir().join(format!("binam_meta_{}_{}.sqlitedb", std::process::id(), SEQ.fetch_add(1, Ordering::SeqCst)));
    std::fs::write(&path, bytes).map_err(|e| DmError::Sqlite(e.to_string()))?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(sq)?;
    Ok(Meta { path, conn })
}

pub fn read_columns(abf: &Abf) -> Result<Vec<ColMeta>, DmError> {
    let m = open(abf)?;
    columns_from(&m.conn)
}

pub fn columns_from(conn: &Connection) -> Result<Vec<ColMeta>, DmError> {
    // esquemas antiguos: sin `InferredDataType` ni `Column.Type` (porte de pbixray, ver model_read.rs)
    let dt = if super::model_read::has_column(conn, "Column", "InferredDataType") { "CASE WHEN c.ExplicitDataType = 1 THEN c.InferredDataType ELSE c.ExplicitDataType END" } else { "c.ExplicitDataType" };
    let tcol = super::model_read::column_type_col(conn);
    let sql = format!("SELECT t.Name, COALESCE(c.ExplicitName, c.InferredName), sfd.FileName, sfh.FileName, sfi.FileName,
            {dt},
            ds.BaseId, ds.Magnitude
        FROM Column c
        JOIN [Table] t ON c.TableId = t.ID
        JOIN ColumnStorage cs ON c.ColumnStorageID = cs.ID
        JOIN AttributeHierarchy ah ON ah.ColumnID = c.ID
        JOIN AttributeHierarchyStorage ahs ON ah.AttributeHierarchyStorageID = ahs.ID
        LEFT JOIN StorageFile sfh ON sfh.ID = ahs.StorageFileID
        LEFT JOIN DictionaryStorage ds ON ds.ID = cs.DictionaryStorageID
        LEFT JOIN StorageFile sfd ON sfd.ID = ds.StorageFileID
        JOIN ColumnPartitionStorage cps ON cps.ColumnStorageID = cs.ID
        JOIN StorageFile sfi ON sfi.ID = cps.StorageFileID
        JOIN PartitionStorage ps ON ps.ID = cps.PartitionStorageID
        WHERE {tcol} IN (1,2,4)
        ORDER BY t.Name, cs.StoragePosition, ps.StoragePosition");
    let mut st = conn.prepare(&sql).map_err(sq)?;
    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<f64>>(6)?,
                r.get::<_, Option<f64>>(7)?,
            ))
        })
        .map_err(sq)?;
    let mut out: Vec<ColMeta> = Vec::new();
    for row in rows {
        let (table, column, dict, hidx, idf, ty, base, mag) = row.map_err(sq)?;
        let column = column.unwrap_or_default();
        if let Some(c) = out.iter_mut().rev().take(1).find(|c| c.table == table && c.column == column) {
            if let Some(i) = idf {
                c.idfs.push(i);
            }
            continue;
        }
        if out.len() > 1_000_000 {
            return Err(DmError::Limit("demasiadas columnas"));
        }
        out.push(ColMeta {
            table,
            column,
            dictionary: dict,
            hidx,
            idfs: idf.into_iter().collect(),
            data_type: ty.unwrap_or(0).max(0) as u32,
            base_id: base.unwrap_or(0.0),
            magnitude: mag.unwrap_or(1.0),
        });
    }
    Ok(out)
}
