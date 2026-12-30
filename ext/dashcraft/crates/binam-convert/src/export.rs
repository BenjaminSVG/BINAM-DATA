//! `export-pbip <project.json> <outdir>`: Binam Data project JSON -> PBIP (TMDL model + PBIR report).
//!
//! Own writer (AST -> files): the model is built as a `pbi_model::Model` and written by
//! `pbi_tmdl::write_model`; the report is written by [`crate::report::write_report`] because
//! DashCraft has no AST -> PBIR writer. Data is not exported (M queries and DAX recreate it).

use crate::diag::{Diag, list_json};
use crate::error::{ConvError, Res};
use crate::report::write_report;
use pbi_model::semantic::{
    CalculationGroup, CalculationItem, Cardinality, Column, ColumnKind, CrossFilter, DataType, Database, Hierarchy, Level, Measure, Model, NamedExpression, Partition,
    PartitionMode, PartitionSource, QueryGroup, Relationship, Role, SecurityFilteringBehavior, SummarizeBy, Table, TablePermission,
};
use pbi_model::ColumnRef;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub(crate) fn file_safe(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' }).collect();
    let t = t.trim().trim_matches('.').to_string();
    if t.is_empty() { "Project".into() } else { t }
}

pub(crate) fn dtype(s: &str) -> DataType {
    match s {
        "number" => DataType::Double,
        "int" | "int64" | "integer" => DataType::Int64,
        "decimal" | "currency" => DataType::Decimal,
        "datetime" | "date" => DataType::DateTime,
        "bool" | "boolean" => DataType::Boolean,
        _ => DataType::String,
    }
}

fn summarize(s: &str) -> Option<SummarizeBy> {
    Some(match s {
        "none" => SummarizeBy::None,
        "sum" => SummarizeBy::Sum,
        "min" => SummarizeBy::Min,
        "max" => SummarizeBy::Max,
        "count" => SummarizeBy::Count,
        "average" => SummarizeBy::Average,
        "distinctcount" => SummarizeBy::DistinctCount,
        _ => return None,
    })
}

