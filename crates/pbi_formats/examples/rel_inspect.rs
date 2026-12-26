//! Resume los índices R$ de un ABF descomprimido, con el lector de Binam Data.
//! Uso: rel_inspect referencia.abf o rel_inspect salida.pbix (XPress9 literal).
use pbi_formats::datamodel::{abf::Abf, meta, read_tables, vertipaq, xpress9, TableData, Value};
use pbi_formats::pbix_write::datamodel_of_pbix;
use rusqlite::Connection;
use std::{collections::HashMap, error::Error};

fn key(v: &Value) -> String {
    format!("{v:?}").to_lowercase()
}

fn check(
    abf: &Abf<'_>,
    columns: &[meta::ColMeta],
    tables: &[TableData],
    ft: &str,
    fc: &str,
    tt: &str,
    tc: &str,
    values: &[u32],
) -> Result<(usize, usize, usize), Box<dyn Error>> {
    let column = |t: &str, c: &str| {
        tables
            .iter()
            .find(|table| table.name == t)
            .and_then(|table| table.columns.iter().find(|column| column.name == c))
    };
    let ids = |t: &str, c: &str| -> Result<Vec<i64>, Box<dyn Error>> {
        let col = columns
            .iter()
            .find(|col| col.table == t && col.column == c)
            .ok_or("columna sin metadatos")?;
        let mut out = Vec::new();
        for idf in &col.idfs {
            let segs = vertipaq::parse_idf(abf.by_name(idf).ok_or("falta IDF")?)?;
            let meta = vertipaq::parse_idfmeta(
                abf.by_name(&format!("{idf}meta")).ok_or("falta IDFMeta")?,
            )?;
            for (seg, meta) in segs.iter().zip(&meta) {
                out.extend(vertipaq::decode_segment(
                    seg,
                    meta,
                    if meta.has_nulls {
                        2
                    } else {
                        i64::from(meta.min_data_id)
                    },
                )?);
            }
        }
        Ok(out)
    };
    let source = column(ft, fc).ok_or("falta origen")?;
    let target = column(tt, tc).ok_or("falta destino")?;
    let target_ids = ids(tt, tc)?;
    let source_ids = ids(ft, fc)?;
    let target: HashMap<_, _> = target
        .values
        .iter()
        .zip(target_ids)
        .enumerate()
        .map(|(row, (v, id))| (key(v), (row as u32 + 1, id.saturating_sub(2) as u32)))
        .collect();
    let mut source_by_id = HashMap::new();
    for (v, id) in source.values.iter().zip(source_ids) {
        source_by_id.insert(id, v);
    }
    let mut physical = 0;
    let mut dictionary = 0;
    let mut total = 0;
    for (id, v) in source_by_id {
        if let Some(&actual) = values.get(id as usize) {
            let (row, target_id) = target.get(&key(v)).copied().unwrap_or_default();
            physical += usize::from(row == actual);
            dictionary += usize::from(target_id == actual);
            total += 1;
        }
    }
    Ok((physical, dictionary, total))
}

fn inspect(abf: &Abf<'_>, c: &Connection) -> Result<(), Box<dyn Error>> {
    let cols = meta::columns_from(c)?;
    let tables = read_tables(abf)?;
    let mut stmt = c.prepare(
        "SELECT ft.Name, coalesce(fc.ExplicitName, fc.InferredName), tt.Name,
         coalesce(tc.ExplicitName, tc.InferredName), ri.RecordCount, ds.LastId, f.FileName
         FROM Relationship AS rel
         JOIN [Table] ft ON ft.ID=rel.FromTableID JOIN [Column] fc ON fc.ID=rel.FromColumnID
         JOIN [Table] tt ON tt.ID=rel.ToTableID JOIN [Column] tc ON tc.ID=rel.ToColumnID
         JOIN ColumnStorage fcs ON fcs.ID=fc.ColumnStorageID
         JOIN DictionaryStorage ds ON ds.ID=fcs.DictionaryStorageID
         JOIN RelationshipStorage rs ON rs.ID=rel.RelationshipStorageID
         JOIN RelationshipIndexStorage ri ON ri.ID=rs.RelationshipIndexStorageID
         JOIN [Column] idx ON idx.TableID=ri.SystemTableID AND idx.ExplicitName='INDEX'
         JOIN ColumnPartitionStorage cp ON cp.ColumnStorageID=idx.ColumnStorageID
         JOIN StorageFile f ON f.ID=cp.StorageFileID ORDER BY rel.ID",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let ft: String = r.get(0)?;
        let fc: String = r.get(1)?;
        let tt: String = r.get(2)?;
        let tc: String = r.get(3)?;
        let count: usize = r.get(4)?;
        let last: u64 = r.get(5)?;
        let filename: String = r.get(6)?;
        let Some(raw) = abf.by_name(&filename) else {
            continue;
        };
        let Some(meta) = abf.by_name(&format!("{filename}meta")) else {
            continue;
        };
        let segs = vertipaq::parse_idfmeta(meta)?;
        let [segment] = segs.as_slice() else {
            return Err("se esperaba un segmento en el índice".into());
        };
        let width = segment.bit_width as usize;
        if !(1..=32).contains(&width) {
            continue;
        }
        let values: Vec<u32> = raw
            .get(8..)
            .ok_or("IDF sin cabecera")?
            .chunks_exact(8)
            .flat_map(|bytes| {
                let word = u64::from_le_bytes(bytes.try_into().unwrap());
                (0..64 / width)
                    .map(move |slot| ((word >> (slot * width)) & ((1u64 << width) - 1)) as u32)
            })
            .take(count)
            .collect();
        println!("{ft}[{fc}] -> {tt}[{tc}]: registros {count}, último ID {last}, ancho {width}, primeras posiciones {:?}",
            &values[..values.len().min(8)]);
        println!(
            "coincidencias (fila, diccionario, examinados): {:?}",
            check(abf, &cols, &tables, &ft, &fc, &tt, &tc, &values)
        );
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("uso: rel_inspect referencia.abf")?;
    let mut bytes = std::fs::read(path)?;
    if bytes.starts_with(b"PK\x03\x04") {
        bytes = xpress9::unpack(&datamodel_of_pbix(&bytes)?)?;
    }
    let abf = Abf::parse(&bytes)?;
    let metadata = meta::open(&abf)?;
    inspect(&abf, &metadata.conn)
}
