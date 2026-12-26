//! Tabular Object Model JSON (`DataModelSchema` in .pbit; same schema the engine exposes). Public TOM JSON shape; unknown fields kept in `raw`.

use crate::Pbix;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Column {
    pub name: String,
    pub data_type: String,
    /// DAX for calculated columns.
    pub expression: Option<String>,
    pub hidden: bool,
}

#[derive(Debug, Clone)]
pub struct Measure {
    pub name: String,
    pub expression: String,
    pub format_string: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub measures: Vec<Measure>,
}

#[derive(Debug, Clone)]
pub struct Relationship {
    pub from: (String, String),
    pub to: (String, String),
    pub active: bool,
}

#[derive(Debug)]
pub struct Model {
    pub tables: Vec<Table>,
    pub relationships: Vec<Relationship>,
    pub raw: Value,
}

/// TOM allows `expression` as a string or an array of lines.
fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => Some(a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("\n")),
        _ => None,
    }
}

impl Model {
    pub fn from_json(s: &str) -> Option<Self> {
        let raw: Value = serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()?;
        let m = raw.get("model")?;
        let tables = m["tables"]
            .as_array()?
            .iter()
            .map(|t| Table {
                name: t["name"].as_str().unwrap_or("").into(),
                columns: t["columns"].as_array().map_or(vec![], |c| {
                    c.iter()
                        .map(|c| Column {
                            name: c["name"].as_str().unwrap_or("").into(),
                            data_type: c["dataType"].as_str().unwrap_or("").into(),
                            expression: text(&c["expression"]),
                            hidden: c["isHidden"].as_bool().unwrap_or(false),
                        })
                        .collect()
                }),
                measures: t["measures"].as_array().map_or(vec![], |c| {
                    c.iter()
                        .map(|c| Measure {
                            name: c["name"].as_str().unwrap_or("").into(),
                            expression: text(&c["expression"]).unwrap_or_default(),
                            format_string: c["formatString"].as_str().map(String::from),
                        })
                        .collect()
                }),
            })
            .collect();
        let relationships = m["relationships"].as_array().map_or(vec![], |r| {
            r.iter()
                .map(|r| Relationship {
                    from: (r["fromTable"].as_str().unwrap_or("").into(), r["fromColumn"].as_str().unwrap_or("").into()),
                    to: (r["toTable"].as_str().unwrap_or("").into(), r["toColumn"].as_str().unwrap_or("").into()),
                    active: r["isActive"].as_bool().unwrap_or(true),
                })
                .collect()
        });
        Some(Model { tables, relationships, raw })
    }

    /// Only .pbit carries a readable schema; .pbix `DataModel` uses a proprietary compression this crate does not read (see notes/01-formats.md).
    pub fn from_pbit(p: &Pbix) -> Option<Self> {
        Self::from_json(&p.read_text("DataModelSchema")?)
    }
}

impl Model {
    /// Loads a model exported by `oracle/export_model.py` (pbixray reading of the .pbix `DataModel`).
    /// Bridge until a native `DataModel` reader exists; measures, calculated columns and relationships are exact, column types are pandas dtypes.
    pub fn from_pbixray_json(s: &str) -> Option<Self> {
        let raw: Value = serde_json::from_str(s).ok()?;
        let str_of = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        let mut tables: Vec<Table> = raw["tables"]
            .as_array()?
            .iter()
            .filter_map(|n| n.as_str())
            .map(|n| Table { name: n.into(), columns: vec![], measures: vec![] })
            .collect();
        let calc: Vec<(String, String, String)> =
            raw["dax_columns"].as_array().map_or(vec![], |a| a.iter().map(|c| (str_of(c, "TableName"), str_of(c, "ColumnName"), str_of(c, "Expression"))).collect());
        for c in raw["schema"].as_array()? {
            let (t, n) = (str_of(c, "TableName"), str_of(c, "ColumnName"));
            let expression = calc.iter().find(|x| x.0 == t && x.1 == n).map(|x| x.2.clone());
            let i = table_index(&mut tables, &t);
            tables[i].columns.push(Column { name: n, data_type: str_of(c, "PandasDataType"), expression, hidden: false });
        }
        for m in raw["dax_measures"].as_array()? {
            let i = table_index(&mut tables, &str_of(m, "TableName"));
            tables[i].measures.push(Measure { name: str_of(m, "Name"), expression: str_of(m, "Expression"), format_string: None });
        }
        let relationships = raw["relationships"].as_array()?.iter().map(|r| Relationship {
            from: (str_of(r, "FromTableName"), str_of(r, "FromColumnName")),
            to: (str_of(r, "ToTableName"), str_of(r, "ToColumnName")),
            active: r["IsActive"].as_bool().unwrap_or(true),
        }).collect();
        Some(Model { tables, relationships, raw })
    }
}

fn table_index(tables: &mut Vec<Table>, name: &str) -> usize {
    tables.iter().position(|t| t.name == name).unwrap_or_else(|| {
        tables.push(Table { name: name.into(), columns: vec![], measures: vec![] });
        tables.len() - 1
    })
}
