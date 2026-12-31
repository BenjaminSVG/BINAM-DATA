//! Guardar como `.pbix` (notes/37): informe y ajustes via `binam-data-convert export-pbit` (se reutiliza lo medido en notes/36) y
//! `DataModel` escrito por `pbi_formats` con las tablas cargadas (ABF + VertiPaq), medidas, relaciones y formatos.
//! Power BI Desktop 2.160 abrió el modelo con datos y medidas (notes/37) y validó el índice de relaciones R$ (notes/42).
//! Abrir `.pbix` (`import_pbix`): lee el `DataModel` con el lector propio (ABF + VertiPaq) y reutiliza el lector de plantillas para el informe.
//! Solo se abren los `DataModel` que sabemos descomprimir: los que escribe Binam Data (bloques XPress9 planos) o un ABF sin comprimir.

use super::App;
use dax_eval::Value;
use pbi_formats::datamodel::{
    abf::Abf,
    model_read::{self, SCHEMA_ANNOTATION},
    model_write::{self, MeasureDef, RelDef, WriteOptions},
    xpress9, ColumnData, TableData, Value as DV,
};
use serde_json::{json, Value as Json};
use std::path::Path;

type E = (u16, String);

/// Anotacion de modelo con los tipos de columna de Binam Data (`Tabla[col]` -> id de `ColType`); solo se aplica si es compatible con el tipo TOM guardado.
const COLTYPES_ANNOTATION: &str = "OpenBI.ColumnTypes";

/// Anotacion de modelo con las columnas marcadas como sensibles (`Tabla[col]` -> `true` o `"derived"`), para que la marca no se pierda en un `.pbix`.
const SENSITIVE_ANNOTATION: &str = "OpenBI.SensitiveColumns";

const MAX_CELLS: usize = 200_000_000;
const MAX_WRITTEN_DATAMODEL: usize = 512 << 20;

/// Codigo `ExplicitDataType` de TOM de un identificador de tipo de columna de Binam Data.
fn tom_type(dtype: &str) -> u32 {
    match dtype {
        "int64" => 6,
        "decimal" | "percentage" => 8,
        "currency" => 10,
        "date" | "datetime" | "time" | "datetimezone" => 9,
        "bool" => 11,
        _ => 2,
    }
}

fn convert_value(v: &Value, ty: u32) -> DV {
    match (v, ty) {
        (Value::Blank, _) => DV::Null,
        (Value::Int(x), 6) => DV::Int(*x),
        (Value::Int(x), 10) => DV::Currency(x.saturating_mul(10_000)),
        (Value::Int(x), 2) => DV::Str(x.to_string()),
        (Value::Int(x), _) => DV::Float(*x as f64),
        (Value::Num(x) | Value::Currency(x), 6) => DV::Int(x.round() as i64),
        (Value::Num(x) | Value::Currency(x), 10) => DV::Currency((x * 10_000.0).round() as i64),
        (Value::Num(x) | Value::Currency(x), 8) => DV::Float(*x),
        (Value::Date(s), 9) => DV::Date(*s as f64 / 86_400.0 + 25_569.0),
        (Value::Bool(b), 11) => DV::Bool(*b),
        (Value::Str(s), 2 | 17) => DV::Str(s.clone().to_string()),
        (Value::Num(x) | Value::Currency(x), 2) => DV::Str(x.to_string()),
        (Value::Bool(b), 2) => DV::Str(if *b { "TRUE" } else { "FALSE" }.into()),
        (Value::Num(x) | Value::Currency(x), _) => DV::Float(*x),
        _ => DV::Null,
    }
}

fn import_diagram(meta: &mut Json, bytes: &[u8], ids: &[(String, String)]) {
    let utf16: Vec<_> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let Ok(text) = String::from_utf16(&utf16) else { return };
    let Ok(layout) = serde_json::from_str::<Json>(text.trim_start_matches('\u{feff}')) else { return };
    for node in layout["Data"].as_array().into_iter().flatten() {
        let Some(id) = node["TableKey"].as_str().and_then(|s| s.strip_prefix("Tables\\")) else { continue };
        let Some((_, name)) = ids.iter().find(|(key, _)| key.eq_ignore_ascii_case(id)) else { continue };
        if let (Some(x), Some(y), Some(w), Some(h)) = (node["Left"].as_f64(), node["Top"].as_f64(), node["Width"].as_f64(), node["Height"].as_f64()) {
            if x.abs() < 100000. && y.abs() < 100000. && (60.0..5000.0).contains(&w) && (30.0..5000.0).contains(&h) {
                meta["pos"][name] = json!([x + 40., y + 40.]);
                meta["size"][name] = json!([w, h]);
            }
        }
    }
}

#[test]
fn diagram_matches_table_ids_not_storage_order() {
    let data = json!({"Data":[{"TableKey":"Tables\\abc","Left":5,"Top":8,"Width":200,"Height":150}]});
    let bytes: Vec<_> = data.to_string().encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut meta = json!({});
    import_diagram(&mut meta, &bytes, &[("abc".into(), "Sales".into())]);
    assert_eq!(meta["pos"]["Sales"], json!([45.0,48.0]));
}

fn relationship_warning(r: &RelDef, reason: &str) -> Json {
    json!({
        "severity": "warning",
        "code": "OBP504",
        "message": format!(
            "La aplicación de escritorio de referencia no mostrará la relación {}[{}] → {}[{}]: {reason}. Binam Data la conserva en OpenBI.Schema.",
            r.from_table, r.from_column, r.to_table, r.to_column,
        ),
    })
}

pub(crate) struct OriginalPackage {
    pub(crate) report: Json,
    pub(crate) layout_parts: Vec<(String, Vec<u8>)>,
    pub(crate) connections: Option<Vec<u8>>,
    pub(crate) zip: pbi_formats::pbix_write::OriginalZip,
    /// huella de la estructura del modelo al abrir (sin filas): si no cambia, el diagrama y los ajustes originales siguen valiendo
    pub(crate) model_fp: u64,
}

