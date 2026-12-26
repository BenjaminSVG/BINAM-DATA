//! Lector de los metadatos del modelo (`metadata.sqlitedb`) que acompanan a las tablas: anotaciones del modelo, medidas, relaciones y
//! particiones M. Con ellos se reconstruye un `DataModelSchema` (TMSL) cuando el `.pbix` no lo trae guardado en la anotacion
//! `OpenBI.Schema` (notes/37, seccion 11).
//!
//! Las consultas de columnas calculadas, tablas calculadas, parametros M (`Expression`), roles RLS, propiedades de columna,
//! cardinalidad de relaciones y la tolerancia a esquemas antiguos (`Column.BindingType`, `Relationship.FromEnd*`) se portan
//! de pbixray (<https://github.com/Hugoberry/pbixray>, commit c5da940b45d2806c8f8d3e109f0d1909117a7db0, `pbixray/meta/sqlite_source.py`):
//!
//! MIT License. Copyright (c) 2024 Igor Cotruta. Se concede permiso, libre de cargos, a cualquier persona que obtenga una copia
//! de este software y de los archivos de documentacion asociados, para utilizarlo sin restriccion (incluidos los derechos de uso,
//! copia, modificacion, fusion, publicacion, distribucion, sublicencia y venta), con la unica condicion de incluir este aviso de
//! copyright y de licencia en todas las copias o partes sustanciales. EL SOFTWARE SE ENTREGA «TAL CUAL», SIN GARANTIA DE NINGUN
//! TIPO. Texto completo en `THIRD_PARTY_NOTICES.md`.

use super::{abf::Abf, meta, DmError, TableData};
use rusqlite::Connection;
use serde_json::{json, Value};

fn sq(e: rusqlite::Error) -> DmError {
    DmError::Sqlite(e.to_string())
}

/// Nombre de la anotacion de modelo donde Binam Data guarda su `DataModelSchema` completo (relaciones, jerarquias, roles, grupos de calculo...).
pub const SCHEMA_ANNOTATION: &str = "OpenBI.Schema";

