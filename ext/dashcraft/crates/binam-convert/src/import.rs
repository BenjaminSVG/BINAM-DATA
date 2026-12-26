//! `import-model`: DashCraft model -> Binam Data project JSON (schema only, no data).
//!
//! Output shapes were checked against `dax_eval::Model::from_case` / `to_case`
//! (`crates/dax_eval/src/{lib,api,info}.rs`) and the `meta` buckets written by
//! `crates/binam/web/model.js`, `dax.js` and `crates/binam/src/lib.rs`.

use crate::diag::{Diag, list_json};
use crate::error::{ConvError, Res};
use crate::locate::{Format, ModelSrc, Status, locate};
use crate::safefs::Guard;
use pbi_model::semantic::{Cardinality, ColumnKind, DataType, Model, SummarizeBy, TableKind};
use serde_json::{Map, Value, json};
use std::path::Path;

/// Rejects a model that declares the same table name twice (names are case-insensitive in a tabular model).
fn reject_dup(names: impl Iterator<Item = String>, origin: &str) -> Res<()> {
    let mut seen = std::collections::HashSet::new();
    for n in names {
        if !seen.insert(n.to_lowercase()) {
            return Err(ConvError::syntax(format!("{origin}: la tabla «{n}» está definida más de una vez (los nombres de tabla no se pueden repetir)")));
        }
    }
    Ok(())
}

/// Table names declared in a TMSL/BIM document (`model.tables[].name`).
pub(crate) fn check_dup_tables_json(bytes: &[u8], origin: &str) -> Res<()> {
    let Ok(j) = serde_json::from_slice::<Value>(bytes) else { return Ok(()) };
    let model = if j["model"].is_object() { &j["model"] } else if j["create"]["database"]["model"].is_object() { &j["create"]["database"]["model"] } else { &j["createOrReplace"]["database"]["model"] };
    reject_dup(model["tables"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str().map(String::from)), origin)
}

/// Name after a top-level `table` keyword of a TMDL line, if any.
fn tmdl_table_name(line: &str) -> Option<String> {
    let rest = line.strip_prefix("table")?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let rest = rest.trim_start();
    if let Some(q) = rest.strip_prefix('\'') {
        let mut out = String::new();
        let mut it = q.chars().peekable();
        while let Some(c) = it.next() {
            if c == '\'' {
                if it.peek() == Some(&'\'') {
                    out.push('\'');
                    it.next();
                } else {
                    break;
                }
            } else {
                out.push(c);
            }
        }
        return Some(out);
    }
    Some(rest.split(|c: char| c.is_whitespace() || c == '=').next().unwrap_or("").to_string()).filter(|n| !n.is_empty())
}

fn load_tmdl(g: &mut Guard, dir: &Path, diags: &mut Vec<Diag>) -> Res<Model> {
    let mut files = Vec::new();
    for f in g.walk(dir)? {
        let is_tmdl = f
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tmdl"));
        if !is_tmdl {
            continue;
        }
        let rel = f
            .strip_prefix(dir)
            .map(|r| {
                r.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .unwrap_or_default();
        let bytes = g.read(&f)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| ConvError::syntax(format!("{rel}: not valid UTF-8 text")))?;
        files.push((rel, text));
    }
    if files.is_empty() {
        return Err(ConvError::format(format!(
            "{}: no .tmdl files",
            dir.display()
        )));
    }
    reject_dup(files.iter().flat_map(|(_, t)| t.lines().filter_map(tmdl_table_name)), "TMDL")?;
    let loaded = pbi_tmdl::load_model(&files).map_err(|e| match e {
        pbi_tmdl::TmdlError::Syntax { .. } | pbi_tmdl::TmdlError::Encoding { .. } => {
            ConvError::syntax(e.to_string())
        }
        pbi_tmdl::TmdlError::Limit { .. } => ConvError::limit(e.to_string()),
        pbi_tmdl::TmdlError::Io { .. } => ConvError::io(e.to_string()),
    })?;
    diags.extend(loaded.diagnostics.iter().map(Diag::from_dc));
    let mut model = loaded.model;
    if model.database.is_none() {
        model.database = loaded.database;
    }
    Ok(model)
}

fn load_bim(g: &mut Guard, file: &Path, diags: &mut Vec<Diag>) -> Res<Model> {
    let bytes = g.read(file)?;
    check_dup_tables_json(&bytes, &g.rel(file))?;
    let opts = pbi_tmsl::ReadOptions {
        source_path: Some(g.rel(file)),
    };
    let loaded = pbi_tmsl::read_bytes(&bytes, &opts).map_err(|e| ConvError::syntax(e.to_string()))?;
    diags.extend(loaded.diagnostics.iter().map(Diag::from_dc));
    let mut model = loaded.model;
    if model.name.is_empty()
        && let Some(n) = loaded.database_name
    {
        model.name = n;
    }
    Ok(model)
}

fn dtype_of(dt: &DataType, what: &str, diags: &mut Vec<Diag>) -> &'static str {
    match dt {
        DataType::Int64 | DataType::Double | DataType::Decimal => "number",
        DataType::DateTime => "datetime",
        DataType::Boolean => "bool",
        DataType::String => "string",
        DataType::Automatic => {
            diags.push(Diag::info("OBC101", format!("{what}: no data type declared (automatic); imported as string")));
            "string"
        }
        other => {
            diags.push(Diag::warning("OBC102", format!("{what}: data type {} has no Binam Data equivalent; imported as string", other.as_str())));
            "string"
        }
    }
}