/// Project JSON -> semantic model.
pub fn build_model(p: &Value, name: &str, diags: &mut Vec<Diag>) -> Model {
    let empty = json!({});
    let meta = if p["meta"].is_object() { &p["meta"] } else { &empty };
    let calcs = p["calcs"].as_array().cloned().unwrap_or_default();
    let queries = p["queries"].as_array().cloned().unwrap_or_default();
    let mut model = Model { name: name.to_string(), database: Some(Database { compatibility_level: Some(1601), ..Database::default() }), ..Model::default() };
    if let Ok(functions) = serde_json::from_value::<pbi_model::PropertyBag>(meta["daxFunctions"].clone()) {
        model.extra.extend(functions.into_iter().filter(|(key, _)| {
            key.eq_ignore_ascii_case("function") || key.eq_ignore_ascii_case("functions")
        }));
        if !model.extra.is_empty() {
            model.database.as_mut().unwrap().compatibility_level = Some(
                meta["daxFunctionsCompatibility"].as_i64().unwrap_or(1702).max(1702),
            );
        }
    }
    model.default_power_bi_data_source_version = Some("powerBI_V3".into());
    model.source_query_culture = meta["sourceQueryCulture"].as_str().map(String::from);
    model.culture = meta["culture"].as_str().filter(|c| !c.is_empty()).map(String::from);
    let cgs = p["calc_groups"].as_object().cloned().unwrap_or_default();
    let mut groups: Vec<String> = Vec::new();
    let packages = &p["report"]["meta"]["customVisuals"];
    if packages.as_object().is_some_and(|o| !o.is_empty()) {
        model.annotations.push(pbi_model::Annotation { name: crate::CUSTOM_VISUALS_ANNOTATION.into(), value: packages.to_string() });
    }

    let sensitive: serde_json::Map<String, Value> = meta["cols"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, col)| !col["sensitive"].is_null())
        .map(|(key, col)| (key.clone(), col["sensitive"].clone()))
        .collect();
    if !sensitive.is_empty() {
        model.annotations.push(pbi_model::Annotation { name: crate::SENSITIVE_ANNOTATION.into(), value: Value::Object(sensitive).to_string() });
    }

    for (tname, t) in p["tables"].as_object().into_iter().flatten() {
        let mut table = Table::new(tname.clone());
        let calc_table = calcs.iter().find(|c| c["kind"] == "table" && c["name"] == tname.as_str());
        let cg = cgs.get(tname);
        for c in t["columns"].as_array().into_iter().flatten() {
            let cname = c["name"].as_str().unwrap_or("").to_string();
            let key = format!("{tname}[{cname}]");
            let m = &meta["cols"][&key];
            let calc_col = calcs.iter().find(|x| x["kind"] == "column" && x["table"] == tname.as_str() && x["name"] == cname.as_str());
            let mut col = if let Some(cc) = calc_col {
                Column::calculated(cname.clone(), dtype(c["dtype"].as_str().unwrap_or("")), cc["expr"].as_str().unwrap_or(""))
            } else {
                let mut col = Column::data(cname.clone(), dtype(c["dtype"].as_str().unwrap_or("")));
                if cg.is_some() {
                    let is_name = cg.and_then(|g| g["col"].as_str()) == Some(cname.as_str());
                    col.kind = ColumnKind::Data { source_column: if is_name { "Name".into() } else { "Ordinal".into() } };
                    // measured (notes/36): the group's name column is a string and `Ordinal` an integer; Desktop refuses anything else
                    col.data_type = if is_name { DataType::String } else { DataType::Int64 };
                } else if calc_table.is_some() {
                    // measured (notes/36): Desktop matches the calculated table's output column by `[Name]` and marks it inferred
                    col.kind = ColumnKind::CalculatedTableColumn { source_column: format!("[{cname}]") };
                    col.is_name_inferred = true;
                    col.is_data_type_inferred = true;
                }
                col
            };
            col.is_hidden = m["hidden"] == true;
            col.description = m["desc"].as_str().map(String::from);
            let fmt = with_format_string(&m["fmt"]);
            col.format_string = fmt["s"].as_str().map(String::from);
            col.annotations.extend(dropdown_format(&fmt));
            if fmt["t"].is_string() && col.format_string.is_none() {
                diags.push(Diag::warning("OBC311", format!("column {key}: the format chosen in the list has no format string here; only Binam Data will apply it")));
            }
            col.sort_by_column = m["sortby"].as_str().map(String::from);
            col.display_folder = m["folder"].as_str().map(String::from);
            col.data_category = m["cat"].as_str().map(String::from);
            col.summarize_by = m["summarize"].as_str().and_then(summarize);
            if meta["tables"][tname]["date"] == cname.as_str() {
                col.is_key = true;
            }
            table.columns.push(col);
        }
        let tm = &meta["tables"][tname];
        table.is_hidden = tm["hidden"] == true;
        // tablas de fecha automática: sin estas marcas la aplicación original las enseña en Datos (notes/68 R76)
        for (prefix, mark) in [("LocalDateTable_", "__PBI_LocalDateTable"), ("DateTableTemplate_", "__PBI_TemplateDateTable")] {
            if tname.starts_with(prefix) {
                (table.is_hidden, table.is_private) = (true, true);
                table.annotations.push(pbi_model::Annotation { name: mark.into(), value: "true".into() });
            }
        }
        table.description = tm["desc"].as_str().map(String::from);
        if tm["date"].is_string() {
            table.data_category = Some("Time".into());
        }
        if let Some(g) = cg {
            let mut items: Vec<(i64, String, Value)> = Vec::new();
            for (n, it) in g["items"].as_object().into_iter().flatten() {
                items.push((it["ord"].as_i64().unwrap_or(items.len() as i64), n.clone(), it.clone()));
            }
            items.sort_by_key(|i| i.0);
            let group = CalculationGroup {
                precedence: g["prec"].as_i64().unwrap_or(0),
                calculation_items: items
                    .into_iter()
                    .map(|(o, n, it)| CalculationItem {
                        name: n,
                        expression: it["expr"].as_str().unwrap_or("").to_string(),
                        ordinal: Some(o),
                        format_string_definition: it["fmt"].as_str().map(String::from),
                        ..CalculationItem::default()
                    })
                    .collect(),
                ..CalculationGroup::default()
            };
            table.calculation_group = Some(Box::new(group));
            table.partitions.push(Partition { name: tname.clone(), source: PartitionSource::Unknown { kind: "calculationGroup".into(), props: Default::default() }, ..Partition::default() });
            groups.push(tname.clone());
        } else if let Some(c) = calc_table {
            table.partitions.push(Partition { name: tname.clone(), source: PartitionSource::Calculated { expression: c["expr"].as_str().unwrap_or("").to_string() }, ..Partition::default() });
        } else if let Some(q) = queries.iter().find(|q| q["name"] == tname.as_str() && q["noload"] != true) {
            // modo de almacenamiento (contrato DirectQuery T1): `meta.storage[tabla].mode` decide el `mode` de la particion;
            // ausente o "import" deja el modo por defecto (no se escribe `mode` en TMDL/TMSL)
            let mut part = Partition {
                name: tname.clone(),
                source: PartitionSource::M { expression: q["m"].as_str().unwrap_or("").to_string() },
                query_group: q["group"].as_str().map(String::from),
                ..Partition::default()
            };
            match meta["storage"][tname]["mode"].as_str().unwrap_or("").to_ascii_lowercase().as_str() {
                "directquery" => part.mode = PartitionMode::DirectQuery,
                "dual" => part.mode = PartitionMode::Dual,
                "directlake" => part.mode = PartitionMode::DirectLake,
                _ => {}
            }
            table.partitions.push(part);
        } else {
            diags.push(Diag::info("OBC303", format!("table {tname}: no query or DAX source; exported without partition (data in Binam Data was loaded by other means)")));
        }
        model.tables.push(table);
    }

    // measured (notes/36): Desktop refuses calculation groups unless implicit measures are discouraged
    if !groups.is_empty() {
        model.discourage_implicit_measures = true;
    }

    // Las ocultas `_X Goal/Status/Trend` no se escriben aparte: son el KPI de `X`. Lo editado en ellas se pasa al KPI.
    let mut kpis: std::collections::HashMap<String, Value> = Default::default();
    let mut helpers: std::collections::HashSet<&str> = Default::default();
    for (mname, m) in p["measures"].as_object().into_iter().flatten() {
        let Some((base, field)) = crate::KPI_PARTS.iter().find_map(|(s, field)| Some((mname.strip_prefix('_')?.strip_suffix(s)?, *field))) else { continue };
        if meta["measures"][mname]["kpiHelper"] != true || p["measures"][base].is_null() || crate::kpi_get(&meta["measures"][base]["extra"]["kpi"], field).is_null() {
            continue;
        }
        helpers.insert(mname);
        let kpi = kpis.entry(base.to_string()).or_insert_with(|| meta["measures"][base]["extra"]["kpi"].clone());
        if let Some(e) = m["expression"].as_str().filter(|e| *e != crate::kpi_text(crate::kpi_get(kpi, field))) {
            crate::kpi_set(kpi, field, e);
        }
        let mm = &meta["measures"][mname];
        if let Some(f) = mm["fmt"]["s"].as_str().filter(|_| field == "targetExpression") {
            crate::kpi_set(kpi, "targetFormatString", f);
        }
        if mm["desc"].is_string() || mm["folder"].is_string() || mm["hidden"] == false {
            diags.push(Diag::warning("OBC310", format!("measure {mname}: it is part of the KPI of {base}; its description, folder and visibility cannot be written")));
        }
    }

    for (mname, m) in p["measures"].as_object().into_iter().flatten() {
        if helpers.contains(mname.as_str()) {
            continue;
        }
        let home = m["home"].as_str().unwrap_or("");
        let Some(t) = model.table_mut(home) else {
            diags.push(Diag::warning("OBC304", format!("measure {mname}: home table {home} not found; not exported")));
            continue;
        };
        let mm = &meta["measures"][mname];
        let mut me = Measure::new(mname.clone(), m["expression"].as_str().unwrap_or(""));
        me.is_hidden = mm["hidden"] == true;
        me.description = mm["desc"].as_str().map(String::from);
        let fmt = with_format_string(&mm["fmt"]);
        me.format_string = fmt["s"].as_str().map(String::from);
        me.annotations.extend(dropdown_format(&fmt));
        if fmt["t"].is_string() && me.format_string.is_none() {
            diags.push(Diag::warning("OBC311", format!("measure {mname}: the format chosen in the list has no format string here; only Binam Data will apply it")));
        }
        me.display_folder = mm["folder"].as_str().map(String::from);
        for (k, v) in mm["extra"].as_object().into_iter().flatten() {
            let v = kpis.get(mname.as_str()).filter(|_| k == "kpi").unwrap_or(v);
            if let Ok(v) = serde_json::from_value(v.clone()) {
                me.extra.insert(k.clone(), v);
            }
        }
        t.measures.push(me);
    }

    for a in meta["nativeAnnotations"].as_array().into_iter().flatten() {
        if a[3] != "Format" {
            continue;
        }
        let (Some(table), Some(name), Some(value)) = (a[1].as_str(), a[2].as_str(), a[4].as_str()) else {
            continue;
        };
        let format = match a[0].as_u64() {
            Some(4) => &meta["cols"][format!("{table}[{name}]")]["fmt"]["s"],
            Some(8) => &meta["measures"][name]["fmt"]["s"],
            _ => continue,
        };
        if a.get(5) != Some(format) {
            continue;
        }
        let Some(table) = model.table_mut(table) else { continue };
        let annotations = match a[0].as_u64() {
            Some(4) => table.columns.iter_mut().find(|c| c.name == name).map(|c| &mut c.annotations),
            Some(8) => table.measures.iter_mut().find(|m| m.name == name).map(|m| &mut m.annotations),
            _ => None,
        };
        if let Some(annotations) = annotations {
            annotations.push(pbi_model::Annotation { name: "Format".into(), value: value.into() });
        }
    }

    for q in &queries {
        let n = q["name"].as_str().unwrap_or("");
        if q["noload"] == true {
            let mut e = NamedExpression::m(n, q["m"].as_str().unwrap_or(""));
            e.query_group = q["group"].as_str().map(String::from);
            model.expressions.push(e);
        }
        if let Some(g) = q["group"].as_str() {
            if !model.query_groups.iter().any(|x| x.folder == g) {
                model.query_groups.push(QueryGroup { folder: g.to_string(), ..QueryGroup::default() });
            }
        }
    }

    for h in meta["hierarchies"].as_array().into_iter().flatten() {
        let (t, n) = (h["table"].as_str().unwrap_or(""), h["name"].as_str().unwrap_or(""));
        if let Some(tb) = model.table_mut(t) {
            tb.hierarchies.push(Hierarchy {
                name: n.to_string(),
                levels: h["levels"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate().map(|(i, c)| Level {
                    name: h["levelNames"][i].as_str().unwrap_or(c).to_string(),
                    ordinal: Some(i as i64),
                    column: c.to_string(),
                    ..Level::default()
                }).collect(),
                ..Hierarchy::default()
            });
        }
    }

    for (i, r) in p["relationships"].as_array().into_iter().flatten().enumerate() {
        let (ft, fc, tt, tc) = (r["from"][0].as_str().unwrap_or(""), r["from"][1].as_str().unwrap_or(""), r["to"][0].as_str().unwrap_or(""), r["to"][1].as_str().unwrap_or(""));
        let key = format!("{ft}[{fc}]>{tt}[{tc}]");
        let e = &meta["rels"][&key];
        let card = e["card"].as_str().unwrap_or("many-one");
        let mut rel = Relationship::new(format!("rel{:03}_{}", i + 1, file_safe(&format!("{ft}_{fc}_{tt}_{tc}"))), ColumnRef::new(ft, fc), ColumnRef::new(tt, tc));
        (rel.from_cardinality, rel.to_cardinality) = match card {
            "one-one" => (Cardinality::One, Cardinality::One),
            "many-many" => (Cardinality::Many, Cardinality::Many),
            _ => (Cardinality::Many, Cardinality::One),
        };
        rel.is_active = r["active"] != false;
        if r["both"] == true {
            rel.cross_filtering_behavior = CrossFilter::BothDirections;
            if e["sec"] == true {
                rel.security_filtering_behavior = SecurityFilteringBehavior::BothDirections;
            }
        }
        model.relationships.push(rel);
    }

    for r in meta["roles"].as_array().into_iter().flatten() {
        let mut role: Role = serde_json::from_value(r["tmsl"].clone()).unwrap_or_else(|_| Role { model_permission: Some("read".into()), ..Role::default() });
        role.name = r["name"].as_str().unwrap_or("").to_string();
        for p in &mut role.table_permissions {
            p.filter_expression = None;
        }
        for (t, e) in r["filters"].as_object().into_iter().flatten() {
            let filter_expression = e.as_str().map(String::from);
            match role.table_permissions.iter_mut().find(|p| &p.table == t) {
                Some(p) => p.filter_expression = filter_expression,
                None => role.table_permissions.push(TablePermission { table: t.clone(), filter_expression, ..TablePermission::default() }),
            }
        }
        // sin filtro ni permisos de objeto: el filtro se borro en Binam Data
        role.table_permissions.retain(|p| p.filter_expression.is_some() || !p.extra.is_empty() || !p.annotations.is_empty());
        model.roles.push(role);
    }
    model
}

