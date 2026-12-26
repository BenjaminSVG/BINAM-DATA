//! Sonda de relaciones con extremos de tipos distintos: decodifica el indice R$ del ABF y comprueba
//! que el destino guardado coincide con el valor del lado uno bajo distintas reglas de igualdad entre tipos.
//! Uso: rel_cross archivo.pbix
use pbi_formats::datamodel::vertipaq;
use pbi_formats::datamodel::{abf::Abf, meta, read_tables, xpress9, DmError, Value};
use pbi_formats::pbix_write::datamodel_of_pbix;
use std::error::Error;

fn ids_of(abf: &Abf, col: &meta::ColMeta) -> Result<Vec<i64>, DmError> {
    let mut out = Vec::new();
    for idf in &col.idfs {
        let segs = vertipaq::parse_idf(abf.by_name(idf).ok_or_else(|| DmError::Format(format!("falta {idf}")))?)?;
        let metas = vertipaq::parse_idfmeta(
            abf.by_name(&format!("{idf}meta")).ok_or_else(|| DmError::Format(format!("falta {idf}meta")))?,
        )?;
        for (seg, meta) in segs.iter().zip(&metas) {
            out.extend(vertipaq::decode_segment(
                seg,
                meta,
                if meta.has_nulls { 2 } else { i64::from(meta.min_data_id) },
            )?);
        }
    }
    Ok(out)
}

fn index_values(abf: &Abf, c: &rusqlite::Connection, sys_table: i64) -> Result<Vec<u32>, DmError> {
    let f: String = c
        .query_row(
            "SELECT sf.FileName FROM [Column] col JOIN ColumnStorage cs ON cs.ID=col.ColumnStorageID
             JOIN ColumnPartitionStorage cps ON cps.ColumnStorageID=cs.ID
             JOIN StorageFile sf ON sf.ID=cps.StorageFileID
             WHERE col.TableID=? AND col.ExplicitName='INDEX'",
            [sys_table],
            |r| r.get(0),
        )
        .map_err(|e| DmError::Sqlite(e.to_string()))?;
    let raw = abf.by_name(&f).ok_or_else(|| DmError::Format(format!("falta {f}")))?;
    let mb = abf.by_name(&format!("{f}meta")).ok_or_else(|| DmError::Format(format!("falta {f}meta")))?;
    let segs = vertipaq::parse_idfmeta(mb)?;
    let [seg] = segs.as_slice() else {
        return Err(DmError::Unsupported("segmentos del indice"));
    };
    let width = seg.bit_width as usize;
    Ok(raw
        .get(8..)
        .ok_or_else(|| DmError::Format("IDF sin cabecera".into()))?
        .chunks_exact(8)
        .flat_map(|b| {
            let w = u64::from_le_bytes(b.try_into().unwrap());
            (0..64 / width).map(move |s| ((w >> (s * width)) & ((1u64 << width) - 1)) as u32)
        })
        .collect())
}

/// Numero canonico: entero, decimal, moneda (1/10000), fecha (dias) y booleano como f64.
fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Currency(i) => Some(*i as f64 / 10000.0),
        Value::Float(f) | Value::Date(f) => Some(*f),
        Value::Bool(b) => Some(*b as u8 as f64),
        _ => None,
    }
}