fn summarize_of(s: &SummarizeBy) -> Option<&'static str> {
    match s {
        SummarizeBy::None => Some("none"),
        SummarizeBy::Sum => Some("sum"),
        SummarizeBy::Min => Some("min"),
        SummarizeBy::Max => Some("max"),
        SummarizeBy::Count => Some("count"),
        SummarizeBy::Average => Some("average"),
        SummarizeBy::DistinctCount => Some("distinctcount"),
        _ => None,
    }
}

fn put(m: &mut Map<String, Value>, k: &str, v: Value) {
    m.insert(k.to_string(), v);
}

/// `{t, d}` del desplegable si la cadena sigue siendo la que se guardó con él; si otra aplicación la cambió, solo la cadena.
fn format_of(s: &str, annotations: &[pbi_model::Annotation]) -> Value {
    annotations
        .iter()
        .find(|a| a.name == crate::FORMAT_ANNOTATION)
        .and_then(|a| serde_json::from_str::<Value>(&a.value).ok())
        .filter(|f| f["s"] == s && f["t"].is_string())
        .unwrap_or_else(|| json!({ "s": s }))
}

/// Eleccion del desplegable que no produjo cadena (moneda escrita por la CLI).
fn list_format(annotations: &[pbi_model::Annotation]) -> Option<Value> {
    let a = annotations.iter().find(|a| a.name == crate::FORMAT_ANNOTATION)?;
    serde_json::from_str::<Value>(&a.value).ok().filter(|f| f["t"].is_string() && f["s"].is_null())
}

/// Canonicalize editable categories and retain semantic-model categories for export.
fn column_category(c: &str) -> Option<&str> {
    let c = c.trim();
    if c.is_empty() || c.eq_ignore_ascii_case("Regular") || c.eq_ignore_ascii_case("Uncategorized") {
        return None;
    }
    ["Address", "City", "Continent", "Country", "County", "StateOrProvince", "Place", "PostalCode", "Latitude", "Longitude", "WebUrl", "ImageUrl", "Barcode"].into_iter().find(|k| k.eq_ignore_ascii_case(c)).or(Some(c))
}

/// Q&A synonyms kept in the `OpenBI_Synonyms` annotation (comma separated), as a JSON list.
fn synonyms_of(anns: &[pbi_model::Annotation]) -> Option<Value> {
    let a = anns.iter().find(|a| a.name == "OpenBI_Synonyms")?;
    let v: Vec<&str> = a.value.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if v.is_empty() { None } else { Some(json!(v)) }
}

fn ann_row(object_id: Value, object_type: i64, a: &pbi_model::Annotation) -> Value {
    json!({ "ObjectID": object_id, "ObjectType": object_type, "Name": a.name, "Value": a.value })
}