fn safe_rel(rel: &str) -> bool {
    let p = Path::new(rel);
    !p.is_absolute() && p.components().all(|c| matches!(c, Component::Normal(_)))
}

fn write_all(dir: &Path, files: &[(String, Vec<u8>)]) -> Res<()> {
    for (rel, bytes) in files {
        if !safe_rel(rel) {
            return Err(ConvError::limit(format!("unsafe output path: {rel}")));
        }
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ConvError::io(format!("{}: {e}", parent.display())))?;
        }
        std::fs::write(&p, bytes).map_err(|e| ConvError::io(format!("{}: {e}", p.display())))?;
    }
    Ok(())
}

/// Writes the PBIP of `project` into `outdir` (created if missing). Refuses to overwrite an existing project of the same name.
pub fn export_project(project: &Value, outdir: &Path) -> Res<Value> {
    let name = file_safe(project["name"].as_str().unwrap_or("Project"));
    let mut diags = Vec::new();
    let pbip = outdir.join(format!("{name}.pbip"));
    let sm_dir = format!("{name}.SemanticModel");
    let rp_dir = format!("{name}.Report");
    for p in [pbip.clone(), outdir.join(&sm_dir), outdir.join(&rp_dir)] {
        if p.exists() {
            return Err(ConvError::io(format!("{} already exists; refusing to overwrite", p.display())));
        }
    }
    let mut model = build_model(project, &name, &mut diags);
    // reports kept as they were when the project was opened (only the first one is edited in Binam Data)
    let mut rp_dirs = vec![rp_dir.clone()];
    let mut extra_reports: Vec<(String, &Value)> = Vec::new();
    for e in project["reports_extra"].as_array().into_iter().flatten() {
        if !e["report"]["pages"].is_array() {
            continue;
        }
        let base = file_safe(e["folder"].as_str().or(e["report"]["pbi"]["displayName"].as_str()).unwrap_or("Report"));
        let mut dir = format!("{base}.Report");
        let mut n = 2;
        while rp_dirs.iter().any(|d| d.eq_ignore_ascii_case(&dir)) || outdir.join(&dir).exists() {
            dir = format!("{base}_{n}.Report");
            n += 1;
        }
        rp_dirs.push(dir.clone());
        extra_reports.push((dir, &e["report"]));
    }
    let artifacts: Vec<Value> = rp_dirs.iter().map(|d| json!({ "report": { "path": d } })).collect();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let base = "https://developer.microsoft.com/json-schemas/fabric";
    files.push((
        format!("{name}.pbip"),
        serde_json::to_vec_pretty(&json!({
            "$schema": format!("{base}/pbip/pbipProperties/1.0.0/schema.json"),
            "version": "1.0",
            "artifacts": artifacts,
            "settings": { "enableAutoRecovery": true },
        }))
        .unwrap_or_default(),
    ));
    files.push((
        format!("{sm_dir}/definition.pbism"),
        serde_json::to_vec_pretty(&json!({ "$schema": format!("{base}/item/semanticModel/definitionProperties/1.0.0/schema.json"), "version": "4.2", "settings": {} })).unwrap_or_default(),
    ));
    let measures = project["measures"].clone();
    let home = move |m: &str| measures[m]["home"].as_str().unwrap_or("").to_string();
    let mut report = if project["report"]["pages"].is_array() { project["report"].clone() } else { json!({ "pages": [] }) };
    crate::report::mark_text_sort(&mut report, project);
    let report_files = write_report(&report, &name, &sm_dir, &home, &mut diags);
    crate::report::save_local_report(&mut model, &report, |path| {
        report_files.iter().find(|(rel, _)| rel == path).and_then(|(_, b)| serde_json::from_slice(b).ok())
    });
    for (rel, text) in pbi_tmdl::write_model(&model, model.database.as_ref()) {
        files.push((format!("{sm_dir}/definition/{}", rel.replace('\\', "/")), text.into_bytes()));
    }
    for (rel, b) in report_files {
        files.push((format!("{rp_dir}/{rel}"), b));
    }
    for (dir, rep) in &extra_reports {
        let display = rep["pbi"]["displayName"].as_str().unwrap_or(dir.strip_suffix(".Report").unwrap_or(dir));
        for (rel, b) in write_report(rep, display, &sm_dir, &home, &mut diags) {
            files.push((format!("{dir}/{rel}"), b));
        }
    }
    // Los contenedores legacy pueden llegar como datos opacos de un visual. Su caché
    // no forma parte de la definición del proyecto. Conservamos visual.query de PBIR.
    for (path, bytes) in &mut files {
        if !path.contains(".Report/definition/pages/") || !path.ends_with("/visual.json") {
            continue;
        }
        let mut doc: Value = serde_json::from_slice(bytes).map_err(|e| ConvError::syntax(format!("{path}: {e}")))?;
        if let Some(container) = doc.as_object_mut() {
            let mut changed = false;
            for key in ["query", "queryHash", "dataBinaryBase64Encoded", "dataTransforms", "dataUpdatedTime"] {
                changed |= container.remove(key).is_some();
            }
            if changed {
                *bytes = serde_json::to_vec_pretty(&doc).map_err(|e| ConvError::syntax(format!("{path}: {e}")))?;
            }
        }
    }
    write_all(outdir, &files)?;
    let list: Vec<&String> = files.iter().map(|f| &f.0).collect();
    let pages = report["pages"].as_array().map_or(0, Vec::len);
    let reports = rp_dirs.len();
    let visuals: usize = report["pages"].as_array().into_iter().flatten().map(|p| p["visuals"].as_array().map_or(0, Vec::len)).sum();
    Ok(json!({
        "ok": true,
        "pbip": pbip.to_string_lossy(),
        "name": name,
        "files": list,
        "summary": { "tables": model.tables.len(), "relationships": model.relationships.len(), "reports": reports, "pages": pages, "visuals": visuals },
        "diagnostics": list_json(&diags),
    }))
}