impl OriginalPackage {
    /// Partes originales que siguen siendo validas: consultas DAX siempre; informe, diagrama, ajustes y metadatos solo si
    /// el informe (y el modelo, para diagrama/ajustes) no cambiaron. `with_dax` = false para las plantillas.
    pub(crate) fn parts_for(&self, report: &Json, model_fp: u64, with_dax: bool) -> Vec<(String, Vec<u8>)> {
        let same_report = &self.report == report;
        let same_model = self.model_fp == model_fp;
        let pbir = self.layout_parts.iter().any(|(name, _)| name.starts_with("Report/definition/"));
        self.layout_parts
            .iter()
            .filter(|(n, _)| match n.as_str() {
                _ if n.starts_with("DAXQueries/") => with_dax,
                _ if pbir && n.starts_with("Report/") => same_report && with_dax,
                _ if n.starts_with("Report/StaticResources/SharedResources/BaseThemes/") => true,
                "Report/LinguisticSchema" => same_model,
                "DiagramLayout" | "DiagramState" | "Settings" | "Metadata" => same_report && same_model,
                _ => same_report,
            })
            .cloned()
            .collect()
    }
}

impl App {
    pub(crate) fn pbix_tables(&self) -> Vec<TableData> {
        self.model
            .tables
            .iter()
            .map(|t| {
                // tabla DirectQuery (contrato T1): no se materializa, el .pbix guarda sus columnas sin filas
                let dq = self.meta["storage"][t.name.as_str()]["mode"].as_str().is_some_and(|m| m.eq_ignore_ascii_case("directquery"));
                TableData {
                name: t.name.clone(),
                columns: t
                    .cols
                    .iter()
                    .map(|(n, v)| {
                        // columna binaria cargada de un .pbix: viaja como texto base64 y se vuelve a guardar como binaria (tipo TOM 17)
                        let binary = self.meta["cols"].as_object().and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(&format!("{}[{}]", t.name, n))).map(|(_, x)| x["binary"] == true)).unwrap_or(false);
                        let ty = if binary { 17 } else { tom_type(self.export_col_dtype(&t.name, n, v)) };
                        let values = if dq { Vec::new() } else { v.iter().map(|x| convert_value(x, ty)).collect() };
                        ColumnData { name: n.clone(), data_type: ty, values }
                    })
                    .collect(),
            }
            })
            .collect()
    }

    /// `true` si la medida entera es un recuento, o SUM/MIN/MAX de una columna de enteros.
    fn whole_result(&self, expression: &str) -> bool {
        let e = expression.trim();
        let Some((function, args)) = e.split_once('(') else { return false };
        // el parentesis de la primera funcion tiene que cerrar al final: `COUNT(..) / 2` no es un recuento
        let mut depth = 1;
        if !args.char_indices().all(|(i, c)| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            depth > 0 || i + 1 == args.len()
        }) || depth != 0
        {
            return false;
        }
        let function = function.trim().to_ascii_uppercase();
        if ["COUNT", "COUNTA", "COUNTAX", "COUNTBLANK", "COUNTROWS", "COUNTX", "DISTINCTCOUNT", "DISTINCTCOUNTNOBLANK"].contains(&function.as_str()) {
            return true;
        }
        let Some((table, column)) = args[..args.len() - 1].trim().strip_suffix(']').and_then(|a| a.split_once('[')) else { return false };
        let table = table.trim().trim_matches('\'');
        ["SUM", "MIN", "MAX"].contains(&function.as_str())
            && self.model.tables.iter().filter(|t| t.name.eq_ignore_ascii_case(table)).any(|t| t.cols.iter().any(|(n, v)| n.eq_ignore_ascii_case(column) && self.export_col_dtype(&t.name, n, v) == "int64"))
    }

    fn pbix_options(&self, pj: &Json, diagnostics: &mut Vec<Json>) -> WriteOptions {
        let mut o = WriteOptions::default();
        for (table, partition) in pj["meta"]["storage"].as_object().into_iter().flatten() {
            let mode = match partition["mode"].as_str().unwrap_or("").to_ascii_lowercase().as_str() {
                "directquery" => 1,
                "dual" => 4,
                "directlake" => 5,
                _ => continue,
            };
            o.partition_modes.insert(table.clone(), mode);
        }
        for (name, m) in pj["measures"].as_object().into_iter().flatten() {
            let mm = &pj["meta"]["measures"][name];
            o.measures.push(MeasureDef {
                table: m["home"].as_str().unwrap_or("").to_string(),
                name: name.clone(),
                expression: m["expression"].as_str().unwrap_or("").to_string(),
                format: mm["fmt"]["s"].as_str().map(String::from),
                // sin tipo ni formato, un recuento o el MAX de un entero quedaria como decimal («2.024,00»)
                data_type: mm["nativeDataType"].as_i64().or_else(|| (mm["fmt"]["s"].is_null() && self.whole_result(m["expression"].as_str().unwrap_or(""))).then_some(6)),
                description: mm["desc"].as_str().map(String::from),
                hidden: mm["hidden"] == true,
                folder: mm["folder"].as_str().map(String::from),
            });
        }
        for r in pj["relationships"].as_array().into_iter().flatten() {
            let rel = RelDef {
                from_table: r["from"][0].as_str().unwrap_or("").to_string(),
                from_column: r["from"][1].as_str().unwrap_or("").to_string(),
                to_table: r["to"][0].as_str().unwrap_or("").to_string(),
                to_column: r["to"][1].as_str().unwrap_or("").to_string(),
                active: r["active"] != false,
                both: r["both"] == true,
            };
            let key = format!("{}[{}]>{}[{}]", rel.from_table, rel.from_column, rel.to_table, rel.to_column);
            match pj["meta"]["rels"][&key]["card"].as_str() {
                Some("many-many") => {
                    let reason = if rel.both { "cardinalidad muchos a muchos con filtro bidireccional" } else { "cardinalidad muchos a muchos" };
                    diagnostics.push(relationship_warning(&rel, reason));
                    continue;
                }
                Some("one-one") => {
                    o.one_to_one.insert(o.relationships.len());
                }
                _ => {}
            }
            o.relationships.push(rel);
        }
        for a in pj["meta"]["nativeAnnotations"].as_array().into_iter().flatten() {
            // las anotaciones propias las escribe el guardado; una copia antigua en el proyecto no se reinserta
            if a[3].as_str().is_some_and(|name| name.starts_with("OpenBI.")) {
                continue;
            }
            if a[3] == "Format" {
                let current = match a[0].as_u64() {
                    Some(4) => &pj["meta"]["cols"][format!("{}[{}]", a[1].as_str().unwrap_or(""), a[2].as_str().unwrap_or(""))]["fmt"]["s"],
                    Some(8) => &pj["meta"]["measures"][a[2].as_str().unwrap_or("")]["fmt"]["s"],
                    _ => &Json::Null,
                };
                if a.get(5).is_some_and(|original| original != current) {
                    continue;
                }
            }
            let text = |i: usize| a[i].as_str().unwrap_or("").to_string();
            o.object_annotations.push(model_read::ObjectAnnotation { object_type: a[0].as_i64().unwrap_or(0), table: text(1), object: text(2), name: text(3), value: text(4) });
        }
        if let Some(cols) = pj["meta"]["cols"].as_object() {
            for (k, v) in cols {
                if let (Some(f), Some((t, c))) = (v["fmt"]["s"].as_str(), k.strip_suffix(']').and_then(|k| k.split_once('['))) {
                    o.column_formats.insert((t.to_string(), c.to_string()), f.to_string());
                }
            }
        }
        for q in pj["queries"].as_array().into_iter().flatten() {
            if q["noload"] != true {
                if let (Some(n), Some(m)) = (q["name"].as_str(), q["m"].as_str()) {
                    o.m_expressions.insert(n.to_string(), m.to_string());
                }
            }
        }
        o
    }

    /// Huella de la estructura del modelo (tablas, columnas, medidas, relaciones, consultas; sin filas ni informe).
    pub(crate) fn model_fingerprint(&mut self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let rows: Vec<usize> = self.model.tables.iter().map(|t| t.rows()).collect();
        let mut pj = self.export_project_json();
        rows.hash(&mut h);
        for k in ["report", "reports_extra", "load", "name", "dax_queries"] {
            if let Some(o) = pj.as_object_mut() {
                o.remove(k);
            }
        }
        pj.to_string().hash(&mut h);
        h.finish()
    }

    /// Detiene el guardado como `.pbix`/`.pbit` si el modelo tiene objetos que se perderian (R103).
    pub(crate) fn check_unsaved(&self, pbix: bool) -> Result<(), E> {
        let mut lost: Vec<String> = self.meta["lost"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        if pbix {
            if !self.model.calc_groups.is_empty() {
                lost.push("grupos de cálculo".into());
            }
            // un KPI que solo se conoce por su grafico (sin la definicion) no se puede escribir
            let measures = &self.meta["measures"];
            if self.meta["kpiStatus"].as_object().is_some_and(|k| k.values().any(|v| measures[v["measure"].as_str().unwrap_or("")]["extra"]["kpi"].is_null())) {
                lost.push("KPI".into());
            }
        }
        // Desktop no abre un archivo con miembros en un rol (R109): se asignan en el servicio
        let has_members = |r: &Json| [&r["tmsl"]["members"], &r["tmsl"]["extra"]["members"]["json"]].iter().any(|m| m.as_array().is_some_and(|m| !m.is_empty()));
        if self.meta["roles"].as_array().is_some_and(|r| r.iter().any(has_members)) {
            lost.push("miembros de roles de seguridad (la aplicación de escritorio de referencia no abre un archivo que los contenga; se asignan en el servicio)".into());
        }
        lost.sort();
        lost.dedup();
        if lost.is_empty() {
            return Ok(());
        }
        let format = if pbix { ".pbix" } else { ".pbit" };
        Err((422, format!("No se guardó el {format}: se perderían del modelo {}. Binam Data aún no puede escribirlos en este formato; guarda como proyecto de Binam Data o conserva el archivo original.", lost.join(", "))))
    }

    /// Escribe el proyecto actual como `.pbix` (modelo con datos + informe). Solo en servidor local; no sobrescribe sin `replace`.
    pub fn export_pbix(&mut self, path: &str, replace: bool, description: &str) -> Result<Json, E> {
        self.export_pbix_checked(path, replace, description, None)
    }

    pub(crate) fn export_pbix_checked(&mut self, path: &str, replace: bool, description: &str, confirmed: Option<&dyn Fn() -> bool>) -> Result<Json, E> {
        if !self.local {
            return Err((403, "Guardar como .pbix solo está permitido en un servidor local (loopback)".into()));
        }
        let path = path.trim();
        if path.is_empty() || path.starts_with('-') {
            return Err((400, "ruta de destino no válida".into()));
        }
        if !path.to_ascii_lowercase().ends_with(".pbix") {
            return Err((400, "el archivo debe tener la extensión .pbix".into()));
        }
        if confirmed.is_none() && !super::trust::write_allowed(path) {
            return Err((403, "Binam Data solo guarda en carpetas elegidas en el cuadro de diálogo de guardado".into()));
        }
        if Path::new(path).exists() && !replace {
            return Err((409, format!("{path} ya existe; no se sobrescribe")));
        }
        self.check_unsaved(true)?;
        let cells: usize = self.model.tables.iter().map(|t| t.rows().saturating_mul(t.cols.len())).fold(0, usize::saturating_add);
        if cells > MAX_CELLS {
            return Err((413, "el modelo tiene demasiadas celdas para guardarlo como .pbix".into()));
        }
        let stamp = crate::pbip::temp_stamp();
        let tmp_pbit = std::env::temp_dir().join(format!("binam_pbix_{}_{}.pbit", std::process::id(), stamp));
        let protegido = self.proteccion.is_some();
        let pbit_path = if protegido { "-".to_string() } else { tmp_pbit.to_string_lossy().into_owned() };
        // el DataModel de un .pbix no lleva jerarquias (Desktop 2.160 las rechaza sin su almacenamiento, notes/57): los niveles del informe
        // se escriben como columnas; `BINAM_PBIX_KEEP_HIERARCHIES=1` conserva los niveles (solo para medir)
        let flatten = std::env::var_os("BINAM_PBIX_KEEP_HIERARCHIES").is_none();
        if flatten {
            if !self.meta.is_object() {
                self.meta = json!({});
            }
            self.meta["pbixFlatten"] = json!(true);
        }
        // una medida sin cadena de formato cuyo nombre lleva «%» se muestra como porcentaje: se exporta con ese formato.
        // Las importadas (con tipo nativo) no: Desktop las muestra como número («0.93») y así deben volver (R120)
        let measures_before = self.meta.get("measures").cloned();
        let percent: Vec<String> = self.export_project_json()["measures"].as_object().into_iter().flatten()
            .map(|(name, _)| name.clone())
            .filter(|name| {
                let mm = &self.meta["measures"][name.as_str()];
                name.contains('%') && mm["fmt"].is_null() && mm["nativeDataType"].is_null()
            })
            .collect();
        for name in &percent {
            if !self.meta.is_object() {
                self.meta = json!({});
            }
            self.meta["measures"][name.as_str()]["fmt"] = json!({ "s": PERCENT_FORMAT });
        }
        let r = self.export_pbit_unchecked(&pbit_path, true, description);
        if flatten {
            if let Some(m) = self.meta.as_object_mut() {
                m.remove("pbixFlatten");
            }
        }
        let pbit_diags = r.as_ref().ok().and_then(|x| x["diagnostics"].as_array().cloned()).unwrap_or_default();
        let pbit = r.and_then(|r| {
            if !protegido {
                return std::fs::read(&tmp_pbit).map_err(|e| (500, format!("no se pudo leer la plantilla intermedia: {e}")));
            }
            let hex = r["pbit_hex"].as_str().ok_or((500, "el convertidor no devolvió la plantilla intermedia".to_string()))?;
            (0..hex.len() / 2).map(|i| hex.get(2 * i..2 * i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()))
                .collect::<Option<Vec<u8>>>().ok_or((500, "plantilla intermedia ilegible".to_string()))
        });
        let _ = std::fs::remove_file(&tmp_pbit);
        let pj = self.export_project_json();
        if !percent.is_empty() {
            match (measures_before, self.meta.as_object_mut()) {
                (Some(before), Some(m)) => {
                    m.insert("measures".into(), before);
                }
                (None, Some(m)) => {
                    m.remove("measures");
                }
                _ => {}
            }
        }
        let pbit = pbit?;
        let tables = self.pbix_tables();
        let mut diags: Vec<Json> = pbit_diags.iter().filter(|d| matches!(d["severity"].as_str(), Some("warning" | "error"))).cloned().collect();
        let mut opts = self.pbix_options(&pj, &mut diags);
        // El modelo completo (relaciones, jerarquias, roles, grupos de calculo, formulas DAX de calculos...) viaja en una anotacion estandar del
        // modelo: Desktop las conserva sin interpretarlas y Binam Data las usa para abrir el archivo con el mismo modelo.
        let schema = pbi_formats::pbix_write::schema_of_pbit(&pbit).map_err(|e| (500, format!("la plantilla intermedia no trae el esquema del modelo: {e}")))?;
        let schema_json: Json = serde_json::from_str(&schema)
            .map_err(|e| (500, format!("el esquema de la plantilla intermedia no es JSON válido: {e}")))?;
        opts.functions = schema_json["model"]["functions"].as_array().cloned().unwrap_or_default();
        opts.function_compatibility = schema_json["compatibilityLevel"].as_i64();
        for function in &opts.functions {
            let omitted: Vec<_> = ["annotations", "extendedProperties", "changedProperties"]
                .into_iter().filter(|key| function[*key].as_array().is_some_and(|items| !items.is_empty())).collect();
            if !omitted.is_empty() {
                let name = function["name"].as_str().unwrap_or_default();
                diags.push(json!({
                    "severity": "warning",
                    "code": "OBP505",
                    "message": format!("La función {name} conserva {} en OpenBI.Schema; estos metadatos no se escriben en el DataModel.", omitted.join(", "))
                }));
            }
        }
        opts.source_query_culture = pj["meta"]["sourceQueryCulture"].as_str().map(String::from);
        opts.culture = schema_json["model"]["culture"].as_str().or_else(|| pj["meta"]["culture"].as_str()).map(String::from);
        opts.annotations.push((SCHEMA_ANNOTATION.to_string(), schema));
        // Desktop da formato "0" a las columnas enteras que importa
        for t in &tables {
            for c in t.columns.iter().filter(|c| c.data_type == 6) {
                opts.column_formats.entry((t.name.clone(), c.name.clone())).or_insert_with(|| "0".into());
            }
        }
        // tipos de columna explicitos de Binam Data (porcentaje, hora, zona horaria, fecha y hora...): el DataModel solo guarda el tipo TOM
        let types: serde_json::Map<String, Json> = self
            .model
            .tables
            .iter()
            .flat_map(|t| t.cols.iter().map(move |(n, v)| (t, n, v)))
            .map(|(t, n, v)| (format!("{}[{}]", t.name, n), json!(self.export_col_dtype(&t.name, n, v))))
            .collect();
        opts.annotations.push((COLTYPES_ANNOTATION.to_string(), Json::Object(types).to_string()));
        let sensitive: serde_json::Map<String, Json> = pj["meta"]["cols"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, col)| !col["sensitive"].is_null())
            .map(|(key, col)| (key.clone(), col["sensitive"].clone()))
            .collect();
        if !sensitive.is_empty() {
            opts.annotations.push((SENSITIVE_ANNOTATION.to_string(), Json::Object(sensitive).to_string()));
        }
        let (dm, omitted) = model_write::write_datamodel_with_report(&tables, &opts).map_err(|e| (500, format!("no se pudo escribir el modelo: {e}")))?;
        if dm.len() > MAX_WRITTEN_DATAMODEL {
            return Err((413, "el DataModel supera 512 MiB".into()));
        }
        for rel in &omitted {
            diags.push(relationship_warning(&opts.relationships[rel.position], &rel.reason.to_string()));
        }
        let fp = self.model_fingerprint();
        let mut layout_parts = self.original_pbix.as_ref().map(|o| o.parts_for(&self.report, fp, true)).unwrap_or_default();
        super::dax_queries::replace_in(&mut layout_parts, &self.dax_queries);
        let connections = self.original_pbix.as_ref().and_then(|original| original.connections.as_deref());
        let zip = self.original_pbix.as_ref().map(|original| &original.zip);
        publish_with(path, replace, |file| {
            pbi_formats::pbix_write::write_pbix(&pbit, &dm, &layout_parts, connections, zip, file)
                .map_err(|e| (500, format!("no se pudo componer el .pbix: {e}")))?;
            if confirmed.is_some_and(|matches| !matches()) {
                return Err((409, "El informe o el archivo cambió desde la propuesta.".into()));
            }
            Ok(())
        })?;
        // visuales de Binam Data sin equivalente en Power BI (el informe del .pbix lo escribe el exportador de plantillas, notes/36)
        let skipped = pbit_diags.iter().filter(|d| d["code"] == "OBC301").count();
        if skipped > 0 {
            diags.push(json!({ "severity": "warning", "code": "OBP503", "message": format!("{skipped} visual(es) de Binam Data quedan fuera del .pbix porque el formato no ofrece un equivalente") }));
        }
        if pj["calcs"].as_array().map_or(false, |a| !a.is_empty()) {
            diags.push(json!({ "severity": "info", "code": "OBP502", "message": "las tablas y columnas calculadas se guardan como datos en el modelo del .pbix (Desktop rechaza fórmulas en tablas de datos) y su fórmula DAX viaja en la anotación OpenBI.Schema: Binam Data las vuelve a abrir como calculadas; se muestran como datos en la aplicación original" }));
        }
        Ok(json!({
            "ok": true,
            "pbix": path,
            "summary": { "tables": tables.len(), "rows": tables.iter().map(|t| t.rows()).sum::<usize>(), "measures": opts.measures.len(), "relationships": opts.relationships.len() - omitted.len() },
            "diagnostics": diags
        }))
    }

    /// Abre un `.pbix`: informe (por el lector de plantillas), modelo (anotacion `OpenBI.Schema` o reconstruido de los metadatos) y los datos
    /// guardados en el `DataModel`. Solo en servidor local.
    pub fn import_pbix(&mut self, path: &str) -> Result<Json, E> {
        self.import_pbix_checked(path, None)
    }

    /// Como `import_pbix`; `confirmed` = rutas externas que el usuario confirmo (ver `trust.rs`).
    pub fn import_pbix_checked(&mut self, path: &str, confirmed: Option<&[String]>) -> Result<Json, E> {
        if !self.local {
            return Err((403, "Abrir .pbix desde una ruta solo está permitido en un servidor local (loopback)".into()));
        }
        let path = path.trim();
        if path.is_empty() || path.starts_with('-') {
            return Err((400, "ruta no válida".into()));
        }
        let md = std::fs::metadata(path).map_err(|_| (404, format!("No existe la ruta: {path}")))?;
        if md.len() > MAX_PBIX_BYTES {
            return Err((413, "el .pbix es demasiado grande".into()));
        }
        let bytes = std::fs::read(path).map_err(|e| (500, format!("no se pudo leer {path}: {e}")))?;
        let dm = pbi_formats::pbix_write::datamodel_of_pbix(&bytes).map_err(|e| (422, e))?;
        let abf_bytes = xpress9::unpack(&dm).map_err(|e| {
            (422, format!("No se puede leer el modelo de este .pbix ({e}). No se pudo decodificar DataModel. Puede estar dañado, usar una variante no admitida o estar cifrado. En la aplicación de escritorio de referencia, usa Archivo > Guardar como > .pbip (o Archivo > Exportar > Plantilla de informe .pbit, sin datos), con otro nombre para no sobrescribir tu .pbix, y abre ese archivo en Binam Data."))
        })?;
        drop(dm);
        let abf = Abf::parse(&abf_bytes).map_err(|e| (422, format!("DataModel no válido: {e}")))?;
        let tables = pbi_formats::datamodel::read_tables_with_encoded_binary(&abf).map_err(|e| (422, format!("no se pudieron leer las tablas del DataModel: {e}")))?;
        let mut info = model_read::read_info(&abf).map_err(|e| (422, format!("metadatos del DataModel no válidos: {e}")))?;
        let stem = Path::new(path).file_stem().map_or("Informe".to_string(), |s| s.to_string_lossy().into_owned());
        // los .pbix anteriores al modelo V3 guardan el M solo en DataMashup (R74)
        let mut mashup_error = None;
        match pbi_formats::pbix_write::mashup_of_pbix(&bytes) {
            Ok(Some(q)) => info.attach_mashup(&q),
            Ok(None) => {}
            Err(e) => mashup_error = Some(format!("No se pudieron leer las consultas de Binam Queries de este .pbix ({e}). Los datos guardados se conservan, pero no se pueden actualizar.")),
        }
        // la anotacion solo vale si nadie cambio los metadatos despues de escribirla (R105)
        let fresh = info.annotation(model_read::FINGERPRINT_ANNOTATION) == Some(info.fingerprint.as_str());
        let stale = !fresh && info.annotation(SCHEMA_ANNOTATION).is_some();
        let (schema, from_annotation) = match info.annotation(SCHEMA_ANNOTATION).filter(|_| fresh) {
            Some(s) => (s.to_string(), true),
            None => (model_read::synth_tmsl(&stem, &tables, &info), false),
        };
        let pbit = pbi_formats::pbix_write::to_pbit(&bytes, &schema).map_err(|e| (422, e))?;
        let (layout_parts, connections, zip) = pbi_formats::pbix_write::preservation_parts(&bytes).map_err(|e| (422, e))?;
        drop(bytes);
        let stamp = crate::pbip::temp_stamp();
        let tmp = std::env::temp_dir().join(format!("binam_open_pbix_{}_{}.pbit", std::process::id(), stamp));
        std::fs::write(&tmp, &pbit).map_err(|e| (500, format!("no se pudo escribir la plantilla intermedia: {e}")))?;
        // Abrir NO ejecuta consultas M: se importan metadatos (modelo, consultas, medidas, calculos) y la instantanea guardada en el DataModel;
        // los datos solo se vuelven a calcular cuando el usuario pide actualizar (/api/refresh). Un .pbix ajeno no ejecuta nada al abrirse.
        let conv = run_import_model(&tmp.to_string_lossy());
        let _ = std::fs::remove_file(&tmp);
        let conv = conv?;
        // las consultas del .pbix no se ejecutan al abrir, pero lo harian al actualizar: mismo aviso que un .pbip (trust.rs)
        // abrir no lee nada de fuera: el permiso se pide al actualizar
        let root = super::trust::project_root(Path::new(path));
        let pending = super::trust::pending(&super::pbip::queries_of(&conv["project"]), path, &root, confirmed);
        self.open_project(&conv["project"]).map_err(|e| (422, e))?;
        if pending.is_some() {
            self.pending_reads = Some((path.to_string(), root));
        }
        let parts = conv["partitions"].as_array().cloned().unwrap_or_default();
        if !info.lost.is_empty() {
            let mut lost = self.meta["lost"].as_array().cloned().unwrap_or_default();
            lost.extend(info.lost.iter().map(|x| json!(x)));
            self.meta["lost"] = Json::Array(lost);
        }
        let proj_tables: Vec<String> = conv["project"]["tables"].as_object().map_or(vec![], |o| o.keys().cloned().collect());
        // contrato DirectQuery (T1): `meta.storage[tabla] = {mode, source}` (el convertidor ya lo emite; esto lo respalda)
        {
            let mut storage = self.meta["storage"].as_object().cloned().unwrap_or_default();
            let mut changed = false;
            for t in &proj_tables {
                if storage.contains_key(t) {
                    continue;
                }
                let mine: Vec<&Json> = parts.iter().filter(|p| p["table"] == t.as_str()).collect();
                if let Some(m) = mine.iter().filter_map(|p| p["mode"].as_str()).find(|m| m.eq_ignore_ascii_case("directquery") || m.eq_ignore_ascii_case("dual")) {
                    let mut e = serde_json::Map::new();
                    e.insert("mode".into(), json!(m));
                    if let Some(src) = mine.iter().find_map(|p| p["m"].as_str()) {
                        e.insert("source".into(), json!(src));
                    }
                    storage.insert(t.clone(), Json::Object(e));
                    changed = true;
                }
            }
            if changed {
                self.meta["storage"] = Json::Object(storage);
            }
        }
        self.load = Default::default();
        self.project_serial += 1;
        for t in &proj_tables {
            let mine: Vec<&Json> = parts.iter().filter(|p| p["table"] == t.as_str()).collect();
            let kind = |p: &&Json| p["kind"].as_str().unwrap_or("m").to_string();
            let pmode = |p: &&Json| p["mode"].as_str().unwrap_or("import").to_string();
            let remote = |p: &&Json| !matches!(kind(p).as_str(), "m" | "calculated" | "calculationGroup") || pmode(p).eq_ignore_ascii_case("directquery");
            let st = if !mine.is_empty() && mine.iter().all(remote) {
                if mine.iter().all(|p| pmode(p).eq_ignore_ascii_case("directquery")) {
                    json!({ "status": "directquery", "message": "Tabla DirectQuery: Binam Data aún no consulta en vivo" })
                } else {
                    json!({ "status": "skipped", "message": format!("origen remoto, DirectQuery o de tipo «{}»: tabla vacía", kind(&mine[0])) })
                }
            } else if mine.iter().any(|p| kind(p) == "calculationGroup") {
                json!({ "status": "skipped", "message": "grupo de cálculo: sus elementos son las filas" })
            } else {
                json!({ "status": "error", "message": "sin datos guardados en el .pbix; actualiza para cargarlos" })
            };
            self.load.insert(t.clone(), st);
        }
        let mut r = json!({
            "external_pending": pending.map(|p| p["external_paths"].clone()),
            "ok": true, "name": self.name, "summary": conv["summary"], "diagnostics": conv["diagnostics"],
            "warnings": conv["diagnostics"].as_array().map_or(vec![], |a| a.iter().filter(|d| matches!(d["severity"].as_str(), Some("warning" | "error"))).map(|d| json!(format!("[{}] {}", d["code"].as_str().unwrap_or("?"), d["message"].as_str().unwrap_or("")))).collect())
        });

        // los datos guardados en el .pbix mandan sobre los que producen las consultas M (Desktop tambien muestra lo guardado hasta actualizar)
        let mut warnings: Vec<String> = mashup_error.into_iter().collect();
        let mut binary = 0usize;
        let saved_types: Json = info.annotation(COLTYPES_ANNOTATION).and_then(|s| serde_json::from_str(s).ok()).unwrap_or(Json::Null);
        for t in &tables {
            let mut dtypes = vec![];
            let mut cols: Vec<(String, Vec<Value>)> = t
                .columns
                .iter()
                .map(|c| {
                    if c.data_type == 17 {
                        binary += c.values.iter().filter(|v| matches!(v, DV::Str(_))).count();
                    }
                    // tipo explicito guardado (anotacion) o ya presente en el proyecto: se conserva si es compatible con el tipo TOM; si no, se infiere
                    let key = format!("{}[{}]", t.name, c.name);
                    let explicit = saved_types[&key]
                        .as_str()
                        .map(String::from)
                        .or_else(|| self.meta["cols"].as_object().and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key)).and_then(|(_, v)| v["dtype"].as_str().map(String::from))))
                        .and_then(|s| crate::infer::ColType::from_id(&s))
                        .filter(|ct| tom_type(ct.id()) == c.data_type && !(*ct == crate::infer::ColType::Date && col_type(c) == crate::infer::ColType::DateTime));
                    dtypes.push((c.name.clone(), explicit.unwrap_or_else(|| col_type(c))));
                    (c.name.clone(), c.values.iter().map(from_dm).collect())
                })
                .collect();
            cols.iter_mut().for_each(|c| dax_eval::share_text(&mut c.1));
            let rows = cols.first().map_or(0, |c| c.1.len());
            match self.model.tables.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&t.name)) {
                Some(x) => x.cols = cols,
                None => self.model.tables.push(dax_eval::Table { name: t.name.clone(), cols }),
            }
            self.set_dtypes(&t.name, &dtypes);
            for c in t.columns.iter().filter(|c| c.data_type == 17) {
                if let Some(o) = self.meta["cols"][format!("{}[{}]", t.name, c.name)].as_object_mut() {
                    o.insert("binary".into(), json!(true));
                }
            }
            // una tabla DirectQuery no se materializa: la instantanea (0 filas) no pisa su estado
            if !self.load.get(&t.name).is_some_and(|x| x["status"] == "directquery") {
                self.load.insert(t.name.clone(), json!({ "status": "ok", "rows": rows }));
            }
        }
        self.model.invalidate();
        self.name = stem;
        if binary > 0 {
            warnings.push(format!("{binary} valor(es) binario(s) se cargan como texto base64 (Binam Data no tiene tipo binario; al guardar de nuevo como .pbix vuelven a ser binarios)"));
        }
        if stale {
            warnings.push("El modelo se cambió con otra aplicación (o lo guardó una versión anterior de Binam Data): se leen los metadatos del .pbix y se descarta la copia que guardó Binam Data".into());
        } else if !from_annotation {
            warnings.push("El .pbix no trae el modelo completo de Binam Data: se reconstruyeron tablas, medidas, relaciones, consultas M, parámetros, columnas y tablas calculadas (con su fórmula), jerarquías y roles desde los metadatos; los ajustes propios de Binam Data no existen en este archivo".into());
        }
        warnings.extend(r["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).map(String::from));
        for (t, st) in &self.load {
            match st["status"].as_str() {
                Some("error") => warnings.push(format!("Datos no cargados en {t}: {}", st["message"].as_str().unwrap_or(""))),
                Some("skipped") | Some("directquery") => warnings.push(format!("{t}: {}", st["message"].as_str().unwrap_or("omitida"))),
                _ => {}
            }
        }
        if let Some(c) = &info.source_query_culture { self.meta["sourceQueryCulture"] = json!(c); }
        for measure in &info.measures {
            if let Some(data_type @ (2 | 6 | 8 | 9 | 10 | 11)) = measure.data_type {
                self.meta["measures"][&measure.name]["nativeDataType"] = json!(data_type);
            }
        }
        if !from_annotation {
            if let Some((_, bytes)) = layout_parts.iter().find(|(name, _)| name == "DiagramState") {
                import_diagram(&mut self.meta, bytes, &info.diagram_tables);
            }
            for (name, graphic) in &info.kpi_graphics {
                self.meta["kpiStatus"][format!("_{name} Status")] = json!({"measure":name, "graphic":graphic});
            }
        }
        if !info.object_annotations.is_empty() {
            self.meta["nativeAnnotations"] = info.object_annotations.iter().map(|a| {
                let mut annotation = vec![json!(a.object_type), json!(a.table), json!(a.object), json!(a.name), json!(a.value)];
                if a.name == "Format" {
                    let format = match a.object_type {
                        4 => &self.meta["cols"][format!("{}[{}]", a.table, a.object)]["fmt"]["s"],
                        8 => &self.meta["measures"][&a.object]["fmt"]["s"],
                        _ => &Json::Null,
                    };
                    annotation.push(format.clone());
                }
                annotation
            }).collect();
        }
        let sensitive: serde_json::Map<String, Json> = info.annotation(SENSITIVE_ANNOTATION).and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
        for (key, mark) in sensitive {
            self.meta["cols"][key]["sensitive"] = mark;
        }
        r["warnings"] = json!(warnings);
        r["load"] = json!(self.load);
        r["model"] = self.model_json();
        r["name"] = json!(self.name);
        self.dax_queries = super::dax_queries::from_parts(&layout_parts);
        if !layout_parts.is_empty() || connections.is_some() {
            self.original_pbix = Some(OriginalPackage { report: self.report.clone(), layout_parts, connections, zip, model_fp: self.model_fingerprint() });
        }
        Ok(r)
    }
}