fn lost_objects(model: &Model) -> Vec<String> {
    let mut lost = std::collections::BTreeSet::new();
    let v = serde_json::to_value(model).unwrap_or(Value::Null);
    let list = |v: &Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
    if !list(&v, "perspectives").is_empty() {
        lost.insert("perspectivas".to_string());
    }
    if list(&v, "cultures").iter().any(|c| !c["translations"].is_null() || !c["extra"]["translations"].is_null()) {
        lost.insert("traducciones".to_string());
    }
    let has = |o: &Value, k: &str| !o[k].is_null() || !o["extra"][k].is_null();
    for t in list(&v, "tables") {
        if has(&t, "defaultDetailRowsDefinition") || has(&t, "refreshPolicy") {
            lost.insert("filas de detalle o actualización incremental".to_string());
        }
        for m in list(&t, "measures") {
            for (k, what) in [("detailRowsDefinition", "filas de detalle o actualización incremental")] {
                if has(&m, k) {
                    lost.insert(what.to_string());
                }
            }
        }
    }
    for r in list(&v, "roles") {
        if r["modelPermission"].as_str().is_some_and(|p| p != "read" && p != "none") {
            lost.insert("permisos de modelo de roles distintos de lectura".to_string());
        }
    }
    lost.into_iter().collect()
}

