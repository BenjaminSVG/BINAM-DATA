//! `.pbit` (Power BI template): export from an Binam Data project and import into one.
//!
//! A `.pbit` is an OPC zip: `Version`, `DataModelSchema` (TMSL, UTF-16LE), `DataMashup` (Power Query),
//! `Report/Layout` (legacy report JSON, UTF-16LE), `Metadata`, `Settings`, `DiagramLayout` and resources.
//! Measured in `notes/36-pbit-medido.md`. A template carries no data: tables are refreshed when it is opened.
//! The container code (`container.rs`) and the layout transform (`layout.rs`) are shared with a future `.pbix`
//! reader/writer, which only has to add the `DataModel` part.

use crate::container::{self, decode_text, read_zip, utf16le, write_zip};
use crate::diag::{Diag, list_json};
use crate::error::{ConvError, Res};
use crate::export::{build_model, file_safe};
use crate::layout::{self, Files};
use crate::locate::Format;
use crate::mashup::{self, Query};
use crate::report::write_report;
use serde_json::{Value, json};
use std::path::Path;

/// Power Query engine version recorded in `Package.xml` (only when a DataMashup is written).
pub const PQ_VERSION: &str = "2.114.322.0";
/// Version recorded in `Settings.QueriesSettings` (value Desktop 2.160 wrote).
pub const QUERIES_SETTINGS_VERSION: &str = "2.72.5556.321";
/// TMSL compatibility level written to `DataModelSchema` (Desktop 2.160 wrote 1606).
pub const COMPAT: i64 = 1606;
/// `CreatedFromRelease` of `Metadata`.
pub const RELEASE: &str = "2026.11";

fn content_types(with_mashup: bool) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"json\" ContentType=\"\"/><Default Extension=\"png\" ContentType=\"\"/><Default Extension=\"gif\" ContentType=\"\"/><Default Extension=\"jpg\" ContentType=\"\"/><Default Extension=\"jpeg\" ContentType=\"\"/><Default Extension=\"svg\" ContentType=\"\"/><Default Extension=\"xml\" ContentType=\"\"/><Override PartName=\"/Version\" ContentType=\"\"/>");
    if with_mashup {
        s.push_str("<Override PartName=\"/DataMashup\" ContentType=\"\"/>");
    }
    s.push_str("<Override PartName=\"/DataModelSchema\" ContentType=\"\"/><Override PartName=\"/DiagramLayout\" ContentType=\"\"/><Override PartName=\"/Report/Layout\" ContentType=\"\"/><Override PartName=\"/Settings\" ContentType=\"application/json\"/><Override PartName=\"/Metadata\" ContentType=\"application/json\"/></Types>");
    s
}

fn queries_of(project: &Value) -> Vec<Query> {
    project["queries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| {
            Some(Query {
                name: q["name"].as_str()?.to_string(),
                expr: q["m"].as_str()?.to_string(),
                loaded: q["noload"] != true,
                group: q["group"].as_str().filter(|g| !g.is_empty()).map(String::from),
            })
        })
        .collect()
}

