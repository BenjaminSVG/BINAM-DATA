//! Vuelco de lo que Binam Data lee de un `.pbix` con la forma JSON de `oracle/pbixray_dump.py` (pbixray). Lo comparten el ejemplo
//! `pbixray_dump` y la prueba `pbix_vs_pbixray` (notes/54).
use pbi_formats::datamodel::{abf::Abf, model_read, read_tables, xpress9, Value};
use serde_json::{json, Value as J};
use std::collections::HashSet;

pub fn dump(pbix: &[u8]) -> Result<J, String> {
    let dm = pbi_formats::pbix_write::datamodel_of_pbix(pbix)?;
    let abf_bytes = xpress9::unpack(&dm).map_err(|e| e.to_string())?;
    drop(dm);
    let abf = Abf::parse(&abf_bytes).map_err(|e| e.to_string())?;
    let tables = read_tables(&abf).map_err(|e| e.to_string())?;
    let info = model_read::read_info(&abf).map_err(|e| e.to_string())?;
    let mut names: Vec<String> = tables.iter().map(|t| t.name.clone()).collect();
    names.sort();
    let mut cols = Vec::new();
    for n in &names {
        let t = tables.iter().find(|t| &t.name == n).unwrap();
        for c in &t.columns {
            let ty = match c.data_type {
                2 => "string",
                6 => "Int64",
                8 => "Float64",
                9 => "datetime64[ns]",
                10 => "decimal.Decimal",
                11 => "bool",
                17 => "bytes",
                _ => "object",
            };
            let nonnull = c.values.iter().filter(|v| !matches!(v, Value::Null)).count();
            let mut e = json!({ "table": t.name, "column": c.name, "type": ty, "rows": t.rows(), "nonnull": nonnull });
            if matches!(c.data_type, 6 | 8) {
                let s: f64 = c.values.iter().map(|v| match v { Value::Int(i) => *i as f64, Value::Float(f) => *f, _ => 0.0 }).sum();
                e["sum"] = json!(s);
            }
            if c.data_type == 2 {
                let d: HashSet<&str> = c.values.iter().filter_map(|v| if let Value::Str(s) = v { Some(s.as_str()) } else { None }).collect();
                e["distinct"] = json!(d.len());
            }
            cols.push(e);
        }
    }
    let opt = |o: &Option<String>| o.as_ref().map_or(J::Null, |s| json!(s));
    Ok(json!({
        "tables": names,
        "columns": cols,
        "measures": info.measures.iter().map(|m| json!({"TableName": m.table, "Name": m.name, "Expression": m.expression, "DisplayFolder": opt(&m.folder), "Description": opt(&m.description)})).collect::<Vec<_>>(),
        "dax_columns": info.calc_columns.iter().map(|(t, c, e)| json!({"TableName": t, "ColumnName": c, "Expression": e})).collect::<Vec<_>>(),
        "dax_tables": info.calc_tables.iter().map(|(t, e)| json!({"TableName": t, "Expression": e})).collect::<Vec<_>>(),
        "power_query": info.m_partitions.iter().map(|(t, e)| json!({"TableName": t, "Expression": e})).collect::<Vec<_>>(),
        "m_parameters": info.parameters.iter().map(|p| json!({"ParameterName": p.name, "Description": opt(&p.description), "Expression": p.expression})).collect::<Vec<_>>(),
        "relationships": info.relationships.iter().map(|r| json!({"FromTableName": r.from_table, "FromColumnName": r.from_column, "ToTableName": r.to_table, "ToColumnName": r.to_column, "IsActive": r.active, "Cardinality": r.cardinality, "CrossFilteringBehavior": if r.both {"Both"} else {"Single"}})).collect::<Vec<_>>(),
        "rls": info.roles.iter().map(|r| json!({"TableName": r.table, "RoleName": r.role, "FilterExpression": opt(&r.filter)})).collect::<Vec<_>>(),
    }))
}

