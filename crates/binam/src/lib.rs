//! Binam Data application logic: a request handler over a DAX model + report. `main.rs` only wires it to HTTP.

use dax_eval::{json_value, looks_like_date, value_json, Ctx, Model, Query, Value};
use serde_json::{json, Value as Json};

// Cargar tablas grandes hace millones de reservas pequeñas y el asignador de Windows es lento con ellas.
// Vale para todos los programas que usan esta biblioteca (servidor, escritorio y MCP).
#[global_allocator]
static ASIGNADOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// mimalloc se guarda la memoria liberada; tras una carga grande se la devolvemos a Windows.
fn devolver_memoria() {
    // SAFETY: mi_collect no tiene requisitos: recorre el montón del hilo y libera las páginas vacías.
    unsafe { libmimalloc_sys::mi_collect(true) }
}


pub mod compartir;
pub mod compartir_carpeta;
mod compartir_cifrado;
pub mod proteccion;
mod compartir_ui;
pub mod errores;
pub mod infer;
pub mod mcp;
mod calc_dependencies;
mod odbc_api;
mod pbip;
pub use pbix::guardar_atomico;
pub(crate) mod pbix;
mod pq_api;
mod pq_cleanup;
mod edicion;
mod serve;
mod showas;
mod dq;
mod limites;
mod sitio;
mod github;
pub use serve::{serve, serve_desktop, Handle};
pub mod trust;
mod network;
#[cfg(windows)]
mod maps;
mod customvisual;
mod sample_en;
mod scripting;
mod sensitive;
mod ai;
mod ai_actions;
mod ai_proposals;
mod ai_tools;
#[cfg(windows)]
mod ai_disconnect;
#[cfg(windows)]
mod network_credentials;
#[cfg(windows)]
pub use network_credentials::forget_all as forget_credentials;
pub use trust::{grant_write, require_write_grants};

const INDEX: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const CHARTS_JS: &str = include_str!("../web/charts.js");
const VIZ_JS: &str = include_str!("../web/viz.js");
const GEO_JS: &str = include_str!("../web/geo.js");
const MAPS_JS: &str = include_str!("../web/maps.js");
const DAX_JS: &str = include_str!("../web/dax.js");
const DAXCAT_JS: &str = include_str!("../web/daxcat.js");
const SUGGEST_JS: &str = include_str!("../web/suggest.js");
const MODEL_JS: &str = include_str!("../web/model.js");
const PQ_JS: &str = concat!("\"use strict\";\nconst PQ_CLEAN_TEMPLATES = ", include_str!("../web/pq-cleanup.json"), ";\n", include_str!("../web/pq.js"));
const M5_JS: &str = include_str!("../web/m5.js");
const INTERACT_JS: &str = include_str!("../web/interact.js");
const CHROME_JS: &str = include_str!("../web/chrome.js");
const EXPORT_JS: &str = include_str!("../web/export.js");
const SHELL_JS: &str = include_str!("../web/shell.js");
const QUICKMEASURE_JS: &str = include_str!("../web/quickmeasure.js");
const GETDATA_JS: &str = include_str!("../web/getdata.js");
const FORMATS_JS: &str = include_str!("../web/formats.js");
const HIER_JS: &str = include_str!("../web/hier.js");
const ROLES_JS: &str = include_str!("../web/roles.js");
const PARAMS_JS: &str = include_str!("../web/params.js");
const CALCGROUP_JS: &str = include_str!("../web/calcgroup.js");
const VCALC_JS: &str = include_str!("../web/vcalc.js");
const ELEMENTS_JS: &str = include_str!("../web/elements.js");
const SPARK_JS: &str = include_str!("../web/spark.js");
const RIBBON3_JS: &str = include_str!("../web/ribbon3.js");
const PAGEFMT_JS: &str = include_str!("../web/pagefmt.js");
const PBFILE_JS: &str = include_str!("../web/pbfile.js");
const TRUST_JS: &str = include_str!("../web/trust.js");
const SITIO_JS: &str = include_str!("../web/sitio.js");
const COMPARTIR_JS: &str = include_str!("../web/compartir.js");
const PROTECCION_JS: &str = include_str!("../web/proteccion.js");
const NETWORK_JS: &str = include_str!("../web/network.js");
const ACTUALIZAR_JS: &str = include_str!("../web/actualizar.js");
const OPTIONS_SCRIPT_JS: &str = include_str!("../web/options_script.js");
const SCRIPT_CONFIRM_JS: &str = include_str!("../web/script_confirm.js");
const AI_JS: &str = include_str!("../web/ai.js");
const DQ_JS: &str = include_str!("../web/dq.js");
const FORMATS_EXTRA_JS: &str = include_str!("../web/formats_extra.js");
const START_JS: &str = include_str!("../web/start.js");
const ICONS_JS: &str = include_str!("../web/icons.js");
const ICONS_FLUENT_JS: &str = include_str!("../web/icons_fluent.js");
const FMTVAL_JS: &str = include_str!("../web/fmtval.js");
const META_JS: &str = include_str!("../web/meta.js");
const DATAPANE_JS: &str = include_str!("../web/datapane.js");
/// Data categories of a column (TMDL `dataCategory` ids) not measured against Desktop: see notes/18-metadatos-modelo.md.
const DATA_CATEGORIES: [&str; 13] = ["Address", "City", "Continent", "Country", "County", "StateOrProvince", "Place", "PostalCode", "Latitude", "Longitude", "WebUrl", "ImageUrl", "Barcode"];
fn data_categories(kind: &str) -> Vec<&'static str> {
    match kind {
        "number" => vec!["PostalCode", "Latitude", "Longitude"],
        "text" => DATA_CATEGORIES.iter().copied().filter(|c| !matches!(*c, "Latitude" | "Longitude")).collect(),
        _ => vec![],
    }
}
const STYLE: &str = include_str!("../web/style.css");
const PQ_CSS: &str = include_str!("../web/pq.css");
const LEGAL: &str = include_str!("../web/legal.html");
const SAMPLE: &str = include_str!("../samples/ventas.binam.json");

mod dax_queries;
mod vcalc;

pub mod actualizar;
mod programar;
pub mod tarea;
pub mod tareas;

pub struct App {
    /// Power Query (M) queries: name and M text, in refresh order
    pub queries: Vec<(String, String)>,
    /// editor-only data per query (lowercase name): `group`, `noload`
    pub qmeta: std::collections::BTreeMap<String, Json>,
    pub model: Model,
    pub report: Json,
    pub name: String,
    /// editor-only model data (layouts, relationship cardinality, column format/hidden/description, date table)
    pub meta: Json,
    /// calculated tables/columns as written (`{kind, table, name, expr}`): re-evaluated in order whenever data changes
    pub calcs: Vec<Json>,
    /// set by `serve` on loopback binds: only then local paths may be opened (import_pbip)
    pub local: bool,
    /// cambia cada vez que se abre otro proyecto: los permisos de credencial de la sesión no pasan de uno a otro
    pub project_serial: u64,
    /// idioma de la interfaz (lo dice el cliente al arrancar): nombres de lo nuevo e informe de ejemplo
    lang_en: bool,
    /// el informe de ejemplo del arranque sigue sin tocar: se puede volver a abrir en otro idioma
    pub startup_sample: bool,
    /// Fuentes ODBC cuya credencial guardada el usuario ha confirmado en este proyecto.
    pub(crate) odbc_confirmed: std::collections::HashSet<String>,
    /// Última carga: celdas con error (en blanco) por tabla, y consultas sin ninguna columna.
    load_errors: Vec<(String, usize)>,
    empty_queries: Vec<String>,
    /// `.pbix` abierto sin permiso para leer fuera de su carpeta: `(ruta, carpeta)`; mientras siga pendiente no se ejecuta M
    pending_reads: Option<(String, std::path::PathBuf)>,
    /// per-table load status of an imported PBIP project: `{status: ok|error|skipped, rows?, message?}`
    pub load: std::collections::BTreeMap<String, Json>,
    /// other PBIR reports of an imported PBIP (`[{folder, report}]`): not editable here, written again by "Guardar como PBIP"
    pub reports_extra: Json,
    original_pbix: Option<pbix::OriginalPackage>,
    /// pestañas de la vista de consultas DAX: `{tabs: [{name, text}], cur}` o `Null`
    pub dax_queries: Json,
    script_cache: pq_m::lib_script::ScriptCache,
    states: pq_cleanup::States,
    dq: dq::Runtime,
    /// eliminaciones de tabla o columna que aún se pueden deshacer
    borrados: Vec<edicion::Borrado>,
    /// (proyecto abierto, id de compartido) cuya carpeta aceptó el usuario en esta sesión
    compartido_autorizado: Option<(u64, String)>,
    compartido_protegido: Option<(std::path::PathBuf, compartir_carpeta::Proteccion)>,
    /// El informe abierto se guarda cifrado; solo queda en memoria y se olvida al abrir otro.
    proteccion: Option<std::sync::Arc<proteccion::Proteccion>>,
}

const SIN_SCRIPTS: &str = "Los scripts de R y Python no se ejecutan en un informe protegido: necesitan escribir los datos sin cifrar en disco.";
const NEEDS_READS: &str = "Falta permiso para leer archivos externos.";

/// Resultado de una tabla en [`App::refresh_report`].
#[derive(Debug, Clone)]
pub struct TableResult {
    pub name: String,
    pub rows: usize,
    pub error: Option<String>,
}

pub struct Resp {
    pub status: u16,
    pub ctype: &'static str,
    pub body: Vec<u8>,
}

fn ok(j: Json) -> Resp {
    Resp { status: 200, ctype: "application/json; charset=utf-8", body: j.to_string().into_bytes() }
}

fn fail(status: u16, msg: impl std::fmt::Display) -> Resp {
    let msg = msg.to_string();
    let mut payload = json!({ "error": msg });
    if let Some(code) = msg.split_whitespace().next().filter(|code| {
        *code == "DQ.Cancelled" || code.strip_prefix("DQ").is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()))
    }) {
        payload["code"] = json!(code);
        payload["ok"] = json!(false);
    }
    Resp { status, ..ok(payload) }
}

fn stat(ctype: &'static str, s: &'static str) -> Resp {
    Resp { status: 200, ctype, body: s.as_bytes().to_vec() }
}

/// Nombres de un documento nuevo en el idioma de la interfaz: (informe sin título, primera página).
fn new_names(en: bool) -> (&'static str, &'static str) {
    if en { ("Untitled", "Page 1") } else { ("Sin título", "Página 1") }
}

fn empty_report(en: bool) -> Json {
    json!({ "pages": [{
        "id": "p1", "name": new_names(en).1, "visuals": [],
        "size": {"type": "16:9", "w": 1920, "h": 1080, "va": "mid"},
        "pbi": {"width": 1920, "height": 1080},
    }] })
}

/// Decode a saved categorical selection from the converter's preserved semantic filter.
fn saved_selection(filter: &Json) -> Option<Vec<(String, String, Vec<Json>)>> {
    let sources = filter["From"].as_array()?;
    let clauses = filter["Where"].as_array()?;
    let [clause] = clauses.as_slice() else { return None };
    let condition = &clause["Condition"]["In"];
    let fields = condition["Expressions"].as_array()?;
    let values = condition["Values"].as_array()?;
    // Multiple tuples with multiple fields cannot be expressed as independent column filters.
    if fields.is_empty() || values.is_empty() || (fields.len() > 1 && values.len() > 1) {
        return None;
    }
    if !values.iter().all(|row| row.as_array().is_some_and(|row| row.len() == fields.len())) {
        return None;
    }
    fields.iter().enumerate().map(|(i, field)| {
        let column = &field["Column"];
        let alias = column["Expression"]["SourceRef"]["Source"].as_str()?;
        let table = sources.iter().find(|src| src["Name"] == alias)?["Entity"].as_str()?;
        let name = column["Property"].as_str()?;
        let selected = values.iter().map(|row| {
            let raw = row[i]["Literal"]["Value"].as_str()?;
            Some(match raw {
                "null" => Json::Null,
                "true" => Json::Bool(true),
                "false" => Json::Bool(false),
                s if s.starts_with('\'') => json!(s.strip_prefix('\'')?.strip_suffix('\'')?.replace("''", "'")),
                s if s.starts_with("datetime'") => {
                    let date = s.strip_prefix("datetime'")?.strip_suffix('\'')?;
                    if !looks_like_date(date) { return None; }
                    json!(date.strip_suffix("T00:00:00").unwrap_or(date))
                }
                s if s.ends_with('L') => json!(s.strip_suffix('L')?.parse::<i64>().ok()?),
                s if s.ends_with('D') => json!(s.strip_suffix('D')?.parse::<f64>().ok()?),
                _ => return None,
            })
        }).collect::<Option<Vec<_>>>()?;
        Some((table.into(), name.into(), selected))
    }).collect()
}

fn restore_saved_filters(scope: &mut Json, model: &Model) {
    let has_column = |table: &str, column: &str| {
        model.tables.iter().any(|t| t.name.eq_ignore_ascii_case(table) && t.col(column).is_some())
    };
    let restored: Vec<(usize, Json)> = scope["pbi"]["unmapped"].as_array().into_iter().flatten().enumerate()
        .filter_map(|(idx, item)| {
            let fields = saved_selection(&item["raw"]["filter"])?;
            let [(table, column, values)] = fields.as_slice() else { return None };
            has_column(table, column).then(|| (idx, json!({
                "kind":"basic", "table":table, "column":column, "values":values,
                "pbi":{"raw":item["raw"],"i":item["i"],"name":item["raw"]["name"],"restored":true}
            })))
        }).collect();
    if !restored.is_empty() {
        if scope["filters"].is_null() { scope["filters"] = json!([]); }
        if let Some(filters) = scope["filters"].as_array_mut() {
            filters.extend(restored.iter().map(|(_, filter)| filter.clone()));
            let unmapped = scope["pbi"]["unmapped"].as_array_mut().unwrap();
            for (idx, _) in restored.into_iter().rev() {
                unmapped.remove(idx);
            }
        }
    }

    if scope["type"] != "slicer" || scope.get("selected").is_some() || scope.get("range").is_some() { return; }
    let Some(groups) = scope["fields"]["groups"].as_array() else { return };
    let Some(saved) = scope["pbi"]["objects"]["general"].as_array().into_iter().flatten()
        .find_map(|item| saved_selection(&item["properties"]["filter"]["filter"])) else { return };
    if groups.is_empty() || groups.len() != saved.len() { return; }
    let levels: Option<Vec<&Vec<Json>>> = groups.iter().map(|g| {
        saved.iter().find(|(t, c, _)| g["table"] == *t && g["column"] == *c && has_column(t, c)).map(|(_, _, vals)| vals)
    }).collect();
    let Some(levels) = levels else { return };
    if levels.len() == 1 {
        scope["selected"] = json!(levels[0]);
    } else {
        let nodes = vec![levels.iter().map(|values| &values[0]).collect::<Vec<_>>()];
        let lv: serde_json::Map<String, Json> = levels.iter().enumerate().map(|(i, v)| (i.to_string(), json!(v))).collect();
        let selected = levels.into_iter().flatten().cloned().collect::<Vec<_>>();
        scope["range"] = json!({"h":{"nodes":nodes,"lv":lv}});
        scope["selected"] = json!(selected);
    }
}

/// Keep the original typed PBIR filter on export when the user has left it untouched.
fn preserve_saved_filters(scope: &mut Json) {
    let Some(filters) = scope.get_mut("filters").and_then(Json::as_array_mut) else { return };
    let mut preserved = Vec::new();
    filters.retain(|filter| {
        let item = &filter["pbi"];
        if item["restored"] != true { return true; }
        let Some(fields) = saved_selection(&item["raw"]["filter"]) else { return true };
        let [(table, column, values)] = fields.as_slice() else { return true };
        if filter["kind"] == "basic" && filter["table"] == *table
            && filter["column"] == *column && filter["values"] == json!(values)
        {
            preserved.push(json!({"i":item["i"],"raw":item["raw"]}));
            false
        } else {
            true
        }
    });
    if !preserved.is_empty() {
        if !scope["pbi"]["unmapped"].is_array() { scope["pbi"]["unmapped"] = json!([]); }
        scope["pbi"]["unmapped"].as_array_mut().unwrap().extend(preserved);
    }
}

fn visit_filter_scopes(report: &mut Json, mut visit: impl FnMut(&mut Json)) {
    visit(report);
    for page in report.get_mut("pages").and_then(Json::as_array_mut).into_iter().flatten() {
        visit(page);
        for visual in page.get_mut("visuals").and_then(Json::as_array_mut).into_iter().flatten() {
            visit(visual);
        }
    }
}

/// Sets the simulated user (USERNAME/USERPRINCIPALNAME, "Ver como > Otro usuario") for the lifetime of the guard.
struct UserGuard(Option<String>);
impl UserGuard {
    fn new(user: Option<&str>) -> Self {
        UserGuard(dax_eval::set_user_name(user.map(str::trim).filter(|u| !u.is_empty()).map(String::from)))
    }
}
impl Drop for UserGuard {
    fn drop(&mut self) {
        dax_eval::set_user_name(self.0.take());
    }
}

impl App {
    pub fn new() -> Self {
        let meta = json!({"culture": "es-ES"});
        let mut model = Model::empty();
        model.info_meta = json!({"_culture": meta["culture"]});
        App { load_errors: vec![], empty_queries: vec![], odbc_confirmed: Default::default(), project_serial: 0, lang_en: false, startup_sample: false, pending_reads: None, queries: vec![], qmeta: Default::default(), model, report: empty_report(false), name: new_names(false).0.into(), meta, calcs: vec![], local: false, load: Default::default(), reports_extra: Json::Null, original_pbix: None, dax_queries: Json::Null, script_cache: Default::default(), states: Default::default(), dq: Default::default(), borrados: vec![], compartido_autorizado: None, compartido_protegido: None, proteccion: None }
    }

    fn upload_pbix(&mut self, body: &[u8]) -> Resp {
        use std::{fs, io::Write, path::Path};
        if !self.local {
            return fail(403, "Abrir .pbix solo está permitido en un servidor local (loopback).");
        }
        let Some(split) = body.iter().take(64 << 10).position(|b| *b == b'\n') else {
            return fail(400, "Faltan los metadatos del archivo .pbix.");
        };
        let Ok(header) = serde_json::from_slice::<Json>(&body[..split]) else {
            return fail(400, "Los metadatos del archivo .pbix no son válidos.");
        };
        let name = header["name"].as_str().unwrap_or("");
        if !name.to_ascii_lowercase().ends_with(".pbix")
            || name.contains(['/', '\\', ':']) || name.chars().any(char::is_control)
            || Path::new(name).file_name().and_then(|name| name.to_str()) != Some(name)
        {
            return fail(400, "El nombre del archivo .pbix no es válido.");
        }
        let mut nonce = [0; 16];
        if getrandom::getrandom(&mut nonce).is_err() {
            return fail(500, "No se pudo generar una ruta temporal.");
        }
        let dir = std::env::temp_dir().join(format!("binam-upload-{:032x}", u128::from_ne_bytes(nonce)));
        if let Err(e) = fs::create_dir(&dir) {
            return fail(500, e);
        }
        let path = dir.join(name);
        let confirmed = header["confirm_paths"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>());
        let result = fs::File::create_new(&path).and_then(|mut f| f.write_all(&body[split + 1..]))
            .map_err(|e| (500, format!("No se pudo escribir el archivo temporal: {e}")))
            .and_then(|()| self.import_pbix_checked(&path.to_string_lossy(), confirmed.as_deref()));
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
        match result {
            Ok(mut r) => {
                if r["ok"] == true && !dq::sources(&self.meta).is_empty() {
                    dq::discard_rows(self);
                    r["dq"] = dq::status(self);
                    r["model"] = self.model_json();
                }
                ok(r)
            }
            Err((status, message)) => fail(status, message),
        }
    }

    /// Abre un archivo local y deja la ejecución de sus consultas sujeta a confianza.
    pub fn open_project_file(&mut self, j: &Json, path: &std::path::Path) -> Result<(), String> {
        self.open_project(j)?;
        self.pending_reads = Some((path.to_string_lossy().into_owned(), trust::project_root(path)));
        // como al abrir desde la ventana: sin nada que confirmar, lo que añada después el usuario no pide permiso
        if self.reads_pending(None).is_none() {
            self.pending_reads = None;
        }
        Ok(())
    }

    /// Replace everything with a project document (`{tables, relationships, measures, calc_groups, report, name}`).
    pub fn open_project(&mut self, j: &Json) -> Result<(), String> {
        self.open_document(j, None)
    }

    /// `cells`: las celdas cuando `j` viene de `dax_eval::read_case`.
    fn open_document(&mut self, j: &Json, cells: Option<dax_eval::CaseCells>) -> Result<(), String> {
        if proteccion::es_protegido(j) {
            return Err(proteccion::PROTEGIDO.into());
        }
        let model = match cells {
            Some(cells) => Model::from_case_read(j, cells),
            None => Model::from_case(j),
        };
        self.model = model.ok_or("el proyecto no tiene tablas, relaciones y medidas válidas")?;
        self.project_serial += 1;
        self.proteccion = None;
        self.pending_reads = None;
        self.original_pbix = None;
        self.dax_queries = dax_queries::normalize(&j["dax_queries"]);
        self.report = if j["report"]["pages"].is_array() { j["report"].clone() } else { empty_report(self.lang_en) };
        // el estado de ejecución de los visuales (p. ej. «script de confianza») nunca llega con el archivo
        let mut informe = Json::Object([("report".to_string(), std::mem::take(&mut self.report))].into_iter().collect());
        compartir::quitar_estado_visual(&mut informe);
        self.report = informe["report"].take();
        visit_filter_scopes(&mut self.report, |scope| restore_saved_filters(scope, &self.model));
        self.name = j["name"].as_str().unwrap_or("Proyecto").to_string();
        self.reports_extra = if j["reports_extra"].is_array() { j["reports_extra"].clone() } else { Json::Null };
        self.meta = if j["meta"].is_object() { j["meta"].clone() } else { json!({}) };
        self.queries = j["queries"].as_array().map_or(vec![], |a| a.iter().filter_map(|q| Some((q["name"].as_str()?.to_string(), q["m"].as_str()?.to_string()))).collect());
        self.qmeta = j["queries"].as_array().map_or(Default::default(), |a| a.iter().filter_map(|q| Some((q["name"].as_str()?.to_lowercase(), json!({ "group": q["group"], "noload": q["noload"] })))).collect());
        self.calcs = j["calcs"].as_array().cloned().unwrap_or_default();
        self.load = j["load"].as_object().map_or(Default::default(), |o| o.iter().filter(|(_, v)| v["status"].is_string()).map(|(k, v)| (k.clone(), v.clone())).collect());
        self.dq.reset_project();
        self.borrados.clear();
        for table in self.model.tables.iter().filter(|t| dq::is_table(&self.meta, &t.name)) {
            self.load.insert(table.name.clone(), json!({ "status": "directquery", "message": "Tabla DirectQuery: confirma el origen para consultar en vivo." }));
        }
        dq::discard_rows(self);
        self.sync_sort();
        Ok(())
    }