fn read_project(path: &Path) -> Res<Value> {
    const LIMIT: u64 = crate::safefs::MAX_FILE_BYTES;
    let io = |e| ConvError::io(format!("{}: {e}", path.display()));
    let mut bytes = Vec::new();
    // "-": el proyecto llega por la entrada estándar (un informe protegido no puede pasar por un archivo temporal)
    if path.as_os_str() == "-" {
        std::io::stdin().take(LIMIT + 1).read_to_end(&mut bytes).map_err(io)?;
    } else {
        let file = std::fs::File::open(path).map_err(io)?;
        if file.metadata().map_err(io)?.len() > LIMIT {
            return Err(ConvError::limit("project file larger than 16 MiB"));
        }
        file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(io)?;
    }
    if bytes.len() as u64 > LIMIT {
        return Err(ConvError::limit("project file larger than 16 MiB"));
    }
    let mut value: Value = serde_json::from_slice(&bytes).map_err(|e| ConvError::syntax(format!("project JSON: {e}")))?;
    if value["binam"] == "cifrado-proyecto" {
        return Err(ConvError::format("el proyecto está protegido con contraseña: ábrelo en Binam Data y escribe la contraseña"));
    }
    if let Some(project) = value.get_mut("project").filter(|project| project.is_object()) {
        return Ok(project.take());
    }
    Ok(value)
}