/// Package parts of the `.pbit` for `project` (no I/O).
///
/// Measured against Desktop 2.160 (`notes/36`): queries travel in the model (M partitions, `expressions`, `queryGroups`) and
/// Desktop writes no `DataMashup` itself; a hand-built one made it skip the template parameter dialog, so it is opt-in
/// (`BINAM_PBIT_MASHUP=1`, experimental) and off by default. The importer still reads `DataMashup` of older templates.
pub fn build_parts(project: &Value, diags: &mut Vec<Diag>) -> Res<(String, Vec<(String, Vec<u8>)>)> {
    let name = file_safe(project["name"].as_str().unwrap_or("Project"));
    let mut model = build_model(project, &name, diags);
    for parameter in project["meta"]["whatif"].as_object().into_iter().flat_map(|parameters| parameters.keys()) {
        diags.push(Diag::warning("OBC434", format!("El parámetro de hipótesis «{parameter}» se exporta como tabla y medida, sin la configuración de parámetro")));
    }
    let queries = queries_of(project);
    // properties every Desktop-written model has (measured): culture, access options, query order
    model.name = "Model".into();
    let culture = model.culture.clone().unwrap_or_else(|| "en-US".to_string());
    model.culture = Some(culture.clone());
    model.source_query_culture.get_or_insert_with(|| culture.clone());
    model.extra.insert("dataAccessOptions".into(), pbi_model::PropValue::Json(json!({ "legacyRedirects": true, "returnErrorValuesAsNull": true })));
    if !queries.is_empty() && !model.annotations.iter().any(|a| a.name == "PBI_QueryOrder") {
        let order: Vec<&str> = queries.iter().map(|q| q.name.as_str()).collect();
        model.annotations.push(pbi_model::Annotation { name: "PBI_QueryOrder".into(), value: serde_json::to_string(&order).unwrap_or_default() });
    }
    let guid = mashup::guid_of(&format!("model:{name}"));
    let with_mashup = std::env::var_os("BINAM_PBIT_MASHUP").is_some();
    let dm = if with_mashup { Some(mashup::write(&queries, model.source_query_culture.as_deref().unwrap_or(&culture))?) } else { None };

    // report: the PBIR files Binam Data already writes, converted to the legacy layout
    let measures = project["measures"].clone();
    let home = move |m: &str| measures[m]["home"].as_str().unwrap_or("").to_string();
    let mut report = if project["report"]["pages"].is_array() { project["report"].clone() } else { json!({ "pages": [] }) };
    crate::report::mark_text_sort(&mut report, project);
    // `.pbix`: su DataModel no lleva jerarquias, asi que los niveles se escriben como columnas (si no, Desktop dice «problema con uno o mas campos»)
    if project["meta"]["pbixFlatten"] == true {
        if !report["pbi"].is_object() {
            report["pbi"] = json!({});
        }
        report["pbi"]["flattenHierarchies"] = json!(true);
    }
    let mut rep_diags = Vec::new();
    let pbir: Files = write_report(&report, &name, &format!("{name}.SemanticModel"), &home, &mut rep_diags).into_iter().collect();
    crate::report::save_local_report(&mut model, &report, |path| pbir.get(path).and_then(|b| serde_json::from_slice(b).ok()));
    let compat = model.database.as_ref().and_then(|db| db.compatibility_level).unwrap_or(COMPAT).max(COMPAT);
    let schema = pbi_tmsl::write_data_model_schema(&model, Some(&guid), Some(compat));
    diags.append(&mut rep_diags);
    let mut out = layout::pbir_to_layout(&pbir, diags);
    layout::apply_legacy_metadata(&mut out, &report["pbi"]["legacyLayout"]);
    let layout_text = serde_json::to_string(&out.layout).map_err(|e| ConvError::syntax(format!("layout: {e}")))?;

    let nodes: Vec<Value> = model
        .tables
        .iter()
        .enumerate()
        .map(|(i, t)| json!({ "location": { "x": 20.0 + 260.0 * (i % 4) as f64, "y": 20.0 + 260.0 * (i / 4) as f64 }, "nodeIndex": t.name, "size": { "height": 200, "width": 234 }, "zIndex": i + 1 }))
        .collect();
    let diagram = json!({ "version": "1.1.0", "diagrams": [{ "ordinal": 0, "scrollPosition": { "x": 0, "y": 0 }, "nodes": nodes, "name": "All tables", "zoomValue": 100, "pinKeyFieldsToTop": false, "showExtraHeaderInfo": false, "hideKeyFieldsWhenCollapsed": false, "tablesLocked": false }], "selectedDiagram": "All tables", "defaultDiagram": "All tables" });
    // `FileDescription` is the template description Desktop shows in the parameter dialog (measured with the COVID sample)
    let mut metadata = json!({ "Version": 5, "AutoCreatedRelationships": [] });
    if let Some(d) = project["description"].as_str().filter(|d| !d.trim().is_empty()) {
        metadata["FileDescription"] = json!(d);
    }
    metadata["CreatedFrom"] = json!("Cloud");
    metadata["CreatedFromRelease"] = json!(RELEASE);
    let settings = json!({ "Version": 2, "ReportSettings": {}, "QueriesSettings": { "TypeDetectionEnabled": true, "RelationshipImportEnabled": true, "Version": QUERIES_SETTINGS_VERSION } });

    let mut parts: Vec<(String, Vec<u8>)> = vec![("[Content_Types].xml".into(), content_types(dm.is_some()).into_bytes())];
    if let Some(dm) = dm {
        parts.push(("DataMashup".into(), dm));
    }
    parts.push(("DataModelSchema".into(), schema));
    parts.push(("DiagramLayout".into(), utf16le(&diagram.to_string())));
    parts.push(("Report/Layout".into(), utf16le(&layout_text)));
    parts.extend(out.resources);
    parts.push(("Settings".into(), utf16le(&settings.to_string())));
    parts.push(("Metadata".into(), utf16le(&metadata.to_string())));
    let version = pbi_formats::validate::package_version(parts.iter().map(|p| p.0.as_str()), false);
    parts.insert(0, ("Version".into(), utf16le(&version)));
    Ok((name, parts))
}