    /// Set or clear one property of `meta[bucket][key]` (`cols` = "Table[Col]", `measures`, `tables`); empty entries are dropped.
    fn set_meta_prop(&mut self, bucket: &str, key: &str, prop: &str, val: Option<Json>) {
        if !self.meta.is_object() {
            self.meta = json!({});
        }
        let mut b = self.meta[bucket].as_object().cloned().unwrap_or_default();
        let mut e = b.get(key).and_then(|x| x.as_object().cloned()).unwrap_or_default();
        match val {
            Some(v) => {
                e.insert(prop.to_string(), v);
            }
            None => {
                e.remove(prop);
            }
        }
        if e.is_empty() {
            b.remove(key);
        } else {
            b.insert(key.to_string(), Json::Object(e));
        }
        self.meta[bucket] = Json::Object(b);
    }

    /// Resolve the target of a metadata property request `{kind: table|column|measure, table, name}` to `(bucket, key)`.
    fn meta_target(&self, j: &Json) -> Result<(&'static str, String), String> {
        let (t, n) = (j["table"].as_str().unwrap_or(""), j["name"].as_str().or(j["column"].as_str()).unwrap_or(""));
        match j["kind"].as_str().unwrap_or("column") {
            "measure" => {
                let m = self.model.measure_list().into_iter().find(|x| x.0.eq_ignore_ascii_case(n)).ok_or(format!("la medida [{n}] no existe"))?;
                Ok(("measures", m.0))
            }
            "table" => {
                let tab = self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).ok_or(format!("no existe la tabla {t}"))?;
                Ok(("tables", tab.name.clone()))
            }
            _ => {
                let tab = self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).ok_or(format!("no existe la tabla {t}"))?;
                tab.col(n).ok_or(format!("no existe la columna {t}[{n}]"))?;
                let real = tab.cols.iter().find(|c| c.0.eq_ignore_ascii_case(n)).map_or(n.to_string(), |c| c.0.clone());
                Ok(("cols", format!("{}[{real}]", tab.name)))
            }
        }
    }

    /// Rebuild the engine's sort-by-column map from `meta.cols[\"Table[Col]\"].sortby` (a column of the same table).
    fn sync_sort(&mut self) {
        self.model.sort_by.clear();
        self.model.data_cat.clear();
        self.model.date_tables.clear();
        if let Some(cols) = self.meta["cols"].as_object() {
            for (k, v) in cols {
                if let (Some((t, c)), Some(cat)) = (k.strip_suffix(']').and_then(|x| x.split_once('[')), v["cat"].as_str()) {
                    self.model.data_cat.insert((t.trim_matches('\'').to_lowercase(), c.to_lowercase()), cat.to_string());
                }
            }
        }
        if let Some(ts) = self.meta["tables"].as_object() {
            for (t, v) in ts {
                // a marked table only counts while its date column still exists
                if let (Some(c), Some(tab)) = (v["date"].as_str(), self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t))) {
                    if tab.col(c).is_some() {
                        self.model.date_tables.insert(t.to_lowercase(), c.to_string());
                    }
                }
            }
        }
        if let Some(cols) = self.meta["cols"].as_object() {
            for (k, v) in cols {
                if let (Some((t, c)), Some(by)) = (k.strip_suffix(']').and_then(|x| x.split_once('[')), v["sortby"].as_str()) {
                    self.model.sort_by.insert((t.trim_matches('\'').to_lowercase(), c.to_lowercase()), (t.trim_matches('\'').to_string(), by.to_string()));
                }
            }
        }
    }

    /// Auto date/time: hidden LocalDateTable (Date, Year, QuarterNo, Quarter, MonthNo, Month, Day) related to the date column, with its
    /// "Date Hierarchy" (Year, Quarter, Month, Day). Month names follow `culture` (FORMAT's locale; default meta.culture, else en-US);
    /// quarter label "Qtr N" (en-US) / "Trim. N" (es-MX) measured in Desktop 2.159 (notes/21). Column names are English internally; Desktop localizes them in es (Año, NroMes, Mes, NroTrimestre, Trimestre, Día; hierarchy "Jerarquía de fechas"), the web client shows the Spanish labels.
    fn auto_date(&mut self, t: &str, c: &str, culture: Option<&str>) -> Result<(), String> {
        let tab = self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).ok_or(format!("no existe la tabla {t}"))?;
        let col = tab.col(c).ok_or(format!("no existe la columna {t}[{c}]"))?;
        if !col.iter().any(|v| matches!(v, Value::Date(_))) {
            return Err("la columna no contiene fechas".into());
        }
        let (tn, cn) = (tab.name.clone(), c.to_string());
        let culture = culture.map(String::from).or_else(|| self.meta["culture"].as_str().map(String::from)).unwrap_or_else(|| "en-US".into());
        let q = if culture.to_lowercase().starts_with("es") { "Trim. " } else { "Qtr " };
        let name = format!("LocalDateTable_{tn}_{cn}");
        let tq = format!("'{}'[{}]", tn.replace('\'', "''"), cn.replace(']', "]]"));
        let expr = format!("ADDCOLUMNS(CALENDAR(DATE(YEAR(MIN({tq})), 1, 1), DATE(YEAR(MAX({tq})), 12, 31)), \"Year\", YEAR([Date]), \"QuarterNo\", QUARTER([Date]), \"Quarter\", \"{q}\" & QUARTER([Date]), \"MonthNo\", MONTH([Date]), \"Month\", FORMAT([Date], \"MMMM\", \"{culture}\"), \"Day\", DAY([Date]))");
        self.calc_table(&name, &expr)?;
        self.remember_calc(json!({ "kind": "table", "name": name, "expr": expr }));
        self.model.add_relationship((tn.clone(), cn.clone()), (name.clone(), "Date".into())).map_err(|e| e.0)?;
        if !self.meta.is_object() {
            self.meta = json!({});
        }
        self.meta["tables"][&name]["hidden"] = json!(true);
        self.meta["tables"][&name]["auto"] = json!(format!("{tn}[{cn}]"));
        self.meta["cols"][format!("{name}[Month]")] = json!({ "sortby": "MonthNo" });
        self.meta["cols"][format!("{name}[Quarter]")] = json!({ "sortby": "QuarterNo" });
        let mut hs = self.meta["hierarchies"].as_array().cloned().unwrap_or_default();
        hs.retain(|h| h["table"] != json!(name));
        hs.push(json!({ "table": name, "name": "Date Hierarchy", "levels": ["Year", "Quarter", "Month", "Day"] }));
        self.meta["hierarchies"] = Json::Array(hs);
        self.sync_sort();
        Ok(())
    }

    /// Remove an auto date table with its relationship, calculation, hierarchy and metadata.
    fn remove_auto_date(&mut self, name: &str) {
        self.model.remove_table(name);
        self.calcs.retain(|x| x["name"].as_str() != Some(name));
        if let Some(a) = self.meta["hierarchies"].as_array().cloned() {
            self.meta["hierarchies"] = Json::Array(a.into_iter().filter(|h| h["table"] != json!(name)).collect());
        }
        if let Some(o) = self.meta["tables"].as_object_mut() {
            o.remove(name);
        }
        let pre = format!("{name}[");
        if let Some(o) = self.meta["cols"].as_object_mut() {
            o.retain(|k, _| !k.starts_with(&pre));
        }
        let rels: Vec<usize> = (0..self.model.rels.len()).filter(|i| self.model.rels[*i].to.0 == name || self.model.rels[*i].from.0 == name).rev().collect();
        for i in rels {
            self.model.remove_relationship(i);
        }
        self.sync_sort();
    }

    /// «Eliminar tabla»: se van también su consulta (si no, volvería al actualizar), sus medidas, cálculos y fechas automáticas.
    fn delete_table(&mut self, name: &str) {
        let same = |n: Option<&str>| n.is_some_and(|n| n.eq_ignore_ascii_case(name));
        let pre = format!("{}[", name.to_lowercase());
        let autos: Vec<String> = self.meta["tables"].as_object().into_iter().flatten()
            .filter(|(_, v)| v["auto"].as_str().is_some_and(|s| s.to_lowercase().starts_with(&pre)))
            .map(|(k, _)| k.clone())
            .collect();
        for auto in autos {
            self.remove_auto_date(&auto);
        }
        self.queries.retain(|q| !q.0.eq_ignore_ascii_case(name));
        self.qmeta.remove(&name.to_lowercase());
        for (measure, home, _) in self.model.measure_list() {
            if home.eq_ignore_ascii_case(name) {
                self.model.remove_measure(&measure);
                if let Some(o) = self.meta.get_mut("measures").and_then(Json::as_object_mut) {
                    o.remove(&measure);
                }
            }
        }
        self.calcs.retain(|c| !(c["kind"] == "table" && same(c["name"].as_str()) || same(c["table"].as_str())));
        for key in ["tables", "storage"] {
            if let Some(o) = self.meta.get_mut(key).and_then(Json::as_object_mut) {
                o.retain(|k, _| !k.eq_ignore_ascii_case(name));
            }
        }
        if let Some(o) = self.meta.get_mut("cols").and_then(Json::as_object_mut) {
            // las marcas de sensible se conservan: siguen ocultando por nombre
            o.retain(|k, v| v["sensitive"] == true || !k.to_lowercase().starts_with(&pre));
        }
        self.model.remove_table(name);
    }

    fn calc_table(&mut self, name: &str, expr: &str) -> Result<(), String> {
        if dq::is_table(&self.meta, name) { return Err("DQ030 No se puede materializar una tabla DirectQuery.".into()); }
        dq::check_expression(self, expr, "")?;
        let rs = self.model.run_dax(&format!("EVALUATE {expr}")).map_err(|e| e.0.trim_start_matches('#').to_string())?;
        let r = rs.into_iter().next().ok_or("la expresión no devuelve una tabla")?;
        let cols = r.columns.iter().enumerate().map(|(k, c)| (c.rsplit_once('[').map_or(c.as_str(), |x| x.1).trim_end_matches(']').to_string(), r.rows.iter().map(|row| row[k].clone()).collect())).collect();
        self.model.set_table(name, cols);
        Ok(())
    }

    fn calc_column(&mut self, t: &str, name: &str, expr: &str) -> Result<(), String> {
        if dq::is_table(&self.meta, t) { return Err("DQ031 No se admiten columnas calculadas en tablas DirectQuery.".into()); }
        dq::check_expression(self, expr, t)?;
        let tn = self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).map(|x| x.name.clone()).ok_or(format!("no existe la tabla {t}"))?;
        let q = format!("EVALUATE ADDCOLUMNS('{}', \"{}\", {expr})", tn.replace('\'', "''"), name.replace('"', "\"\""));
        let rs = self.model.run_dax(&q).map_err(|e| e.0.trim_start_matches('#').to_string())?;
        let r = rs.into_iter().next().ok_or("sin resultado")?;
        let vals: Vec<Value> = r.rows.iter().map(|row| row.last().cloned().unwrap_or(Value::Blank)).collect();
        let tab = self.model.tables.iter_mut().find(|x| x.name == tn).unwrap();
        if vals.len() != tab.rows() {
            return Err("la columna no tiene una fila por registro".into());
        }
        tab.cols.retain(|c| !c.0.eq_ignore_ascii_case(name));
        tab.cols.push((name.to_string(), vals));
        self.model.invalidate();
        Ok(())
    }

    /// Re-evaluate calculated tables and columns after their dependencies.
    pub fn recalc(&mut self) -> Result<(), String> {
        match self.recalc_all().into_iter().next() {
            Some((_, e)) => Err(e),
            None => Ok(()),
        }
    }

    /// Like `recalc` but keeps going after a failure: returns `(table, message)` for each calculation that failed.
    pub fn recalc_all(&mut self) -> Vec<(String, String)> {
        let calcs = self.calcs.clone();
        let dependencies = calc_dependencies::dependencies(&self.model, &calcs);
        let mut dependents = vec![Vec::new(); calcs.len()];
        let mut pending: Vec<_> = dependencies.iter().map(|deps| deps.len()).collect();
        let mut ready = std::collections::BTreeSet::new();
        for (index, deps) in dependencies.iter().enumerate() {
            for &dep in deps {
                dependents[dep].push(index);
            }
            if deps.is_empty() {
                ready.insert(index);
            }
        }

        let describe_error = |index: usize, error: &str| {
            let c = &calcs[index];
            let name = c["name"].as_str().unwrap_or("");
            if c["kind"] == "table" {
                (name.to_string(), format!("tabla calculada {name}: {error}"))
            } else {
                let t = c["table"].as_str().unwrap_or("");
                (t.to_string(), format!("columna calculada {t}[{name}]: {error}"))
            }
        };
        let mut errs = Vec::new();
        let mut failed = vec![false; calcs.len()];
        while let Some(index) = ready.pop_first() {
            let c = &calcs[index];
            let (name, expr) = (c["name"].as_str().unwrap_or(""), c["expr"].as_str().unwrap_or(""));
            let result = if dependencies[index].iter().any(|&dep| failed[dep]) {
                Err("no se pudo recalcular una dependencia".to_string())
            } else if c["kind"] == "table" {
                self.calc_table(name, expr)
            } else {
                let t = c["table"].as_str().unwrap_or("");
                // the source table may have been removed: skip silently, the definition stays
                if self.model.tables.iter().any(|x| x.name.eq_ignore_ascii_case(t)) {
                    self.calc_column(t, name, expr)
                } else {
                    Ok(())
                }
            };
            if let Err(e) = result {
                failed[index] = true;
                errs.push(describe_error(index, &e));
            }
            for &next in &dependents[index] {
                pending[next] -= 1;
                if pending[next] == 0 {
                    ready.insert(next);
                }
            }
        }
        for (index, count) in pending.into_iter().enumerate() {
            if count > 0 {
                errs.push(describe_error(index, "dependencia circular entre cálculos"));
            }
        }
        self.model.invalidate();
        errs
    }

    fn remember_calc(&mut self, c: Json) {
        self.calcs.retain(|x| !(x["kind"] == c["kind"] && x["name"].as_str().map(str::to_lowercase) == c["name"].as_str().map(str::to_lowercase) && x["table"].as_str().map(str::to_lowercase) == c["table"].as_str().map(str::to_lowercase)));
        self.calcs.push(c);
    }

    /// Rename a measure everywhere: model, other measures, calculated definitions and report fields.
    pub fn rename_measure(&mut self, from: &str, to: &str) -> Result<(), String> {
        let to = to.trim();
        if to.is_empty() {
            return Err("el nombre no puede estar vacío".into());
        }
        let list = self.model.measure_list();
        let (_, home, expr) = list.iter().find(|x| x.0.eq_ignore_ascii_case(from)).cloned().ok_or(format!("la medida [{from}] no existe"))?;
        if !from.eq_ignore_ascii_case(to) && (list.iter().any(|x| x.0.eq_ignore_ascii_case(to)) || self.model.tables.iter().any(|t| t.col(to).is_some() && t.name.eq_ignore_ascii_case(&home))) {
            return Err(format!("ya existe [{to}]"));
        }
        let old = list.iter().find(|x| x.0.eq_ignore_ascii_case(from)).unwrap().0.clone();
        self.model.remove_measure(&old);
        self.model.set_measure(to, &home, &rename_refs(&expr, &old, to));
        for (n, h, e) in list.iter().filter(|x| !x.0.eq_ignore_ascii_case(&old)) {
            let ne = rename_refs(e, &old, to);
            if ne != *e {
                self.model.set_measure(n, h, &ne);
            }
        }
        for c in self.calcs.iter_mut() {
            if let Some(e) = c["expr"].as_str() {
                c["expr"] = json!(rename_refs(e, &old, to));
            }
        }
        fn walk(j: &mut Json, from: &str, to: &str) {
            match j {
                Json::Object(m) => {
                    if m.get("type").and_then(|t| t.as_str()) == Some("measure") && m.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case(from)) {
                        m.insert("name".into(), json!(to));
                    }
                    // filtro «N superiores por medida»: {by: {name}}
                    if let Some(by) = m.get_mut("by").filter(|b| b["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(from))) {
                        by["name"] = json!(to);
                    }
                    for v in m.values_mut() {
                        walk(v, from, to);
                    }
                }
                Json::Array(a) => a.iter_mut().for_each(|v| walk(v, from, to)),
                _ => {}
            }
        }
        walk(&mut self.report, &old, to);
        for k in ["measures"] {
            if let Some(o) = self.meta.get_mut(k).and_then(|m| m.as_object_mut()) {
                if let Some(v) = o.remove(&old) {
                    o.insert(to.to_string(), v);
                }
            }
        }
        self.model.invalidate();
        Ok(())
    }

    pub fn load_sample(&mut self) {
        let mut j: Json = serde_json::from_str(SAMPLE).expect("embedded sample is valid JSON");
        if self.lang_en {
            sample_en::translate(&mut j);
        }
        self.open_project(&j).expect("embedded sample is a valid project");
    }

    /// Desktop column type of `Table[col]`: the one recorded at load (`meta.cols[...].dtype`) while it still fits the values,
    /// else derived from them (numbers are decimal; dates with a time of day are date/time).
    fn col_dtype(&self, table: &str, col: &str, vals: &[Value]) -> &'static str {
        let key = format!("{table}[{col}]");
        let legacy = |v: &Value| match v {
            Value::Num(_) | Value::Currency(_) | Value::Int(_) => "number",
            Value::Date(_) => "date",
            Value::Bool(_) => "bool",
            _ => "text",
        };
        let first = vals.iter().find(|x| **x != Value::Blank);
        let have = first.map_or("text", legacy);
        let set = self.meta["cols"].as_object().and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key)).and_then(|(_, v)| v["dtype"].as_str()));
        if let Some(t) = set.and_then(infer::ColType::from_id).filter(|t| first.is_none() || t.legacy() == have) {
            return t.id();
        }
        match first {
            Some(Value::Num(_) | Value::Currency(_) | Value::Int(_))
                if vals.iter().any(|v| matches!(v, Value::Int(_)))
                    && vals.iter().all(|v| *v == Value::Blank || exact_i64(v).is_some()) =>
            {
                "int64"
            }
            Some(Value::Num(_) | Value::Currency(_) | Value::Int(_)) => "decimal",
            Some(Value::Date(_)) => {
                if vals.iter().all(|v| !matches!(v, Value::Date(d) if d.rem_euclid(86400) != 0)) { "date" } else { "datetime" }
            }
            Some(Value::Bool(_)) => "bool",
            _ => "text",
        }
    }

    /// Record the load-time column types of a (re)imported table in `meta.cols`.
    fn set_dtypes(&mut self, table: &str, types: &[(String, infer::ColType)]) {
        if !self.meta.is_object() {
            self.meta = json!({});
        }
        let mut cols = self.meta["cols"].as_object().cloned().unwrap_or_default();
        let prefix = format!("{}[", table.to_lowercase());
        for (k, v) in cols.iter_mut() {
            if k.to_lowercase().starts_with(&prefix) {
                if let Some(o) = v.as_object_mut() {
                    o.remove("dtype");
                }
            }
        }
        for (c, t) in types {
            let e = cols.entry(format!("{table}[{c}]")).or_insert_with(|| json!({}));
            if let Some(o) = e.as_object_mut() {
                o.insert("dtype".into(), json!(t.id()));
            }
        }
        self.meta["cols"] = Json::Object(cols);
    }

    fn keep_dtypes(&mut self, table: &str) {
        let Some(old) = self.model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(table)) else { return };
        let types: Vec<(String, &str)> = old.cols.iter()
            .filter(|(_, v)| v.iter().any(|x| *x != Value::Blank))
            .map(|(n, v)| (format!("{}[{n}]", old.name), self.col_dtype(&old.name, n, v)))
            .collect();
        if !self.meta.is_object() {
            self.meta = json!({});
        }
        if !self.meta["cols"].is_object() {
            self.meta["cols"] = json!({});
        }
        for (key, t) in types {
            self.meta["cols"][key]["dtype"] = json!(t);
        }
    }

    /// Whether a table or column comes from a DAX definition (Desktop gives them their own icon in the Data pane).
    fn is_calc(&self, kind: &str, table: Option<&str>, name: &str) -> bool {
        let same = |x: &Json, y: &str| x.as_str().is_some_and(|x| x.to_lowercase() == y.to_lowercase());
        self.calcs.iter().any(|c| c["kind"] == kind && same(&c["name"], name) && table.is_none_or(|t| same(&c["table"], t)))
    }

    fn model_json(&self) -> Json {
        let tables: Vec<Json> = self
            .model
            .tables
            .iter()
            .map(|t| {
                let cols: Vec<Json> = t
                    .cols
                    .iter()
                    .map(|(n, v)| {
                        let ty = match v.iter().find(|x| **x != Value::Blank) {
                            Some(Value::Num(_) | Value::Currency(_) | Value::Int(_)) => "number",
                            Some(Value::Date(_)) => "date",
                            Some(Value::Bool(_)) => "bool",
                            _ => "text",
                        };
                        let mut col = json!({ "name": n, "type": ty, "dtype": self.col_dtype(&t.name, n, v) });
                        if self.is_calc("column", Some(&t.name), n) {
                            col["calc"] = json!(true);
                        }
                        col
                    })
                    .collect();
                let mut table = json!({ "name": t.name, "rows": t.rows(), "columns": cols });
                if self.is_calc("table", None, &t.name) {
                    table["calc"] = json!(true);
                }
                table
            })
            .collect();
        let rels: Vec<Json> = self.model.rels.iter().enumerate().map(|(i, r)| json!({ "i": i, "from": [r.from.0, r.from.1], "to": [r.to.0, r.to.1], "active": r.active, "both": r.both })).collect();
        let measures: Vec<Json> = self.model.measure_list().into_iter().map(|(n, h, e)| json!({ "name": n, "home": h, "expression": e })).collect();
        let queries = self.queries_json();
        let mut order: Vec<&dax_eval::CalcGroup> = self.model.calc_groups.iter().collect();
        order.sort_by(|a, b| b.prec.cmp(&a.prec)); // like the model tree of Desktop: highest precedence first
        let calcgroups: Vec<Json> = order.iter().map(|g| json!({ "table": g.table, "column": g.col, "precedence": g.prec, "items": g.items.iter().map(|(n, e)| json!({ "name": n, "expr": e, "fmt": g.fmts.get(n) })).collect::<Vec<_>>() })).collect();
        let mut response = json!({ "name": self.name, "tables": tables, "relationships": rels, "measures": measures, "calcgroups": calcgroups, "queries": queries, "meta": self.meta, "load": self.load, "serial": self.project_serial });
        if self.proteccion.is_some() {
            response["protegido"] = json!(true);
        }
        let sensitive = sensitive::keys(self);
        if !sensitive.is_empty() {
            response["sensitive"] = json!(sensitive);
        }
        let dq = dq::status(self);
        if dq["directquery"].as_array().is_some_and(|tables| !tables.is_empty()) {
            response["dq"] = dq;
        }
        response
    }

    fn queries_json(&self) -> Vec<Json> {
        let meta = |n: &str| self.qmeta.get(&n.to_lowercase()).cloned().unwrap_or(Json::Null);
        self.queries.iter().map(|(n, m)| {
            let mut q = json!({ "name": n, "m": m, "group": meta(n)["group"], "noload": meta(n)["noload"].as_bool().unwrap_or(false) });
            if dq::is_table(&self.meta, n) { q["storage"] = json!("directQuery"); }
            q
        }).collect()
    }

    fn project_json(&self) -> Json {
        self.project_with(self.model.to_case())
    }

    /// El proyecto sin las celdas: `self.model.case_document(&esqueleto)` lo escribe completo sin montar antes un objeto por celda
    /// (con un millón de filas, guardar llegaba a ocupar 2 GB).
    pub(crate) fn project_skeleton(&self) -> Json {
        self.project_with(self.model.case_skeleton())
    }

    fn project_with(&self, mut j: Json) -> Json {
        j["openbi"] = json!(1);
        j["name"] = json!(self.name);
        j["report"] = self.report.clone();
        visit_filter_scopes(&mut j["report"], preserve_saved_filters);
        if self.reports_extra.is_array() {
            j["reports_extra"] = self.reports_extra.clone();
        }
        j["meta"] = self.meta.clone();
        j["queries"] = Json::Array(self.queries_json());
        j["calcs"] = Json::Array(self.calcs.clone());
        j["load"] = json!(self.load);
        if !self.dax_queries.is_null() {
            j["dax_queries"] = self.dax_queries.clone();
        }
        j
    }

    fn export_col_dtype(&self, table: &str, col: &str, vals: &[Value]) -> &'static str {
        if vals.iter().all(|v| *v == Value::Blank) {
            let key = format!("{table}[{col}]");
            if let Some(dtype) = self.meta["cols"].as_object()
                .and_then(|cols| cols.iter().find(|(name, _)| name.eq_ignore_ascii_case(&key)))
                .and_then(|(_, col)| col["dtype"].as_str())
                .and_then(infer::ColType::from_id)
            {
                return dtype.id();
            }
        }
        let dtype = self.col_dtype(table, col, vals);
        // sin tipo declarado, los numeros enteros entran como Int64 (como importa Desktop un libro de Excel)
        let key = format!("{table}[{col}]");
        let declared = self.meta["cols"].as_object().is_some_and(|m| m.iter().any(|(k, v)| k.eq_ignore_ascii_case(&key) && v["dtype"].is_string()));
        let integral = |v: &Value| matches!(v, Value::Blank | Value::Int(_)) || matches!(v, Value::Num(x) if x.fract() == 0.0 && x.abs() < 9e15);
        if dtype == "decimal" && !declared && vals.iter().all(integral) {
            return "int64";
        }
        dtype
    }

    /// Proyecto para los exportadores de plantilla/PBIP/BIM/TMDL: sin filas (no hacen falta y superaban el limite de 16 MiB del
    /// convertidor) y con el tipo de columna de Desktop (los enteros no pasan a `double`).
    fn export_project_json(&mut self) -> Json {
        // tipos y filas antes de vaciar las columnas: el JSON con valores de un modelo grande ocupa decenas de veces su tamano
        let dtypes: Vec<Vec<&'static str>> = self
            .model
            .tables
            .iter()
            .map(|t| {
                t.cols
                    .iter()
                    .map(|(n, v)| match self.export_col_dtype(&t.name, n, v) {
                        "int64" => "int64",
                        "currency" => "currency",
                        "decimal" | "percentage" => "number",
                        "date" | "datetime" | "time" | "datetimezone" => "datetime",
                        "bool" => "bool",
                        _ => "string",
                    })
                    .collect()
            })
            .collect();
        let saved: Vec<Vec<Vec<Value>>> = self.model.tables.iter_mut().map(|t| t.cols.iter_mut().map(|c| std::mem::take(&mut c.1)).collect()).collect();
        let mut j = self.project_json();
        for (t, cols) in self.model.tables.iter_mut().zip(saved) {
            for (c, v) in t.cols.iter_mut().zip(cols) {
                c.1 = v;
            }
        }
        for (t, types) in self.model.tables.iter().zip(&dtypes) {
            if let Some(cols) = j["tables"][t.name.as_str()]["columns"].as_array_mut() {
                for (c, ty) in cols.iter_mut().zip(types) {
                    c["dtype"] = json!(ty);
                }
            }
        }
        // lo deducido se guarda en la exportación: allí puede faltar el linaje que permitió deducirlo
        let sensitive = sensitive::keys(self);
        for table in &self.model.tables {
            for (column, _) in &table.cols {
                let key = format!("{}[{column}]", table.name);
                if sensitive.contains(&key.to_lowercase()) && j["meta"]["cols"][key.as_str()]["sensitive"] != true {
                    j["meta"]["cols"][key.as_str()]["sensitive"] = json!("derived");
                }
            }
        }
        let locale = system_locale();
        for kind in ["measures", "cols"] {
            for m in j["meta"][kind].as_object_mut().into_iter().flat_map(|o| o.values_mut()) {
                if m["fmt"]["t"].is_string() {
                    fill_format_string(&mut m["fmt"], &locale);
                }
            }
        }
        j
    }

    /// Forget the per-column metadata (sort, hidden, format) of a calculation group's table.
    fn meta_forget_cols(&mut self, table: &str, col: &str) {
        if let Some(o) = self.meta["cols"].as_object_mut() {
            for c in [col, "Ordinal"] {
                o.remove(&format!("{table}[{c}]"));
            }
        }
    }

    /// "Summarize by" default of a column: the model property when set, else by type
    /// (numbers add up, dates show the earliest, text and booleans are counted). "none" = Don't summarize.
    fn default_agg(&self, t: &str, c: &str) -> Result<String, String> {
        let tab = self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).ok_or(format!("no existe la tabla {t}"))?;
        let col = tab.col(c).ok_or(format!("no existe la columna {t}[{c}]"))?;
        let set = self.meta["cols"].as_object().and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(&format!("{}[{c}]", tab.name))).and_then(|(_, v)| v["summarize"].as_str().map(str::to_lowercase)));
        Ok(match set.as_deref() {
            Some("sum") => "SUM",
            Some("average" | "avg") => "AVERAGE",
            Some("min") => "MIN",
            Some("max") => "MAX",
            Some("count") => if matches!(col.iter().find(|v| **v != Value::Blank), Some(Value::Num(_) | Value::Currency(_) | Value::Int(_))) { "COUNT" } else { "COUNTA" },
            Some("distinctcount" | "countd") => "DISTINCTCOUNT",
            Some("median") => "MEDIAN",
            Some("stdev" | "stdev.s") => "STDEV.S",
            Some("var" | "var.s" | "variance") => "VAR.S",
            Some("first") => "FIRST",
            Some("last") => "LAST",
            Some("none") => return Err(format!("{t}[{c}] está marcada como «No resumir»")),
            _ => match col.iter().find(|v| **v != Value::Blank) {
                Some(Value::Num(_) | Value::Currency(_) | Value::Int(_)) => "SUM",
                Some(Value::Date(_)) => "MIN",
                _ => "COUNTA",
            },
        }
        .into())
    }

    fn parse_measures(&self, arr: &Json) -> Result<Vec<(String, String, String)>, String> {
        let mut measures = vec![];
        for m in arr.as_array().map_or(&vec![], |a| a) {
            if let Some(name) = m["name"].as_str() {
                let home = self.model.measure_list().into_iter().find(|x| x.0.eq_ignore_ascii_case(name)).map(|x| x.1).ok_or_else(|| format!("la medida [{name}] no existe"))?;
                measures.push((name.to_string(), format!("[{}]", name.replace(']', "]]")), home));
            } else if let (Some(agg), Some(t), Some(c)) = (m["agg"].as_str(), m["table"].as_str(), m["column"].as_str()) {
                let mut agg = agg.to_uppercase();
                if agg == "AUTO" {
                    agg = self.default_agg(t, c)?;
                }
                if agg == "STDEV" { agg = "STDEV.S".into(); } else if agg == "VAR" { agg = "VAR.S".into(); }
                if !["SUM", "AVERAGE", "MIN", "MAX", "COUNT", "COUNTA", "DISTINCTCOUNT", "MEDIAN", "STDEV.S", "VAR.S", "FIRST", "LAST"].contains(&agg.as_str()) {
                    return Err(format!("agregación no admitida: {agg}"));
                }
                let label = m["label"].as_str().map_or_else(|| format!("{} de {c}", agg_name(&agg)), String::from);
                let cr = format!("'{}'[{}]", t.replace('\'', "''"), c.replace(']', "]]"));
                // First/Last: first/last non-blank value in sort order (Desktop's exact definition: no medido)
                let dax = match agg.as_str() {
                    "FIRST" => format!("FIRSTNONBLANKVALUE({cr}, MIN({cr}))"),
                    "LAST" => format!("LASTNONBLANKVALUE({cr}, MAX({cr}))"),
                    _ => format!("{agg}({cr})"),
                };
                measures.push((label, dax, t.to_string()));
            } else if let Some(dax) = m["dax"].as_str() {
                measures.push((m["label"].as_str().unwrap_or("Valor").to_string(), dax.to_string(), m["home"].as_str().unwrap_or("").to_string()));
            } else {
                return Err("medida de consulta inválida".into());
            }
        }
        Ok(measures)
    }

    /// Distinct values of a column (as JSON) for filter evaluation.
    fn distinct(model: &Model, t: &str, c: &str) -> Result<Vec<Json>, String> {
        let q = Query { groups: vec![(t.to_string(), c.to_string())], measures: vec![], filters: vec![], order: None, limit: 1_000_000 };
        let r = model.query(&q).map_err(|e| e.0.trim_start_matches('#').to_string())?;
        Ok(r.rows.iter().map(|row| value_json(&row[0])).collect())
    }

    /// Filters: basic `{values}`, advanced `{kind:"adv", conds:[{op,value}], logic}`, `{kind:"topn", n, dir, by}`,
    /// `{kind:"meas", by, conds, logic}` (rows of the visual whose value matches). All become value lists.
    fn resolve_filters(&self, model: &Model, arr: &Json) -> Result<Vec<(String, String, Vec<Value>)>, String> {
        const NONE: &str = "\u{1}__sin_coincidencias__";
        let mut out: Vec<(String, String, Vec<Value>)> = vec![];
        let mut tops = vec![];
        let none = vec![];
        for f in arr.as_array().unwrap_or(&none) {
            let (t, c) = (f["table"].as_str().ok_or("filtro inválido")?, f["column"].as_str().ok_or("filtro inválido")?);
            match f["kind"].as_str().unwrap_or("basic") {
                "adv" => {
                    let conds: Vec<(&str, &Json)> = f["conds"].as_array().map_or(vec![], |a| a.iter().map(|x| (x["op"].as_str().unwrap_or("eq"), &x["value"])).collect());
                    if conds.is_empty() {
                        continue;
                    }
                    let or = f["logic"].as_str() == Some("or");
                    let keep: Vec<Value> = Self::distinct(model, t, c)?.iter().filter(|x| if or { conds.iter().any(|(o, v)| cmp_match(o, x, v)) } else { conds.iter().all(|(o, v)| cmp_match(o, x, v)) }).map(json_value).collect();
                    out.push((t.to_string(), c.to_string(), if keep.is_empty() { vec![Value::Str(NONE.into())] } else { keep }));
                }
                "topn" | "meas" => tops.push(f),
                _ => out.push((t.to_string(), c.to_string(), f["values"].as_array().map_or(vec![], |a| a.iter().map(json_value).collect()))),
            }
        }
        for f in tops {
            let (t, c) = (f["table"].as_str().unwrap_or(""), f["column"].as_str().unwrap_or(""));
            let by = self.parse_measures(&json!([f["by"].clone()]))?;
            let by_value = f["kind"] == "meas";
            let q = Query { groups: vec![(t.to_string(), c.to_string())], measures: by, filters: out.clone(), order: Some((1, f["dir"].as_str() != Some("bottom"))), limit: if by_value { 0 } else { f["n"].as_u64().unwrap_or(5).max(1) as usize } };
            let r = model.query(&q).map_err(|e| e.0.trim_start_matches('#').to_string())?;
            let or = f["logic"].as_str() == Some("or");
            let conds: Vec<(&str, &Json)> = f["conds"].as_array().map_or(vec![], |a| a.iter().map(|x| (x["op"].as_str().unwrap_or("eq"), &x["value"])).collect());
            let hit = |x: &Json| if or { conds.iter().any(|(o, v)| cmp_match(o, x, v)) } else { conds.iter().all(|(o, v)| cmp_match(o, x, v)) };
            let keep: Vec<Value> = r.rows.iter().filter(|row| !by_value || hit(&value_json(&row[1]))).map(|row| row[0].clone()).collect();
            out.push((t.to_string(), c.to_string(), if keep.is_empty() { vec![Value::Str(NONE.into())] } else { keep }));
        }
        Ok(out)
    }

    /// Field parameters (`meta.params[table] = {display, fields}`): a group on the display column becomes the selected
    /// fields' columns and a `{param: table}` measure becomes the selected fields' measures/sums, in table order.
    fn expand_params(&self, b: &Json) -> Json {
        let Some(params) = self.meta["params"].as_object().filter(|p| !p.is_empty()) else { return b.clone() };
        if b["param_raw"].as_bool() == Some(true) {
            return b.clone(); // segmentador: etiquetas del parámetro tal cual
        }
        let mut b = b.clone();
        let filters_in = b["filters"].clone();
        let selected = |pt: &str, display: &str, fields: &str, order_name: &str| -> Vec<(String, String, String)> {
            let Some(t) = self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(pt)) else { return vec![] };
            let (Some(d), Some(f)) = (t.col(display), t.col(fields)) else { return vec![] };
            let keep: Option<Vec<String>> = filters_in.as_array().and_then(|fs| {
                fs.iter()
                    .find(|x| x["table"].as_str().is_some_and(|y| y.eq_ignore_ascii_case(pt)) && x["column"].as_str().is_some_and(|y| y.eq_ignore_ascii_case(display)))
                    .map(|x| x["values"].as_array().map_or(vec![], |a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()))
            });
            let order = t.col(&order_name).cloned();
            let mut idx: Vec<usize> = (0..t.rows()).collect();
            if let Some(o) = order {
                idx.sort_by(|a, b| dax_eval::cmp_values(&o[*a], &o[*b]));
            }
            idx.into_iter()
                .filter_map(|i| {
                    let label = dax_eval::text(&d[i]);
                    if keep.as_ref().is_some_and(|k| !k.contains(&label)) {
                        return None;
                    }
                    let r = dax_eval::text(&f[i]);
                    let (tb, col) = r.rsplit_once('[')?;
                    Some((label, tb.trim().trim_matches('\'').to_string(), col.trim_end_matches(']').to_string()))
                })
                .collect()
        };
        for (pt, def) in params {
            let (display, fields) = (def["display"].as_str().unwrap_or(""), def["fields"].as_str().unwrap_or(""));
            let order_name = def["order"].as_str().map_or(format!("{display} Order"), String::from);
            if let Some(gs) = b["groups"].as_array().cloned() {
                let mut out = vec![];
                for g in gs {
                    if g[0].as_str().is_some_and(|x| x.eq_ignore_ascii_case(pt)) && g[1].as_str().is_some_and(|x| x.eq_ignore_ascii_case(display)) {
                        for (_, t, c) in selected(pt, display, fields, &order_name) {
                            if self.model.measure_list().iter().all(|m| !m.0.eq_ignore_ascii_case(&c)) {
                                out.push(json!([t, c]));
                            }
                        }
                    } else {
                        out.push(g);
                    }
                }
                b["groups"] = Json::Array(out);
            }
            if let Some(ms) = b["measures"].as_array().cloned() {
                let mut out = vec![];
                for m in ms {
                    if m["param"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(pt)) {
                        for (label, t, c) in selected(pt, display, fields, &order_name) {
                            let home = self.model.measure_list().iter().find(|x| x.0.eq_ignore_ascii_case(&c)).map(|x| x.1.clone());
                            match home {
                                Some(home) => out.push(json!({ "dax": format!("[{}]", c.replace(']', "]]")), "label": label, "home": home })),
                                None => out.push(json!({ "dax": format!("SUM('{}'[{}])", t.replace('\'', "''"), c.replace(']', "]]")), "label": label, "home": t })),
                            }
                        }
                    } else {
                        out.push(m);
                    }
                }
                b["measures"] = Json::Array(out);
            }
        }
        b
    }

    /// `meta.rels["Many[col]>One[col]"].sec`: the relationship applies row-level security filters in both directions.
    fn rel_security_both(&self, r: &dax_eval::Rel) -> bool {
        let key = format!("{}[{}]>{}[{}]", r.from.0, r.from.1, r.to.0, r.to.1);
        self.meta["rels"].as_object().is_some_and(|o| o.iter().any(|(k, v)| k.eq_ignore_ascii_case(&key) && v["sec"].as_bool().unwrap_or(false)))
    }

    /// Row-level security ("Ver como"): a copy of the model where each selected role's table filters have removed rows.
    /// A table is restricted only when every selected role filters it (roles without a filter on a table see all of it);
    /// several roles are a union; filters propagate along active relationships (one to many, both ways when bidirectional).
    pub fn rls_model(&self, roles: &[String]) -> Result<Model, String> {
        let defs = self.meta["roles"].as_array().cloned().unwrap_or_default();
        let mut picked = vec![];
        for r in roles {
            picked.push(defs.iter().find(|d| d["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(r))).ok_or(format!("no existe el rol {r}"))?.clone());
        }
        if picked.iter().any(|r| r["filters"].as_object().into_iter().flatten().any(|(t, _)| dq::is_table(&self.meta, t))) {
            return Err(dq::ROLE_ERROR.into());
        }
        let mut base = Model::from_case(&self.model.to_case()).ok_or("no se pudo copiar el modelo")?;
        let mut mask: std::collections::HashMap<String, Vec<bool>> = Default::default();
        for t in self.model.tables.iter().map(|t| t.name.clone()).collect::<Vec<_>>() {
            let exprs: Vec<Option<String>> = picked.iter().map(|r| r["filters"][&t].as_str().map(String::from).or_else(|| r["filters"].as_object().and_then(|o| o.iter().find(|(k, _)| k.eq_ignore_ascii_case(&t)).and_then(|(_, v)| v.as_str().map(String::from))))).collect();
            if picked.is_empty() || exprs.iter().any(|e| e.as_deref().is_none_or(|x| x.trim().is_empty())) {
                continue;
            }
            let rows = self.model.tables.iter().find(|x| x.name == t).map_or(0, |x| x.rows());
            let mut allowed = vec![false; rows];
            for e in exprs.into_iter().flatten() {
                dq::check_expression(self, &e, &t).map_err(|_| dq::ROLE_ERROR.to_owned())?;
                let q = format!("EVALUATE ADDCOLUMNS('{}', \"__rls\", IF({e}, 1, 0))", t.replace('\'', "''"));
                let rs = base.run_dax(&q).map_err(|x| format!("rol, tabla {t}: {}", x.0.trim_start_matches('#')))?;
                let r = rs.into_iter().next().ok_or("filtro sin resultado")?;
                if r.rows.len() != rows {
                    return Err(format!("el filtro de {t} no devuelve una fila por registro"));
                }
                for (i, row) in r.rows.iter().enumerate() {
                    if matches!(row.last(), Some(Value::Num(n) | Value::Currency(n)) if *n != 0.0) {
                        allowed[i] = true;
                    }
                }
            }
            mask.insert(t.to_lowercase(), allowed);
        }
        // propagate along relationships until nothing changes
        for _ in 0..16 {
            let mut changed = false;
            for r in self.model.rels.iter().filter(|r| r.active) {
                for (many, one, flow_back) in [(&r.from, &r.to, false), (&r.from, &r.to, true)] {
                    // forward: restricted `one` side filters the `many` side; backward only for bidirectional relationships
                    let (src, dst) = if flow_back { (many, one) } else { (one, many) };
                    // backward flow needs a bidirectional relationship AND "Aplicar filtro de seguridad en ambas direcciones" (meta.rels[...].sec)
                    if flow_back && !(r.both && self.rel_security_both(r)) {
                        continue;
                    }
                    let Some(sm) = mask.get(&src.0.to_lowercase()).cloned() else { continue };
                    if dq::is_table(&self.meta, &dst.0) { return Err(dq::ROLE_ERROR.into()); }
                    let (Some(st), Some(dt)) = (base.tables.iter().find(|t| t.name.eq_ignore_ascii_case(&src.0)), base.tables.iter().find(|t| t.name.eq_ignore_ascii_case(&dst.0))) else { continue };
                    let (Some(sc), Some(dc)) = (st.col(&src.1), dt.col(&dst.1)) else { continue };
                    let mixed = dax_eval::text_number_pair(sc, dc);
                    let keys: std::collections::HashSet<_> = sc.iter().zip(&sm).filter(|(_, ok)| **ok).map(|(v, _)| base.join_key(v.key(), mixed)).collect();
                    let cur = mask.get(&dst.0.to_lowercase()).cloned().unwrap_or_else(|| vec![true; dc.len()]);
                    let next: Vec<bool> = dc.iter().zip(&cur).map(|(v, c)| *c && keys.contains(&base.join_key(v.key(), mixed))).collect();
                    if next != cur {
                        changed = true;
                        mask.insert(dst.0.to_lowercase(), next);
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for t in base.tables.iter_mut() {
            if let Some(m) = mask.get(&t.name.to_lowercase()) {
                for c in t.cols.iter_mut() {
                    let keep: Vec<Value> = c.1.iter().zip(m).filter(|(_, k)| **k).map(|(v, _)| v.clone()).collect();
                    c.1 = keep;
                }
            }
        }
        base.sort_by = self.model.sort_by.clone();
        base.data_cat = self.model.data_cat.clone();
        base.date_tables = self.model.date_tables.clone();
        base.invalidate();
        Ok(base)
    }

    fn query(&self, b: &Json) -> Result<Json, String> {
        let cancel = dq::request_cancel();
        let check = cancel.flag();
        let result = dax_eval::with_eval_interrupt(
            move || check.load(std::sync::atomic::Ordering::Acquire),
            || self.query_visual(b, &cancel),
        );
        if cancel.flag().load(std::sync::atomic::Ordering::Acquire) {
            return Err("DQ.Cancelled Se canceló la consulta DirectQuery.".into());
        }
        result
    }

    fn query_visual(&self, b: &Json, cancel: &pq_m::OutboundCancel) -> Result<Json, String> {
        let mut b0 = self.expand_params(b);
        if let Some(h) = b0["hier"].as_object().cloned() {
            let (t, n) = (h["table"].as_str().unwrap_or(""), h["name"].as_str().unwrap_or(""));
            let hd = self.meta["hierarchies"].as_array().and_then(|a| a.iter().find(|x| x["table"].as_str().is_some_and(|y| y.eq_ignore_ascii_case(t)) && x["name"].as_str().is_some_and(|y| y.eq_ignore_ascii_case(n)))).cloned().ok_or(format!("no existe la jerarquía {t}.{n}"))?;
            let levels = hd["levels"].as_array().cloned().unwrap_or_default();
            let level = h.get("level").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let path = h.get("path").and_then(|x| x.as_array()).cloned().unwrap_or_default();
            let expand = h.get("expand").and_then(|x| x.as_bool()).unwrap_or(false);
            if level >= levels.len() || (!expand && path.len() != level) {
                return Err("nivel o ruta de la jerarquía inválidos".into());
            }
            let mut fs = b0["filters"].as_array().cloned().unwrap_or_default();
            // expand (drill "expandir"): every level down to `level`, no path filter; a null path entry (drill "siguiente nivel") filters nothing
            if !expand {
                for (i, v) in path.iter().enumerate().filter(|(_, v)| !v.is_null()) {
                    fs.push(json!({ "table": hd["table"], "column": levels[i], "values": [v] }));
                }
            }
            b0["filters"] = Json::Array(fs);
            let hg: Vec<Json> = if expand { levels[..=level].iter().map(|l| json!([hd["table"], l])).collect() } else { vec![json!([hd["table"], levels[level]])] };
            // `pos`/`n`: the client also sends its own groups and the hierarchy replaces `n` of them from `pos` (the other wells keep their place); without `pos` it is the whole grouping
            match h.get("pos").and_then(|x| x.as_u64()) {
                Some(pos) => {
                    let mut gs = b0["groups"].as_array().cloned().unwrap_or_default();
                    let pos = (pos as usize).min(gs.len());
                    let n = (h.get("n").and_then(|x| x.as_u64()).unwrap_or(0) as usize).min(gs.len() - pos);
                    gs.splice(pos..pos + n, hg);
                    b0["groups"] = Json::Array(gs);
                }
                None => b0["groups"] = Json::Array(hg),
            }
        }
        let b = &b0;
        let roles: Vec<String> = b["as"].as_array().map_or(vec![], |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
        let _as_user = UserGuard::new(b["user"].as_str());
        let rls = if roles.is_empty() && b["user"].as_str().is_none_or(|u| u.trim().is_empty()) { None } else { Some(self.rls_model(&roles)?) };
        let model = rls.as_ref().unwrap_or(&self.model);
        let pair = |v: &Json| -> Result<(String, String), String> { Ok((v[0].as_str().ok_or("campo de agrupación inválido")?.to_string(), v[1].as_str().ok_or("campo de agrupación inválido")?.to_string())) };
        let groups = b["groups"].as_array().map_or(Ok(vec![]), |a| a.iter().map(pair).collect::<Result<Vec<_>, _>>())?;
        let measures = self.parse_measures(&b["measures"])?;
        let order = b["order"]["col"].as_u64().map(|c| (c as usize, b["order"]["desc"].as_bool().unwrap_or(false)));
        let mut q = Query { groups, measures, filters: vec![], order, limit: b["limit"].as_u64().unwrap_or(500) as usize };
        model.set_measure_fmts(self.measure_fmts());
        let filters = b["filters"].as_array().map(Vec::as_slice).unwrap_or_default();
        let mut plan = q.clone();
        let mut topn = false;
        for f in filters {
            let table = f["table"].as_str().ok_or("filtro inválido")?;
            let column = f["column"].as_str().ok_or("filtro inválido")?;
            match f["kind"].as_str() {
                Some("adv" | "topn" | "meas") => {
                    plan.filters.push((table.into(), column.into(), vec![]));
                    if f["kind"] != "adv" {
                        topn = true;
                        plan.measures.extend(self.parse_measures(&json!([f["by"].clone()]))?);
                    }
                }
                _ => plan.filters.push((table.into(), column.into(),
                    f["values"].as_array().map_or(vec![], |a| a.iter().map(json_value).collect()))),
            }
        }
        let modified_context = topn || !b["show"].is_null() || !b["matrix"].is_null()
            || q.measures.iter().zip(b["measures"].as_array().into_iter().flatten()).any(|(_, m)| !m["show"].is_null());
        let live = dq::prepare(self, model, &plan, cancel, b, !modified_context)?;
        let model = live.as_ref().map_or(model, |(model, _)| model);
        let filter_model = live.as_ref().map_or(&self.model, |(model, _)| model);
        q.filters = self.resolve_filters(filter_model, &b["filters"])?;
        let mut r = model.query(&q).map_err(|e| e.0.trim_start_matches('#').to_string())?;
        let show_as = b["show"].as_object().is_some_and(|o| !o.is_empty()) || b["show"].as_array().is_some_and(|a| !a.is_empty());
        let fmts = std::mem::take(&mut r.fmts);
        showas::apply(model, b, &q, &mut r)?;
        // visual calculations run over the finished rows, in order, each one able to use the previous ones
        let vcs: Vec<&Json> = b["vcalcs"].as_array().map_or(vec![], |a| a.iter().collect());
        // matrix (`matrix`: number of row fields; the last group is the column field): cells are evaluated with the row, column and grand totals (notes/25)
        let mx_nr = b["matrix"].as_u64().map(|n| n as usize).filter(|&n| n >= 1 && n + 1 == q.groups.len() && !vcs.is_empty());
        let mut mtot: Option<(Vec<Vec<Value>>, Vec<Vec<Value>>, Vec<Value>)> = None;
        if let Some(nr) = mx_nr {
            let sub = |gs: Vec<(String, String)>| {
                let q2 = Query { groups: gs, measures: q.measures.clone(), filters: q.filters.clone(), order: None, limit: 5000 };
                model.query(&q2).map_err(|e| e.0.trim_start_matches('#').to_string())
            };
            let (rowsq, colsq, grand) = (sub(q.groups[..nr].to_vec())?, sub(q.groups[nr..].to_vec())?, sub(vec![])?);
            let w = r.columns.len() - (nr + 1);
            let pad = |v: &[Value]| -> Vec<Value> { (0..w).map(|k| v.get(k).cloned().unwrap_or(Value::Blank)).collect() };
            let key = |vs: &[Value]| vs.iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join("\u{0}");
            let tuples: Vec<Vec<Value>> = rowsq.rows.iter().map(|x| x[..nr].to_vec()).collect();
            let colv: Vec<Value> = colsq.rows.iter().map(|x| x[0].clone()).collect();
            let (nrl, ncl) = (tuples.len(), colv.len());
            let cellmap: std::collections::HashMap<(String, String), Vec<Value>> = r.rows.iter().map(|x| ((key(&x[..nr]), key(&x[nr..nr + 1])), x[nr + 1..].to_vec())).collect();
            let (ri, ci): (std::collections::HashMap<String, usize>, std::collections::HashMap<String, usize>) = (tuples.iter().enumerate().map(|(i, t)| (key(t), i)).collect(), colv.iter().enumerate().map(|(j, c)| (key(std::slice::from_ref(c)), j)).collect());
            let mut flat: Vec<Vec<Value>> = vec![];
            for i in 0..=nrl {
                for j in 0..=ncl {
                    let mut row: Vec<Value> = if i < nrl { tuples[i].clone() } else { vec![Value::Blank; nr] };
                    row.push(if j < ncl { colv[j].clone() } else { Value::Blank });
                    let ms = match (i < nrl, j < ncl) {
                        (true, true) => cellmap.get(&(key(&tuples[i]), key(std::slice::from_ref(&colv[j])))).map_or(pad(&[]), |v| pad(v)),
                        (true, false) => pad(&rowsq.rows[i][nr..]),
                        (false, true) => pad(&colsq.rows[j][1..]),
                        (false, false) => pad(grand.rows.first().map_or(&[][..], |g| &g[..])),
                    };
                    row.extend(ms);
                    flat.push(row);
                }
            }
            let mut cols = r.columns.clone();
            for vc in &vcs {
                let (label, expr) = (vc["label"].as_str().unwrap_or("Cálculo"), vc["expr"].as_str().unwrap_or(""));
                let vals = vcalc::eval_matrix(expr, &cols, &flat, nr, nrl, ncl).map_err(|e| format!("{label}: {e}"))?;
                cols.push(label.to_string());
                for (row, v) in flat.iter_mut().zip(vals) {
                    row.push(v);
                }
            }
            let nc1 = ncl + 1;
            for row in r.rows.iter_mut() {
                if let (Some(&i), Some(&j)) = (ri.get(&key(&row[..nr])), ci.get(&key(&row[nr..nr + 1]))) {
                    let extra = flat[i * nc1 + j][r.columns.len()..].to_vec();
                    row.truncate(r.columns.len());
                    row.extend(extra);
                }
            }
            r.columns = cols;
            let tail = |f: &Vec<Value>| f[nr + 1..].to_vec();
            mtot = Some((
                (0..nrl).map(|i| tuples[i].iter().cloned().chain(tail(&flat[i * nc1 + ncl])).collect()).collect(),
                (0..ncl).map(|j| std::iter::once(colv[j].clone()).chain(tail(&flat[nrl * nc1 + j])).collect()).collect(),
                tail(&flat[nrl * nc1 + ncl]),
            ));
        } else {
            for vc in &vcs {
                let (label, expr) = (vc["label"].as_str().unwrap_or("Cálculo"), vc["expr"].as_str().unwrap_or(""));
                let vals = vcalc::eval(expr, &r.columns, &r.rows, q.groups.len()).map_err(|e| format!("{label}: {e}"))?;
                r.columns.push(label.to_string());
                for (row, v) in r.rows.iter_mut().zip(vals) {
                    row.push(v);
                }
            }
        }
        // hidden fields (`hide`: column names) stay available to the calculations above but leave the result; group columns cannot be hidden
        let hide: Vec<String> = b["hide"].as_array().map_or(vec![], |a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_lowercase())).collect());
        let drop: Vec<usize> = (q.groups.len()..r.columns.len()).filter(|&k| hide.contains(&r.columns[k].to_lowercase())).collect();
        let hid = !drop.is_empty();
        if hid {
            let keep = |k: usize| !drop.contains(&k);
            r.columns = r.columns.iter().enumerate().filter(|(k, _)| keep(*k)).map(|(_, c)| c.clone()).collect();
            for row in r.rows.iter_mut() {
                *row = row.iter().enumerate().filter(|(k, _)| keep(*k)).map(|(_, c)| c.clone()).collect();
            }
            // the matrix totals carry [group values | measures] (rows), [column value | measures] (cols) or [measures] (grand): the same fields leave
            if let Some((rt, ct, g)) = mtot.as_mut() {
                let (nr, drop2) = (mx_nr.unwrap_or(0), drop.clone());
                let cut = |v: &mut Vec<Value>, lead: usize| *v = v.iter().enumerate().filter(|(k, _)| *k < lead || !drop2.contains(&(k - lead + nr + 1))).map(|(_, c)| c.clone()).collect();
                rt.iter_mut().for_each(|v| cut(v, nr));
                ct.iter_mut().for_each(|v| cut(v, 1));
                cut(g, 0);
            }
        }
        let mut out = json!({ "columns": r.columns, "rows": r.rows.iter().map(|row| row.iter().map(value_json).collect::<Vec<_>>()).collect::<Vec<_>>(), "truncated": r.truncated });
        out["dates"] = json!((0..r.columns.len()).filter(|&col| r.rows.iter().any(|row| matches!(row[col], Value::Date(_)))).collect::<Vec<_>>());
        if let Some((_, stats)) = live {
            out["dq"] = stats;
        }
        if let Some((rt, ct, g)) = &mtot {
            let j = |v: &Vec<Value>| v.iter().map(value_json).collect::<Vec<_>>();
            out["mtot"] = json!({ "rows": rt.iter().map(j).collect::<Vec<_>>(), "cols": ct.iter().map(j).collect::<Vec<_>>(), "grand": j(g) });
        }
        // dynamic format strings of calculation items: per row, per requested measure (null = the measure's own format)
        if !fmts.is_empty() && !show_as && !hid && fmts.len() == r.rows.len() {
            out["fmts"] = json!(fmts);
        }
        Ok(out)
    }

    /// Static format strings of the measures (`meta.measures[name].fmt.s`) for SELECTEDMEASUREFORMATSTRING().
    fn measure_fmts(&self) -> std::collections::HashMap<String, String> {
        self.meta["measures"].as_object().map_or(Default::default(), |o| o.iter().filter_map(|(n, m)| m["fmt"]["s"].as_str().map(|f| (n.to_lowercase(), f.to_string()))).collect())
    }

    /// Run a query and replace the model table of the same name.
    fn load_query(&mut self, name: &str, m: &str) -> Result<(), String> {
        if dq::is_table(&self.meta, name) {
            return Ok(());
        }
        let ctx = self.table_query_context()?;
        let result = pq_api::evaluate_table(&ctx, m);
        self.apply_table(name, result)
    }

    fn table_query_context(&self) -> Result<pq_api::Context, String> {
        if self.reads_pending(None).is_some() {
            return Err(NEEDS_READS.to_string());
        }
        Ok(pq_api::Context::for_load(self))
    }

    fn apply_table(&mut self, name: &str, r: pq_api::TableResult) -> Result<(), String> {
        self.load_errors.retain(|(t, _)| !t.eq_ignore_ascii_case(name));
        // an imported PBIP project keeps a per-table status that follows every reload
        let tracked = !self.load.is_empty();
        match r {
            Ok((mut cols, errors)) => {
                if errors > 0 {
                    self.load_errors.push((name.to_string(), errors));
                }
                if let Some(metadata) = self.meta["cols"].as_object() {
                    for (column, values) in &mut cols {
                        let key = format!("{name}[{column}]");
                        if metadata.iter().any(|(k, v)| k.eq_ignore_ascii_case(&key) && v["dtype"] == "text") {
                            for value in values.iter_mut().filter(|v| !matches!(v, Value::Blank | Value::Str(_))) {
                                *value = Value::Str(dax_eval::text(value).into());
                            }
                        }
                    }
                }
                // an emptied source keeps the column types it had: there are no values to infer them from
                if cols.iter().all(|c| c.1.is_empty()) {
                    self.keep_dtypes(name);
                }
                if tracked {
                    self.load.insert(name.to_string(), json!({ "status": "ok", "rows": cols.first().map_or(0, |c| c.1.len()) }));
                }
                self.model.set_table(name, cols);
                self.forget_cleaning(name);
                Ok(())
            }
            Err(e) => {
                if tracked {
                    self.load.insert(name.to_string(), json!({ "status": "error", "message": e }));
                }
                Err(e)
            }
        }
    }

    /// La tabla se ha cargado de nuevo desde su origen: las copias de la limpieza ya no valen.
    fn forget_cleaning(&mut self, table: &str) {
        self.states.forget(table);
        pq_cleanup::set_stale(self, table, false);
    }

    /// Infer unambiguous many-to-one links when Excel tables are first applied.
    fn detect_excel_relationships(&mut self, added: &[Json]) {
        let mut links = Vec::new();
        for many in &self.model.tables {
            for (column, values) in &many.cols {
                let key = column.to_lowercase();
                if key.len() <= 2 || !(key.starts_with("id") || key.ends_with("id") || key.ends_with("key")) { continue; }
                let fk: std::collections::HashSet<_> = values.iter().filter(|v| !matches!(v, Value::Blank)).map(Value::key).collect();
                if fk.is_empty() || fk.len() == values.len() { continue; }
                let mut candidates = self.model.tables.iter().filter(|one| {
                    if one.name == many.name || !added.iter().any(|t| *t == many.name || *t == one.name) { return false; }
                    let Some(pk) = one.col(column) else { return false };
                    let keys: std::collections::HashSet<_> = pk.iter().map(Value::key).collect();
                    keys.len() == pk.len() && !pk.iter().any(|v| matches!(v, Value::Blank)) && fk.is_subset(&keys)
                });
                if let Some(one) = candidates.next() {
                    if candidates.next().is_none() {
                        links.push(((many.name.clone(), column.clone()), (one.name.clone(), column.clone())));
                    }
                }
            }
        }
        // Links that start at a table no other link points to (facts) go first, so the direct path stays active.
        let dims: std::collections::HashSet<String> = links.iter().map(|(_, to)| to.0.clone()).collect();
        links.sort_by_key(|(from, _)| dims.contains(&from.0));
        for (from, to) in links {
            if self.model.rels.iter().any(|r| (r.from.0 == from.0 && r.to.0 == to.0) || (r.from.0 == to.0 && r.to.0 == from.0)) { continue; }
            let second_path = self.closes_second_path(&from.0, &to.0);
            if self.model.add_relationship(from, to).is_ok() && second_path {
                if let Some(r) = self.model.rels.last_mut() { r.active = false; }
                self.model.invalidate();
            }
        }
    }

    /// Would an active `many` -> `one` relationship let some table filter another one through two active paths?
    fn closes_second_path(&self, many: &str, one: &str) -> bool {
        // tables reached from `start` along the active filter direction (one -> many, both ways when bidirectional) or against it
        let reach = |start: &str, forward: bool| {
            let mut seen = vec![start.to_lowercase()];
            let mut i = 0;
            while i < seen.len() {
                for r in self.model.rels.iter().filter(|r| r.active) {
                    let (from, to) = (r.from.0.to_lowercase(), r.to.0.to_lowercase());
                    let next = [(&to, &from, forward || r.both), (&from, &to, !forward || r.both)];
                    for (a, b, open) in next {
                        if open && *a == seen[i] && !seen.contains(b) { seen.push(b.clone()); }
                    }
                }
                i += 1;
            }
            seen
        };
        let below = reach(many, true);
        reach(one, false).iter().any(|up| reach(up, true).iter().any(|t| below.contains(t)))
    }

    /// Reload every loadable query, then the calculated tables/columns. In an imported PBIP project a failing
    /// table does not stop the rest: its error stays in `load`.
    /// Returns a warning per table that keeps its data because it has no usable query.
    fn refresh_all(&mut self) -> Result<Vec<String>, String> {
        self.dq.clear_cache();
        self.load_errors.clear();
        self.empty_queries.clear();
        let mut kept: Vec<String> = self.load.iter()
            .filter(|(t, st)| st["status"] == "ok" && !self.queries.iter().any(|(q, _)| q.eq_ignore_ascii_case(t)))
            .filter(|(t, _)| !self.calcs.iter().any(|c| c["kind"] == "table" && c["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(t))))
            .filter(|(t, _)| self.model.tables.iter().any(|x| x.name.eq_ignore_ascii_case(t) && x.rows() > 0))
            .map(|(t, _)| format!("{t}: no tiene consulta de Binam Queries; se conservan los datos cargados"))
            .collect();
        let ctx = self.table_query_context();
        let mut results = Vec::new();
        for (n, m) in &self.queries {
            if pq_api::is_placeholder(m) && self.model.tables.iter().any(|t| t.name.eq_ignore_ascii_case(n) && t.rows() > 0) {
                kept.push(format!("{n}: su consulta está vacía; se conservan los datos cargados"));
                continue;
            }
            if pq_api::is_param(m) || self.qmeta.get(&n.to_lowercase()).is_some_and(|x| x["noload"] == true) || self.load.get(n).is_some_and(|x| x["status"] == "skipped") || dq::is_table(&self.meta, n) {
                continue;
            }
            let ctx = match &ctx {
                Ok(ctx) => ctx,
                Err(e) if self.load.is_empty() => return Err(format!("{n}: {e}")),
                Err(_) => continue,
            };
            let result = pq_api::evaluate_table(ctx, m);
            if self.load.is_empty() {
                // una consulta sin columnas no deja sin cargar a las demás
                if matches!(&result, Err(e) if e == pq_api::NO_COLUMNS) {
                    self.empty_queries.push(n.clone());
                    continue;
                }
                if let Err(e) = &result {
                    return Err(format!("{n}: {e}"));
                }
            }
            results.push((n.clone(), result));
        }
        for (name, result) in results {
            let _ = self.apply_table(&name, result);
        }
        let errs = self.recalc_all();
        if self.load.is_empty() {
            return errs.into_iter().next().map_or(Ok(kept), |x| Err(x.1));
        }
        for table in &self.model.tables {
            let name = &table.name;
            if self.is_calc("table", None, name)
                && self.load.get(name).is_some_and(|x| !matches!(x["status"].as_str(), Some("skipped" | "directquery")))
                && !errs.iter().any(|(t, _)| t.eq_ignore_ascii_case(name))
            {
                self.load.insert(name.clone(), json!({ "status": "ok", "rows": table.rows() }));
            }
        }
        for (t, e) in errs {
            if self.load.get(&t).is_some_and(|x| !matches!(x["status"].as_str(), Some("skipped" | "directquery"))) {
                self.load.insert(t, json!({ "status": "error", "message": e }));
            }
        }
        Ok(kept)
    }

    /// Actualización completa con resultado por tabla: sigue tras un fallo y no decide si se guarda (eso es de `actualizar`).
    /// `scope` envuelve cada consulta (permisos de red y plazo propios por tabla).
    pub fn refresh_report(&mut self, scope: &dyn Fn(&mut dyn FnMut())) -> Vec<TableResult> {
        self.dq.clear_cache();
        let mut out: Vec<TableResult> = Vec::new();
        for (name, m) in self.queries.clone() {
            if dq::is_table(&self.meta, &name)
                || pq_api::is_param(&m)
                || self.qmeta.get(&name.to_lowercase()).is_some_and(|x| x["noload"] == true)
                || self.load.get(&name).is_some_and(|x| x["status"] == "skipped")
                || (pq_api::is_placeholder(&m) && self.model.tables.iter().any(|t| t.name.eq_ignore_ascii_case(&name) && t.rows() > 0))
            {
                continue;
            }
            let mut result = Err("la consulta no llegó a ejecutarse".to_string());
            scope(&mut || result = self.load_query(&name, &m));
            out.push(TableResult { name, rows: 0, error: result.err() });
        }
        for (table, error) in self.recalc_all() {
            match out.iter_mut().find(|r| r.name.eq_ignore_ascii_case(&table)) {
                Some(r) => r.error = r.error.take().or(Some(error)),
                None => out.push(TableResult { name: table, rows: 0, error: Some(error) }),
            }
        }
        for r in &mut out {
            r.rows = self.model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(&r.name)).map_or(0, |t| t.rows());
        }
        out
    }

    fn refreshed_json(&self, warnings: Vec<String>) -> Json {
        let mut j = self.model_json();
        if !warnings.is_empty() {
            j["refreshWarnings"] = json!(warnings);
        }
        // estructurados: el texto visible lo pone la interfaz, en su idioma
        if !self.load_errors.is_empty() {
            j["loadErrors"] = self.load_errors.iter().map(|(t, n)| json!({ "table": t, "errors": n })).collect();
        }
        if !self.empty_queries.is_empty() {
            j["emptyQueries"] = json!(self.empty_queries);
        }
        j
    }

    fn export_parquet(&self, name: &str) -> Result<Vec<u8>, (u16, String)> {
        use pbi_formats::{write_parquet, ParquetColumn, ParquetValues as P};

        enum Cells<'a> {
            Text(Vec<Option<&'a str>>),
            Integer(Vec<Option<i64>>),
            Decimal(Vec<Option<f64>>),
            Boolean(Vec<Option<bool>>),
            Date(Vec<Option<i32>>),
            DateTime(Vec<Option<i64>>),
        }

        fn collect<'a, T>(
            values: &'a [Value],
            convert: impl Fn(&'a Value) -> Option<T>,
        ) -> Option<Vec<Option<T>>> {
            values.iter().map(|value| match value {
                Value::Blank => Some(None),
                value => convert(value).map(Some),
            }).collect()
        }

        let table = self.model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| (404, format!("no existe la tabla {name}")))?;
        let mut buffers = Vec::with_capacity(table.cols.len());
        for (column, values) in &table.cols {
            let dtype = if values.iter().all(|v| *v == Value::Blank) {
                let key = format!("{}[{column}]", table.name);
                self.meta["cols"].as_object()
                    .and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key)))
                    .and_then(|(_, m)| m["dtype"].as_str())
                    .unwrap_or("text")
            } else {
                self.col_dtype(&table.name, column, values)
            };
            let buffer = match dtype {
                "text" => collect(values, |v| match v {
                    Value::Str(s) => Some(s.as_ref()),
                    _ => None,
                }).map(Cells::Text),
                "int64" => collect(values, exact_i64).map(Cells::Integer),
                "decimal" | "percentage" => collect(values, |v| match v {
                    Value::Int(n) => Some(*n as f64),
                    Value::Num(n) | Value::Currency(n) => Some(*n),
                    _ => None,
                }).map(Cells::Decimal),
                "bool" => collect(values, |v| match v {
                    Value::Bool(b) => Some(*b),
                    _ => None,
                }).map(Cells::Boolean),
                "date" => collect(values, |v| match v {
                    Value::Date(s) if s.rem_euclid(86400) == 0 => i32::try_from(s.div_euclid(86400)).ok(),
                    _ => None,
                }).map(Cells::Date),
                "datetime" => collect(values, |v| match v {
                    Value::Date(s) => s.checked_mul(1_000_000),
                    _ => None,
                }).map(Cells::DateTime),
                _ => None,
            }.ok_or_else(|| (422, format!("no se puede exportar {column} como {dtype}")))?;
            buffers.push(buffer);
        }
        let columns: Vec<_> = table.cols.iter().zip(&buffers).map(|((name, _), cells)| {
            let values = match cells {
                Cells::Text(v) => P::Text(v),
                Cells::Integer(v) => P::Integer(v),
                Cells::Decimal(v) => P::Decimal(v),
                Cells::Boolean(v) => P::Boolean(v),
                Cells::Date(v) => P::Date(v),
                Cells::DateTime(v) => P::DateTime(v),
            };
            ParquetColumn { name, values }
        }).collect();
        let mut bytes = Vec::new();
        write_parquet(&mut bytes, &table.name, &columns).map_err(|e| (422, e.to_string()))?;
        Ok(bytes)
    }

    pub(crate) fn handle_ai(
        &mut self,
        network: &mut network::NetworkSettings,
        method: &str,
        path: &str,
        query: &str,
        body: &[u8],
    ) -> Option<ai::Reply> {
        if !path.starts_with("/api/ai/") {
            return None;
        }
        Some(if self.local {
            dq::discard_rows(self);
            ai::route(self, network, method, path, query, body)
        } else {
            fail(403, "Asistente IA disponible solo en el servidor local.").into()
        })
    }

    /// Lo que falta por confirmar de las consultas actuales; `None` si no hay nada pendiente.
    fn reads_pending(&self, confirmed: Option<&[String]>) -> Option<Json> {
        let (path, root) = self.pending_reads.as_ref()?;
        trust::pending_with_storage(&self.queries, &self.meta, path, root, confirmed)
    }

    pub fn handle(&mut self, method: &str, url: &str, body: &[u8]) -> Resp {
        let r = self.atender(method, url, body);
        let path = url.split_once('?').map_or(url, |(path, _)| path);
        if method == "POST" && matches!(path, "/api/queries" | "/api/queries/refresh" | "/api/refresh" | "/api/import/csv" | "/api/import/pbix" | "/api/import/sample" | "/api/project" | "/api/m/run" | "/api/m/steps") {
            devolver_memoria();
        }
        r
    }

    fn atender(&mut self, method: &str, url: &str, body: &[u8]) -> Resp {
        let path = url.split_once('?').map_or(url, |(path, _)| path);
        if method == "POST" && matches!(path, "/api/m/run" | "/api/m/steps" | "/api/queries" | "/api/queries/refresh" | "/api/refresh") && self.reads_pending(None).is_some()
            && !(path == "/api/queries" && pq_cleanup::is_restore(self, body))
        {
            return fail(409, NEEDS_READS);
        }
        if path == compartir_ui::RUTA || path.starts_with("/api/compartir/") {
            if !self.local {
                return fail(403, "Compartir requiere el servidor local.");
            }
            return match tarea::carpeta_datos() {
                Some(dir) => self.compartir_route(&dir, method, path, body),
                None => fail(500, "No se encontró la carpeta de datos de Binam Data."),
            };
        }
        if path == scripting::VISUAL {
            if self.proteccion.is_some() {
                return fail(403, SIN_SCRIPTS);
            }
            return scripting::visual(self.local, method, body);
        }
        if path == "/api/errores" || path.starts_with("/api/errores/") {
            if !self.local {
                return fail(403, "El informe de errores requiere el servidor local.");
            }
            if let Some(r) = errores::ruta(method, path, body) {
                return r;
            }
        }
        // los scripts escriben los datos sin cifrar en disco: en un informe protegido quedan desactivados
        if self.local && self.proteccion.is_none() && method == "POST" && matches!(
            path, "/api/m/run" | "/api/m/steps" | "/api/queries" | "/api/queries/refresh" | "/api/refresh"
        ) {
            let settings = network::NetworkSettings::load_scripts();
            let cache = self.script_cache.clone();
            // Apply/Load also uses /api/queries/refresh. Only explicit refresh forces scripts to run again.
            let refresh = path == "/api/refresh";
            return pq_m::lib_script::with_script_cache(&cache, &settings, scripting::settings_revision(), refresh, || {
                if matches!(path, "/api/queries" | "/api/queries/refresh" | "/api/refresh") {
                    scripting::confirm_query_execution(body, || self.handle_inner(method, url, body))
                } else {
                    self.handle_inner(method, url, body)
                }
            });
        }
        self.handle_inner(method, url, body)
    }

    /// Evaluate an embedded request under a host-owned cancellation handle.
    pub fn handle_cancellable(&mut self, method: &str, url: &str, body: &[u8], cancel: pq_m::OutboundCancel) -> Resp {
        dq::with_request_cancel(cancel, || self.handle(method, url, body))
    }

    fn handle_inner(&mut self, method: &str, url: &str, body: &[u8]) -> Resp {
        let (path, qs) = url.split_once('?').unwrap_or((url, ""));
        let param = |k: &str| qs.split('&').filter_map(|p| p.split_once('=')).find(|(a, _)| *a == k).map(|(_, v)| url_decode(v));
        let json_body = || serde_json::from_slice::<Json>(body).map_err(|e| format!("JSON inválido: {e}"));
        macro_rules! tryj {
            ($e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(e) => return fail(400, e),
                }
            };
        }
        if method != "GET" && !matches!(path, "/api/idioma" | "/api/query" | "/api/dax") {
            self.startup_sample = false;
        }
        match (method, path) {
            ("GET", "/" | "/index.html") => Resp {
                status: 200,
                ctype: "text/html; charset=utf-8",
                body: INDEX.replace("{{BINAM_VERSION}}", env!("CARGO_PKG_VERSION")).replace("{{BINAM_LOCALE}}", &system_locale()).into_bytes(),
            },
            ("GET", "/ui-theme.js") => stat(
                "text/javascript; charset=utf-8",
                include_str!("../web/ui-theme.js"),
            ),
            ("GET", "/i18n.js") => stat("text/javascript; charset=utf-8", include_str!("../web/i18n.js")),
            ("GET", "/lang/en-base.js") => stat("text/javascript; charset=utf-8", include_str!("../web/lang/en-base.js")),
            ("GET", "/lang/en-pq.js") => stat("text/javascript; charset=utf-8", include_str!("../web/lang/en-pq.js")),
            ("GET", "/lang/en-visuals.js") => stat("text/javascript; charset=utf-8", include_str!("../web/lang/en-visuals.js")),
            ("GET", "/lang/en-model.js") => stat("text/javascript; charset=utf-8", include_str!("../web/lang/en-model.js")),
            ("GET", "/lang/en-server.js") => stat("text/javascript; charset=utf-8", include_str!("../web/lang/en-server.js")),
            ("GET", "/lang/en-desktop.js") => stat("text/javascript; charset=utf-8", include_str!("../web/lang/en-desktop.js")),
            ("GET", "/dialogos.js") => stat("text/javascript; charset=utf-8", include_str!("../web/dialogos.js")),
            ("GET", "/errores.js") => stat("text/javascript; charset=utf-8", include_str!("../web/errores.js")),
            ("GET", "/startup.js") => stat("text/javascript; charset=utf-8", include_str!("../web/startup.js")),
            ("GET", "/brand/icon-64.png") => Resp {
                status: 200,
                ctype: "image/png",
                body: include_bytes!("../web/brand/icon-64.png").to_vec(),
            },
            ("GET", "/version.js") => stat("text/javascript; charset=utf-8", include_str!("../web/version.js")),
            ("GET", "/app.js") => stat("text/javascript; charset=utf-8", APP_JS),
            ("GET", "/charts.js") => stat("text/javascript; charset=utf-8", CHARTS_JS),
            ("GET", "/viz.js") => stat("text/javascript; charset=utf-8", VIZ_JS),
            ("GET", "/vivo.js") => stat("text/javascript; charset=utf-8", include_str!("../web/vivo.js")),
            ("GET", "/vivo/cifrado.js") => stat("text/javascript; charset=utf-8", include_str!("../web/vivo/cifrado.js")),
            ("GET", "/vivo/viewer.js") => stat("text/javascript; charset=utf-8", include_str!("../web/vivo/viewer.js")),
            ("GET", "/vivo/viewer.css") => stat("text/css; charset=utf-8", include_str!("../web/vivo/viewer.css")),
            ("GET", "/geo.js") => stat("text/javascript; charset=utf-8", GEO_JS),
            ("GET", "/maps.js") => stat("text/javascript; charset=utf-8", MAPS_JS),
            ("GET", "/customvisual.js") => stat("text/javascript; charset=utf-8", include_str!("../web/customvisual.js")),
            ("POST", customvisual::ROUTE) => {
                if !self.local { return fail(403, "La importación requiere una sesión local."); }
                if body.len() > customvisual::MAX_PACKAGE { return fail(413, "El paquete supera los 25 MiB."); }
                match customvisual::inspect(body) {
                    Ok(visual) => ok(visual),
                    Err(e) => fail(400, e),
                }
            }
            ("GET", "/dax.js") => stat("text/javascript; charset=utf-8", DAX_JS),
            ("GET", "/daxcat.js") => stat("text/javascript; charset=utf-8", DAXCAT_JS),
            ("GET", "/suggest.js") => stat("text/javascript; charset=utf-8", SUGGEST_JS),
            ("GET", "/model.js") => stat("text/javascript; charset=utf-8", MODEL_JS),
            ("GET", "/pq.js") => stat("text/javascript; charset=utf-8", PQ_JS),
            ("GET", "/m5.js") => stat("text/javascript; charset=utf-8", M5_JS),
            ("GET", "/interact.js") => stat("text/javascript; charset=utf-8", INTERACT_JS),
            ("GET", "/chrome.js") => stat("text/javascript; charset=utf-8", CHROME_JS),
            ("GET", "/export.js") => stat("text/javascript; charset=utf-8", EXPORT_JS),
            ("GET", "/shell.js") => stat("text/javascript; charset=utf-8", SHELL_JS),
            ("GET", "/quickmeasure.js") => stat("text/javascript; charset=utf-8", QUICKMEASURE_JS),
            ("GET", "/getdata.js") => stat("text/javascript; charset=utf-8", GETDATA_JS),
            ("GET", "/formats.js") => stat("text/javascript; charset=utf-8", FORMATS_JS),
            ("GET", "/hier.js") => stat("text/javascript; charset=utf-8", HIER_JS),
            ("GET", "/meta.js") => stat("text/javascript; charset=utf-8", META_JS),
            ("GET", "/datapane.js") => stat("text/javascript; charset=utf-8", DATAPANE_JS),
            ("GET", "/roles.js") => stat("text/javascript; charset=utf-8", ROLES_JS),
            ("GET", "/params.js") => stat("text/javascript; charset=utf-8", PARAMS_JS),
            ("GET", "/calcgroup.js") => stat("text/javascript; charset=utf-8", CALCGROUP_JS),
            ("GET", "/vcalc.js") => stat("text/javascript; charset=utf-8", VCALC_JS),
            ("GET", "/elements.js") => stat("text/javascript; charset=utf-8", ELEMENTS_JS),
            ("GET", "/spark.js") => stat("text/javascript; charset=utf-8", SPARK_JS),
            ("GET", "/ribbon3.js") => stat("text/javascript; charset=utf-8", RIBBON3_JS),
            ("GET", "/pagefmt.js") => stat("text/javascript; charset=utf-8", PAGEFMT_JS),
            ("GET", "/pbfile.js") => stat("text/javascript; charset=utf-8", PBFILE_JS),
            ("GET", "/actualizar.js") => stat("text/javascript; charset=utf-8", ACTUALIZAR_JS),
            ("GET", "/network.js") => stat("text/javascript; charset=utf-8", NETWORK_JS),
            ("GET", "/options_script.js") => stat("text/javascript; charset=utf-8", OPTIONS_SCRIPT_JS),
            ("GET", "/script_confirm.js") => stat("text/javascript; charset=utf-8", SCRIPT_CONFIRM_JS),
            ("GET", "/ai.js") => stat("text/javascript; charset=utf-8", AI_JS),
            ("GET", "/dq.js") => stat("text/javascript; charset=utf-8", DQ_JS),
            ("GET", "/trust.js") => stat("text/javascript; charset=utf-8", TRUST_JS),
            ("GET", "/sitio.js") => stat("text/javascript; charset=utf-8", SITIO_JS),
            ("GET", "/compartir.js") => stat("text/javascript; charset=utf-8", COMPARTIR_JS),
            ("GET", "/proteccion.js") => stat("text/javascript; charset=utf-8", PROTECCION_JS),
            ("GET", "/formats_extra.js") => stat("text/javascript; charset=utf-8", FORMATS_EXTRA_JS),
            ("GET", "/start.js") => stat("text/javascript; charset=utf-8", START_JS),
            ("GET", "/icons.js") => stat("text/javascript; charset=utf-8", ICONS_JS),
            ("GET", "/icons_fluent.js") => stat("text/javascript; charset=utf-8", ICONS_FLUENT_JS),
            ("GET", "/fmtval.js") => stat("text/javascript; charset=utf-8", FMTVAL_JS),
            ("GET", "/style.css") => stat("text/css; charset=utf-8", STYLE),
            ("GET", "/brand/files/binam.svg") => stat("image/svg+xml", include_str!("../web/brand/files/binam.svg")),
            ("GET", "/brand/files/theme.svg") => stat("image/svg+xml", include_str!("../web/brand/files/theme.svg")),
            ("GET", "/brand/files/pbix.svg") => stat("image/svg+xml", include_str!("../web/brand/files/pbix.svg")),
            ("GET", "/brand/files/pbit.svg") => stat("image/svg+xml", include_str!("../web/brand/files/pbit.svg")),
            ("GET", "/brand/files/pbip.svg") => stat("image/svg+xml", include_str!("../web/brand/files/pbip.svg")),
            ("GET", "/brand/files/pbids.svg") => stat("image/svg+xml", include_str!("../web/brand/files/pbids.svg")),
            ("GET", "/brand/files/pbiviz.svg") => stat("image/svg+xml", include_str!("../web/brand/files/pbiviz.svg")),
            ("GET", "/brand/files/bim.svg") => stat("image/svg+xml", include_str!("../web/brand/files/bim.svg")),
            ("GET", "/brand/files/tmdl.svg") => stat("image/svg+xml", include_str!("../web/brand/files/tmdl.svg")),
            ("GET", "/brand/files/csv.svg") => stat("image/svg+xml", include_str!("../web/brand/files/csv.svg")),
            ("GET", "/brand/files/xlsx.svg") => stat("image/svg+xml", include_str!("../web/brand/files/xlsx.svg")),
            ("GET", "/brand/files/json.svg") => stat("image/svg+xml", include_str!("../web/brand/files/json.svg")),
            ("GET", "/pq.css") => stat("text/css; charset=utf-8", PQ_CSS),
            ("GET", "/legal/build") => ok(json!({
                "version": env!("CARGO_PKG_VERSION"),
                "build": option_env!("BINAM_BUILD"),
            })),
            ("GET", "/legal") => stat("text/html; charset=utf-8", LEGAL),
            ("GET", "/legal/page.js") => stat("text/javascript; charset=utf-8", include_str!("../web/legal.js")),
            ("GET", p) if p.starts_with("/legal/") => match &p[7..] {
                "license" => stat("text/plain; charset=utf-8", include_str!("../../../LICENSE")),
                "privacy" => stat("text/plain; charset=utf-8", include_str!("../../../PRIVACY.md")),
                "privacy_es" => stat("text/plain; charset=utf-8", include_str!("../../../PRIVACY_ES.md")),
                "trademarks" => stat("text/plain; charset=utf-8", include_str!("../../../TRADEMARKS.md")),
                "third_party" => stat("text/plain; charset=utf-8", include_str!("../../../THIRD_PARTY_NOTICES.md")),
                _ => fail(404, "no existe"),
            },
            ("POST", "/api/idioma") => {
                let en = param("lang").as_deref() == Some("en");
                if en != self.lang_en {
                    let untouched = self.model.tables.is_empty() && self.report == empty_report(self.lang_en);
                    self.lang_en = en;
                    if self.startup_sample {
                        self.load_sample();
                    } else if untouched {
                        self.report = empty_report(en);
                        self.name = new_names(en).0.into();
                    }
                }
                ok(json!({ "ok": true }))
            }
            ("GET", "/api/model") => ok(self.model_json()),
            ("GET", "/api/table") => {
                let name = tryj!(param("name").ok_or("falta name"));
                let limit = param("limit").and_then(|l| l.parse().ok()).unwrap_or(100usize);
                let t = tryj!(self.model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(&name)).ok_or(format!("no existe la tabla {name}")));
                // time-of-day columns show only the clock (they are stored on 1899-12-30, as Desktop does)
                let is_time: Vec<bool> = t.cols.iter().map(|(n, v)| self.col_dtype(&t.name, n, v) == "time").collect();
                let cell = |k: usize, v: &Value| match (is_time[k], value_json(v)) {
                    (true, Json::String(s)) if s.len() >= 19 => Json::String(s[11..].to_string()),
                    (true, Json::String(s)) if s.len() == 10 => Json::String("00:00:00".into()),
                    (_, j) => j,
                };
                let rows: Vec<Json> = (0..t.rows().min(limit)).map(|i| Json::Array(t.cols.iter().enumerate().map(|(k, (_, v))| cell(k, &v[i])).collect())).collect();
                ok(json!({ "columns": t.cols.iter().map(|c| c.0.clone()).collect::<Vec<_>>(), "rows": rows, "total": t.rows() }))
            }
            ("POST", "/api/import/csv") => {
                let name = tryj!(param("name").ok_or("falta name"));
                if dq::is_table(&self.meta, &name) {
                    return fail(400, "DQ031 No se pueden cargar filas en una tabla DirectQuery.");
                }
                let text = decode_csv_bytes(body);
                // load culture: ?culture= (the browser/OS language), else the project's `meta.culture`, else en-US
                let culture = param("culture").or_else(|| self.meta["culture"].as_str().map(String::from)).unwrap_or_else(|| "en-US".into());
                let typed = tryj!(parse_csv_typed(&text, &culture));
                let types: Vec<(String, infer::ColType)> = typed.iter().map(|(n, t, _)| (n.clone(), *t)).collect();
                self.model.set_table(&name, typed.into_iter().map(|(n, _, v)| (n, v)).collect());
                self.set_dtypes(&name, &types);
                self.forget_cleaning(&name);
                tryj!(self.recalc());
                // al reemplazar una tabla se quitan las relaciones cuyas columnas ya no existen (si no, ninguna consulta funciona)
                let tables = &self.model.tables;
                self.model.rels.retain(|r| [&r.from, &r.to].iter().all(|(t, c)| tables.iter().any(|x| x.name.eq_ignore_ascii_case(t) && x.col(c).is_some())));
                self.model.invalidate();
                ok(self.model_json())
            }
            ("POST", "/api/import/sample") => {
                self.load_sample();
                ok(self.model_json())
            }
            ("DELETE", "/api/table") => {
                let tn = tryj!(param("name").ok_or("falta name"));
                // keep_query: se desactiva la carga (la consulta, las medidas y los cálculos siguen)
                if param("keep_query").is_some() {
                    self.model.remove_table(&tn);
                } else {
                    let mut names = vec![tn.clone()];
                    let pre = format!("{}[", tn.to_lowercase());
                    names.extend(self.meta["tables"].as_object().into_iter().flatten()
                        .filter(|(_, v)| v["auto"].as_str().is_some_and(|s| s.to_lowercase().starts_with(&pre)))
                        .map(|(k, _)| k.clone()));
                    let snap = self.foto(&names);
                    self.delete_table(&tn);
                    self.load.remove(&tn);
                    // lo que dependía de la tabla queda con error, como en Desktop
                    self.recalc_all();
                    self.apilar(snap);
                    return ok(self.model_json());
                }
                self.load.remove(&tn);
                tryj!(self.recalc());
                ok(self.model_json())
            }
            ("POST", "/api/tables/rename") => {
                let j = tryj!(json_body());
                tryj!(self.rename_table(j["from"].as_str().unwrap_or(""), j["to"].as_str().unwrap_or("")));
                ok(self.model_json())
            }
            ("POST", "/api/columns/rename") => {
                let j = tryj!(json_body());
                let s = |k: &str| j[k].as_str().unwrap_or("");
                tryj!(self.rename_column(s("table"), s("from"), s("to"), j["m"].as_str()));
                ok(self.model_json())
            }
            ("POST", "/api/columns/delete") => {
                let j = tryj!(json_body());
                let s = |k: &str| j[k].as_str().unwrap_or("");
                tryj!(self.delete_column(s("table"), s("column"), j["m"].as_str()));
                ok(self.model_json())
            }
            ("POST", "/api/undo_delete") => {
                tryj!(self.restaurar_borrado());
                ok(self.model_json())
            }
            ("POST", "/api/relationships") => {
                let j = tryj!(json_body());
                let p = |v: &Json| (v[0].as_str().unwrap_or("").to_string(), v[1].as_str().unwrap_or("").to_string());
                tryj!(self.model.add_relationship(p(&j["from"]), p(&j["to"])).map_err(|e| e.0));
                if let Some(r) = self.model.rels.last_mut() {
                    r.active = j["active"].as_bool().unwrap_or(true);
                    r.both = j["both"].as_bool().unwrap_or(false);
                }
                self.model.invalidate();
                ok(self.model_json())
            }
            ("DELETE", "/api/relationships") => {
                self.model.remove_relationship(param("i").and_then(|i| i.parse().ok()).unwrap_or(usize::MAX));
                ok(self.model_json())
            }
            ("POST", "/api/measures/validate") => {
                let j = tryj!(json_body());
                let (home, expr) = (j["home"].as_str().unwrap_or(""), j["expression"].as_str().unwrap_or(""));
                match self.model.eval_expr(expr, home, &Ctx::default()) {
                    Ok(v) => ok(json!({ "ok": true, "value": value_json(&v) })),
                    Err(e) => ok(json!({ "ok": false, "error": e.0.trim_start_matches('#') })),
                }
            }
            ("POST", "/api/measures") => {
                let j = tryj!(json_body());
                let (name, home, expr) = (j["name"].as_str().unwrap_or("").trim(), j["home"].as_str().unwrap_or(""), j["expression"].as_str().unwrap_or(""));
                if name.is_empty() {
                    return fail(400, "la medida necesita un nombre");
                }
                tryj!(dax_parser::parse(expr).map_err(|e| format!("DAX inválido: {e}")));
                self.model.set_measure(name, home, expr);
                ok(self.model_json())
            }
            ("DELETE", "/api/measures") => {
                self.model.remove_measure(&tryj!(param("name").ok_or("falta name")));
                ok(self.model_json())
            }
            ("POST", "/api/dax") => {
                let j = tryj!(json_body());
                let src = j["query"].as_str().unwrap_or("");
                tryj!(dq::check_dax(self, src));
                let limit = j["limit"].as_u64().unwrap_or(1000) as usize;
                let roles: Vec<String> = j["as"].as_array().map_or(vec![], |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
                let _as_user = UserGuard::new(j["user"].as_str());
                let fmts = self.measure_fmts();
                let mut role_model;
                let model = if roles.is_empty() && j["user"].as_str().is_none_or(|u| u.trim().is_empty()) {
                    &mut self.model
                } else {
                    role_model = tryj!(self.rls_model(&roles));
                    &mut role_model
                };
                model.set_user_hierarchies(&self.meta["hierarchies"]);
                model.set_info_project_meta(&self.meta);
                model.set_measure_fmts(fmts);
                let res = model.run_dax(src);
                match res {
                    Ok(rs) => ok(json!({ "results": rs.iter().map(|r| json!({ "columns": r.columns, "dates": (0..r.columns.len()).filter(|k| r.rows.iter().any(|row| matches!(row[*k], Value::Date(_)))).collect::<Vec<_>>(), "total": r.rows.len(), "rows": r.rows.iter().take(limit).map(|row| row.iter().map(value_json).collect::<Vec<_>>()).collect::<Vec<_>>() })).collect::<Vec<_>>() })),
                    Err(e) => fail(400, e.0.trim_start_matches('#')),
                }
            }
            ("GET", "/api/dax/queries") => ok(self.dax_queries.clone()),
            ("PUT", "/api/dax/queries") => {
                self.dax_queries = dax_queries::normalize(&tryj!(json_body()));
                ok(json!({ "ok": true }))
            }
            ("PUT", "/api/meta") => {
                let j = tryj!(json_body());
                if !j.is_object() {
                    return fail(400, "meta debe ser un objeto");
                }
                self.meta = j;
                self.sync_sort();
                ok(self.model_json())
            }
            ("PUT", "/api/relationships") => {
                let j = tryj!(json_body());
                let i = tryj!(j["i"].as_u64().map(|i| i as usize).filter(|i| *i < self.model.rels.len()).ok_or("relación inexistente"));
                let p = |v: &Json| (v[0].as_str().unwrap_or("").to_string(), v[1].as_str().unwrap_or("").to_string());
                let (from, to) = (p(&j["from"]), p(&j["to"]));
                for (t, c) in [&from, &to] {
                    let ok_col = self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).is_some_and(|x| x.col(c).is_some());
                    if !ok_col {
                        return fail(400, format!("no existe la columna {t}[{c}]"));
                    }
                }
                let r = &mut self.model.rels[i];
                (r.from, r.to) = (from, to);
                r.active = j["active"].as_bool().unwrap_or(true);
                r.both = j["both"].as_bool().unwrap_or(false);
                self.model.invalidate();
                ok(self.model_json())
            }
            ("POST", "/api/dax/check") => {
                let j = tryj!(json_body());
                let src = j["query"].as_str().unwrap_or("");
                let r = if j["kind"] == "query" { dax_parser::parse_query(src).map(|_| ()) } else { dax_parser::parse(src).map(|_| ()) };
                ok(match r {
                    Ok(()) => json!({ "ok": true }),
                    Err(e) => json!({ "ok": false, "error": e.to_string() }),
                })
            }
            // new calculated table / column: evaluated once with the DAX engine and stored as data
            ("POST", "/api/calc/table") => {
                let j = tryj!(json_body());
                let (name, expr) = (j["name"].as_str().unwrap_or("").trim(), j["expression"].as_str().unwrap_or(""));
                if name.is_empty() {
                    return fail(400, "la tabla necesita un nombre");
                }
                tryj!(self.calc_table(name, expr));
                self.remember_calc(json!({ "kind": "table", "name": name, "expr": expr }));
                ok(self.model_json())
            }
            ("POST", "/api/calc/column") => {
                let j = tryj!(json_body());
                let (t, name, expr) = (j["table"].as_str().unwrap_or(""), j["name"].as_str().unwrap_or("").trim(), j["expression"].as_str().unwrap_or(""));
                if name.is_empty() {
                    return fail(400, "la columna necesita un nombre");
                }
                tryj!(self.calc_column(t, name, expr));
                self.remember_calc(json!({ "kind": "column", "table": t, "name": name, "expr": expr }));
                ok(self.model_json())
            }
            // deshacer una columna calculada (la usa la ventana con los cambios de MCP)
            ("DELETE", "/api/calc/column") => {
                let (t, name) = (tryj!(param("table").ok_or("falta table")), tryj!(param("name").ok_or("falta name")));
                let is_it = |c: &Json| c["kind"] == "column" && c["table"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&t)) && c["name"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&name));
                if !self.calcs.iter().any(is_it) {
                    return fail(404, "no existe esa columna calculada");
                }
                let used = format!("[{}]", name.to_lowercase());
                let end = |e: &(String, String)| e.0.eq_ignore_ascii_case(&t) && e.1.eq_ignore_ascii_case(&name);
                if self.model.rels.iter().any(|r| end(&r.from) || end(&r.to))
                    || self.model.measures.values().any(|m| format!("{m:?}").to_lowercase().contains(&used))
                    || self.calcs.iter().any(|c| !is_it(c) && c["expr"].as_str().is_some_and(|e| e.to_lowercase().contains(&used)))
                {
                    return fail(409, "no se puede borrar: una relación, medida o cálculo usa esa columna");
                }
                let calcs = self.calcs.clone();
                self.calcs.retain(|c| !is_it(c));
                let mut removed = None;
                if let Some((at, table)) = self.model.tables.iter_mut().enumerate().find(|x| x.1.name.eq_ignore_ascii_case(&t)) {
                    if let Some(i) = table.cols.iter().position(|c| c.0.eq_ignore_ascii_case(&name)) {
                        removed = Some((at, i, table.cols.remove(i)));
                    }
                }
                self.model.invalidate();
                if let Err(e) = self.recalc() {
                    // nada a medias: vuelven la definición y la columna
                    self.calcs = calcs;
                    if let Some((at, i, column)) = removed {
                        self.model.tables[at].cols.insert(i, column);
                    }
                    self.model.invalidate();
                    return fail(409, e);
                }
                ok(self.model_json())
            }
            // Sort by column: {table, column, by} ("by" empty clears it)
            ("POST", "/api/sortby") => {
                let j = tryj!(json_body());
                let (t, c, by) = (j["table"].as_str().unwrap_or(""), j["column"].as_str().unwrap_or(""), j["by"].as_str().unwrap_or(""));
                let tab = tryj!(self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).ok_or(format!("no existe la tabla {t}")));
                tryj!(tab.col(c).ok_or(format!("no existe la columna {t}[{c}]")));
                if !by.is_empty() {
                    tryj!(tab.col(by).ok_or(format!("no existe la columna {t}[{by}]")));
                    if by.eq_ignore_ascii_case(c) {
                        return fail(400, "una columna no puede ordenarse por sí misma");
                    }
                    // Desktop rejects keys that are not 1:1 with the column (each value has exactly one key and vice versa)
                    let (cv, bv) = (tab.col(c).unwrap(), tab.col(by).unwrap());
                    let (mut fwd, mut back) = (std::collections::HashMap::<String, String>::new(), std::collections::HashMap::<String, String>::new());
                    for (x, y) in cv.iter().zip(bv.iter()) {
                        let (x, y) = (format!("{x:?}"), format!("{y:?}"));
                        if fwd.insert(x.clone(), y.clone()).is_some_and(|o| o != y) || back.insert(y, x.clone()).is_some_and(|o| o != x) {
                            return fail(400, format!("no se puede ordenar {t}[{c}] por {t}[{by}]: la relación entre ambas columnas no es uno a uno"));
                        }
                    }
                }
                let key = format!("{}[{c}]", tab.name);
                if !self.meta.is_object() {
                    self.meta = json!({});
                }
                let cols = self.meta["cols"].as_object().cloned().unwrap_or_default();
                let mut cols = cols;
                let mut e = cols.get(&key).and_then(|x| x.as_object().cloned()).unwrap_or_default();
                if by.is_empty() { e.remove("sortby"); } else { e.insert("sortby".into(), json!(by)); }
                if e.is_empty() { cols.remove(&key); } else { cols.insert(key, Json::Object(e)); }
                self.meta["cols"] = Json::Object(cols);
                self.sync_sort();
                ok(self.model_json())
            }
            // Field parameter (Nuevo parámetro > Campos): {name, fields:[{label, ref}]}; ref is NAMEOF text such as 'T'[Col]
            // Display folder: `Carpeta\Sub` (several folders separated by `;`); a field, measure or table; empty = remove
            ("POST", "/api/displayfolder") => {
                let j = tryj!(json_body());
                let (bucket, key) = tryj!(self.meta_target(&j));
                let raw = j["folder"].as_str().unwrap_or("");
                if raw.chars().any(|c| c.is_control()) {
                    return fail(400, "el nombre de la carpeta contiene caracteres no válidos");
                }
                let folders: Vec<String> = raw
                    .split(';')
                    .map(|f| f.split('\\').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\\"))
                    .filter(|f| !f.is_empty())
                    .collect();
                self.set_meta_prop(bucket, &key, "folder", if folders.is_empty() { None } else { Some(json!(folders.join(";"))) });
                ok(self.model_json())
            }
            // Data category of a column; only the categories Desktop offers for its type (empty / Uncategorized = none)
            ("POST", "/api/datacategory") => {
                let j = tryj!(json_body());
                let (bucket, key) = tryj!(self.meta_target(&j));
                if bucket != "cols" {
                    return fail(400, "la categoría de datos solo se aplica a columnas");
                }
                let cat = j["category"].as_str().unwrap_or("");
                let (t, c) = key.strip_suffix(']').and_then(|x| x.split_once('[')).unwrap_or(("", ""));
                let tab = tryj!(self.model.tables.iter().find(|x| x.name == t).ok_or("tabla"));
                let first = tab.col(c).and_then(|v| v.iter().find(|x| **x != Value::Blank));
                let kind = match first {
                    Some(Value::Num(_) | Value::Currency(_) | Value::Int(_)) => "number",
                    Some(Value::Date(_)) => "date",
                    Some(Value::Bool(_)) => "bool",
                    _ => "text",
                };
                if cat.is_empty() || cat == "Uncategorized" || cat == "Regular" {
                    self.set_meta_prop("cols", &key, "cat", None);
                } else {
                    let allowed = data_categories(kind);
                    if !DATA_CATEGORIES.contains(&cat) {
                        return fail(400, format!("categoría de datos desconocida: {cat}"));
                    }
                    if !allowed.contains(&cat) {
                        return fail(400, format!("la categoría {cat} no es válida para una columna de tipo {kind}"));
                    }
                    self.set_meta_prop("cols", &key, "cat", Some(json!(cat)));
                }
                self.sync_sort();
                ok(self.model_json())
            }
            // Synonyms for Q&A: `synonyms` as a list or a comma-separated string; empty = remove
            ("POST", "/api/synonyms") => {
                let j = tryj!(json_body());
                let (bucket, key) = tryj!(self.meta_target(&j));
                let items: Vec<String> = match &j["synonyms"] {
                    Json::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
                    Json::String(s) => s.split(',').map(str::to_string).collect(),
                    _ => vec![],
                };
                let mut out: Vec<String> = vec![];
                for s in items.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    if s.chars().any(|c| c.is_control()) {
                        return fail(400, "un sinónimo contiene caracteres no válidos");
                    }
                    if !out.iter().any(|o| o.eq_ignore_ascii_case(s)) {
                        out.push(s.to_string());
                    }
                }
                self.set_meta_prop(bucket, &key, "syn", if out.is_empty() { None } else { Some(json!(out)) });
                ok(self.model_json())
            }
            ("POST", "/api/parameter/fields") => {
                let j = tryj!(json_body());
                let name = j["name"].as_str().unwrap_or("").trim().to_string();
                let items = tryj!(j["fields"].as_array().filter(|a| !a.is_empty()).ok_or("el parámetro necesita campos"));
                if name.is_empty() {
                    return fail(400, "el parámetro necesita un nombre");
                }
                let mut rows = vec![];
                for (i, f) in items.iter().enumerate() {
                    let (label, r) = (f["label"].as_str().unwrap_or(""), f["ref"].as_str().unwrap_or(""));
                    let Some((tb, col)) = r.rsplit_once('[') else { return fail(400, format!("referencia de campo inválida: {r}")) };
                    let (tb, col) = (tb.trim().trim_matches('\''), col.trim_end_matches(']'));
                    let known = self.model.tables.iter().any(|t| t.name.eq_ignore_ascii_case(tb) && t.col(col).is_some()) || self.model.measure_list().iter().any(|m| m.0.eq_ignore_ascii_case(col));
                    if !known {
                        return fail(400, format!("no existe el campo {r}"));
                    }
                    rows.push(format!("(\"{}\", NAMEOF('{}'[{}]), {i})", label.replace('"', "\"\""), tb.replace('\'', "''"), col));
                }
                // Desktop (es-ES) names the helper columns «<name> Campos» / «<name> Orden» (notes/14); the UI sends them, the API default stays English
                let fcol = j["fields_name"].as_str().map(str::trim).filter(|x| !x.is_empty()).map_or(format!("{name} Fields"), String::from);
                let ocol = j["order_name"].as_str().map(str::trim).filter(|x| !x.is_empty()).map_or(format!("{name} Order"), String::from);
                let (q, qf, qo) = (name.replace('"', "\"\""), fcol.replace('"', "\"\""), ocol.replace('"', "\"\""));
                let expr = format!("SELECTCOLUMNS({{{}}}, \"{q}\", [Value1], \"{qf}\", [Value2], \"{qo}\", [Value3])", rows.join(", "));
                tryj!(self.calc_table(&name, &expr));
                self.remember_calc(json!({ "kind": "table", "name": name, "expr": expr }));
                if !self.meta.is_object() {
                    self.meta = json!({});
                }
                self.meta["params"][&name] = json!({ "display": name, "fields": fcol, "order": ocol });
                for c in [name.clone(), fcol.clone()] {
                    self.meta["cols"][format!("{name}[{c}]")] = json!({ "sortby": ocol });
                }
                // like Desktop: the label column is the only visible one; the NAMEOF column and the order column are hidden, order is formatted "0"
                self.meta["cols"][format!("{name}[{fcol}]")]["hidden"] = json!(true);
                self.meta["cols"][format!("{name}[{ocol}]")] = json!({ "hidden": true, "fmt": { "s": "0" } });
                self.sync_sort();
                ok(self.model_json())
            }
            // What-if parameter: GENERATESERIES table + SELECTEDVALUE measure ({name, min, max, step, default})
            ("POST", "/api/parameter/whatif") => {
                let j = tryj!(json_body());
                let name = j["name"].as_str().unwrap_or("").trim().to_string();
                if name.is_empty() {
                    return fail(400, "el parámetro necesita un nombre");
                }
                let (min, max, step) = (j["min"].as_f64().unwrap_or(0.0), j["max"].as_f64().unwrap_or(100.0), j["step"].as_f64().unwrap_or(1.0));
                if !(step > 0.0) || max < min || !min.is_finite() || !max.is_finite() || !step.is_finite() {
                    return fail(400, "intervalo inválido: se necesita mínimo <= máximo y un incremento > 0");
                }
                if (max - min) / step > 1_000_000.0 {
                    return fail(400, "el parámetro tendría demasiados valores");
                }
                // optional: type int|float|fixed (fixed = GENERATESERIES(CURRENCY(..)) like Desktop), measure name (Desktop es-ES: «Valor de <name>»), default (absent = no default argument)
                let (ty, mname) = (j["type"].as_str().unwrap_or("float"), j["measure"].as_str().map(str::trim).filter(|x| !x.is_empty()).map_or(format!("{name} Value"), String::from));
                let q = name.replace('"', "\"\"");
                let ser = if ty == "fixed" { format!("GENERATESERIES(CURRENCY({min}), CURRENCY({max}), CURRENCY({step}))") } else { format!("GENERATESERIES({min}, {max}, {step})") };
                let expr = format!("SELECTCOLUMNS({ser}, \"{q}\", [Value])");
                tryj!(self.calc_table(&name, &expr));
                self.remember_calc(json!({ "kind": "table", "name": name, "expr": expr }));
                let col = format!("'{}'[{}]", name.replace('\'', "''"), name.replace(']', "]]"));
                let dax = match j["default"].as_f64() {
                    Some(d) => format!("SELECTEDVALUE({col}, {d})"),
                    None => format!("SELECTEDVALUE({col})"),
                };
                self.model.set_measure(&mname, &name, &dax);
                if !self.meta.is_object() {
                    self.meta = json!({});
                }
                // formats measured in Desktop 2.159 (notes/14): integer "0" on column and measure, fixed decimal a currency string, decimal none
                let fmt = match ty {
                    "int" => Some("0"),
                    "fixed" => Some(r"\$#,0.###############;-\$#,0.###############;\$#,0.###############"),
                    _ => None,
                };
                if let Some(f) = fmt {
                    self.meta["measures"][&mname]["fmt"] = json!({ "s": f });
                    if ty == "int" {
                        self.meta["cols"][format!("{name}[{name}]")]["fmt"] = json!({ "s": f });
                    }
                }
                self.meta["whatif"][&name] = json!({ "measure": mname, "min": min, "max": max, "step": step, "default": j["default"].clone(), "type": ty });
                ok(self.model_json())
            }
            // Calculation group (Vista de modelo > Grupo de cálculo): {name, column, precedence?, items:[{name, expr, fmt?}], replace?, old?}.
            // `replace` (or `old`, the previous table name when renaming) overwrites an existing group; the table has one row per item plus a hidden
            // `Ordinal` the name column sorts by; items keep the order of the array.
            ("POST", "/api/calcgroup") => {
                let j = tryj!(json_body());
                let name = j["name"].as_str().unwrap_or("").trim().to_string();
                let col = j["column"].as_str().unwrap_or("").trim().to_string();
                if name.is_empty() || col.is_empty() {
                    return fail(400, "el grupo de cálculo necesita un nombre y un nombre de columna");
                }
                let old = j["old"].as_str().map(str::trim).filter(|x| !x.is_empty()).unwrap_or(&name).to_string();
                let cur = self.model.calc_groups.iter().find(|g| g.table.eq_ignore_ascii_case(&old)).map(|g| (g.table.clone(), g.col.clone(), g.prec));
                if cur.is_some() && !j["replace"].as_bool().unwrap_or(false) && j["old"].is_null() {
                    return fail(400, format!("ya existe un grupo de cálculo llamado «{name}»"));
                }
                let renamed_to_other = !name.eq_ignore_ascii_case(&old);
                if self.model.tables.iter().any(|t| t.name.eq_ignore_ascii_case(&name)) && (cur.is_none() || renamed_to_other) {
                    return fail(400, format!("ya existe una tabla llamada «{name}»"));
                }
                if col.eq_ignore_ascii_case("Ordinal") {
                    return fail(400, "«Ordinal» está reservado para la columna de orden");
                }
                let arr = tryj!(j["items"].as_array().filter(|a| !a.is_empty()).ok_or("el grupo de cálculo necesita al menos un elemento"));
                let mut items: Vec<(String, String, Option<String>)> = vec![];
                for it in arr {
                    let n = it["name"].as_str().unwrap_or("").trim().to_string();
                    let e = it["expr"].as_str().unwrap_or("").to_string();
                    if n.is_empty() {
                        return fail(400, "un elemento de cálculo necesita un nombre");
                    }
                    if items.iter().any(|x| x.0.eq_ignore_ascii_case(&n)) {
                        return fail(400, format!("ya existe un elemento de cálculo llamado «{n}»"));
                    }
                    tryj!(dax_parser::parse(&e).map_err(|x| format!("DAX inválido en el elemento «{n}»: {x}")));
                    let f = it["fmt"].as_str().map(str::to_string).filter(|f| !f.trim().is_empty());
                    if let Some(f) = &f {
                        tryj!(dax_parser::parse(f).map_err(|x| format!("Cadena de formato dinámico inválida en el elemento «{n}»: {x}")));
                    }
                    items.push((n, e, f));
                }
                // Desktop (measured, notes/17): the first group has precedence 0, each new one the highest + 1
                let prec = j["precedence"].as_i64().or(cur.as_ref().map(|c| c.2)).unwrap_or_else(|| self.model.calc_groups.iter().map(|g| g.prec + 1).max().unwrap_or(0));
                if let Some((t, c, _)) = &cur {
                    self.model.remove_table(t);
                    self.meta_forget_cols(t, c);
                }
                self.model.set_calc_group(&name, &col, prec, items);
                if !self.meta.is_object() {
                    self.meta = json!({});
                }
                if j["discourage"].as_bool() == Some(true) {
                    self.meta["discourageImplicit"] = json!(true); // Desktop: the first group turns on «desaconsejar medidas implícitas» (notes/17)
                }
                self.meta["cols"][format!("{name}[{col}]")] = json!({ "sortby": "Ordinal" });
                self.meta["cols"][format!("{name}[Ordinal]")] = json!({ "hidden": true, "fmt": { "s": "0" } });
                self.sync_sort();
                ok(self.model_json())
            }
            ("DELETE", "/api/calcgroup") => {
                let name = tryj!(param("name").ok_or("falta name"));
                let Some((t, c)) = self.model.calc_groups.iter().find(|g| g.table.eq_ignore_ascii_case(&name)).map(|g| (g.table.clone(), g.col.clone())) else { return fail(404, format!("no existe el grupo de cálculo «{name}»")) };
                self.model.remove_table(&t);
                self.meta_forget_cols(&t, &c);
                self.sync_sort();
                ok(self.model_json())
            }
            // Roles (Administrar roles): {name, filters: {Table: "DAX boolean expression"}}
            ("POST", "/api/roles") => {
                let j = tryj!(json_body());
                let name = j["name"].as_str().unwrap_or("").trim().to_string();
                if name.is_empty() {
                    return fail(400, "el rol necesita un nombre");
                }
                let filters = tryj!(j["filters"].as_object().cloned().ok_or("el rol necesita filters"));
                for (t, e) in &filters {
                    if dq::is_table(&self.meta, t) { return fail(400, dq::ROLE_ERROR); }
                    tryj!(self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).ok_or(format!("no existe la tabla {t}")));
                    tryj!(dax_parser::parse(e.as_str().unwrap_or("")).map_err(|x| format!("DAX inválido en {t}: {x}")));
                }
                if !self.meta.is_object() {
                    self.meta = json!({});
                }
                let mut roles = self.meta["roles"].as_array().cloned().unwrap_or_default();
                // al editar un rol se conservan sus miembros y permisos de objeto (`tmsl`)
                let tmsl = roles.iter().find(|r| r["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&name))).map(|r| r["tmsl"].clone()).unwrap_or(Json::Null);
                roles.retain(|r| !r["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&name)));
                let mut role = json!({ "name": name, "filters": filters });
                if tmsl.is_object() {
                    role["tmsl"] = tmsl;
                }
                roles.push(role);
                let previous = self.meta["roles"].take();
                self.meta["roles"] = Json::Array(roles);
                // validate against the data now so a broken filter is reported when it is defined
                if let Err(error) = self.rls_model(&[name]) {
                    self.meta["roles"] = previous;
                    return fail(400, error);
                }
                self.model.set_roles(&self.meta["roles"]);
                ok(self.model_json())
            }
            ("DELETE", "/api/roles") => {
                let name = tryj!(param("name").ok_or("falta name"));
                if let Some(a) = self.meta["roles"].as_array().cloned() {
                    self.meta["roles"] = Json::Array(a.into_iter().filter(|r| !r["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&name))).collect());
                    self.model.set_roles(&self.meta["roles"]);
                }
                ok(self.model_json())
            }
            // User hierarchy: {table, name, levels:[col,...]}
            ("POST", "/api/hierarchy") => {
                let j = tryj!(json_body());
                let (t, name) = (j["table"].as_str().unwrap_or(""), j["name"].as_str().unwrap_or("").trim());
                let levels: Vec<String> = j["levels"].as_array().map_or(vec![], |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
                // Desktop's «Crear jerarquía» starts with the field itself as the only level: one level is enough (levels are added afterwards)
                if name.is_empty() || levels.is_empty() {
                    return fail(400, "una jerarquía necesita nombre y al menos un nivel");
                }
                let tab = tryj!(self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).ok_or(format!("no existe la tabla {t}")));
                for l in &levels {
                    tryj!(tab.col(l).ok_or(format!("no existe la columna {t}[{l}]")));
                }
                let tn = tab.name.clone();
                if !self.meta.is_object() {
                    self.meta = json!({});
                }
                let mut hs = self.meta["hierarchies"].as_array().cloned().unwrap_or_default();
                hs.retain(|h| !(h["table"] == json!(tn) && h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))));
                hs.push(json!({ "table": tn, "name": name, "levels": levels }));
                self.meta["hierarchies"] = Json::Array(hs);
                ok(self.model_json())
            }
            // Edit a hierarchy: {table, name, to?: new name, levels?: [col,...]} (rename, add/remove/reorder levels); a visual using it follows on the client
            ("PUT", "/api/hierarchy") => {
                let j = tryj!(json_body());
                let (t, name) = (j["table"].as_str().unwrap_or(""), j["name"].as_str().unwrap_or(""));
                let mut hs = self.meta["hierarchies"].as_array().cloned().unwrap_or_default();
                let i = tryj!(hs.iter().position(|h| h["table"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(t)) && h["name"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(name))).ok_or(format!("no existe la jerarquía {t}.{name}")));
                let tn = hs[i]["table"].as_str().unwrap_or("").to_string();
                if let Some(to) = j["to"].as_str().map(str::trim) {
                    if to.is_empty() {
                        return fail(400, "el nombre no puede estar vacío");
                    }
                    if hs.iter().enumerate().any(|(k, h)| k != i && h["table"] == json!(tn) && h["name"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(to))) {
                        return fail(400, format!("ya existe la jerarquía {to}"));
                    }
                    hs[i]["name"] = json!(to);
                }
                if let Some(a) = j["levels"].as_array() {
                    let levels: Vec<String> = a.iter().filter_map(|x| x.as_str().map(String::from)).collect();
                    if levels.is_empty() {
                        return fail(400, "una jerarquía necesita al menos un nivel");
                    }
                    let tab = tryj!(self.model.tables.iter().find(|x| x.name == tn).ok_or(format!("no existe la tabla {tn}")));
                    for l in &levels {
                        tryj!(tab.col(l).ok_or(format!("no existe la columna {tn}[{l}]")));
                    }
                    if let Some(names) = hs[i]["levelNames"].as_array() {
                        let mut by_column = std::collections::HashMap::<_, std::collections::VecDeque<_>>::new();
                        for (column, name) in hs[i]["levels"].as_array().into_iter().flatten().zip(names) {
                            if let Some(column) = column.as_str() {
                                by_column.entry(column.to_ascii_lowercase()).or_default().push_back(name.clone());
                            }
                        }
                        let names: Vec<_> = levels.iter().map(|column| {
                            by_column.get_mut(&column.to_ascii_lowercase()).and_then(|names| names.pop_front())
                                .unwrap_or_else(|| json!(column))
                        }).collect();
                        hs[i]["levelNames"] = json!(names);
                    }
                    hs[i]["levels"] = json!(levels);
                }
                self.meta["hierarchies"] = Json::Array(hs);
                ok(self.model_json())
            }
            ("DELETE", "/api/hierarchy") => {
                let (t, name) = (tryj!(param("table").ok_or("falta table")), tryj!(param("name").ok_or("falta name")));
                let hs = self.meta["hierarchies"].as_array().cloned().unwrap_or_default();
                let n0 = hs.len();
                let hs: Vec<Json> = hs.into_iter().filter(|h| !(h["table"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&t)) && h["name"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&name)))).collect();
                if hs.len() == n0 {
                    return fail(404, format!("no existe la jerarquía {t}.{name}"));
                }
                self.meta["hierarchies"] = Json::Array(hs);
                ok(self.model_json())
            }
            // Mark as date table: the column must hold unique, non-blank dates
            ("POST", "/api/datetable") => {
                let j = tryj!(json_body());
                let (t, c) = (j["table"].as_str().unwrap_or(""), j["column"].as_str().unwrap_or(""));
                let tab = tryj!(self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(t)).ok_or(format!("no existe la tabla {t}")));
                let col = tryj!(tab.col(c).ok_or(format!("no existe la columna {t}[{c}]")));
                if col.iter().any(|v| !matches!(v, Value::Date(_))) {
                    return fail(400, "la columna de fecha no puede tener vacíos ni valores que no sean fechas");
                }
                let mut seen = std::collections::HashSet::new();
                if !col.iter().all(|v| seen.insert(v.key())) {
                    return fail(400, "la columna de fecha debe tener valores únicos");
                }
                let tn = tab.name.clone();
                let real = tab.cols.iter().find(|x| x.0.eq_ignore_ascii_case(c)).map_or(c.to_string(), |x| x.0.clone());
                // Desktop: the date column also becomes the table's key; one marked column per table (not measured: see notes/18)
                self.meta["tables"][&tn]["date"] = json!(real);
                self.sync_sort();
                ok(self.model_json())
            }
            ("DELETE", "/api/datetable") => {
                let t = tryj!(param("table").ok_or("falta table"));
                let tn = tryj!(self.model.tables.iter().find(|x| x.name.eq_ignore_ascii_case(&t)).map(|x| x.name.clone()).ok_or(format!("no existe la tabla {t}")));
                self.set_meta_prop("tables", &tn, "date", None);
                self.sync_sort();
                ok(self.model_json())
            }
            // Auto date/time: hidden LocalDateTable (Date, Year, QuarterNo, Quarter, MonthNo, Month, Day) related to the column
            ("POST", "/api/autodate") => {
                let j = tryj!(json_body());
                tryj!(self.auto_date(j["table"].as_str().unwrap_or(""), j["column"].as_str().unwrap_or(""), j["culture"].as_str()));
                ok(self.model_json())
            }
            // «Fecha y hora automáticas»: {enabled, culture?} creates (or removes) the LocalDateTable of every date column of the file; the flag lives in meta.autodate
            ("POST", "/api/autodate/all") => {
                let j = tryj!(json_body());
                let on = j["enabled"].as_bool().unwrap_or(true);
                if !self.meta.is_object() {
                    self.meta = json!({});
                }
                self.meta["autodate"] = json!(on);
                if on {
                    let cols: Vec<(String, String)> = self
                        .model
                        .tables
                        .iter()
                        .filter(|t| !self.meta["tables"][&t.name]["auto"].is_string() && !t.name.starts_with("LocalDateTable_"))
                        .flat_map(|t| t.cols.iter().filter(|c| c.1.iter().any(|v| matches!(v, Value::Date(_))) && self.meta["tables"][&t.name]["date"].as_str() != Some(c.0.as_str())).map(|c| (t.name.clone(), c.0.clone())).collect::<Vec<_>>())
                        .collect();
                    for (t, c) in cols {
                        if !self.model.tables.iter().any(|x| x.name == format!("LocalDateTable_{t}_{c}")) {
                            tryj!(self.auto_date(&t, &c, j["culture"].as_str()));
                        }
                    }
                } else {
                    let autos: Vec<String> = self.model.tables.iter().filter(|t| self.meta["tables"][&t.name]["auto"].is_string()).map(|t| t.name.clone()).collect();
                    for n in autos {
                        self.remove_auto_date(&n);
                    }
                    tryj!(self.recalc());
                }
                ok(self.model_json())
            }
            ("DELETE", "/api/autodate") => {
                let n = tryj!(param("name").ok_or("falta name"));
                if !self.meta["tables"][&n]["auto"].is_string() {
                    return fail(404, format!("{n} no es una tabla de fecha automática"));
                }
                self.remove_auto_date(&n);
                tryj!(self.recalc());
                ok(self.model_json())
            }
            ("POST", "/api/measures/rename") => {
                let j = tryj!(json_body());
                tryj!(self.rename_measure(j["from"].as_str().unwrap_or(""), j["to"].as_str().unwrap_or("")));
                ok(self.model_json())
            }
            // Refresh all: Power Query queries, then calculated tables and columns in dependency order.
            ("POST", "/api/refresh") => {
                let kept = tryj!(self.refresh_all());
                ok(self.refreshed_json(kept))
            }
            ("POST", "/api/import/pbix") => self.upload_pbix(body),
            ("POST", "/api/import_pbip") => {
                let j = tryj!(json_body());
                let confirmed: Option<Vec<String>> = j["confirm_paths"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
                match self.import_pbip_checked(j["path"].as_str().unwrap_or(""), confirmed.as_deref()) {
                    Ok(mut r) => {
                        if r["ok"] == true {
                            if let Some(ms) = j["path"].as_str().and_then(|p| std::fs::metadata(p).ok())
                                .and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
                                r["modifiedMs"] = json!(ms.as_millis() as u64);
                            }
                        }
                        if r["ok"] == true && !dq::sources(&self.meta).is_empty() {
                            dq::discard_rows(self);
                            r["dq"] = dq::status(self);
                            r["model"] = self.model_json();
                        }
                        ok(r)
                    }
                    Err((st, m)) => fail(st, m),
                }
            }
            ("POST", "/api/export_pbip") => {
                let j = tryj!(json_body());
                match self.export_pbip(j["dir"].as_str().unwrap_or(""), j["name"].as_str()) {
                    Ok(r) => ok(r),
                    Err((st, m)) => fail(st, m),
                }
            }
            ("POST", "/api/export_pbit") => {
                let j = tryj!(json_body());
                match self.export_pbit(j["path"].as_str().unwrap_or(""), j["replace"].as_bool() == Some(true), j["description"].as_str().unwrap_or("")) {
                    Ok(r) => ok(r),
                    Err((st, m)) => fail(st, m),
                }
            }
            ("POST", "/api/export_pbix") => {
                let j = tryj!(json_body());
                match self.export_pbix(j["path"].as_str().unwrap_or(""), j["replace"].as_bool() == Some(true), j["description"].as_str().unwrap_or("")) {
                    Ok(r) => ok(r),
                    Err((st, m)) => fail(st, m),
                }
            }
            ("POST", "/api/export_parquet") => {
                let j = tryj!(json_body());
                let name = j["table"].as_str().unwrap_or("");
                match self.export_parquet(name) {
                    Ok(body) => Resp { status: 200, ctype: "application/vnd.apache.parquet", body },
                    Err((status, message)) => fail(status, message),
                }
            }
            ("POST", "/api/export_model") => {
                let j = tryj!(json_body());
                match self.export_model(j["kind"].as_str().unwrap_or(""), j["dir"].as_str().unwrap_or("")) {
                    Ok(r) => ok(r),
                    Err((st, m)) => fail(st, m),
                }
            }
            ("POST", "/api/m/parse") => {
                let j = tryj!(json_body());
                ok(json!({"error": pq_m::parse(j["m"].as_str().unwrap_or("")).err()}))
            }
            ("POST", "/api/m/run") => {
                let request = tryj!(dq::m_preview(self, tryj!(json_body())));
                scripting::run_query(&pq_api::Context::new(self), &request)
            }
            ("POST", "/api/m/steps") => {
                let request = tryj!(dq::m_preview(self, tryj!(json_body())));
                ok(tryj!(scripting::query_steps(&pq_api::Context::new(self), request)))
            }
            ("GET", "/api/odbc/sources") => ok(odbc_api::sources()),
            ("POST", "/api/odbc/credentials") => {
                let info = tryj!(odbc_api::credentials(&tryj!(json_body())));
                self.odbc_confirmed.extend(info["path"].as_str().map(String::from));
                ok(info)
            }
            ("DELETE", "/api/odbc/credentials") => ok(odbc_api::forget(param("path"))),
            ("POST", "/api/queries") => {
                let j = tryj!(json_body());
                let (name, m) = (j["name"].as_str().unwrap_or("").trim().to_string(), j["m"].as_str().unwrap_or("").to_string());
                if name.is_empty() {
                    return fail(400, "la consulta necesita un nombre");
                }
                let load = j["load"].as_bool().unwrap_or(false);
                // deshacer o rehacer una limpieza: los datos acompañan a la consulta sin releer el origen
                if !load && pq_cleanup::query_m(self, &name).is_some_and(|old| old != m) {
                    pq_cleanup::restore(self, &name, &m);
                    if j["virtual"] == true {
                        self.states.set_virtual(self.project_serial, &name, &m);
                        return ok(self.model_json());
                    }
                }
                if j["storage"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("directQuery")) || dq::is_table(&self.meta, &name) {
                    tryj!(dq::register(self, &name, &m, &j["columns"]));
                } else if j["load"].as_bool().unwrap_or(false) && !pq_api::is_param(&m) && !j["noload"].as_bool().unwrap_or(false) {
                    tryj!(self.load_query(&name, &m));
                    tryj!(self.recalc());
                }
                self.qmeta.insert(name.to_lowercase(), json!({ "group": j["group"], "noload": j["noload"].as_bool().unwrap_or(false) }));
                match self.queries.iter_mut().find(|q| q.0.eq_ignore_ascii_case(&name)) {
                    Some(q) => *q = (name, m),
                    None => self.queries.push((name, m)),
                }
                ok(self.model_json())
            }
            ("DELETE", "/api/queries") => {
                let name = tryj!(param("name").ok_or("falta name"));
                self.queries.retain(|q| !q.0.eq_ignore_ascii_case(&name));
                self.qmeta.remove(&name.to_lowercase());
                ok(self.model_json())
            }
            ("POST", "/api/queries/refresh") => {
                let kept = tryj!(self.refresh_all());
                if !body.is_empty() {
                    let opts = tryj!(json_body());
                    if let Some(added) = opts["newExcelTables"].as_array().filter(|a| !a.is_empty()) {
                        self.detect_excel_relationships(added);
                    }
                }
                ok(self.refreshed_json(kept))
            }
            ("GET", "/api/dq/status") => ok(dq::status(self)),
            ("POST", "/api/dq/confirm") => ok(tryj!(dq::confirm(self, &tryj!(json_body())))),
            ("POST", "/api/query") => ok(tryj!(self.query(&tryj!(json_body())))),
            ("GET", "/api/report") => ok(self.report.clone()),
            ("PUT", "/api/report") => {
                // quien va a publicar escribe solo sobre el informe que tiene delante, no sobre el de otra ventana
                if param("serial").is_some_and(|s| s != self.project_serial.to_string()) {
                    return fail(409, compartir_ui::CAMBIADO);
                }
                let j = tryj!(json_body());
                if !j["pages"].is_array() {
                    return fail(400, "el informe necesita pages");
                }
                if let Some(t) = j["title"].as_str() {
                    self.name = t.to_string();
                }
                self.report = j;
                ok(json!({ "ok": true }))
            }
            ("GET", "/api/trust") => ok(self.reads_pending(None).unwrap_or_else(|| json!({ "ok": true }))),
            ("POST", "/api/trust") => {
                let j = tryj!(json_body());
                let confirmed: Vec<String> = j["confirm_paths"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                match self.reads_pending(Some(&confirmed)) {
                    Some(p) => ok(p),
                    None => {
                        self.pending_reads = None;
                        ok(json!({ "ok": true }))
                    }
                }
            }
            // protegido: sale ya cifrado, así que todo lo que lo guarde escribe cifrado
            ("GET", "/api/project") => {
                let skeleton = self.project_skeleton();
                let document = self.model.case_document(&skeleton);
                match &self.proteccion {
                    Some(p) => match p.sellar(&document) {
                        Ok(texto) => Resp { status: 200, ctype: "application/json", body: texto.into_bytes() },
                        Err(e) => fail(500, e),
                    },
                    None => match serde_json::to_vec(&document) {
                        Ok(body) => Resp { status: 200, ctype: "application/json; charset=utf-8", body },
                        Err(e) => fail(500, e),
                    },
                }
            }
            ("GET", "/api/proteccion") => ok(json!({ "protegido": self.proteccion.is_some() })),
            ("POST", "/api/proteccion") => {
                if !self.local {
                    return fail(403, "Proteger con contraseña requiere el servidor local.");
                }
                let mut j = tryj!(json_body());
                if j["quitar"] == true {
                    self.proteccion = None;
                } else {
                    let password = tomar_contrasena(&mut j).unwrap_or_default();
                    self.proteccion = Some(std::sync::Arc::new(tryj!(proteccion::Proteccion::nueva(&password))));
                }
                ok(json!({ "ok": true, "protegido": self.proteccion.is_some() }))
            }
            ("POST", "/api/project") => {
                // las celdas se leen directas a columnas: un objeto por celda ocupaba más de 1 GB con 1 M de filas
                let (mut j, cells) = tryj!(dax_eval::read_case(body).map_err(|e| format!("JSON inválido: {e}")));
                let mut cells = Some(cells);
                let mut abierta = None;
                if proteccion::es_protegido(&j) {
                    // lo que añade la interfaz viaja junto al sobre, no dentro
                    let password = tomar_contrasena(&mut j);
                    let extras: Vec<(String, Json)> = ["path", "confirm_paths"].into_iter()
                        .filter_map(|k| j.as_object_mut()?.remove(k).map(|v| (k.to_string(), v))).collect();
                    let Some(password) = password else { return ok(json!({ "status": "pending_password" })) };
                    let (mut claro, p) = match proteccion::abrir(&j, &password) {
                        Ok(r) => r,
                        Err(e) => return fail(403, e),
                    };
                    if let Some(o) = claro.as_object_mut() {
                        o.remove("confirm_paths");
                        o.remove("path");
                        o.extend(extras);
                    }
                    j = claro;
                    cells = None;
                    abierta = Some(std::sync::Arc::new(p));
                }
                // Un documento JSON no puede declarar su propia carpeta de confianza.
                let confirmed: Option<Vec<String>> = j["confirm_paths"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
                let qs = pbip::queries_of(&j);
                if !qs.is_empty() {
                    let path = j["path"].as_str().or(j["file"].as_str()).unwrap_or(j["name"].as_str().unwrap_or("proyecto"));
                    let meta = if j["meta"].is_object() { j["meta"].clone() } else { json!({}) };
                    if let Some(p) = trust::pending_with_storage(&qs, &meta, path, std::path::Path::new(""), confirmed.as_deref()) {
                        return ok(p);
                    }
                }
                tryj!(self.open_document(&j, cells));
                self.proteccion = abierta;
                ok(self.model_json())
            }
            _ => fail(404, format!("no existe {method} {path}")),
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// La saca del cuerpo para que no quede en el JSON y la borra de memoria al soltarla.
fn tomar_contrasena(j: &mut Json) -> Option<zeroize::Zeroizing<String>> {
    match j.as_object_mut()?.remove("contrasena")? {
        Json::String(s) => Some(zeroize::Zeroizing::new(s)),
        _ => None,
    }
}

fn m_cell(v: &pq_m::Value) -> Value {
    use pq_m::Value as M;
    match v {
        M::Null | M::Err(_) => Value::Blank,
        M::Num(n) => Value::Num(*n),
        M::Bool(b) => Value::Bool(*b),
        M::Text(s) => Value::Str(s.clone().into()),
        M::Date(d) => Value::Date(d * 86400),
        M::DateTime(s) | M::DateTimeZone(s, _) => Value::Date(s.div_euclid(10_000_000)),
        other => Value::Str(other.show().into()),
    }
}

/// `m_cell` de una celda que ya no se necesita: el texto repetido no se vuelve a copiar.
fn m_take_cell(cell: pq_m::Value, shared: &mut dax_eval::SharedText) -> Value {
    match cell {
        pq_m::Value::Text(s) => Value::Str(shared.get(&s)),
        other => m_cell(&other),
    }
}

/// Las columnas de una tabla que ya no se necesita: cada fila se libera al pasarla y los textos no se copian.
fn m_take_columns(t: pq_m::Table) -> Vec<(String, Vec<Value>)> {
    let n = t.rows.len();
    let mut columns: Vec<(String, Vec<Value>)> = t.cols.into_iter().map(|c| (c, Vec::with_capacity(n))).collect();
    let mut shared: Vec<dax_eval::SharedText> = columns.iter().map(|_| Default::default()).collect();
    for row in t.rows {
        for ((column, shared), cell) in columns.iter_mut().zip(&mut shared).zip(row) {
            column.1.push(m_take_cell(cell, shared));
        }
    }
    columns
}

/// A query result as model columns: a table as is, a list as one column, anything else as one cell.
fn m_columns(v: &pq_m::Value) -> Result<Vec<(String, Vec<Value>)>, String> {
    use pq_m::Value as M;
    Ok(match v {
        M::Table(t) => t.cols.iter().enumerate().map(|(i, c)| (c.clone(), t.rows.iter().map(|r| m_cell(&r[i])).collect())).collect(),
        M::List(l) => vec![("Value".into(), l.iter().map(m_cell).collect())],
        M::Record(r) => r.iter().map(|(k, x)| (k.clone(), vec![m_cell(x)])).collect(),
        M::Func(_) | M::Type(_) | M::Binary(_) => return Err(format!("la consulta devuelve un valor de tipo {} que no se puede cargar", v.type_name())),
        other => vec![("Value".into(), vec![m_cell(other)])],
    })
}

fn agg_name(a: &str) -> &'static str {
    match a {
        "SUM" => "Suma",
        "AVERAGE" => "Promedio",
        "MIN" => "Mínimo",
        "MAX" => "Máximo",
        "COUNT" | "COUNTA" => "Recuento",
        "MEDIAN" => "Mediana",
        "STDEV.S" => "Desv. estándar",
        "VAR.S" => "Varianza",
        "FIRST" => "Primero",
        "LAST" => "Último",
        _ => "Recuento distinto",
    }
}

pub fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Bytes of a CSV as text: UTF-16 (LE or BE) when a byte order mark says so, otherwise UTF-8, or Windows-1252 when the bytes are not UTF-8; the BOM is dropped.
/// Same rule as `Csv.Document` in the M engine (pq_m keeps its decoder private).
fn decode_csv_bytes(b: &[u8]) -> std::borrow::Cow<'_, str> {
    let u16s = |rest: &[u8], be: bool| -> String {
        let u: Vec<u16> = rest.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&u)
    };
    match b {
        [0xFF, 0xFE, rest @ ..] => u16s(rest, false).into(),
        [0xFE, 0xFF, rest @ ..] => u16s(rest, true).into(),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest),
        // UTF-8, lo corriente: se lee donde está, sin copiar el archivo entero
        _ => std::str::from_utf8(b).map_or_else(|_| pq_m::decode_ansi(b).into(), Into::into),
    }
}

