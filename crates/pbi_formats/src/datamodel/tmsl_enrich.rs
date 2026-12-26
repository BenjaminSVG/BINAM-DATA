//! Enriquecimiento de `WriteOptions` desde el TMSL de la anotación `OpenBI.Schema` (notes/57 §9).
//!
//! La exportacion `.pbix` solo pasa al escritor medidas, relaciones, formatos y M; el resto del modelo (propiedades de columna, ocultos,
//! calculadas, ordenacion, tablas de fecha automatica con su jerarquia y variacion, roles) viaja en ese TMSL. Aqui se traduce a las
//! opciones del escritor **por grupos**: solo los grupos de `DEFAULT_GROUPS` (medidos como «abre en Desktop 2.160») se aplican por omision;
//! `WriteOptions::enrich_groups` permite pedir otro conjunto para generar variantes de medicion.

use super::model_write::{
    ColumnMetaW, ExpressionW, HierarchyW, RelDef, RoleMemberW, RolePermW, RoleW, TableMetaW, VariationW,
    WriteOptions,
};
use super::TableData;
use serde_json::Value as J;

/// Propiedades de columna: formato, carpeta, descripcion, categoria, agregacion y clave (notes/57 §9, variantes 31-32).
pub const G_PROPS: u32 = 1;
/// `IsHidden` de tablas y columnas (variantes 29-30).
pub const G_HIDDEN: u32 = 2;
/// Columnas calculadas con su DAX (variantes 27-28).
pub const G_CALC_COLUMNS: u32 = 4;
/// Tablas calculadas (particion DAX, variantes 25-26).
pub const G_CALC_TABLES: u32 = 8;
/// `SortByColumnID` (variantes 35-36).
pub const G_SORT: u32 = 16;
/// `SystemFlags` de las tablas de fecha automatica (variantes 55-58).
pub const G_SYSFLAGS: u32 = 32;
/// Jerarquias de las tablas de fecha automatica con su almacenamiento U$, y variacion + `ShowAsVariationsOnly` (juntas). Medido en Desktop (unombre_*/variacion_*).
pub const G_DATE_HIERARCHY: u32 = 64;
/// Jerarquias de usuario con su almacenamiento U$. Medido en Desktop (custprof_clave_userhier/full).
pub const G_USER_HIERARCHY: u32 = 128;
/// Roles RLS/OLS (`Role`, `TablePermission`, `ColumnPermission`, `RoleMembership`). El DBCC de las muestras rls/ols venia de los
/// diccionarios (notes/57 §12, corregido en R96); sin escribirlos se perdia la seguridad (R103).
pub const G_ROLES: u32 = 256;
/// Parametros y consultas compartidas de M (`Expression`). Medido en Desktop (dqparams_exprs abre).
pub const G_EXPRESSIONS: u32 = 512;
/// Cardinalidad, integridad referencial y almacenamiento lógico de relaciones. Las marcas (cardinalidad, RelyOnReferentialIntegrity,
/// filtros de seguridad) abren en Desktop; la escritura de relaciones LÓGICAS para extremos incompatibles (reltypes/rellogical)
/// es otra opción (`logical_relationship_fallback`) y está RECHAZADA (TMProxyRelationship::GetStorageID).
pub const G_RELATIONSHIPS: u32 = 1024;

/// Grupos medidos como «abre» en Desktop 2.160 (notes/57 §9 y matriz de `D:\obi-build\tB\RESULTADOS_DESKTOP.md`).
/// Fuera: las relaciones lógicas (`logical_relationship_fallback`, opt-in).
/// `G_EXPRESSIONS` abre en Desktop (dqparams_exprs); solo escribe las expresiones referenciadas por
/// las particiones, asi que no materializa parametros que el original guarda solo en DataMashup.
pub const DEFAULT_GROUPS: u32 = G_PROPS
    | G_HIDDEN
    | G_CALC_COLUMNS
    | G_CALC_TABLES
    | G_SORT
    | G_SYSFLAGS
    | G_DATE_HIERARCHY
    | G_USER_HIERARCHY
    | G_ROLES
    | G_EXPRESSIONS
    | G_RELATIONSHIPS;