#[derive(Debug, Default)]
pub struct ModelInfo {
    pub diagram_tables: Vec<(String, String)>,
    pub kpi_graphics: Vec<(String, String)>,
    /// Anotaciones del modelo (ObjectType 1): (nombre, valor).
    pub annotations: Vec<(String, String)>,
    /// (tabla, nombre, expresion DAX, formato, oculta, descripcion, carpeta)
    pub measures: Vec<MeasureRow>,
    pub functions: Vec<Value>,
    pub compatibility_level: Option<i64>,
    /// (tabla lado muchos, columna, tabla lado uno, columna, activa, ambas direcciones)
    pub relationships: Vec<RelRow>,
    /// Particiones de tipo M: (tabla, expresion).
    pub m_partitions: Vec<(String, String)>,
    /// Particiones heredadas (`Type = 1`, o esquema sin `Type` con origen de datos): (tabla, SQL). El M esta en `DataMashup` ([`ModelInfo::attach_mashup`]).
    pub query_partitions: Vec<(String, String)>,
    /// Carpeta de cada consulta de M: (consulta, carpeta).
    pub query_groups: Vec<(String, String)>,
    /// Modo TOM de cada particion de tipo M (`Partition.Mode`): (tabla, codigo; 0 import, 1 directQuery, 2 default, 3 push, 4 dual, 5 directLake).
    pub partition_modes: Vec<(String, i64)>,
    /// Cultura del modelo (`Model.Culture`), si consta.
    pub culture: Option<String>,
    pub source_query_culture: Option<String>,
    /// «Ordenar por columna» (`Column.SortByColumnID`): (tabla, columna, columna que la ordena). Solo dentro de la misma tabla.
    pub sort_columns: Vec<(String, String, String)>,
    /// Tablas ocultas (`Table.IsHidden`), p. ej. las `LocalDateTable_*`/`DateTableTemplate_*` de fecha automática.
    pub hidden_tables: Vec<String>,
    /// Columnas ocultas (`Column.IsHidden`): (tabla, columna). Los `RowNumber-*` y las columnas de las tablas de fecha automática vienen marcadas.
    pub hidden_columns: Vec<(String, String)>,
    /// Jerarquias (`Hierarchy`/`Level`): (tabla, nombre, oculta, [(ordinal, nombre de nivel, columna)]).
    pub hierarchies: Vec<HierarchyRow>,
    /// Variaciones (`Variation` con `IsDefault`): (tabla origen, columna origen, tabla de la jerarquía, nombre de la jerarquía).
    /// Así `DimDate.Date` sabe que su jerarquía «Date Hierarchy» vive en `LocalDateTable_<guid>`.
    pub variations: Vec<VariationRow>,
    /// Columnas calculadas (`Column.Type = 2`): (tabla, columna, expresion DAX). Porte de pbixray `dax_columns`.
    pub calc_columns: Vec<(String, String, String)>,
    /// Tablas calculadas (`Partition.Type = 2`): (tabla, expresion DAX). Porte de pbixray `dax_tables`.
    pub calc_tables: Vec<(String, String)>,
    /// Parametros y consultas compartidas de M (`Expression`): porte de pbixray `m_parameters`.
    pub parameters: Vec<ParamRow>,
    /// Filas de RLS (`TablePermission` + `Role`): porte de pbixray `rls`.
    pub roles: Vec<RoleRow>,
    /// Miembros de roles: (rol, miembro TMSL).
    pub role_members: Vec<(String, Value)>,
    /// Anotaciones de objetos (tablas, columnas, medidas...) que se reescriben tal cual al guardar (R104).
    pub object_annotations: Vec<ObjectAnnotation>,
    /// KPI y formatos dinamicos de medidas: (medida, propiedad TMSL, valor).
    pub measure_extras: Vec<(String, &'static str, Value)>,
    /// Huella actual de los metadatos; ver `FINGERPRINT_ANNOTATION` (R105).
    pub fingerprint: String,
    /// Objetos presentes en los metadatos que Binam Data no conserva (R103).
    pub lost: Vec<String>,
    /// Fuentes de datos del modelo (`DataSource`): porte de pbixray `datasources`.
    pub data_sources: Vec<DataSourceRow>,
    /// Propiedades de columna (formato, resumen por defecto, descripcion, carpeta, categoria, clave, orden de presentacion).
    pub column_props: Vec<ColumnProps>,
    /// Descripcion y categoria de datos de tabla: (tabla, descripcion, categoria).
    pub table_props: Vec<(String, Option<String>, Option<String>)>,
}

#[derive(Debug, Default, Clone)]
pub struct ParamRow {
    pub name: String,
    pub description: Option<String>,
    pub expression: String,
}

#[derive(Debug, Default, Clone)]
pub struct RoleRow {
    pub table: String,
    pub role: String,
    pub description: Option<String>,
    pub filter: Option<String>,
    pub model_permission: i64,
    pub metadata_permission: Option<i64>,
    pub column_permissions: Vec<(String, i64)>,
}

#[derive(Debug, Default, Clone)]
pub struct DataSourceRow {
    pub name: String,
    pub description: Option<String>,
    pub connection_string: Option<String>,
    pub provider: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct ColumnProps {
    pub table: String,
    pub name: String,
    pub format: Option<String>,
    /// Código de agregación almacenado en el ABF de Desktop.
    pub summarize_by: Option<i64>,
    pub description: Option<String>,
    pub folder: Option<String>,
    pub data_category: Option<String>,
    pub is_key: bool,
    pub display_ordinal: Option<i64>,
}

#[derive(Debug, Default, Clone)]
pub struct HierarchyRow {
    pub table: String,
    pub name: String,
    pub hidden: bool,
    /// (ordinal, nombre del nivel, nombre de la columna del nivel en la tabla)
    pub levels: Vec<(i64, String, String)>,
}

#[derive(Debug, Default, Clone)]
pub struct VariationRow {
    pub table: String,
    pub column: String,
    pub name: String,
    pub hierarchy_table: String,
    pub hierarchy: String,
}

#[derive(Debug, Default, Clone)]
pub struct MeasureRow {
    pub table: String,
    pub name: String,
    pub expression: String,
    pub format: Option<String>,
    pub data_type: Option<i64>,
    pub hidden: bool,
    pub description: Option<String>,
    pub folder: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct RelRow {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub active: bool,
    pub both: bool,
    /// Cardinalidad como la entrega pbixray: `M:1`, `1:1`, `1:M` o `M:M` (desde:hasta).
    pub cardinality: String,
    pub rely_on_ri: bool,
    pub join_on_date: bool,
    pub security_both: bool,
}

const MAX_ROWS: usize = 1_000_000;

fn query<T>(c: &Connection, sql: &str, f: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<Vec<T>, DmError> {
    let mut st = c.prepare(sql).map_err(sq)?;
    let it = st.query_map([], |r| f(r)).map_err(sq)?;
    let mut out = Vec::new();
    for r in it {
        if out.len() >= MAX_ROWS {
            return Err(DmError::Limit("demasiadas filas de metadatos"));
        }
        out.push(r.map_err(sq)?);
    }
    Ok(out)
}

/// Como `query`, pero solo tolera que falte la tabla o la columna (esquema mas antiguo/minimo): cualquier otro error SQLite se propaga.
fn query_opt<T>(c: &Connection, sql: &str, f: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<Vec<T>, DmError> {
    match query(c, sql, f) {
        Err(DmError::Sqlite(m)) if m.contains("no such table") || m.contains("no such column") => Ok(vec![]),
        r => r,
    }
}

/// ¿Existe `column` en `table` del esquema SQLite? Los esquemas antiguos (Power Pivot, .pbix viejos) no tienen todas las columnas modernas.
pub fn has_column(c: &Connection, table: &str, column: &str) -> bool {
    let Ok(mut st) = c.prepare(&format!("PRAGMA table_info(\"{}\")", table.replace('"', ""))) else { return false };
    let Ok(rows) = st.query_map([], |r| r.get::<_, String>(1)) else { return false };
    let found = rows.flatten().any(|n| n.eq_ignore_ascii_case(column));
    found
}

/// Fragmento SELECT: `expr AS alias` si la columna existe; si no, `NULL AS alias` (porte de pbixray `_col_or_null`).
fn col_or_null(c: &Connection, table: &str, qualified: &str, alias: &str) -> String {
    let bare = qualified.rsplit('.').next().unwrap_or(qualified);
    if has_column(c, table, bare) { format!("{qualified} AS {alias}") } else { format!("NULL AS {alias}") }
}

/// `Column.Type` (1 datos, 2 calculada, 3 numero de fila, 4 columna de tabla calculada); los esquemas antiguos lo guardan en `BindingType`.
pub fn column_type_col(c: &Connection) -> &'static str {
    if has_column(c, "Column", "Type") { "c.Type" } else { "c.BindingType" }
}

/// Nombre de una columna de extremo de `Relationship` (en esquemas antiguos `FromColumnID` es `FromEndColumnID`).
fn rel_col(c: &Connection, modern: &str) -> String {
    if has_column(c, "Relationship", "FromColumnID") {
        return modern.to_string();
    }
    if let Some(rest) = modern.strip_prefix("From") {
        return format!("FromEnd{rest}");
    }
    if let Some(rest) = modern.strip_prefix("To") {
        return format!("ToEnd{rest}");
    }
    modern.to_string()
}

// Legacy visual queries refer to KPI expressions as hidden measures, absent from Measure.
fn append_kpi_measures(c: &Connection, measures: &mut Vec<MeasureRow>) -> Result<(), DmError> {
    let mut names: std::collections::HashSet<_> = measures.iter().map(|m| m.name.to_lowercase()).collect();
    for (suffix, field, fmt) in [("Goal", "TargetExpression", "k.TargetFormatString"), ("Status", "StatusExpression", "NULL"), ("Trend", "TrendExpression", "NULL")] {
        let sql = format!("SELECT t.Name, m.Name, k.{field}, {fmt} FROM KPI k JOIN Measure m ON k.MeasureID=m.ID JOIN [Table] t ON m.TableID=t.ID WHERE k.{field} IS NOT NULL ORDER BY m.ID");
        for row in query_opt(c, &sql, |r| Ok(MeasureRow {
            table: r.get(0)?, name: format!("_{} {suffix}", r.get::<_, String>(1)?), expression: r.get(2)?,
            format: r.get(3)?, data_type: None, hidden: true, description: None, folder: None,
        }))? {
            if !row.expression.trim().is_empty() && names.insert(row.name.to_lowercase()) {
                measures.push(row);
            }
        }
    }
    Ok(())
}

#[test]
fn legacy_kpi_references_are_hidden_and_unique() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE [Table](ID,Name); INSERT INTO [Table] VALUES(1,'Metrics');
        CREATE TABLE Measure(ID,TableID,Name); INSERT INTO Measure VALUES(2,1,'Sales');
        CREATE TABLE KPI(MeasureID,TargetExpression,TargetFormatString,StatusExpression);
        INSERT INTO KPI VALUES(2,'10','#,0','[Sales]-[_Sales Goal]');").unwrap();
    let mut rows = Vec::new();
    append_kpi_measures(&c, &mut rows).unwrap();
    append_kpi_measures(&c, &mut rows).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "_Sales Goal");
    assert_eq!(rows[1].name, "_Sales Status");
    assert!(rows.iter().all(|m| m.hidden));
}

fn compatibility_level(abf: &Abf) -> Option<i64> {
    abf.files.iter().filter(|file| file.file_name().ends_with(".db.xml")).filter_map(|file| {
        let text = crate::decode_text(abf.bytes(file))?;
        let doc = roxmltree::Document::parse(&text).ok()?;
        doc.descendants().find(|node| node.has_tag_name("CompatibilityLevel"))?
            .text()?.trim().parse::<i64>().ok()
    }).max()
}

/// Lee anotaciones de modelo, medidas, relaciones y particiones M. Las tablas ausentes del esquema SQLite dan listas vacias; los demas errores se propagan.
pub fn read_info(abf: &Abf) -> Result<ModelInfo, DmError> {
    let m = meta::open(abf)?;
    let c = &m.conn;
    let annotations = query_opt(c, "SELECT Name, Value FROM Annotation WHERE ObjectType = 1", |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, Option<String>>(1)?.unwrap_or_default())))?;
    let data_type = col_or_null(c, "Measure", "m.DataType", "MeasureDataType");
    let mut measures = query_opt(
        c,
        &format!("SELECT t.Name, m.Name, m.Expression, m.FormatString, m.IsHidden, m.Description, m.DisplayFolder, {data_type} FROM Measure m JOIN [Table] t ON m.TableID = t.ID ORDER BY m.ID"),
        |r| {
            Ok(MeasureRow {
                table: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                name: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                expression: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                format: r.get(3)?,
                hidden: r.get::<_, Option<i64>>(4)?.unwrap_or(0) != 0,
                description: r.get(5)?,
                folder: r.get(6)?,
                data_type: r.get(7)?,
            })
        },
    )
    ?;
    append_kpi_measures(c, &mut measures)?;
    let functions = query_opt(c, "SELECT Name, Expression, Description, IsHidden, LineageTag, SourceLineageTag FROM [Function] ORDER BY ID", |r| {
        let mut function = json!({ "name": r.get::<_, String>(0)?, "expression": r.get::<_, String>(1)? });
        for (index, key) in [(2, "description"), (4, "lineageTag"), (5, "sourceLineageTag")] {
            if let Some(value) = r.get::<_, Option<String>>(index)? {
                function[key] = json!(value);
            }
        }
        if r.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0 {
            function["isHidden"] = json!(true);
        }
        Ok(function)
    })?;
    let (ftid, fcid, ttid, tcid, fcard, tcard) = (rel_col(c, "FromTableID"), rel_col(c, "FromColumnID"), rel_col(c, "ToTableID"), rel_col(c, "ToColumnID"), rel_col(c, "FromCardinality"), rel_col(c, "ToCardinality"));
    let rely = if has_column(c, "Relationship", "RelyOnReferentialIntegrity") { "r.RelyOnReferentialIntegrity" } else { "0" };
    let date_join = col_or_null(c, "Relationship", "r.JoinOnDateBehavior", "JoinOnDateBehavior");
    let security = col_or_null(c, "Relationship", "r.SecurityFilteringBehavior", "SecurityFilteringBehavior");
    let relationships = query_opt(
        c,
        &format!(
            "SELECT ft.Name, COALESCE(fc.ExplicitName, fc.InferredName), tt.Name, COALESCE(tc.ExplicitName, tc.InferredName), r.IsActive, r.CrossFilteringBehavior, r.{fcard}, r.{tcard}, {rely}, {date_join}, {security}
         FROM Relationship r JOIN [Table] ft ON r.{ftid} = ft.ID JOIN Column fc ON r.{fcid} = fc.ID
         JOIN [Table] tt ON r.{ttid} = tt.ID JOIN Column tc ON r.{tcid} = tc.ID ORDER BY r.ID"
        ),
        |r| {
            let card = |i: usize| if r.get::<_, Option<i64>>(i).ok().flatten() == Some(2) { "M" } else { "1" };
            Ok(RelRow {
                from_table: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                from_column: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                to_table: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                to_column: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                active: r.get::<_, Option<i64>>(4)?.unwrap_or(1) != 0,
                both: r.get::<_, Option<i64>>(5)?.unwrap_or(1) == 2,
                cardinality: format!("{}:{}", card(6), card(7)),
                rely_on_ri: r.get::<_, Option<i64>>(8)?.unwrap_or(0) != 0,
                join_on_date: r.get::<_, Option<i64>>(9)? == Some(2),
                security_both: r.get::<_, Option<i64>>(10)? == Some(2),
            })
        },
    )?;
    let m_partitions = query_opt(c, "SELECT t.Name, p.QueryDefinition FROM Partition p JOIN [Table] t ON p.TableID = t.ID WHERE p.Type = 4 ORDER BY p.ID", |r| {
        Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, Option<String>>(1)?.unwrap_or_default()))
    })
    ?;
    // esquema muy antiguo (sin `Partition.Type`): con origen de datos es una consulta; sin el, DAX de una tabla calculada
    let typed = has_column(c, "Partition", "Type");
    let sql_of = |cond: &str| {
        query_opt(c, &format!("SELECT t.Name, p.QueryDefinition FROM Partition p JOIN [Table] t ON p.TableID = t.ID WHERE {cond} ORDER BY p.ID"), |r| {
            Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, Option<String>>(1)?.unwrap_or_default()))
        })
    };
    let query_partitions = sql_of(if typed { "p.Type = 1" } else { "p.DataSourceID <> 0" })?;
    // Type 1 (legado) y 4 (M); la 2 (calculada) queda fuera: su modo no viaja al TMSL y generaba diffs asimetricas.
    // synth_tmsl traduce el modo a TMSL y el banco compara `partmode/` en ambos lados.
    let partition_modes = query_opt(c, "SELECT t.Name, p.Mode FROM Partition p JOIN [Table] t ON p.TableID = t.ID WHERE p.Type IN (1, 4) ORDER BY p.ID", |r| {
        Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, Option<i64>>(1)?.unwrap_or(0)))
    })
    ?;
    let source_query_culture = query_opt(c, "SELECT SourceQueryCulture FROM Model ORDER BY ID LIMIT 1", |r| r.get::<_, Option<String>>(0))?.into_iter().next().flatten().filter(|s| !s.trim().is_empty());
    let culture = query_opt(c, "SELECT Culture FROM Model ORDER BY ID LIMIT 1", |r| r.get::<_, Option<String>>(0))?.into_iter().next().flatten().filter(|s| !s.trim().is_empty());
    let sort_columns = query_opt(
        c,
        "SELECT t.Name, COALESCE(c.ExplicitName, c.InferredName), COALESCE(sc.ExplicitName, sc.InferredName)
         FROM [Column] c JOIN [Table] t ON c.TableId = t.ID JOIN [Column] sc ON sc.ID = c.SortByColumnID
         WHERE c.SortByColumnID IS NOT NULL AND c.SortByColumnID <> 0 ORDER BY c.ID",
        |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, Option<String>>(2)?.unwrap_or_default())),
    )?
    .into_iter()
    .filter(|(_, c, s)| !c.is_empty() && !s.is_empty())
    .collect();
    let hidden_tables = query_opt(c, "SELECT Name FROM [Table] WHERE IsHidden = 1", |r| r.get::<_, Option<String>>(0).map(|o| o.unwrap_or_default()))?
        .into_iter()
        .filter(|n| !n.is_empty())
        .collect();
    let hidden_columns = query_opt(
        c,
        "SELECT t.Name, COALESCE(c.ExplicitName, c.InferredName) FROM [Column] c JOIN [Table] t ON c.TableID = t.ID WHERE c.IsHidden = 1",
        |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, Option<String>>(1)?.unwrap_or_default())),
    )?
    .into_iter()
    .filter(|(t, c)| !t.is_empty() && !c.is_empty())
    .collect();
    let hierarchy_rows = query_opt(
        c,
        "SELECT t.Name, h.Name, h.IsHidden, l.Ordinal, l.Name, COALESCE(c.ExplicitName, c.InferredName)
         FROM Hierarchy h JOIN [Table] t ON h.TableID = t.ID JOIN Level l ON l.HierarchyID = h.ID
         LEFT JOIN [Column] c ON l.ColumnID = c.ID ORDER BY h.ID, l.Ordinal",
        |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get::<_, Option<i64>>(2)?.unwrap_or(0) != 0,
                r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                r.get::<_, Option<String>>(5)?.unwrap_or_default(),
            ))
        },
    )?;
    let mut hierarchies: Vec<HierarchyRow> = Vec::new();
    for (t, h, hid, ord, lvl, col) in hierarchy_rows {
        let col = if col.is_empty() { lvl.clone() } else { col };
        match hierarchies.last_mut().filter(|x| x.table == t && x.name == h) {
            Some(x) => x.levels.push((ord, lvl, col)),
            None => hierarchies.push(HierarchyRow { table: t, name: h, hidden: hid, levels: vec![(ord, lvl, col)] }),
        }
    }
    let variations = query_opt(
        c,
        "SELECT ft.Name, COALESCE(fc.ExplicitName, fc.InferredName), ht.Name, h.Name, v.Name
         FROM Variation v
         JOIN [Column] fc ON v.ColumnID = fc.ID JOIN [Table] ft ON fc.TableID = ft.ID
         JOIN Hierarchy h ON v.DefaultHierarchyID = h.ID JOIN [Table] ht ON h.TableID = ht.ID
         WHERE v.IsDefault <> 0",
        |r| {
            Ok(VariationRow {
                table: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                column: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                hierarchy_table: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                hierarchy: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                name: r.get::<_, Option<String>>(4)?.unwrap_or_else(|| "Variation".into()),
            })
        },
    )?
    .into_iter()
    .filter(|v| !v.table.is_empty() && !v.column.is_empty() && !v.hierarchy_table.is_empty() && !v.hierarchy.is_empty())
    .collect();
    let str0 = |r: &rusqlite::Row, i: usize| -> rusqlite::Result<String> { Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default()) };
    let tcol = column_type_col(c);
    let calc_columns = query_opt(
        c,
        &format!("SELECT t.Name, COALESCE(c.ExplicitName, c.InferredName), c.Expression FROM [Column] c JOIN [Table] t ON c.TableID = t.ID WHERE {tcol} = 2 ORDER BY c.ID"),
        |r| Ok((str0(r, 0)?, str0(r, 1)?, str0(r, 2)?)),
    )?;
    let calc_tables = sql_of(if typed { "p.Type = 2" } else { "p.DataSourceID = 0 AND p.QueryDefinition <> ''" })?;
    let parameters = query_opt(c, "SELECT Name, Description, Expression FROM Expression ORDER BY ID", |r| {
        Ok(ParamRow { name: str0(r, 0)?, description: r.get(1)?, expression: str0(r, 2)? })
    })?;
    let metadata_permission = col_or_null(c, "TablePermission", "tp.MetadataPermission", "MetadataPermission");
    let mut roles = query_opt(
        c,
        &format!("SELECT t.Name, r.Name, r.Description, tp.FilterExpression, r.ModelPermission, {metadata_permission}, tp.ID FROM Role r LEFT JOIN TablePermission tp ON r.ID = tp.RoleID LEFT JOIN [Table] t ON t.ID = tp.TableID ORDER BY r.ID, tp.ID"),
        |r| Ok((r.get::<_, Option<i64>>(6)?, RoleRow { table: str0(r, 0)?, role: str0(r, 1)?, description: r.get(2)?, filter: r.get(3)?, model_permission: r.get::<_, Option<i64>>(4)?.unwrap_or(0), metadata_permission: r.get(5)?, column_permissions: Vec::new() })),
    )?;
    for (permission, name, code) in query_opt(c,
        "SELECT p.TablePermissionID, COALESCE(c.ExplicitName, c.InferredName), p.MetadataPermission FROM ColumnPermission p JOIN [Column] c ON c.ID = p.ColumnID ORDER BY p.ID",
        |r| Ok((r.get::<_, i64>(0)?, str0(r, 1)?, r.get::<_, i64>(2)?)),
    )? {
        if let Some((_, role)) = roles.iter_mut().find(|(id, _)| *id == Some(permission)) {
            role.column_permissions.push((name, code));
        }
    }
    let roles = roles.into_iter().map(|(_, role)| role).collect();
    let data_sources = query_opt(c, "SELECT Name, Description, ConnectionString, Provider FROM DataSource ORDER BY ID", |r| {
        Ok(DataSourceRow { name: str0(r, 0)?, description: r.get(1)?, connection_string: r.get(2)?, provider: r.get(3)? })
    })?;
    let (folder, ordinal) = (col_or_null(c, "Column", "c.DisplayFolder", "DisplayFolder"), col_or_null(c, "Column", "c.DisplayOrdinal", "DisplayOrdinal"));
    let column_props = query_opt(
        c,
        &format!(
            "SELECT t.Name, COALESCE(c.ExplicitName, c.InferredName), c.FormatString, c.SummarizeBy, c.Description, {folder}, c.DataCategory, c.IsKey, {ordinal}
             FROM [Column] c JOIN [Table] t ON c.TableID = t.ID WHERE {tcol} IN (1, 2, 4) ORDER BY c.ID"
        ),
        |r| {
            Ok(ColumnProps {
                table: str0(r, 0)?,
                name: str0(r, 1)?,
                format: r.get(2)?,
                summarize_by: r.get(3)?,
                description: r.get(4)?,
                folder: r.get(5)?,
                data_category: r.get(6)?,
                is_key: r.get::<_, Option<i64>>(7)?.unwrap_or(0) != 0,
                display_ordinal: r.get(8)?,
            })
        },
    )?;
    let table_props = query_opt(c, "SELECT Name, Description, DataCategory FROM [Table] ORDER BY ID", |r| Ok((str0(r, 0)?, r.get(1)?, r.get(2)?)))?;
    let diagram_tables = query_opt(c,
        "SELECT a.Value, t.Name FROM Annotation a JOIN [Table] t ON t.ID=a.ObjectID WHERE a.ObjectType=3 AND a.Name='PBI_Id' AND a.Value IS NOT NULL",
        |r| Ok((r.get(0)?, r.get(1)?)))?;
    let kpi_graphics = query_opt(c,
        "SELECT m.Name,k.StatusGraphic FROM KPI k JOIN Measure m ON m.ID=k.MeasureID WHERE k.StatusGraphic IS NOT NULL",
        |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut lost = Vec::new();
    let mut measure_extras: Vec<(String, &'static str, Value)> = query_opt(c,
        "SELECT m.Name, k.Description, k.TargetDescription, k.TargetExpression, k.TargetFormatString, k.StatusGraphic, k.StatusDescription, k.StatusExpression, k.TrendGraphic, k.TrendDescription, k.TrendExpression FROM KPI k JOIN Measure m ON m.ID=k.MeasureID ORDER BY k.ID",
        |r| {
            let mut o = serde_json::Map::new();
            for (i, key) in KPI_FIELDS.iter().enumerate() {
                if let Some(v) = r.get::<_, Option<String>>(i + 1)? {
                    o.insert((*key).into(), v.into());
                }
            }
            Ok((str0(r, 0)?, "kpi", Value::Object(o)))
        })?;
    measure_extras.extend(query_opt(c,
        "SELECT m.Name, f.Expression FROM FormatStringDefinition f JOIN Measure m ON m.ID=f.ObjectID WHERE f.ObjectType=8",
        |r| Ok((str0(r, 0)?, "formatStringDefinition", json!({ "expression": str0(r, 1)? }))))?);
    for (table, what) in [("Perspective", "perspectivas"), ("ObjectTranslation", "traducciones"), ("CalculationGroup", "grupos de cálculo"), ("DetailRowsDefinition", "filas de detalle")] {
        // una tabla de sistema ausente (modelos antiguos) cuenta como vacia
        if !query_opt(c, &format!("SELECT 1 FROM [{table}] LIMIT 1"), |r| r.get::<_, i64>(0))?.is_empty() {
            lost.push(what.to_string());
        }
    }
    let role_members = query_opt(c,
        "SELECT r.Name, m.MemberName, m.MemberID, m.IdentityProvider, m.MemberType FROM RoleMembership m JOIN Role r ON r.ID = m.RoleID ORDER BY m.ID",
        |r| {
            let mut o = serde_json::Map::new();
            for (k, i) in [("memberName", 1), ("memberId", 2), ("identityProvider", 3)] {
                if let Some(v) = r.get::<_, Option<String>>(i)? {
                    o.insert(k.into(), v.into());
                }
            }
            match r.get::<_, Option<i64>>(4)? {
                Some(2) => { o.insert("memberType".into(), "user".into()); }
                Some(3) => { o.insert("memberType".into(), "group".into()); }
                _ => {}
            }
            Ok((str0(r, 0)?, Value::Object(o)))
        })?;
    let object_annotations = query_opt(c, &format!("SELECT a.ObjectType, o.t, o.n, a.Name, a.Value FROM Annotation a JOIN ({NAMED_OBJECTS}) o ON o.type = a.ObjectType AND o.id = a.ObjectID WHERE a.Name NOT LIKE 'OpenBI.%' ORDER BY a.ID"), |r| {
        Ok(ObjectAnnotation { object_type: r.get(0)?, table: str0(r, 1)?, object: str0(r, 2)?, name: str0(r, 3)?, value: str0(r, 4)? })
    })?;
    let fingerprint = fingerprint(c)?;
    Ok(ModelInfo { compatibility_level: compatibility_level(abf), measure_extras, object_annotations, fingerprint, role_members, lost, source_query_culture, diagram_tables, kpi_graphics, annotations, measures, functions, relationships, m_partitions, query_partitions, query_groups: Vec::new(), partition_modes, culture, sort_columns, hidden_tables, hidden_columns, hierarchies, variations, calc_columns, calc_tables, parameters, roles, data_sources, column_props, table_props })
}