/// `export-pbip <project.json> <outdir>`.
pub fn export_pbip(project_file: &Path, outdir: &Path) -> Res<Value> {
    let v = read_project(project_file)?;
    export_project(&v, &PathBuf::from(outdir))
}

/// `export-model <project.json> <bim|tmdl>`: the semantic model alone, as text files (nothing is written to disk here).
/// `bim` gives one `<name>.bim`; `tmdl` gives the TMDL folder layout (`database.tmdl`, `model.tmdl`, `tables/*.tmdl`...).
pub fn export_model(project_file: &Path, kind: &str) -> Res<Value> {
    let v = read_project(project_file)?;
    let name = file_safe(v["name"].as_str().unwrap_or("Project"));
    let mut diags = Vec::new();
    let model = build_model(&v, &name, &mut diags);
    let files: Vec<Value> = match kind {
        "bim" => vec![json!({ "path": format!("{name}.bim"), "text": pbi_tmsl::write_bim(&model, Some(&name), None) })],
        "tmdl" => pbi_tmdl::write_model(&model, model.database.as_ref()).into_iter().map(|(rel, text)| json!({ "path": rel.replace('\\', "/"), "text": text })).collect(),
        _ => return Err(ConvError::usage("export-model: kind must be bim or tmdl")),
    };
    Ok(json!({ "ok": true, "kind": kind, "name": name, "files": files, "diagnostics": list_json(&diags) }))
}