/// `binam-data-convert import-model <ruta>` sin shell: 60 s y 64 MiB de salida como maximo (como en pbip.rs).
fn run_import_model(path: &str) -> Result<Json, E> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    const MAX_OUT: u64 = 64 << 20;
    let exe = super::pbip::find_convert().map_err(|e| (501, e))?;
    let mut cmd = Command::new(&exe);
    cmd.args(["import-model", path]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| (500, format!("No se pudo ejecutar el convertidor {}: {e}", exe.display())))?;
    let mut out = child.stdout.take().ok_or((500, "sin salida del convertidor".to_string()))?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut out).take(MAX_OUT + 1).read_to_end(&mut buf);
        buf
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() > std::time::Duration::from_secs(60) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err((504, "El convertidor superó el tiempo máximo (60 s)".into()));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(e) => return Err((500, format!("convertidor: {e}"))),
        }
    };
    let buf = reader.join().unwrap_or_default();
    if buf.len() as u64 > MAX_OUT {
        return Err((413, "La salida del convertidor supera 64 MiB".into()));
    }
    let j: Option<Json> = serde_json::from_slice(&buf).ok();
    match (status.success(), j) {
        (true, Some(j)) if j["ok"] == true => Ok(j),
        (_, Some(j)) => Err((422, format!("No se pudo abrir el .pbix: {}", j["error"].as_str().or(j["error"]["message"].as_str()).unwrap_or("respuesta no válida")))),
        _ => Err((422, "el convertidor no pudo leer la plantilla del .pbix".into())),
    }
}