impl ModelInfo {
    /// Completa el M que un `.pbix` heredado guarda solo en `DataMashup`: cada particion `SELECT [Q].* FROM [Q]` recibe la consulta `Q`
    /// y las demas consultas (parametros, funciones, intermedias) pasan a expresiones compartidas. Lo que el modelo ya trae no se toca.
    pub fn attach_mashup(&mut self, queries: &[crate::mashup::MashupQuery]) {
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let mut used: Vec<&str> = Vec::new();
        for (table, sql) in &self.query_partitions {
            if self.m_partitions.iter().any(|(t, _)| t == table) {
                continue;
            }
            let name = crate::mashup::query_of_partition(sql).unwrap_or_else(|| table.clone());
            let Some(q) = queries.iter().find(|q| same(&q.name, &name)) else { continue };
            if same(&q.name, table) {
                used.push(&q.name);
                self.m_partitions.push((table.clone(), q.expr.clone()));
            } else {
                // tabla con otro nombre: la consulta conserva el suyo (otras pueden citarla) y la tabla la referencia
                self.m_partitions.push((table.clone(), format!("let\n    Source = #\"{}\"\nin\n    Source", q.name.replace('"', "\"\""))));
            }
        }
        for q in queries {
            if let Some(g) = &q.group {
                self.query_groups.push((q.name.clone(), g.clone()));
            }
            let known = used.contains(&q.name.as_str()) || self.m_partitions.iter().any(|(t, _)| same(t, &q.name)) || self.parameters.iter().any(|p| same(&p.name, &q.name));
            if !known {
                self.parameters.push(ParamRow { name: q.name.clone(), description: None, expression: q.expr.clone() });
            }
        }
    }