/// `export-pbit <project.json> <out.pbit>`.
pub fn export_pbit_file(project_file: &Path, out: &Path, replace: bool) -> Res<Value> {
    let v = read_project(project_file)?;
    crate::pbit::export_pbit(&v, out, replace)
}

#[cfg(test)]
mod r76 {
    #[test]
    fn funciones_tmdl_sobreviven_al_guardar_el_proyecto() {
        use crate::{import, locate::Format};
        let loaded = pbi_tmdl::load_model(&[
            ("database.tmdl".into(), "database\n\tcompatibilityLevel: 1702\n".into()),
            ("model.tmdl".into(), "model Model\n".into()),
            ("functions.tmdl".into(), "/// Función de ejemplo\nfunction Binam.Doble = (x : NUMERIC) => x * 2\n\nfunction Binam.Uno = () => 1\n".into()),
        ]).unwrap();
        let document = import::build(&loaded.model, "m", Format::TmdlFolder, "", Vec::new());
        let project = &document["project"];
        assert_eq!(project["info_meta"]["USERDEFINEDFUNCTIONS"][0]["Name"], "Binam.Doble");
        assert_eq!(project["info_meta"]["USERDEFINEDFUNCTIONS"][1]["Name"], "Binam.Uno");
        let restored = super::build_model(project, "m", &mut Vec::new());
        assert_eq!(restored.database.as_ref().unwrap().compatibility_level, Some(1702));
        let emitted = pbi_tmdl::write_model(&restored, restored.database.as_ref());
        let reopened = pbi_tmdl::load_model(&emitted).unwrap();
        assert_eq!(loaded.model.extra["function"], reopened.model.extra["function"]);
    }