pub(super) fn str_of(j: &J) -> Option<String> {
    match j {
        J::String(s) => Some(s.clone()),
        J::Array(a) => Some(
            a.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    }
}

fn is_date_auto(name: &str) -> bool {
    name.starts_with("LocalDateTable_") || name.starts_with("DateTableTemplate_")
}

/// Codigo `Column.SummarizeBy` (TOM AggregateFunction: 2 none, 3 sum, 4 min, 5 max, 6 count, 7 average, 8 distinctCount) medido en Desktop:
/// los numericos «sum» llevan 3 y los de texto/fecha/booleano 2.
fn summarize_code(s: &str, data_type: u32) -> Option<i64> {
    Some(match s {
        "none" => 2,
        "sum" if matches!(data_type, 6 | 8 | 10) => 3,
        "sum" => 2,
        "min" => 4,
        "max" => 5,
        "count" => 6,
        "average" => 7,
        "distinctCount" => 8,
        _ => return None,
    })
}

/// Copia de las opciones completada con lo que dice el TMSL de la anotacion (nunca pisa lo que el llamador ya puso).
pub fn enriched(opts: &WriteOptions, tables: &[TableData]) -> WriteOptions {
    let mut o = opts.clone();
    let Some(schema) = opts
        .annotations
        .iter()
        .find(|(n, _)| n == "OpenBI.Schema")
        .map(|(_, v)| v)
    else {
        return o;
    };
    let Ok(j) = serde_json::from_str::<J>(schema) else {
        return o;
    };
    // `BINAM_PBIX_ENRICH` (mascara de `G_*`) y `BINAM_PBIX_LOGICAL_RELS=1` solo sirven para generar variantes de medicion con la API real
    let env_groups = std::env::var("BINAM_PBIX_ENRICH")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let groups = opts.enrich_groups.or(env_groups).unwrap_or(DEFAULT_GROUPS);
    // las relaciones lógicas para extremos incompatibles están rechazadas en Desktop (GetStorageID): solo por opción explícita
    if std::env::var_os("BINAM_PBIX_LOGICAL_RELS").is_some() {
        o.logical_relationship_fallback = true;
    }
    apply(
        &mut o,
        if j["model"].is_object() {
            &j["model"]
        } else {
            &j
        },
        tables,
        groups,
    );
    o
}

fn apply(o: &mut WriteOptions, model: &J, tables: &[TableData], groups: u32) {
    for m in model["tables"].as_array().into_iter().flatten().flat_map(|t| t["measures"].as_array().into_iter().flatten()) {
        let Some(name) = m["name"].as_str() else { continue };
        if m["kpi"].is_object() {
            o.kpis.push((name.to_string(), m["kpi"].clone()));
            // las medidas ocultas _X Goal/Status/Trend son el propio KPI, no medidas aparte
            let parts = [" Goal", " Status", " Trend"].map(|s| format!("_{name}{s}"));
            o.measures.retain(|x| !parts.contains(&x.name));
        }
        if let Some(f) = str_of(&m["formatStringDefinition"]["expression"]) {
            o.format_strings.push((name.to_string(), f));
        }
    }
    let has = |g: u32| groups & g != 0;
    if has(G_RELATIONSHIPS) {
        for rj in model["relationships"].as_array().into_iter().flatten() {
            let (Some(ft), Some(fc), Some(tt), Some(tc)) = (
                rj["fromTable"].as_str(),
                rj["fromColumn"].as_str(),
                rj["toTable"].as_str(),
                rj["toColumn"].as_str(),
            ) else {
                continue;
            };
            let position = o
                .relationships
                .iter()
                .position(|r| {
                    (
                        r.from_table.as_str(),
                        r.from_column.as_str(),
                        r.to_table.as_str(),
                        r.to_column.as_str(),
                    ) == (ft, fc, tt, tc)
                })
                .unwrap_or_else(|| {
                    let position = o.relationships.len();
                    o.relationships.push(RelDef {
                        from_table: ft.into(),
                        from_column: fc.into(),
                        to_table: tt.into(),
                        to_column: tc.into(),
                        active: rj["isActive"] != false,
                        both: rj["crossFilteringBehavior"] == "bothDirections",
                    });
                    position
                });
            let from = if rj["fromCardinality"] == "one" { 1 } else { 2 };
            let to = if rj["toCardinality"] == "many" { 2 } else { 1 };
            o.rel_cardinality.entry(position).or_insert((from, to));
            if rj["relyOnReferentialIntegrity"] == true {
                o.rel_rely_on_ri.insert(position);
            }
            if rj["securityFilteringBehavior"] == "bothDirections" {
                o.rel_security_both.insert(position);
            }
        }
    }
    let calc_expr_of = |tj: &J| -> Option<String> {
        let p = tj["partitions"].as_array()?.first()?;
        (p["source"]["type"] == "calculated")
            .then(|| str_of(&p["source"]["expression"]))
            .flatten()
    };
    let mut date_hier: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for tj in model["tables"].as_array().into_iter().flatten() {
        let Some(tname) = tj["name"].as_str() else {
            continue;
        };
        let Some(td) = tables.iter().find(|t| t.name == tname) else {
            continue;
        };
        let date_auto =
            is_date_auto(tname) && tj["hierarchies"].as_array().is_some_and(|h| !h.is_empty());
        let calc = calc_expr_of(tj);
        if has(G_CALC_TABLES) {
            if let Some(e) = &calc {
                o.calc_tables
                    .entry(tname.to_string())
                    .or_insert_with(|| e.clone());
            }
        }
        let is_calc_table = o.calc_tables.contains_key(tname);
        {
            let tm: &mut TableMetaW = o.table_meta.entry(tname.to_string()).or_default();
            if has(G_HIDDEN) && tj["isHidden"] == true {
                tm.hidden = true;
            }
            if has(G_PROPS) {
                if tm.description.is_none() {
                    tm.description = tj["description"].as_str().map(String::from);
                }
                if tm.data_category.is_none() {
                    tm.data_category = tj["dataCategory"].as_str().map(String::from);
                }
            }
            if date_auto && has(G_SYSFLAGS) {
                tm.system_flags = 2;
            }
            if date_auto && has(G_DATE_HIERARCHY) && tname.starts_with("DateTableTemplate_") {
                tm.is_private = true;
            }
        }
        for cj in tj["columns"].as_array().into_iter().flatten() {
            let Some(cname) = cj["name"].as_str() else {
                continue;
            };
            let Some(cd) = td.columns.iter().find(|c| c.name == cname) else {
                continue;
            };
            let cm: &mut ColumnMetaW = o
                .column_meta
                .entry((tname.to_string(), cname.to_string()))
                .or_default();
            if has(G_HIDDEN) && (cj["isHidden"] == true || (date_auto && has(G_SYSFLAGS))) {
                cm.hidden = true;
            }
            if has(G_SORT) && cm.sort_by.is_none() {
                cm.sort_by = cj["sortByColumn"]
                    .as_str()
                    .filter(|s| td.columns.iter().any(|c| c.name == *s))
                    .map(String::from);
            }
            if has(G_PROPS) {
                if cm.format.is_none() {
                    cm.format = cj["formatString"].as_str().map(String::from);
                }
                if cm.description.is_none() {
                    cm.description = cj["description"].as_str().map(String::from);
                }
                if cm.folder.is_none() {
                    cm.folder = cj["displayFolder"].as_str().map(String::from);
                }
                if cm.data_category.is_none() {
                    cm.data_category = cj["dataCategory"].as_str().map(String::from);
                }
                if cm.summarize_by.is_none() {
                    cm.summarize_by = if date_auto && has(G_SYSFLAGS) {
                        Some(2)
                    } else {
                        cj["summarizeBy"]
                            .as_str()
                            .and_then(|s| summarize_code(s, cd.data_type))
                    };
                }
                if cj["isKey"] == true {
                    cm.is_key = true;
                }
            }
            if date_auto && has(G_SYSFLAGS) && cm.system_flags.is_none() {
                cm.system_flags = Some(2);
            }
            match cj["type"].as_str() {
                Some("calculated") if has(G_CALC_COLUMNS) && cm.column_type == 0 => {
                    if let Some(e) = str_of(&cj["expression"]) {
                        cm.column_type = 2;
                        cm.expression = Some(e);
                    }
                }
                Some("calculatedTableColumn")
                    if has(G_CALC_TABLES) && is_calc_table && cm.column_type == 0 =>
                {
                    cm.column_type = 4
                }
                _ => {}
            }
        }
        let wants_h = if date_auto {
            has(G_DATE_HIERARCHY)
        } else {
            has(G_USER_HIERARCHY)
        };
        if wants_h {
            for hj in tj["hierarchies"].as_array().into_iter().flatten() {
                let Some(hname) = hj["name"].as_str() else {
                    continue;
                };
                if o.hierarchies
                    .iter()
                    .any(|h| h.table == tname && h.name == hname)
                {
                    continue;
                }
                let levels: Vec<(i64, String, String)> = hj["levels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .filter_map(|(k, l)| {
                        Some((
                            l["ordinal"].as_i64().unwrap_or(k as i64),
                            l["name"].as_str()?.to_string(),
                            l["column"].as_str()?.to_string(),
                        ))
                    })
                    .collect();
                if levels.is_empty()
                    || levels
                        .iter()
                        .any(|(_, _, c)| !td.columns.iter().any(|x| x.name == *c))
                {
                    continue;
                }
                o.hierarchies.push(HierarchyW {
                    table: tname.to_string(),
                    name: hname.to_string(),
                    hidden: hj["isHidden"] == true,
                    levels,
                    structure_type: 1,
                });
            }
        }
    }
    if has(G_DATE_HIERARCHY) {
        for (position, rel) in o.relationships.iter().enumerate() {
            if rel.to_table.starts_with("LocalDateTable_") && rel.to_column == "Date" {
                o.rel_join_on_date.insert(position);
            }
        }
        for h in &o.hierarchies {
            if h.table.starts_with("LocalDateTable_") {
                date_hier
                    .entry(h.table.clone())
                    .or_insert_with(|| h.name.clone());
            }
        }
        for tj in model["tables"].as_array().into_iter().flatten() {
            let Some(table) = tj["name"].as_str() else {
                continue;
            };
            for cj in tj["columns"].as_array().into_iter().flatten() {
                let Some(column) = cj["name"].as_str() else {
                    continue;
                };
                for v in cj["variations"].as_array().into_iter().flatten() {
                    let (Some(target), Some(hierarchy)) = (
                        v["hierarchyTable"]
                            .as_str()
                            .or_else(|| v["defaultHierarchy"]["table"].as_str()),
                        v["hierarchy"]
                            .as_str()
                            .or_else(|| v["defaultHierarchy"]["hierarchy"].as_str()),
                    ) else {
                        continue;
                    };
                    if date_hier.contains_key(target)
                        && o.hierarchies
                            .iter()
                            .any(|h| h.table == target && h.name == hierarchy)
                        && !o
                            .variations
                            .iter()
                            .any(|v| v.table == table && v.column == column)
                    {
                        o.variations.push(VariationW {
                            table: table.into(),
                            column: column.into(),
                            name: v["name"].as_str().unwrap_or("Variation").into(),
                            hierarchy_table: target.into(),
                            hierarchy: hierarchy.into(),
                            relationship: None,
                        });
                    }
                }
            }
        }
        // variacion: columna de fecha -> jerarquia de su LocalDateTable (la relacion es la propia columna->Date)
        for rj in model["relationships"].as_array().into_iter().flatten() {
            let (Some(ft), Some(fc), Some(tt)) = (
                rj["fromTable"].as_str(),
                rj["fromColumn"].as_str(),
                rj["toTable"].as_str(),
            ) else {
                continue;
            };
            let Some(h) = date_hier
                .get(tt)
                .filter(|_| tt.starts_with("LocalDateTable_"))
            else {
                continue;
            };
            if o.variations.iter().any(|v| v.table == ft && v.column == fc) {
                continue;
            }
            o.variations.push(VariationW {
                table: ft.to_string(),
                column: fc.to_string(),
                name: "Variation".into(),
                hierarchy_table: tt.to_string(),
                hierarchy: h.clone(),
                relationship: Some((ft.to_string(), fc.to_string())),
            });
            o.table_meta
                .entry(tt.to_string())
                .or_default()
                .show_as_variations_only = true;
        }
    }
    if has(G_ROLES) && o.roles.is_empty() {
        for rj in model["roles"].as_array().into_iter().flatten() {
            let Some(name) = rj["name"].as_str() else {
                continue;
            };
            let metadata_code = |permission: &J| match permission.as_str() {
                Some("default") => Some(0),
                Some("none") => Some(1),
                _ => None,
            };
            let permissions = rj["tablePermissions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    Some(RolePermW {
                        table: p["name"].as_str()?.to_string(),
                        filter: str_of(&p["filterExpression"]).filter(|s| !s.trim().is_empty()),
                        state: 1,
                        metadata_permission: metadata_code(&p["metadataPermission"]),
                        column_permissions: p["columnPermissions"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|cp| {
                                Some((
                                    cp["name"].as_str()?.to_string(),
                                    metadata_code(&cp["metadataPermission"])?,
                                ))
                            })
                            .collect(),
                    })
                })
                .collect();
            let model_permission = match rj["modelPermission"].as_str() {
                Some("read") => 2,
                Some("none") => 1,
                _ if o.role_model_permission == 0 => 2,
                _ => o.role_model_permission,
            };
            o.roles.push(RoleW {
                name: name.to_string(),
                description: rj["description"].as_str().map(String::from),
                model_permission,
                permissions,
                members: rj["members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(member_of)
                    .collect(),
            });
        }
    }
    if has(G_EXPRESSIONS) && o.expressions.is_empty() {
        // Solo las expresiones que el modelo usa: las particiones las invocan por nombre y una
        // expresion puede invocar a otra (closure transitivo). Las que nadie referencia (p. ej. los
        // parametros que un DirectQuery antiguo solo guarda en DataMashup) no se materializan: el
        // original no las tiene en `Expression` y serian diffs `expr/ [added]` del ratchet.
        let mut texts: Vec<String> = o.m_expressions.values().cloned().collect();
        for tj in model["tables"].as_array().into_iter().flatten() {
            for pj in tj["partitions"].as_array().into_iter().flatten() {
                if let Some(e) = str_of(&pj["source"]["expression"]) {
                    texts.push(e);
                }
            }
        }
        let candidates: Vec<(String, ExpressionW)> = model["expressions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|ej| {
                let (name, e) = (ej["name"].as_str()?, str_of(&ej["expression"])?);
                Some((
                    name.to_string(),
                    ExpressionW {
                        name: name.to_string(),
                        description: ej["description"].as_str().map(String::from),
                        kind: 0,
                        expression: e,
                        m_attributes: None,
                    },
                ))
            })
            .collect();
        let mut used = vec![false; candidates.len()];
        loop {
            let mut grew = false;
            for (i, (name, e)) in candidates.iter().enumerate() {
                if !used[i] && texts.iter().any(|t| m_references(t, name)) {
                    used[i] = true;
                    texts.push(e.expression.clone());
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        for (i, (_, e)) in candidates.into_iter().enumerate() {
            if used[i] {
                o.expressions.push(e);
            }
        }
    }
}

/// Miembro TMSL (`memberName`, `memberId`, `identityProvider`, `memberType`).
pub(super) fn member_of(m: &J) -> RoleMemberW {
    RoleMemberW {
        name: m["memberName"].as_str().map(String::from),
        id: m["memberId"].as_str().map(String::from),
        identity_provider: m["identityProvider"].as_str().map(String::from),
        member_type: match m["memberType"].as_str() {
            Some("user") => 2,
            Some("group") => 3,
            _ => 1,
        },
    }
}

/// `name` aparece en `text` como identificador M: limite de palabra o forma entrecomillada `#"name"`.
fn m_references(text: &str, name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let (t, n) = (text.as_bytes(), name.as_bytes());
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0;
    while i + n.len() <= t.len() {
        if t[i..i + n.len()] == *n {
            let before = i == 0 || !word(t[i - 1]);
            let j = i + n.len();
            let after = j == t.len() || !word(t[j]);
            if before && after {
                return true;
            }
        }
        i += 1;
    }
    false
}