/// CSV with header row; delimiter `,` `;` or tab (the most frequent in the header); quoted fields; types inferred per column.
pub fn parse_csv(text: &str) -> Result<Vec<(String, Vec<Value>)>, String> {
    Ok(parse_csv_typed(text, "en-US")?.into_iter().map(|(n, _, v)| (n, v)).collect())
}

/// Regional format of Windows («Formato regional», not the display language), as a BCP 47 tag: Desktop writes numbers with it.
/// `BINAM_LOCALE` overrides it (tests); empty elsewhere, and the UI then falls back to the browser language.
pub fn system_locale() -> String {
    let raw = std::env::var("BINAM_LOCALE").ok().filter(|x| !x.is_empty()).or_else(os_locale).unwrap_or_default();
    locale_tag(&raw)
}

/// El desplegable «Formato» guarda `{t, d}`; los formatos de archivo solo entienden la cadena `s`.
fn fill_format_string(f: &mut Json, locale: &str) {
    if f["s"].is_string() {
        return;
    }
    let d = f["d"].as_u64().unwrap_or(2).min(15) as usize;
    let z = if d == 0 { String::new() } else { format!(".{}", "0".repeat(d)) };
    let s = match f["t"].as_str() {
        Some("int") => "#,0".to_string(),
        Some("dec") => format!("#,0{z}"),
        Some("pct") => format!("0{z}%;-0{z}%;0{z}%"),
        Some("cur") => {
            let (pre, post) = match locale {
                "es-PY" => ("\"₲\" ", ""),
                "pt-BR" => ("\"R$\" ", ""),
                "en-GB" => ("£", ""),
                "es-ES" | "de-DE" | "fr-FR" | "it-IT" | "pt-PT" => ("", " €"),
                _ => ("\\$", ""),
            };
            format!("{pre}#,0{z}{post};-{pre}#,0{z}{post};{pre}#,0{z}{post}")
        }
        _ => return,
    };
    f["s"] = json!(s);
}