const MAX_PBIX_BYTES: u64 = 2 << 30;

/// El porcentaje que la interfaz dibuja para una medida sin formato: un decimal y «%».
const PERCENT_FORMAT: &str = "0.0 %;-0.0 %;0.0 %";

/// Reemplaza `path` entero o no lo toca (lo usa la ventana en «Guardar como»).
pub fn guardar_atomico(path: &Path, bytes: &[u8]) -> Result<(), String> {
    publish_with(&path.to_string_lossy(), true, |f| std::io::Write::write_all(f, bytes).map_err(|e| (500, e.to_string()))).map_err(|(_, e)| e)
}

/// Publica `bytes` en `path` sin carrera: temporal exclusivo (`create_new`, nombre unico, misma carpeta, nunca sigue enlaces) y
/// publicacion sin reemplazo por defecto (enlace duro: falla si el destino existe, tambien si aparece tras la comprobacion previa).
/// Con `replace` se usa `rename` (reemplaza el destino; si es un enlace simbolico se sustituye el enlace, no su destino).
#[cfg(test)]
fn publish_file(path: &str, bytes: &[u8], replace: bool) -> Result<(), E> {
    use std::io::Write;
    publish_with(path, replace, |file| file.write_all(bytes).map_err(|e| (500, format!("no se pudo escribir {path}: {e}"))))
}