/// Reglas de igualdad candidatas entre un valor del lado muchos y uno del lado uno.
fn eq(mode: u8, a: &Value, b: &Value) -> bool {
    match mode {
        // solo mismo tipo numerico
        0 => matches!((a, b), (Value::Int(_), Value::Int(_)) | (Value::Float(_), Value::Float(_)) | (Value::Date(_), Value::Date(_)) | (Value::Currency(_), Value::Currency(_)) | (Value::Bool(_), Value::Bool(_))) && a == b,
        // todo numero canonico
        1 => match (num(a), num(b)) {
            (Some(x), Some(y)) => x == y,
            _ => a == b,
        },
        // numero canonico + texto que parsea a numero
        2 => match (a, b) {
            (Value::Str(s), _) | (_, Value::Str(s)) => {
                let t = s.trim();
                match (t.parse::<f64>(), num(if matches!(a, Value::Str(_)) { b } else { a })) {
                    (Ok(x), Some(y)) => x == y,
                    _ => a == b,
                }
            }
            _ => match (num(a), num(b)) {
                (Some(x), Some(y)) => x == y,
                _ => a == b,
            },
        },
        _ => unreachable!(),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args().nth(1).expect("uso: rel_cross <pbix>");
    let bytes = std::fs::read(&path)?;
    let dm = if bytes.starts_with(b"PK\x03\x04") { datamodel_of_pbix(&bytes)? } else { bytes };
    let abf_bytes = xpress9::unpack(&dm)?;
    let abf = Abf::parse(&abf_bytes)?;
    let m = meta::open(&abf)?;
    let c = &m.conn;
    let tables = read_tables(&abf)?;
    let cols = meta::columns_from(c)?;
    let col_of = |t: &str, cn: &str| cols.iter().find(|x| x.table == t && x.column == cn).cloned();
    let vals_of = |t: &str, cn: &str| -> Vec<Value> {
        tables
            .iter()
            .find(|x| x.name == t)
            .and_then(|x| x.columns.iter().find(|y| y.name == cn))
            .map(|y| y.values.clone())
            .unwrap_or_default()
    };
    let mut st = c.prepare(
        "SELECT ft.Name, COALESCE(fc.ExplicitName,fc.InferredName), fc.ExplicitDataType,
                tt.Name, COALESCE(tc.ExplicitName,tc.InferredName), tc.ExplicitDataType,
                ri.SystemTableID, ri.RecordCount
         FROM Relationship r
         JOIN [Table] ft ON ft.ID=r.FromTableID JOIN [Column] fc ON fc.ID=r.FromColumnID
         JOIN [Table] tt ON tt.ID=r.ToTableID JOIN [Column] tc ON tc.ID=r.ToColumnID
         JOIN RelationshipStorage rs ON rs.ID=r.RelationshipStorageID
         JOIN RelationshipIndexStorage ri ON ri.ID=rs.RelationshipIndexStorageID
         ORDER BY r.ID",
    )?;
    let rels: Vec<(String, String, u32, String, String, u32, i64, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))?
        .collect::<Result<_, _>>()?;
    for (ft, fc, fty, tt, tc, tty, sys, _rec) in rels {
        if fty == tty {
            continue;
        }
        println!("\n=== {ft}[{fc}]({fty}) -> {tt}[{tc}]({tty}) sys={sys}");
        let (Some(fcm), Some(tcm)) = (col_of(&ft, &fc), col_of(&tt, &tc)) else {
            println!("  sin metadatos de columna");
            continue;
        };
        let fids = ids_of(&abf, &fcm)?;
        let fv = vals_of(&ft, &fc);
        let tv = vals_of(&tt, &tc);
        let index = index_values(&abf, c, sys)?;
        let mut stats = [0usize; 3];
        let mut shown = 0;
        for (r, &fid) in fids.iter().enumerate() {
            let Some(&pos) = index.get(fid.max(0) as usize) else { continue };
            if pos == 0 {
                continue;
            }
            let Some(tv_) = tv.get(pos as usize - 1) else { continue };
            let fv_ = fv.get(r).cloned().unwrap_or(Value::Null);
            for (m, s) in stats.iter_mut().enumerate() {
                if eq(m as u8, &fv_, tv_) {
                    *s += 1;
                }
            }
            if shown < 12 {
                println!("  fila {r} id={fid} pos={pos} {:?} -> {:?}", fv_, tv_);
                shown += 1;
            }
        }
        println!("  filas comprobadas por regla (estricta, numerica, numerica+texto): {stats:?}");
    }
    Ok(())
}