#[test]
fn dropdown_formats_get_a_format_string() {
    let s = |t: &str, d: u64, l: &str| {
        let mut f = json!({ "t": t, "d": d });
        fill_format_string(&mut f, l);
        f["s"].as_str().unwrap().to_string()
    };
    assert_eq!(s("pct", 1, "es-ES"), "0.0%;-0.0%;0.0%");
    assert_eq!(s("int", 2, "es-ES"), "#,0");
    assert_eq!(s("dec", 0, "es-ES"), "#,0");
    assert_eq!(s("cur", 2, "es-ES"), "#,0.00 €;-#,0.00 €;#,0.00 €");
    assert_eq!(s("cur", 0, "en-US"), "\\$#,0;-\\$#,0;\\$#,0");
}

/// `es-ES_tradnl` -> `es-ES`; anything that is not a plain tag is dropped (the value goes into an HTML attribute).
fn locale_tag(raw: &str) -> String {
    let tag = raw.split(['_', '.']).next().unwrap_or("");
    if tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') { tag.into() } else { String::new() }
}

#[cfg(windows)]
fn os_locale() -> Option<String> {
    let mut buf = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
    // SAFETY: the buffer is valid for the length passed; the call writes at most that many units.
    let n = unsafe { windows_sys::Win32::Globalization::GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
}

#[cfg(not(windows))]
fn os_locale() -> Option<String> {
    None
}

#[test]
fn locale_goes_into_the_page() {
    assert_eq!(locale_tag("es-MX"), "es-MX");
    assert_eq!(locale_tag("es-ES_tradnl"), "es-ES");
    assert_eq!(locale_tag("x\"><script>"), "");
    assert!(INDEX.contains("data-locale=\"{{BINAM_LOCALE}}\""));
}

/// `parse_csv` with the load culture (decimal/group separators, day/month order) and the Desktop column type of each column.
pub fn parse_csv_typed(text: &str, culture: &str) -> Result<Vec<(String, infer::ColType, Vec<Value>)>, String> {
    let columns = csv_text_columns(text)?;
    // las columnas se infieren por separado: con archivos grandes, una por núcleo (tres como mucho: cada una ocupa memoria mientras se infiere); cada una suelta su texto al terminar
    let threads = if text.len() < 1 << 20 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(columns.len()).min(3) };
    let total = columns.len();
    let pending = std::sync::Mutex::new(columns.into_iter().enumerate());
    let done = std::sync::Mutex::new((0..total).map(|_| None).collect::<Vec<_>>());
    let work = || loop {
        let Some((i, (name, column))) = pending.lock().unwrap().next() else { break };
        let (ty, values) = infer::infer_typed(&column.iter().collect::<Vec<_>>(), culture);
        done.lock().unwrap()[i] = Some((name, ty, values));
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(work);
        }
        work();
    });
    Ok(done.into_inner().unwrap().into_iter().flatten().collect())
}