pub(crate) fn publish_with(path: &str, replace: bool, write: impl FnOnce(&mut std::fs::File) -> Result<(), E>) -> Result<(), E> {
    let dest = Path::new(path);
    let dir = match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let stem = dest.file_name().map_or("pbix".to_string(), |s| s.to_string_lossy().into_owned());
    let fail = |e: std::io::Error| (500u16, format!("no se pudo escribir {path}: {e}"));
    let mut tmp = None;
    for n in 0..64u32 {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let cand = dir.join(format!(".{stem}.{}.{stamp}.{n}.binam-tmp", std::process::id()));
        match std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&cand) {
            Ok(f) => {
                tmp = Some((cand, f));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(fail(e)),
        }
    }
    let (tmp_path, mut f) = tmp.ok_or_else(|| (500u16, format!("no se pudo crear un temporal exclusivo junto a {path}")))?;
    let written = write(&mut f).and_then(|_| f.sync_all().map_err(fail));
    drop(f);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    let res = if replace {
        std::fs::rename(&tmp_path, dest).map_err(fail)
    } else {
        match std::fs::hard_link(&tmp_path, dest) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err((409u16, format!("{path} ya existe; no se sobrescribe"))),
            // sistema de archivos sin enlaces duros: creacion exclusiva del destino y copia (si falla se retira lo escrito)
            Err(_) => match std::fs::OpenOptions::new().write(true).create_new(true).open(dest) {
                Ok(mut d) => {
                    let r = std::fs::File::open(&tmp_path)
                        .and_then(|mut src| std::io::copy(&mut src, &mut d))
                        .and_then(|_| d.sync_all());
                    drop(d);
                    if r.is_err() {
                        let _ = std::fs::remove_file(dest);
                    }
                    r.map_err(fail)
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err((409u16, format!("{path} ya existe; no se sobrescribe"))),
                Err(e) => Err(fail(e)),
            },
        }
    };
    if !(replace && res.is_ok()) {
        let _ = std::fs::remove_file(&tmp_path);
    }
    res
}