    #[test]
    fn anotaciones_de_funciones_viajan_entre_tmdl_y_bim() {
        let original = pbi_tmdl::load_model(&[
            ("model.tmdl".into(), "model Model\n".into()),
            ("functions.tmdl".into(), "function F = () => 1\n\tannotation Library = Example\n\tannotation Version = 1\n".into()),
        ]).unwrap();
        let bim = pbi_tmsl::write_bim(&original.model, Some("Model"), Some(1702));
        let json: serde_json::Value = serde_json::from_str(&bim).unwrap();
        let function = &json["model"]["functions"][0];
        assert!(function.get("annotation").is_none());
        assert_eq!(function["annotations"], serde_json::json!([
            {"name": "Library", "value": "Example"}, {"name": "Version", "value": "1"}
        ]));
        let converted = pbi_tmsl::read_bim(&bim).unwrap();
        let files = pbi_tmdl::write_model(&converted.model, None);
        let reopened = pbi_tmdl::load_model(&files).unwrap();
        assert_eq!(original.model.extra["function"], reopened.model.extra["function"]);
    }

    #[test]
    fn automatic_date_tables_stay_private() {
        let t = |name: &str| (name.to_string(), serde_json::json!({ "columns": {} }));
        let tables: serde_json::Map<_, _> = [t("LocalDateTable_1"), t("DateTableTemplate_1"), t("Ventas")].into_iter().collect();
        let m = super::build_model(&serde_json::json!({ "tables": tables }), "m", &mut Vec::new());
        let marks: std::collections::BTreeMap<_, _> = m.tables.iter().map(|t| (t.name.as_str(), (t.is_hidden && t.is_private, t.annotations.len()))).collect();
        assert_eq!(marks, [("DateTableTemplate_1", (true, 1)), ("LocalDateTable_1", (true, 1)), ("Ventas", (false, 0))].into_iter().collect());
    }
}

/// Guardado sin pasar por la app (CLI) el desplegable solo trae `{t, d}`: la cadena sale de ahi.
/// La moneda depende de la region y se queda solo en la anotacion.
fn with_format_string(fmt: &Value) -> Value {
    let mut fmt = fmt.clone();
    if fmt["t"].is_string() && !fmt["s"].is_string() {
        let d = fmt["d"].as_u64().unwrap_or(2).min(15) as usize;
        let z = if d == 0 { String::new() } else { format!(".{}", "0".repeat(d)) };
        match fmt["t"].as_str() {
            Some("int") => fmt["s"] = json!("#,0"),
            Some("dec") => fmt["s"] = json!(format!("#,0{z}")),
            Some("pct") => fmt["s"] = json!(format!("0{z}%;-0{z}%;0{z}%")),
            _ => {}
        }
    }
    fmt
}

/// La elección del desplegable de formato (`{t, d}`) no cabe en TOM: viaja en una anotación junto a la cadena que produjo.
fn dropdown_format(fmt: &Value) -> Option<pbi_model::Annotation> {
    fmt["t"].is_string().then(|| pbi_model::Annotation { name: crate::FORMAT_ANNOTATION.into(), value: fmt.to_string() })
}