/// Celdas de una columna de un CSV, seguidas en un solo texto (una `String` por celda pesa varias veces más).
#[derive(Default)]
pub(crate) struct CsvColumn {
    text: String,
    ends: Vec<u32>,
}

impl CsvColumn {
    fn push(&mut self, cell: &str) {
        self.text.push_str(cell);
        // el cuerpo de una petición está limitado a 512 MB, lejos de los 4 GB
        self.ends.push(self.text.len() as u32);
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &str> + '_ {
        self.ends.iter().scan(0, |start, &end| {
            let cell = &self.text[*start..end as usize];
            *start = end as usize;
            Some(cell)
        })
    }
}

const MAX_PADDED_CELLS: usize = 20_000_000;

/// Columnas de un CSV tal como están escritas, sin inferir tipos.
pub(crate) fn csv_text_columns(text: &str) -> Result<Vec<(String, CsvColumn)>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().ok_or("el CSV está vacío")?;
    let delim = [',', ';', '\t'].into_iter().max_by_key(|d| first.matches(*d).count()).unwrap();
    // la primera fila es la cabecera; el resto va directo a su columna, sin guardar las filas
    let mut header: Vec<String> = vec![];
    let mut columns: Option<Vec<(String, CsvColumn)>> = None;
    let (mut field, mut at, mut quoted) = (String::new(), 0, false);
    let mut padded = 0;
    let mut chars = text.chars().peekable();
    loop {
        let c = chars.next();
        let (end_field, end_row) = match (c, quoted) {
            (Some('"'), true) if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
                (false, false)
            }
            (Some('"'), _) => {
                quoted = !quoted;
                (false, false)
            }
            (Some(c), false) if c == delim => (true, false),
            (Some('\r'), false) => (false, false),
            (Some('\n'), false) => (true, true),
            (Some(c), _) => {
                field.push(c);
                (false, false)
            }
            // última fila sin salto de línea
            (None, _) => {
                let pending = !field.is_empty() || at > 0;
                (pending, pending)
            }
        };
        if end_field {
            match &mut columns {
                None => header.push(field.clone()),
                Some(columns) => {
                    if let Some((_, column)) = columns.get_mut(at) {
                        column.push(&field);
                    }
                }
            }
            field.clear();
            at += 1;
        }
        if end_row {
            match &mut columns {
                None => columns = Some(csv_header(&header)),
                Some(columns) => {
                    // rellenar filas cortas no puede convertir un archivo de 1 MB en gigabytes
                    padded += columns.len().saturating_sub(at);
                    if padded > MAX_PADDED_CELLS {
                        return Err("el CSV tiene demasiadas celdas vacías por filas incompletas".into());
                    }
                    columns.iter_mut().skip(at).for_each(|(_, column)| column.push(""));
                }
            }
            at = 0;
        }
        if c.is_none() {
            break;
        }
    }
    columns.ok_or_else(|| "el CSV está vacío".into())
}