/// Projects `model` to the response document.
pub fn build(model: &Model, name: &str, format: Format, path: &str, mut diags: Vec<Diag>) -> Value {
    let mut tables = Map::new();
    let (mut meta_tables, mut meta_cols, mut meta_measures, mut meta_rels) =
        (Map::new(), Map::new(), Map::new(), Map::new());
    let (mut measures, mut calc_groups) = (Map::new(), Map::new());
    let (mut calc_tables, mut calc_cols) = (Vec::new(), Vec::new());
    let (mut hierarchies, mut roles, mut queries, mut partitions) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut storage = Map::new();
    let mut ann_rows: Vec<Value> = model
        .annotations
        .iter()
        .map(|a| ann_row(json!(1), 1, a))
        .collect();
    let (mut ncols, mut nmeasures) = (0usize, 0usize);

    // named M expressions first (parameters, functions, shared queries)
    let mut parameters = Vec::new();
    for e in &model.expressions {
        let full = e.full_expression();
        queries.push(json!({ "name": e.name, "m": full, "group": e.query_group, "noload": true }));
        if e.is_parameter() {
            let rec = e.meta_record();
            let rec: Map<String, Value> = rec.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
            parameters.push(json!({
                "name": e.name,
                "type": e.parameter_type(),
                "value": e.expression,
                "meta": rec,
                "query_group": e.query_group,
                "description": e.description,
            }));
        }
    }

    for t in &model.tables {
        let kind = t.kind();
        let group = if kind == TableKind::CalculationGroup { t.effective_calculation_group() } else { None };
        let group_col = group.as_ref().and_then(|_| t.calculation_group_column().map(|c| c.name.clone()));
        let ord_col = group.as_ref().and_then(|_| t.calculation_group_ordinal_column().map(|c| c.name.clone()));
        let mut cols = Vec::new();
        for c in &t.columns {
            if matches!(c.kind, ColumnKind::RowNumber) {
                continue;
            }
            ncols += 1;
            let what = format!("{}[{}]", t.name, c.name);
            let dt = dtype_of(&c.data_type, &what, &mut diags);
            // schema only; the exception is a calculation-group table, whose rows are the items themselves
            let mut values: Vec<Value> = Vec::new();
            if let Some(g) = &group {
                if group_col.as_deref() == Some(c.name.as_str()) {
                    values = g.calculation_items.iter().map(|i| json!(i.name)).collect();
                } else if ord_col.as_deref() == Some(c.name.as_str()) {
                    values = g.calculation_items.iter().enumerate().map(|(k, i)| json!(i.ordinal.unwrap_or(k as i64))).collect();
                }
            }
            cols.push(json!({ "name": c.name, "dtype": dt, "values": values }));

            let mut cm = Map::new();
            match c.data_type {
                DataType::Int64 => put(&mut cm, "dtype", json!("int64")),
                DataType::Double => put(&mut cm, "dtype", json!("decimal")),
                DataType::Decimal => put(&mut cm, "dtype", json!("currency")),
                DataType::DateTime => put(&mut cm, "dtype", json!("datetime")),
                DataType::Boolean => put(&mut cm, "dtype", json!("bool")),
                _ => {}
            }
            if c.is_hidden {
                put(&mut cm, "hidden", json!(true));
            }
            if let Some(d) = &c.description {
                put(&mut cm, "desc", json!(d));
            }
            if let Some(f) = &c.format_string {
                put(&mut cm, "fmt", format_of(f, &c.annotations));
            } else if let Some(f) = list_format(&c.annotations) {
                put(&mut cm, "fmt", f);
            }
            if let Some(s) = &c.sort_by_column {
                put(&mut cm, "sortby", json!(s));
            }
            if let Some(f) = c.display_folder.as_deref().filter(|f| !f.trim().is_empty()) {
                put(&mut cm, "folder", json!(f));
            }
            if let Some(cat) = c.data_category.as_deref().and_then(column_category) {
                put(&mut cm, "cat", json!(cat));
            }
            if let Some(s) = synonyms_of(&c.annotations) {
                put(&mut cm, "syn", s);
            }
            if let Some(s) = c.summarize_by.as_ref().and_then(summarize_of) {
                put(&mut cm, "summarize", json!(s));
            }
            if let Some(expr) = c.expression() {
                put(&mut cm, "expr", json!(expr));
                calc_cols.push(json!({ "kind": "column", "table": t.name, "name": c.name, "expr": expr }));
            }
            if !cm.is_empty() {
                meta_cols.insert(what.clone(), Value::Object(cm));
            }
            for a in &c.annotations {
                ann_rows.push(ann_row(json!(format!("@c:{}|{}", t.name, c.name)), 4, a));
            }
        }
        tables.insert(t.name.clone(), json!({ "columns": cols }));

        let mut tm = Map::new();
        if t.is_hidden {
            put(&mut tm, "hidden", json!(true));
        }
        if let Some(d) = &t.description {
            put(&mut tm, "desc", json!(d));
        }
        if t.data_category.as_deref().is_some_and(|c| c.eq_ignore_ascii_case("time"))
            && let Some(k) = t.columns.iter().find(|c| c.is_key)
        {
            put(&mut tm, "date", json!(k.name));
        }
        if let Some(s) = synonyms_of(&t.annotations) {
            put(&mut tm, "syn", s);
        }
        if let Some(expr) = t.calculated_expression() {
            put(&mut tm, "expr", json!(expr));
            calc_tables.push(json!({ "kind": "table", "name": t.name, "expr": expr }));
        }
        if !tm.is_empty() {
            meta_tables.insert(t.name.clone(), Value::Object(tm));
        }
        for a in &t.annotations {
            ann_rows.push(ann_row(json!(format!("@t:{}", t.name)), 3, a));
        }
        // modo de almacenamiento (contrato DirectQuery T1): `meta.storage[tabla] = {mode, source}` conserva
        // `directQuery` y `dual`; `dual` se trata como importada. Entity/DirectLake siguen con OBC103.
        let p_modes: Vec<&str> = t.partitions.iter().map(|p| p.mode.as_str()).collect();
        let storage_mode = if p_modes.iter().any(|m| m.eq_ignore_ascii_case("directQuery")) {
            Some("directQuery")
        } else if p_modes.iter().any(|m| m.eq_ignore_ascii_case("dual")) {
            Some("dual")
        } else {
            None
        };
        if let Some(sm) = storage_mode {
            let msrc = t.partitions.iter().find_map(|p| match &p.source {
                pbi_model::PartitionSource::M { expression } if !expression.trim().is_empty() => Some(expression.clone()),
                _ => None,
            });
            let mut e = Map::new();
            put(&mut e, "mode", json!(sm));
            if let Some(m) = msrc {
                put(&mut e, "source", json!(m));
            }
            storage.insert(t.name.clone(), Value::Object(e));
        }
        if kind == TableKind::Remote {
            if storage_mode == Some("directQuery") {
                // recognizable = navegacion directa de SQL Server (Sql.Database/Sql.Databases); el resto se marca para el nivel 2 (DQ010)
                let sql = t.partitions.iter().any(|p| matches!(&p.source, pbi_model::PartitionSource::M { expression } if expression.to_ascii_lowercase().contains("sql.database")));
                if !sql {
                    diags.push(Diag::info("OBC108", format!("table {}: DirectQuery source is not a SQL Server navigation Binam Data recognizes; the table stays empty", t.name)));
                }
            } else {
                diags.push(Diag::info("OBC103", format!("table {}: DirectQuery/DirectLake/entity source; Binam Data imports data, it does not query live", t.name)));
            }
        }

        if let Some(g) = &group {
            let col = group_col.clone().unwrap_or_default();
            let mut items = Map::new();
            for (k, i) in g.calculation_items.iter().enumerate() {
                let mut it = json!({ "ord": i.ordinal.unwrap_or(k as i64), "expr": i.expression });
                if let Some(f) = &i.format_string_definition {
                    it["fmt"] = json!(f);
                }
                items.insert(i.name.clone(), it);
            }
            calc_groups.insert(t.name.clone(), json!({ "col": col, "prec": g.precedence, "items": items }));
        }

        for m in &t.measures {
            nmeasures += 1;
            measures.insert(m.name.clone(), json!({ "home": t.name, "expression": m.expression }));
            let mut mm = Map::new();
            let extra: Map<String, Value> = ["kpi", "formatStringDefinition"].iter().filter_map(|k| Some((k.to_string(), serde_json::to_value(m.extra.get(*k)?).ok()?))).collect();
            if !extra.is_empty() {
                put(&mut mm, "extra", Value::Object(extra));
            }
            if m.is_hidden {
                put(&mut mm, "hidden", json!(true));
            }
            if let Some(d) = &m.description {
                put(&mut mm, "desc", json!(d));
            }
            if let Some(f) = &m.format_string {
                put(&mut mm, "fmt", format_of(f, &m.annotations));
            } else if let Some(f) = list_format(&m.annotations) {
                put(&mut mm, "fmt", f);
            }
            if let Some(f) = m.display_folder.as_deref().filter(|f| !f.trim().is_empty()) {
                put(&mut mm, "folder", json!(f));
            }
            if let Some(s) = synonyms_of(&m.annotations) {
                put(&mut mm, "syn", s);
            }
            if !mm.is_empty() {
                meta_measures.insert(m.name.clone(), Value::Object(mm));
            }
            for a in &m.annotations {
                ann_rows.push(ann_row(json!(format!("@m:{}", m.name)), 8, a));
            }
        }

        for h in &t.hierarchies {
            let (levels, names): (Vec<&str>, Vec<&str>) = h.levels.iter()
                .filter(|l| !l.column.is_empty())
                .map(|l| (l.column.as_str(), l.name.as_str()))
                .unzip();
            if levels.len() < 2 {
                diags.push(Diag::info("OBC104", format!("hierarchy {}.{} has fewer than two levels; imported anyway", t.name, h.name)));
            }
            let mut hierarchy = json!({ "table": t.name, "name": h.name, "levels": levels });
            if names != levels {
                hierarchy["levelNames"] = json!(names);
            }
            hierarchies.push(hierarchy);
        }

        let mut m_seen = false;
        for p in &t.partitions {
            let (m, dax) = match &p.source {
                pbi_model::PartitionSource::M { expression } => (Some(expression.clone()), None),
                pbi_model::PartitionSource::Calculated { expression } => (None, Some(expression.clone())),
                _ => (None, None),
            };
            // `source` (other kinds: entity/query text) only when it is not already `m`/`dax`
            let source = if m.is_some() || dax.is_some() { None } else { p.source.expression() };
            partitions.push(json!({
                "table": t.name, "name": p.name, "kind": p.source.kind_name(), "mode": p.mode.as_str(),
                "m": m, "dax": dax, "query_group": p.query_group, "source": source,
            }));
            if let Some(m) = m {
                if m_seen {
                    diags.push(Diag::warning("OBC105", format!("table {}: more than one M partition; only the first becomes a query", t.name)));
                } else {
                    m_seen = true;
                    queries.push(json!({ "name": t.name, "m": m, "group": p.query_group, "noload": false }));
                }
            }
        }
    }

    // relationships: Binam Data `from` is the many side
    let mut rels = Vec::new();
    let mut ext_rels = Vec::new();
    for r in &model.relationships {
        let (card, swap) = match (&r.from_cardinality, &r.to_cardinality) {
            (Cardinality::Many, Cardinality::One) => ("many-one", false),
            (Cardinality::One, Cardinality::Many) => ("many-one", true),
            (Cardinality::One, Cardinality::One) => ("one-one", false),
            (Cardinality::Many, Cardinality::Many) => {
                diags.push(Diag::warning("OBC106", format!("relationship {}: many-to-many imported as card=many-many; check how the engine filters it", r.name)));
                ("many-many", false)
            }
            _ => ("many-one", false),
        };
        let (f, t) = if swap { (&r.to, &r.from) } else { (&r.from, &r.to) };
        if matches!(r.cross_filtering_behavior, pbi_model::CrossFilter::Automatic) {
            diags.push(Diag::info("OBC107", format!("relationship {}: crossFilteringBehavior automatic imported as single direction", r.name)));
        }
        let both = r.is_bidirectional() || card == "one-one";
        rels.push(json!({ "from": [f.table, f.column], "to": [t.table, t.column], "active": r.is_active, "both": both }));
        let key = format!("{}[{}]>{}[{}]", f.table, f.column, t.table, t.column);
        let sec = matches!(r.security_filtering_behavior, pbi_model::SecurityFilteringBehavior::BothDirections);
        let mut e = Map::new();
        put(&mut e, "card", json!(card));
        if sec && both {
            put(&mut e, "sec", json!(true));
        }
        meta_rels.insert(key.clone(), Value::Object(e));
        ext_rels.push(json!({
            "key": key, "name": r.name, "swapped": swap,
            "fromCardinality": r.from_cardinality.as_str(), "toCardinality": r.to_cardinality.as_str(),
            "crossFilteringBehavior": r.cross_filtering_behavior.as_str(),
            "securityFilteringBehavior": r.security_filtering_behavior.as_str(),
            "relyOnReferentialIntegrity": r.rely_on_referential_integrity,
        }));
    }

    for r in &model.roles {
        let mut filters = Map::new();
        for p in &r.table_permissions {
            if let Some(e) = &p.filter_expression {
                filters.insert(p.table.clone(), json!(e));
            }
        }
        // el rol completo (miembros, OLS, descripcion) viaja en `tmsl`; `filters` es lo que Binam Data edita
        roles.push(json!({ "name": r.name, "filters": filters, "tmsl": serde_json::to_value(r).unwrap_or(Value::Null) }));
    }

    // objetos que Binam Data no conserva: el guardado como .pbix/.pbit se detiene si hay alguno (R103)
    let lost = lost_objects(model);
    // El KPI no trae sus medidas `_X Goal/Status/Trend`, que las visuales consultan: se recrean ocultas.
    let mut kpi_status = Map::new();
    for (base, mm) in meta_measures.clone() {
        let kpi = &mm["extra"]["kpi"];
        for (suffix, field) in crate::KPI_PARTS {
            let name = format!("_{base}{suffix}");
            let expression = crate::kpi_text(crate::kpi_get(kpi, field));
            if expression.trim().is_empty() || measures.keys().any(|k| k.eq_ignore_ascii_case(&name)) {
                continue;
            }
            measures.insert(name.clone(), json!({ "home": measures[&base]["home"], "expression": expression }));
            // marca: solo estas vuelven a plegarse en el KPI al exportar (una medida real puede llamarse igual)
            let mut hidden = json!({ "hidden": true, "kpiHelper": true });
            if let Some(f) = crate::kpi_get(kpi, "targetFormatString").as_str().filter(|_| field == "targetExpression") {
                hidden["fmt"] = format_of(f, &[]);
            }
            meta_measures.insert(name.clone(), hidden);
            if let Some(g) = crate::kpi_get(kpi, "statusGraphic").as_str().filter(|_| field == "statusExpression") {
                kpi_status.insert(name, json!({ "measure": base, "graphic": g }));
            }
        }
    }

    let functions: pbi_model::PropertyBag = model.extra.iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("function") || key.eq_ignore_ascii_case("functions"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let function_rows: Vec<Value> = functions.values().flat_map(|value| {
        let to_info = |entry: &pbi_model::PropValue| {
            let mut value = entry.to_json();
            if let pbi_model::PropValue::Object(object) = entry {
                if let Some(description) = &object.description {
                    value["description"] = json!(description);
                }
            }
            value
        };
        let value = match value {
            pbi_model::PropValue::List(items) => json!(items.iter().map(to_info).collect::<Vec<_>>()),
            entry => to_info(entry),
        };
        let objects = match value {
            Value::Array(items) => items,
            item => vec![item],
        };
        objects
    }).filter_map(|value| {
        Some(json!({
            "Name": value["name"].as_str()?,
            "Expression": crate::kpi_text(&value["expression"]),
            "Description": value["description"],
        }))
    }).collect();

    let mut meta = Map::new();
    if !functions.is_empty() {
        put(&mut meta, "daxFunctions", json!(functions));
        put(&mut meta, "daxFunctionsCompatibility", json!(model.database.as_ref().and_then(|db| db.compatibility_level)));
    }
    if !kpi_status.is_empty() {
        put(&mut meta, "kpiStatus", Value::Object(kpi_status));
    }
    put(&mut meta, "lost", json!(lost));
    if let Some(c) = model.source_query_culture.as_deref().filter(|c| !c.trim().is_empty()) {
        put(&mut meta, "sourceQueryCulture", json!(c));
    }
    if let Some(c) = model.culture.as_deref().filter(|c| !c.is_empty()) {
        put(&mut meta, "culture", json!(c));
    }
    put(&mut meta, "hierarchies", Value::Array(hierarchies.clone()));
    put(&mut meta, "rels", Value::Object(meta_rels));
    put(&mut meta, "tables", Value::Object(meta_tables));
    let saved = model.annotations.iter().find(|a| a.name == crate::SENSITIVE_ANNOTATION);
    for (key, mark) in saved.and_then(|a| serde_json::from_str::<Map<String, Value>>(&a.value).ok()).unwrap_or_default() {
        let col = meta_cols.entry(key).or_insert_with(|| json!({}));
        col["sensitive"] = mark;
    }
    put(&mut meta, "cols", Value::Object(meta_cols));
    put(&mut meta, "measures", Value::Object(meta_measures));
    put(&mut meta, "roles", Value::Array(roles));
    if !storage.is_empty() {
        put(&mut meta, "storage", Value::Object(storage));
    }

    let mut project = Map::new();
    put(&mut project, "openbi", json!(1));
    put(&mut project, "name", json!(name));
    put(&mut project, "tables", Value::Object(tables));
    put(&mut project, "relationships", Value::Array(rels));
    put(&mut project, "measures", Value::Object(measures));
    put(&mut project, "calc_groups", Value::Object(calc_groups));
    // `from_case` ignores `meta.hierarchies` as soon as `info_meta` is an object, so the
    // hierarchy rows travel inside it (same row shape as info::meta_from_user_hierarchies).
    if !ann_rows.is_empty() || !hierarchies.is_empty() || !function_rows.is_empty() {
        let (mut hs, mut ls) = (Vec::new(), Vec::new());
        for h in &hierarchies {
            let (t, n) = (h["table"].as_str().unwrap_or(""), h["name"].as_str().unwrap_or(""));
            hs.push(json!({ "TableID": format!("@t:{t}"), "Name": n, "IsHidden": false, "State": 1, "HideMembers": 0 }));
            for (i, c) in h["levels"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate() {
                let name = h["levelNames"][i].as_str().unwrap_or(c);
                ls.push(json!({ "HierarchyID": format!("@h:{t}|{n}"), "Ordinal": i, "Name": name, "ColumnID": format!("@c:{t}|{c}") }));
            }
        }
        let mut im = Map::new();
        put(&mut im, "HIERARCHIES", Value::Array(hs));
        put(&mut im, "LEVELS", Value::Array(ls));
        if !ann_rows.is_empty() {
            put(&mut im, "ANNOTATIONS", Value::Array(ann_rows));
        }
        if !function_rows.is_empty() {
            let compatibility = model.database.as_ref().and_then(|db| db.compatibility_level).unwrap_or(1702);
            put(&mut im, "_compat", json!(compatibility.max(1702)));
            put(&mut im, "USERDEFINEDFUNCTIONS", json!(function_rows));
        }
        put(&mut project, "info_meta", Value::Object(im));
    }
    put(&mut project, "meta", Value::Object(meta));
    put(&mut project, "queries", Value::Array(queries));
    let mut calcs = calc_tables;
    calcs.extend(calc_cols);
    put(&mut project, "calcs", Value::Array(calcs));

    let dc_model = serde_json::to_value(model).unwrap_or(Value::Null);
    let summary = json!({
        "tables": model.tables.len(), "columns": ncols, "measures": nmeasures,
        "relationships": model.relationships.len(), "calc_groups": project["calc_groups"].as_object().map_or(0, Map::len),
    });
    json!({
        "ok": true,
        "project": Value::Object(project),
        "partitions": partitions,
        "parameters": parameters,
        "summary": summary,
        "ext": {
            "source": { "format": format.name(), "path": path },
            "relationships": ext_rels,
            "dc_model": dc_model,
        },
        "diagnostics": list_json(&diags),
    })
}

fn project_name(path: &Path, format: Format, model: &Model) -> String {
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let n = match format {
        Format::Pbip => stem(path),
        Format::PbipFolder | Format::TmdlFolder => path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        Format::SemanticModelFolder => {
            let n = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            n.strip_suffix(".SemanticModel").unwrap_or(&n).to_string()
        }
        Format::Pbit => stem(path),
        Format::Bim => model.database.as_ref().and_then(|d| d.name.clone()).unwrap_or_else(|| stem(path)),
    };
    if n.is_empty() { "Project".to_string() } else { n }
}

/// Devuelve al informe los paquetes `.pbiviz` guardados en el modelo.
pub(crate) fn restore_custom_visuals(model: &Model, project: &mut Value) {
    let saved = model.annotations.iter().find(|a| a.name == crate::CUSTOM_VISUALS_ANNOTATION);
    let Some(v) = saved.and_then(|a| serde_json::from_str::<Value>(&a.value).ok()).filter(Value::is_object) else { return };
    if !project["report"].is_object() {
        project["report"] = json!({ "pages": [] });
    }
    project["report"]["meta"]["customVisuals"] = v;
}

/// `import-model <path>`.
pub fn import_model(path: &Path) -> Res<Value> {
    let loc = locate(path)?;
    if loc.format == Format::Pbit {
        return crate::pbit::import_pbit(path);
    }
    let mut diags = loc.diagnostics.clone();
    let src = match (&loc.status, &loc.model) {
        (Status::Remote(d), _) => {
            return Err(ConvError::remote(format!("the report is bound to a remote model ({d}); only local models can be imported")));
        }
        (Status::Missing, _) | (_, None) => {
            return Err(ConvError::format(format!("{}: no semantic model found in the project", path.display())));
        }
        (Status::Local, Some(s)) => s.clone(),
    };
    let mut g = Guard::new(&loc.root);
    let model = match &src {
        ModelSrc::Tmdl(dir) => load_tmdl(&mut g, dir, &mut diags)?,
        ModelSrc::Bim(file) => load_bim(&mut g, file, &mut diags)?,
    };
    let name = project_name(path, loc.format, &model);
    let mut rdiags = Vec::new();
    let rep = crate::report::import_project_report(path, &loc.root, &mut rdiags, Some(&model))?;
    let mut out = build(&model, &name, loc.format, &path.to_string_lossy(), diags);
    if let Some((r, extra)) = rep {
        out["project"]["report"] = r;
        if !extra.is_empty() {
            out["project"]["reports_extra"] = Value::Array(extra);
        }
    }
    restore_custom_visuals(&model, &mut out["project"]);
    if let Some(report) = out["project"].get_mut("report") {
        crate::report::restore_local_report(&model, report);
    }
    if let Some(a) = out["diagnostics"].as_array_mut() {
        a.extend(list_json(&rdiags).as_array().cloned().unwrap_or_default());
    }
    Ok(out)
}