/// `export-pbit <project.json> <out.pbit>`.
pub fn export_pbit(project: &Value, out: &Path, replace: bool) -> Res<Value> {
    let mut diags = Vec::new();
    let (name, parts) = build_parts(project, &mut diags)?;
    pbi_formats::validate::package_parts(&parts).map_err(ConvError::format)?;
    // "-": el paquete vuelve por la salida estándar en hexadecimal, sin tocar el disco
    let hex = if out.as_os_str() == "-" {
        Some(crate::container::zip_bytes(&parts)?.iter().map(|b| format!("{b:02x}")).collect::<String>())
    } else {
        write_zip(out, &parts, replace)?;
        None
    };
    let tables = project["tables"].as_object().map_or(0, |t| t.len());
    let pages = project["report"]["pages"].as_array().map_or(0, Vec::len);
    let visuals: usize = project["report"]["pages"].as_array().into_iter().flatten().map(|p| p["visuals"].as_array().map_or(0, Vec::len)).sum();
    diags.push(Diag::info("OBC430", "plantilla sin datos: las tablas se rellenan al actualizar al abrir el .pbit en la aplicación de escritorio de referencia"));
    let mut result = json!({
        "ok": true,
        "pbit": out.to_string_lossy(),
        "name": name,
        "files": parts.iter().map(|p| p.0.clone()).collect::<Vec<_>>(),
        "summary": { "tables": tables, "queries": project["queries"].as_array().map_or(0, Vec::len), "pages": pages, "visuals": visuals },
        "diagnostics": list_json(&diags),
    });
    if let Some(hex) = hex {
        result["pbit_hex"] = hex.into();
    }
    Ok(result)
}

/// Entries of the package (for `inspect`).
pub fn entries(path: &Path) -> Res<Vec<String>> {
    Ok(read_zip(path)?.into_iter().map(|(n, _)| n).collect())
}