fn csv_header(header: &[String]) -> Vec<(String, CsvColumn)> {
    let mut names: Vec<String> = vec![];
    for (i, h) in header.iter().enumerate() {
        let mut n = h.trim().to_string();
        if n.is_empty() {
            n = format!("Columna{}", i + 1);
        }
        // duplicate headers get `_1`, `_2`... as Table.PromoteHeaders does (oracle: `a;a` -> `a`, `a_1`)
        let base = n.clone();
        let mut k = 0;
        while names.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
            k += 1;
            n = format!("{base}_{k}");
        }
        names.push(n);
    }
    names.into_iter().map(|name| (name, CsvColumn::default())).collect()
}

fn exact_i64(value: &Value) -> Option<i64> {
    match *value {
        Value::Int(n) => Some(n),
        Value::Num(n) | Value::Currency(n) if n.fract() == 0.0 && n >= i64::MIN as f64 && n < -(i64::MIN as f64) => {
            Some(n as i64)
        }
        _ => None,
    }
}

fn filter_i64(value: &Json) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

/// Advanced-filter predicate on a JSON cell. Dates compare by ISO day, numbers numerically, text case-insensitively.
fn cmp_match(op: &str, x: &Json, a: &Json) -> bool {
    let blank = x.is_null() || x.as_str() == Some("");
    match op {
        "blank" => return blank,
        "nblank" => return !blank,
        _ => {}
    }
    if x.is_null() {
        return matches!(op, "ne" | "ncontains" | "nstarts" | "nends");
    }
    let txt = |j: &Json| match j {
        Json::String(s) => s.clone(),
        o => o.to_string(),
    };
    let (sx, sa) = (txt(x), txt(a));
    let ord = if let (Some(p), Some(q)) = (x.as_f64(), a.as_f64().or_else(|| sa.parse().ok())) {
        match (x.as_i64(), filter_i64(a)) {
            (Some(p), Some(q)) => Some(p.cmp(&q)),
            (Some(p), None) if !q.is_nan() => Some(dax_eval::cmp_values(&Value::int(p), &Value::Num(q))),
            (None, Some(q)) if !p.is_nan() => Some(dax_eval::cmp_values(&Value::Num(p), &Value::int(q))),
            _ => p.partial_cmp(&q),
        }
    } else if looks_like_date(&sa) && sx.len() >= 10 {
        Some(sx[..10].cmp(&sa[..10]))
    } else {
        Some(sx.to_lowercase().cmp(&sa.to_lowercase()))
    };
    let (lx, la) = (sx.to_lowercase(), sa.to_lowercase());
    use std::cmp::Ordering::*;
    match op {
        "eq" => ord == Some(Equal),
        "ne" => ord != Some(Equal),
        "lt" => ord == Some(Less),
        "le" => matches!(ord, Some(Less | Equal)),
        "gt" => ord == Some(Greater),
        "ge" => matches!(ord, Some(Greater | Equal)),
        "contains" => lx.contains(&la),
        "ncontains" => !lx.contains(&la),
        "starts" => lx.starts_with(&la),
        "nstarts" => !lx.starts_with(&la),
        "ends" => lx.ends_with(&la),
        "nends" => !lx.ends_with(&la),
        _ => true,
    }
}