fn from_dm(v: &DV) -> Value {
    match v {
        DV::Null => Value::Blank,
        DV::Binary(b) => Value::Str(pbi_formats::datamodel::vertipaq_write::base64(b).into()),
        DV::Int(i) => Value::Num(*i as f64),
        DV::Float(f) => Value::Num(*f),
        DV::Str(s) => Value::Str(s.clone().into()),
        DV::Bool(b) => Value::Bool(*b),
        DV::Date(d) => Value::Date(((*d - 25_569.0) * 86_400.0).round() as i64),
        DV::Currency(c) => Value::Num(*c as f64 / 10_000.0),
    }
}

fn col_type(c: &ColumnData) -> crate::infer::ColType {
    use crate::infer::ColType as T;
    match c.data_type {
        6 => T::Int64,
        10 => T::Currency,
        11 => T::Bool,
        9 => {
            if c.values.iter().any(|v| matches!(v, DV::Date(d) if d.fract().abs() > 1e-9)) {
                T::DateTime
            } else {
                T::Date
            }
        }
        8 => T::Decimal,
        _ => T::Text,
    }
}

#[cfg(test)]
mod tests {
    use super::publish_file;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("binam_pub_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn publicar_no_reemplaza_aunque_aparezca_tras_la_comprobacion() {
        // simula la carrera: el destino ya existe cuando se publica (la comprobacion previa con exists() no lo vio)
        let d = dir("race");
        let dest = d.join("a.pbix");
        std::fs::write(&dest, b"ajeno").unwrap();
        let e = publish_file(&dest.to_string_lossy(), b"nuevo", false).unwrap_err();
        assert_eq!(e.0, 409);
        assert_eq!(std::fs::read(&dest).unwrap(), b"ajeno");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "sin temporales sobrantes");
        publish_file(&dest.to_string_lossy(), b"nuevo", true).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"nuevo");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let fresh = d.join("b.pbix");
        publish_file(&fresh.to_string_lossy(), b"x", false).unwrap();
        assert_eq!(std::fs::read(&fresh).unwrap(), b"x");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
    }

    #[test]
    fn el_temporal_antiguo_de_nombre_fijo_no_se_toca() {
        // antes: `<ruta>.binam-tmp` se truncaba/seguia; ahora el temporal es exclusivo y de nombre unico
        let d = dir("fixed");
        let dest = d.join("c.pbix");
        let old = d.join("c.pbix.binam-tmp");
        std::fs::write(&old, b"no tocar").unwrap();
        publish_file(&dest.to_string_lossy(), b"datos", false).unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), b"no tocar");
        assert_eq!(std::fs::read(&dest).unwrap(), b"datos");
    }
}

#[cfg(test)]
mod guardado_interrumpido {
    #[test]
    fn un_fallo_a_media_escritura_no_toca_el_archivo_ni_deja_temporales() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("binam-medias-{}", crate::pbip::temp_stamp()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("informe.binam");
        std::fs::write(&ruta, b"anterior").unwrap();
        let r = super::publish_with(&ruta.to_string_lossy(), true, |f| {
            f.write_all(b"a med").unwrap();
            Err((500, "disco lleno".into()))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read(&ruta).unwrap(), b"anterior");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