/// `import-model x.pbit`: model (schema + Power Query) and report of a template as an Binam Data project.
pub fn import_pbit(path: &Path) -> Res<Value> {
    let parts = read_zip(path)?;
    pbi_formats::validate::package_parts(&parts).map_err(ConvError::format)?;
    let get = |n: &str| parts.iter().find(|(p, _)| p == n).map(|(_, b)| b.as_slice());
    let mut diags: Vec<Diag> = Vec::new();
    let schema = get("DataModelSchema").ok_or_else(|| ConvError::format(format!("{}: not a .pbit (no DataModelSchema; a .pbix keeps its model in DataModel and is not supported)", path.display())))?;
    crate::import::check_dup_tables_json(schema, "DataModelSchema")?;
    let opts = pbi_tmsl::ReadOptions { source_path: Some("DataModelSchema".into()) };
    let loaded = pbi_tmsl::read_bytes(schema, &opts).map_err(|e| ConvError::syntax(e.to_string()))?;
    diags.extend(loaded.diagnostics.iter().map(Diag::from_dc));
    let model = loaded.model;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if stem.is_empty() { "Project".to_string() } else { stem };
    let mut out = crate::import::build(&model, &name, Format::Pbit, &path.to_string_lossy(), diags);

    // Power Query: queries the model does not know (the editor needs them all)
    if let Some(dm) = get("DataMashup") {
        match mashup::read(dm) {
            Ok(m) => {
                let known: Vec<String> = out["project"]["queries"].as_array().into_iter().flatten().filter_map(|q| q["name"].as_str().map(String::from)).collect();
                let loaded_names: Vec<String> = out["project"]["tables"].as_object().map(|t| t.keys().cloned().collect()).unwrap_or_default();
                let mut added = 0;
                for (n, expr) in &m.queries {
                    if !known.contains(n) {
                        let noload = !loaded_names.contains(n);
                        if let Some(a) = out["project"]["queries"].as_array_mut() {
                            a.push(json!({ "name": n, "m": expr, "group": Value::Null, "noload": noload }));
                            added += 1;
                        }
                    }
                }
                if added > 0 {
                    push_diag(&mut out, Diag::info("OBC431", format!("DataMashup: {added} consulta(s) de Binam Queries que el modelo no incluye se añadieron al proyecto")));
                }
            }
            Err(e) => push_diag(&mut out, Diag::warning("OBC432", format!("DataMashup no legible: {}", e.message))),
        }
    } else {
        push_diag(&mut out, Diag::info("OBC433", "el .pbit no tiene DataMashup: las consultas de Binam Queries se leen del modelo (particiones M, expresiones y grupos)"));
    }

    // report: legacy layout -> PBIR files in memory -> the same importer as a PBIP
    let has_pbir = parts.iter().any(|(n, _)| n.starts_with("Report/definition/"));
    if has_pbir {
        // informe PBIR (Desktop reciente): Report/definition/** -> mismas rutas que una carpeta .Report
        let mut mem = pbi_pbir::MemoryFileSource::new();
        for (n, b) in &parts {
            if let Some(r) = n.strip_prefix("Report/") {
                if r.starts_with("definition/") || r.starts_with("StaticResources/") || crate::report::custom_resource_path(r) || r == ".platform" {
                    mem.insert(r.to_string(), b.clone());
                }
            }
        }
        let mut rd = Vec::new();
        let rep = crate::report::import_report_files(mem, "Report/definition", &mut rd, Some(&model))?;
        let (np, nv) = (rep["pages"].as_array().map_or(0, Vec::len), rep["pages"].as_array().into_iter().flatten().map(|p| p["visuals"].as_array().map_or(0, Vec::len)).sum::<usize>());
        out["project"]["report"] = rep;
        for d in rd {
            push_diag(&mut out, d);
        }
        push_diag(&mut out, Diag::info("OBC221", format!("informe PBIR leído de Report/definition: {np} página(s), {nv} visual(es)")));
    } else if let Some(l) = get("Report/Layout") {
        let text = decode_text(l)?;
        let lj: Value = serde_json::from_str(text.trim_start_matches('\u{FEFF}')).map_err(|e| ConvError::syntax(format!("Report/Layout: {e}")))?;
        let mut res = Files::new();
        for (n, b) in &parts {
            if let Some(r) = n.strip_prefix("Report/") {
                if r.starts_with("StaticResources/") || crate::report::custom_resource_path(r) {
                    res.insert(r.to_string(), b.clone());
                }
            }
        }
        let mut rd = Vec::new();
        let pbir = layout::layout_to_pbir(&lj, &res, &mut rd);
        let mut mem = pbi_pbir::MemoryFileSource::new();
        for (p, b) in pbir {
            mem.insert(p, b);
        }
        let rep = crate::report::import_report_files(mem, "Report/Layout", &mut rd, Some(&model))?;
        out["project"]["report"] = rep;
        out["project"]["report"]["pbi"]["legacyLayout"] = layout::legacy_metadata(&lj, &res);
        for d in rd {
            push_diag(&mut out, d);
        }
    } else {
        push_diag(&mut out, Diag::warning("OBC200", "el archivo no contiene informe legible (ni Report/definition de PBIR ni Report/Layout): se muestra una página vacía; el informe no se importó"));
    }
    let _ = container::MAX_ENTRIES;
    crate::import::restore_custom_visuals(&model, &mut out["project"]);
    if let Some(report) = out["project"].get_mut("report") {
        crate::report::restore_local_report(&model, report);
    }
    Ok(out)
}

fn push_diag(out: &mut Value, d: Diag) {
    if let Some(a) = out["diagnostics"].as_array_mut() {
        a.push(d.to_json());
    }
}