/// Replace bare `[from]` references (measures; `Table[col]` is left alone) outside string literals.
pub fn rename_refs(expr: &str, from: &str, to: &str) -> String {
    let c: Vec<char> = expr.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        match c[i] {
            '"' => {
                out.push('"');
                i += 1;
                while i < c.len() {
                    out.push(c[i]);
                    if c[i] == '"' {
                        if c.get(i + 1) == Some(&'"') { i += 1; out.push('"') } else { break }
                    }
                    i += 1;
                }
            }
            '[' => {
                let bare = !out.chars().last().is_some_and(|p| p.is_alphanumeric() || p == '_' || p == '\'');
                let mut name = String::new();
                let mut j = i + 1;
                while j < c.len() {
                    if c[j] == ']' {
                        if c.get(j + 1) == Some(&']') { name.push(']'); j += 1 } else { break }
                    } else {
                        name.push(c[j])
                    }
                    j += 1;
                }
                if bare && name.eq_ignore_ascii_case(from) {
                    out.push_str(&format!("[{}]", to.replace(']', "]]")));
                } else {
                    out.extend(&c[i..=j.min(c.len() - 1)]);
                }
                i = j;
            }
            ch => out.push(ch),
        }
        i += 1;
    }
    out
}

/// One CSV column read with the en-US culture (see `infer::infer_typed` for the culture-aware version).
pub fn infer_column(raw: &[&str]) -> Vec<Value> {
    infer::infer_typed(raw, "en-US").1
}