    pub fn annotation(&self, name: &str) -> Option<&str> {
        // la ultima gana: un .pbix guardado con el filtro roto lleva tambien una copia antigua
        self.annotations.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// `mode` TMSL de una particion segun el codigo TOM `Partition.Mode` (ModeType: 0 import, 1 directQuery, 2 default, 3 push, 4 dual, 5 directLake).
fn tmsl_mode(mode: i64) -> &'static str {
    match mode {
        1 => "directQuery",
        2 => "default",
        4 => "dual",
        5 => "directLake",
        _ => "import",
    }
}

/// Columnas de texto de `KPI` en el orden de la tabla, con su nombre TMSL.
pub(super) const KPI_FIELDS: [&str; 10] = ["description", "targetDescription", "targetExpression", "targetFormatString", "statusGraphic", "statusDescription", "statusExpression", "trendGraphic", "trendDescription", "trendExpression"];

/// Anotacion con la huella de los metadatos tal como los escribio Binam Data. Si ya no coincide, otra aplicacion cambio el modelo y la
/// anotacion `OpenBI.Schema` esta desfasada: mandan los metadatos (R105).
pub const FINGERPRINT_ANNOTATION: &str = "OpenBI.Fingerprint";

#[derive(Debug, Clone, Default)]
pub struct ObjectAnnotation {
    /// TOM `ObjectType` (1 modelo, 3 tabla, 4 columna, 6 particion, 8 medida, 9 jerarquia, 34 rol, 41 expresion).
    pub object_type: i64,
    pub table: String,
    pub object: String,
    pub name: String,
    pub value: String,
}

/// Objetos anotables por nombre: (type, id, t = tabla, n = nombre).
pub(super) const NAMED_OBJECTS: &str = "SELECT 1 AS type, ID AS id, '' AS t, '' AS n FROM Model
    UNION ALL SELECT 3, ID, Name, '' FROM [Table]
    UNION ALL SELECT 4, c.ID, t.Name, COALESCE(c.ExplicitName, c.InferredName) FROM [Column] c JOIN [Table] t ON t.ID = c.TableID
    UNION ALL SELECT 6, p.ID, t.Name, p.Name FROM Partition p JOIN [Table] t ON t.ID = p.TableID
    UNION ALL SELECT 8, m.ID, t.Name, m.Name FROM Measure m JOIN [Table] t ON t.ID = m.TableID
    UNION ALL SELECT 9, h.ID, t.Name, h.Name FROM Hierarchy h JOIN [Table] t ON t.ID = h.TableID
    UNION ALL SELECT 34, ID, '', Name FROM Role
    UNION ALL SELECT 41, ID, '', Name FROM Expression";

/// Huella (FNV-1a) de lo que un usuario puede cambiar en el modelo, independiente de identificadores y fechas.
pub(super) fn fingerprint(c: &Connection) -> Result<String, DmError> {
    const COL: &str = "COALESCE(c.ExplicitName, c.InferredName)";
    let queries = [
        "SELECT quote(Culture) FROM Model".to_string(),
        "SELECT quote(Name)||quote(IsHidden)||quote(Description) FROM [Table]".to_string(),
        format!("SELECT quote(t.Name)||quote({COL})||quote(c.ExplicitDataType)||quote(c.Expression)||quote(c.IsHidden)||quote(c.FormatString)||quote(c.SummarizeBy)||quote(c.SortByColumnID <> 0)||quote(c.DataCategory) FROM [Column] c JOIN [Table] t ON t.ID = c.TableID"),
        "SELECT quote(t.Name)||quote(m.Name)||quote(m.Expression)||quote(m.FormatString)||quote(m.IsHidden)||quote(m.Description)||quote(m.DisplayFolder) FROM Measure m JOIN [Table] t ON t.ID = m.TableID".to_string(),
        "SELECT quote(a.Name)||quote(b.Name)||quote(r.IsActive)||quote(r.CrossFilteringBehavior)||quote(r.FromCardinality)||quote(r.ToCardinality) FROM Relationship r JOIN [Table] a ON a.ID = r.FromTableID JOIN [Table] b ON b.ID = r.ToTableID".to_string(),
        "SELECT quote(h.Name)||quote(l.Name)||quote(l.Ordinal) FROM Level l JOIN Hierarchy h ON h.ID = l.HierarchyID".to_string(),
        "SELECT quote(Name)||quote(QueryDefinition)||quote(Mode) FROM Partition".to_string(),
        "SELECT quote(Name)||quote(Expression) FROM Expression".to_string(),
        "SELECT quote(r.Name)||quote(r.ModelPermission)||quote(t.Name)||quote(p.FilterExpression)||quote(p.MetadataPermission) FROM Role r LEFT JOIN TablePermission p ON p.RoleID = r.ID LEFT JOIN [Table] t ON t.ID = p.TableID".to_string(),
        "SELECT quote(RoleID <> 0)||quote(MemberName)||quote(MemberID) FROM RoleMembership".to_string(),
        "SELECT quote(Name) FROM Perspective".to_string(),
    ];
    // solo cuentan si tienen filas: la huella de los archivos sin KPI ni formatos dinamicos no cambia
    let optional = [
        "SELECT quote(MeasureID)||quote(TargetExpression)||quote(TargetFormatString)||quote(StatusGraphic)||quote(StatusExpression)||quote(TrendGraphic)||quote(TrendExpression) FROM KPI".to_string(),
        "SELECT quote(m.Name)||quote(f.Expression) FROM FormatStringDefinition f JOIN Measure m ON m.ID=f.ObjectID".to_string(),
        "SELECT quote(Name)||quote(Expression)||quote(Description)||quote(IsHidden)||quote(LineageTag)||quote(SourceLineageTag) FROM [Function]".to_string(),
    ];
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for (k, sql) in queries.iter().chain(&optional).enumerate() {
        let mut rows = query_opt(c, sql, |r| Ok(r.get::<_, Option<String>>(0)?.unwrap_or_default()))?;
        if k >= queries.len() && rows.is_empty() {
            continue;
        }
        rows.sort();
        for b in format!("{k}:{}\n", rows.join("\n")).bytes() {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    Ok(format!("{hash:016x}"))
}

/// `summarizeBy` de TMSL según el código almacenado en el ABF de Desktop.
fn tmsl_summarize(a: i64) -> Option<&'static str> {
    match a {
        2 => Some("none"),
        3 => Some("sum"),
        4 => Some("min"),
        5 => Some("max"),
        6 => Some("count"),
        7 => Some("average"),
        8 => Some("distinctCount"),
        _ => None,
    }
}

fn tmsl_type(dt: u32) -> &'static str {
    match dt {
        6 => "int64",
        8 => "double",
        9 => "dateTime",
        10 => "decimal",
        11 => "boolean",
        17 => "binary",
        _ => "string",
    }
}

/// `DataModelSchema` (TMSL) minimo a partir de las tablas leidas y los metadatos: tablas con sus columnas, particion M, medidas y relaciones.
/// Es lo que se usa cuando el archivo no lleva la anotacion `OpenBI.Schema` (p. ej. un ABF sin comprimir de otro origen).
pub fn synth_tmsl(name: &str, tables: &[TableData], info: &ModelInfo) -> String {
    let group_of = |q: &str| info.query_groups.iter().find(|(n, _)| n == q).map(|(_, g)| g.as_str());
    let mut ts = Vec::new();
    for t in tables {
        let sort_of = |name: &str| info.sort_columns.iter().find(|(tn, cn, _)| tn == &t.name && cn == name).map(|(_, _, s)| s.clone());
        let col_hidden = |cname: &str| info.hidden_columns.iter().any(|(tn, cn)| tn == &t.name && cn == cname);
        let variation_of = |cname: &str| info.variations.iter().find(|v| v.table == t.name && v.column == cname);
        let cols: Vec<Value> = t
            .columns
            .iter()
            .map(|c| {
                let mut o = json!({ "name": c.name, "dataType": tmsl_type(c.data_type), "sourceColumn": c.name });
                if let Some(s) = sort_of(&c.name) {
                    o["sortByColumn"] = json!(s);
                }
                if col_hidden(&c.name) {
                    o["isHidden"] = json!(true);
                }
                // columna calculada: la expresion DAX viaja en el TMSL (los valores ya estan en el almacen columnar)
                if let Some((_, _, e)) = info.calc_columns.iter().find(|(tn, cn, e)| tn == &t.name && cn == &c.name && !e.trim().is_empty()) {
                    o["type"] = json!("calculated");
                    o["expression"] = json!(e.lines().collect::<Vec<_>>());
                    o.as_object_mut().map(|m| m.remove("sourceColumn"));
                }
                if let Some(p) = info.column_props.iter().find(|p| p.table == t.name && p.name == c.name) {
                    if let Some(f) = p.format.as_ref().filter(|f| !f.is_empty()) {
                        o["formatString"] = json!(f);
                    }
                    if let Some(a) = p.summarize_by.and_then(tmsl_summarize) {
                        o["summarizeBy"] = json!(a);
                    }
                    if let Some(d) = p.description.as_ref().filter(|d| !d.is_empty()) {
                        o["description"] = json!(d);
                    }
                    if let Some(d) = p.folder.as_ref().filter(|d| !d.is_empty()) {
                        o["displayFolder"] = json!(d);
                    }
                    if let Some(d) = p.data_category.as_ref().filter(|d| !d.is_empty()) {
                        o["dataCategory"] = json!(d);
                    }
                    if p.is_key {
                        o["isKey"] = json!(true);
                    }
                }
                // la variación (p. ej. DimDate.Date -> jerarquía «Date Hierarchy» de su LocalDateTable) viaja en la columna;
                // `pbi-tmsl` la conserva en `extra` y el conversor la usa para resolver niveles de jerarquía de los visuales
                if let Some(v) = variation_of(&c.name) {
                    o["variations"] = json!([{ "name": v.name, "isDefault": true, "hierarchyTable": v.hierarchy_table, "hierarchy": v.hierarchy }]);
                }
                o
            })
            .collect();
        let hs: Vec<Value> = info
            .hierarchies
            .iter()
            .filter(|h| h.table == t.name)
            .map(|h| {
                let mut o = json!({
                    "name": h.name,
                    "levels": h.levels.iter().map(|(ord, lvl, col)| json!({ "name": lvl, "column": col, "ordinal": ord })).collect::<Vec<_>>()
                });
                if h.hidden {
                    o["isHidden"] = json!(true);
                }
                o
            })
            .collect();
        let ms: Vec<Value> = info
            .measures
            .iter()
            .filter(|m| m.table == t.name)
            .map(|m| {
                let mut o = json!({ "name": m.name, "expression": m.expression });
                if let Some(f) = &m.format {
                    o["formatString"] = json!(f);
                }
                if m.hidden {
                    o["isHidden"] = json!(true);
                }
                if let Some(d) = &m.description {
                    o["description"] = json!(d);
                }
                if let Some(f) = &m.folder {
                    o["displayFolder"] = json!(f);
                }
                for (_, key, value) in info.measure_extras.iter().filter(|x| x.0 == m.name) {
                    o[*key] = value.clone();
                }
                o
            })
            .collect();
        let expr = info.m_partitions.iter().find(|(n, _)| *n == t.name).map(|(_, e)| e.as_str());
        let sql = info.query_partitions.iter().find(|(n, _)| *n == t.name).map(|(_, e)| e.as_str());
        let mode = tmsl_mode(info.partition_modes.iter().find(|(n, _)| *n == t.name).map_or(0, |(_, m)| *m));
        // tabla calculada (`Partition.Type = 2`, porte de pbixray `dax_tables`): la particion es DAX, no M
        let calc = info.calc_tables.iter().find(|(n, e)| *n == t.name && !e.trim().is_empty()).map(|(_, e)| e.as_str());
        let lines = |e: &str| e.lines().map(String::from).collect::<Vec<_>>();
        // sin M conocido no se inventa una consulta vacia: al actualizar borraria los datos guardados (R74)
        let mut partitions = match (calc, expr, sql) {
            (Some(e), ..) => vec![json!({ "name": t.name, "mode": "import", "source": { "type": "calculated", "expression": lines(e) } })],
            (_, Some(e), _) => vec![json!({ "name": t.name, "mode": mode, "source": { "type": "m", "expression": lines(e) } })],
            (_, _, Some(e)) if mode == "directQuery" => vec![json!({ "name": t.name, "mode": mode, "source": { "type": "query", "query": lines(e) } })],
            _ => vec![],
        };
        if let (Some(p), Some(g)) = (partitions.first_mut(), group_of(&t.name)) {
            p["queryGroup"] = json!(g);
        }
        let mut to = json!({
            "name": t.name,
            "columns": cols,
            "partitions": partitions,
            "measures": ms
        });
        if let Some(d) = info.table_props.iter().find(|(n, _, _)| *n == t.name).and_then(|(_, d, _)| d.as_ref()).filter(|d| !d.is_empty()) {
            to["description"] = json!(d);
        }
        if let Some(c) = info.table_props.iter().find(|(n, _, _)| *n == t.name).and_then(|(_, _, c)| c.as_ref()).filter(|c| !c.is_empty()) {
            to["dataCategory"] = json!(c);
        }
        if info.hidden_tables.iter().any(|n| n == &t.name) {
            to["isHidden"] = json!(true);
        }
        if !hs.is_empty() {
            to["hierarchies"] = Value::Array(hs);
        }
        ts.push(to);
    }
    // medidas de tablas que no tienen columnas (solo medidas): no se pierden
    let rels: Vec<Value> = info
        .relationships
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let mut o = json!({ "name": format!("rel{}", i + 1), "fromTable": r.from_table, "fromColumn": r.from_column, "toTable": r.to_table, "toColumn": r.to_column });
            if !r.active {
                o["isActive"] = json!(false);
            }
            if r.both {
                o["crossFilteringBehavior"] = json!("bothDirections");
            }
            if r.join_on_date {
                o["joinOnDateBehavior"] = json!("datePartOnly");
            }
            if r.security_both {
                o["securityFilteringBehavior"] = json!("bothDirections");
            }
            // cardinalidad distinta de muchos -> uno (el valor por omision de TMSL)
            if let Some((f, t)) = r.cardinality.split_once(':') {
                if f == "1" {
                    o["fromCardinality"] = json!("one");
                }
                if t == "M" {
                    o["toCardinality"] = json!("many");
                }
            }
            if r.rely_on_ri {
                o["relyOnReferentialIntegrity"] = json!(true);
            }
            o
        })
        .collect();
    let mut model = json!({ "culture": info.culture.as_deref().unwrap_or("en-US"), "defaultPowerBIDataSourceVersion": "powerBI_V3", "tables": ts, "relationships": rels });
    if let Some(c) = &info.source_query_culture { model["sourceQueryCulture"] = json!(c); }
    if !info.parameters.is_empty() {
        model["expressions"] = info
            .parameters
            .iter()
            .map(|p| {
                let mut o = json!({ "name": p.name, "kind": "m", "expression": p.expression.lines().collect::<Vec<_>>() });
                if let Some(d) = p.description.as_ref().filter(|d| !d.is_empty()) {
                    o["description"] = json!(d);
                }
                if let Some(g) = group_of(&p.name) {
                    o["queryGroup"] = json!(g);
                }
                o
            })
            .collect();
    }
    let mut folders: Vec<&str> = Vec::new();
    for (_, g) in &info.query_groups {
        if !folders.contains(&g.as_str()) {
            folders.push(g);
        }
    }
    if !folders.is_empty() {
        model["queryGroups"] = folders.iter().enumerate().map(|(i, g)| json!({ "folder": g, "annotations": [{ "name": "PBI_QueryGroupOrder", "value": i.to_string() }] })).collect();
    }
    if !info.roles.is_empty() {
        let mut roles: Vec<Value> = Vec::new();
        for r in &info.roles {
            let mut tp = json!({ "name": r.table, "filterExpression": r.filter.as_deref().unwrap_or_default() });
            if r.metadata_permission == Some(1) {
                tp["metadataPermission"] = json!("none");
            }
            if !r.column_permissions.is_empty() {
                tp["columnPermissions"] = json!(r.column_permissions.iter().map(|(name, code)| {
                    json!({ "name": name, "metadataPermission": if *code == 1 { "none" } else { "default" } })
                }).collect::<Vec<_>>());
            }
            match roles.iter_mut().find(|x| x["name"] == json!(r.role)) {
                Some(x) => {
                    if !r.table.is_empty() {
                        x["tablePermissions"].as_array_mut().unwrap().push(tp);
                    }
                }
                None => {
                    let mut o = json!({ "name": r.role, "modelPermission": if r.model_permission <= 1 { "none" } else { "read" }, "tablePermissions": if r.table.is_empty() { vec![] } else { vec![tp] } });
                    if let Some(d) = r.description.as_ref().filter(|d| !d.is_empty()) {
                        o["description"] = json!(d);
                    }
                    roles.push(o);
                }
            }
        }
        for o in &mut roles {
            let members: Vec<Value> = info.role_members.iter().filter(|(role, _)| o["name"] == json!(role)).map(|(_, m)| m.clone()).collect();
            if !members.is_empty() {
                o["members"] = Value::Array(members);
            }
        }
        model["roles"] = Value::Array(roles);
    }
    if !info.functions.is_empty() {
        model["functions"] = json!(info.functions);
    }
    let minimum = if info.functions.is_empty() { 1606 } else { 1702 };
    let compatibility = info.compatibility_level.unwrap_or(minimum).max(minimum);
    json!({ "name": name, "compatibilityLevel": compatibility, "model": model }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datamodel::{ColumnData, TableData};

    /// Porte de pbixray: columnas calculadas con su expresion, tablas calculadas, parametros M, roles RLS, formato/resumen/descripcion/carpeta
    /// de columna y cardinalidad de relacion viajan al TMSL sintetizado.
    #[test]
    fn synth_tmsl_emits_calculated_objects_parameters_roles_and_column_props() {
        let col = |n: &str, ty: u32| ColumnData { name: n.into(), data_type: ty, values: vec![] };
        let tables = vec![
            TableData { name: "Ventas".into(), columns: vec![col("Importe", 8), col("Margen", 8)] },
            TableData { name: "Calendario".into(), columns: vec![col("Fecha", 9)] },
        ];
        let info = ModelInfo {
            calc_columns: vec![("Ventas".into(), "Margen".into(), "[Importe] * 0.2".into())],
            calc_tables: vec![("Calendario".into(), "CALENDARAUTO()".into())],
            parameters: vec![ParamRow { name: "Pais".into(), description: Some("filtro".into()), expression: "\"CL\" meta [IsParameterQuery=true]".into() }],
            roles: vec![
                RoleRow { table: "Ventas".into(), role: "Chile".into(), filter: Some("[Pais] = \"CL\"".into()), model_permission: 2, ..Default::default() },
                RoleRow { table: "Calendario".into(), role: "Chile".into(), filter: Some("TRUE()".into()), model_permission: 2, ..Default::default() },
            ],
            column_props: vec![ColumnProps {
                table: "Ventas".into(),
                name: "Importe".into(),
                format: Some("#,0.00".into()),
                summarize_by: Some(3),
                description: Some("monto".into()),
                folder: Some("Montos".into()),
                data_category: None,
                is_key: false,
                display_ordinal: Some(0),
            }],
            relationships: vec![RelRow {
                from_table: "Ventas".into(),
                from_column: "Fecha".into(),
                to_table: "Calendario".into(),
                to_column: "Fecha".into(),
                active: true,
                both: false,
                cardinality: "M:1".into(),
                rely_on_ri: false,
                join_on_date: false,
                security_both: false,
            }],
            ..Default::default()
        };
        let j: Value = serde_json::from_str(&synth_tmsl("X", &tables, &info)).unwrap();
        let ts = j["model"]["tables"].as_array().unwrap();
        let v = &ts[0];
        assert_eq!(v["columns"][0]["formatString"], "#,0.00");
        assert_eq!(v["columns"][0]["summarizeBy"], "sum");
        assert_eq!(v["columns"][0]["displayFolder"], "Montos");
        assert_eq!(v["columns"][1]["type"], "calculated");
        assert_eq!(v["columns"][1]["expression"][0], "[Importe] * 0.2");
        assert!(v["columns"][1]["sourceColumn"].is_null());
        assert_eq!(ts[1]["partitions"][0]["source"]["type"], "calculated");
        assert_eq!(ts[1]["partitions"][0]["source"]["expression"][0], "CALENDARAUTO()");
        assert_eq!(j["model"]["expressions"][0]["name"], "Pais");
        assert_eq!(j["model"]["roles"].as_array().unwrap().len(), 1);
        assert_eq!(j["model"]["roles"][0]["tablePermissions"].as_array().unwrap().len(), 2);
        assert!(j["model"]["relationships"][0]["fromCardinality"].is_null(), "M:1 es el valor por omision");
    }

    /// muestra A: las `LocalDateTable_*` ocultas con su jerarquía y la variación de `DimDate.Date`
    /// tienen que sobrevivir al TMSL sintetizado (el conversor las usa para el panel Datos y los niveles).
    #[test]
    fn synth_tmsl_emits_hidden_flags_hierarchies_and_variations() {
        let col = |n: &str| ColumnData { name: n.into(), data_type: 2, values: vec![] };
        let tables = vec![
            TableData { name: "DimDate".into(), columns: vec![col("Date")] },
            TableData { name: "LocalDateTable_x".into(), columns: vec![col("Year"), col("Month")] },
        ];
        let info = ModelInfo {
            hidden_tables: vec!["LocalDateTable_x".into()],
            hidden_columns: vec![("LocalDateTable_x".into(), "RowNumber-1".into()), ("DimDate".into(), "Date".into())],
            hierarchies: vec![HierarchyRow {
                table: "LocalDateTable_x".into(),
                name: "Date Hierarchy".into(),
                hidden: true,
                levels: vec![(0, "Year".into(), "Year".into()), (1, "Month".into(), "Month".into())],
            }],
            variations: vec![VariationRow { table: "DimDate".into(), column: "Date".into(), name: "Variación".into(), hierarchy_table: "LocalDateTable_x".into(), hierarchy: "Date Hierarchy".into() }],
            ..Default::default()
        };
        let j: Value = serde_json::from_str(&synth_tmsl("muestra A", &tables, &info)).unwrap();
        let ts = j["model"]["tables"].as_array().unwrap();
        let dim = &ts[0];
        assert_eq!(dim["name"], "DimDate");
        assert!(dim["isHidden"].is_null(), "DimDate no está oculta");
        assert_eq!(dim["columns"][0]["isHidden"], true, "columna oculta de DimDate");
        assert_eq!(dim["columns"][0]["variations"][0]["hierarchyTable"], "LocalDateTable_x");
        assert_eq!(dim["columns"][0]["variations"][0]["hierarchy"], "Date Hierarchy");
        let loc = &ts[1];
        assert_eq!(loc["isHidden"], true, "tabla de fecha automática oculta");
        assert_eq!(loc["hierarchies"][0]["name"], "Date Hierarchy");
        assert_eq!(loc["hierarchies"][0]["isHidden"], true);
        assert_eq!(loc["hierarchies"][0]["levels"][1], json!({ "name": "Month", "column": "Month", "ordinal": 1 }));
    }
}

/// Un cambio hecho por otra aplicacion en los metadatos cambia la huella: la anotacion `OpenBI.Schema` queda desfasada (R105).
#[test]
fn metadata_changes_make_the_fingerprint_stale() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(include_str!("schema_ddl.sql")).unwrap();
    c.execute_batch("INSERT INTO [Table](ID, Name) VALUES(1,'T'); INSERT INTO Measure(ID, TableID, Name, Expression) VALUES(2,1,'M','1');").unwrap();
    let written = fingerprint(&c).unwrap();
    c.execute_batch("UPDATE Measure SET ModifiedTime = 5; INSERT INTO Annotation(ID, ObjectID, ObjectType, Name, Value) VALUES(3,1,3,'x','y');").unwrap();
    assert_eq!(fingerprint(&c).unwrap(), written);
    for sql in ["UPDATE Measure SET Expression = '2'", "INSERT INTO Measure(ID, TableID, Name, Expression) VALUES(4,1,'N','1')", "INSERT INTO Role(ID, Name, ModelPermission) VALUES(5,'R',2)"] {
        let before = fingerprint(&c).unwrap();
        c.execute_batch(sql).unwrap();
        assert_ne!(fingerprint(&c).unwrap(), before, "{sql}");
    }
}