#[test]
fn enteros_sin_tipo_declarado_se_guardan_como_int64() {
    let mut app = App::new();
    app.open_project(&json!({
        "tables": {"V": {"columns": [{"name": "Id", "values": [1, null, 3]}, {"name": "Precio", "values": [1, 2.5]}, {"name": "Tasa", "values": [1, 2]}]}},
        "relationships": [], "measures": {},
        "meta": {"cols": {"V[Tasa]": {"dtype": "decimal"}}}
    })).unwrap();
    let types: Vec<u32> = app.pbix_tables()[0].columns.iter().map(|c| c.data_type).collect();
    assert_eq!(types, [6, 8, 8]);
}

#[test]
fn parquet_exporta_enteros_grandes_y_nulos() {
    use pbi_formats::{write_parquet, ParquetColumn, ParquetValues};

    let id = 9_007_199_254_740_993_i64;
    let mut app = App::new();
    app.open_project(&json!({
        "tables": {"T": {"columns": [
            {"name": "Id", "values": [1, null, id]},
            {"name": "Decimal", "values": [1, null, id]}
        ]}},
        "relationships": [], "measures": {},
        "meta": {"cols": {"T[Decimal]": {"dtype": "decimal"}}}
    })).unwrap();
    let mut expected = Vec::new();
    write_parquet(&mut expected, "T", &[
        ParquetColumn { name: "Id", values: ParquetValues::Integer(&[Some(1), None, Some(id)]) },
        ParquetColumn { name: "Decimal", values: ParquetValues::Decimal(&[Some(1.0), None, Some(id as f64)]) },
    ]).unwrap();
    assert_eq!(app.export_parquet("T").unwrap(), expected);
}

#[test]
fn filtros_avanzados_distinguen_enteros_vecinos() {
    let lower = 9_007_199_254_740_992_i64;
    let upper = lower + 1;
    for filter in [json!(upper), json!(upper.to_string())] {
        assert!(cmp_match("eq", &json!(upper), &filter));
        assert!(!cmp_match("eq", &json!(lower as f64), &filter));
        assert!(cmp_match("lt", &json!(lower as f64), &filter));
    }
    assert!(!cmp_match("eq", &json!(i64::MAX), &json!(i64::MAX as u64 + 1)));
}

#[test]
fn refresh_preserves_declared_text_columns() {
    let mut app = App::new();
    app.open_project(&json!({
        "tables": {"DimDate": {"columns": [
            {"name": "Year", "values": ["2024"]},
            {"name": "Is Weekend", "values": ["TRUE"]},
            {"name": "Day", "values": [1]}
        ]}},
        "relationships": [], "measures": {},
        "meta": {"cols": {"DimDate[Year]": {"dtype": "text"}, "DimDate[Is Weekend]": {"dtype": "text"}}}
    })).unwrap();
    app.load_query("DimDate", "#table({\"Year\", \"Is Weekend\", \"Day\"}, {{2025, false, 2}, {null, true, 3}})").unwrap();
    let tables = app.pbix_tables();
    assert_eq!(tables[0].columns[0].data_type, 2);
    assert_eq!(tables[0].columns[0].values, [pbi_formats::datamodel::Value::Str("2025".into()), pbi_formats::datamodel::Value::Null]);
    assert_eq!(tables[0].columns[1].data_type, 2);
    assert_eq!(tables[0].columns[2].data_type, 6);
}

#[test]
fn empty_project_page_starts_in_full_hd() {
    let app = App::new();
    let project = app.project_json();
    let size = &project["report"]["pages"][0]["size"];
    assert_eq!(size, &json!({"type": "16:9", "w": 1920, "h": 1080, "va": "mid"}));
}

#[test]
fn pbix_upload_reaches_binary_importer() {
    let mut app = App::new();
    let body = b"{\"name\":\"Ventas.pbix\"}\nPK\x03\x04";
    assert_eq!(app.handle("POST", "/api/import/pbix", body).status, 403);
    app.local = true;
    assert_eq!(app.handle("POST", "/api/import/pbix", body).status, 422);
    let bad_name = b"{\"name\":\"../Ventas.pbix\"}\nPK\x03\x04";
    assert_eq!(app.handle("POST", "/api/import/pbix", bad_name).status, 400);
}

#[cfg(test)]
mod source_fixes {
    use super::*;

    #[test]
    fn ansi_upload_is_decoded_and_utf8_is_kept() {
        assert_eq!(decode_csv_bytes(b"Pe\xf1a"), "Peña");
        assert_eq!(decode_csv_bytes("Peña".as_bytes()), "Peña");
    }

    #[test]
    fn emptied_query_keeps_column_types() {
        let mut app = App::default();
        app.load_query("T", "#table(type table [v = Int64.Type], {{1}})").unwrap();
        app.load_query("T", "#table(type table [v = Int64.Type], {})").unwrap();
        let v = &app.model.tables.iter().find(|t| t.name == "T").unwrap().cols[0].1;
        assert_eq!(app.col_dtype("T", "v", v), "decimal");
    }
}

#[cfg(test)]
mod refresh_report_tests {
    use super::*;

    #[test]
    fn una_buena_y_una_rota_dan_ambos_resultados() {
        for tracked in [false, true] {
            let mut app = App::new();
            app.queries = vec![("Mala".into(), "error \"rota\"".into()), ("Buena".into(), "#table({\"v\"}, {{1}, {2}})".into())];
            if tracked {
                app.load.insert("Mala".into(), json!({ "status": "ok" }));
            }
            let r = app.refresh_report(&|f| f());
            assert_eq!(r.len(), 2, "{r:?}");
            assert!(r[0].error.as_deref().is_some_and(|e| e.contains("rota")), "{r:?}");
            assert_eq!((r[1].error.as_deref(), r[1].rows), (None, 2), "{r:?}");
        }
    }
}

#[test]
fn project_opened_from_argument_requires_trust_on_refresh() {
    let mut app = App::new();
    let doc = json!({
        "tables": {}, "relationships": [], "measures": {},
        "report": empty_report(false),
        "queries": [{"name": "Datos", "m": "File.Contents(archivo)"}]
    });
    app.open_project_file(&doc, std::path::Path::new("recibido.binam")).unwrap();
    assert_eq!(app.handle("POST", "/api/refresh", b"{}").status, 409);
    let mut doc = doc;
    doc["queries"] = json!([{"name": "Datos", "m": "#table({\"a\"}, {{1}})"}]);
    app.open_project_file(&doc, std::path::Path::new("propio.binam")).unwrap();
    app.queries.push(("Nueva".into(), "File.Contents(\"C:/propio.csv\")".into()));
    assert!(app.reads_pending(None).is_none());
}

pub mod version_nueva;
mod version_red;
pub mod recuperacion;

#[cfg(test)]
mod guia_tests {
    use super::*;

    #[test]
    fn fechas_sin_argumentos_y_tabla_reemplazada() {
        let mut app = App::new();
        app.load_sample();
        for f in ["DATESYTD", "DATEADD", "FIRSTDATE", "SAMEPERIODLASTYEAR", "PREVIOUSMONTH", "DATESBETWEEN"] {
            assert!(app.model.run_dax(&format!("EVALUATE ROW(\"x\", {f}())")).is_err(), "{f}");
        }
        assert_eq!(app.handle("POST", "/api/import/csv?name=Ventas", b"a,b\n1,2\n").status, 200);
        assert!(app.model.run_dax("EVALUATE ROW(\"x\", SUM(Ventas[a]))").is_ok());
    }
}
