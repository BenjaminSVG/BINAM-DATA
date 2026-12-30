//! Open a Power BI project (PBIP / TMDL / model.bim) with its data: runs the separate `binam-data-convert`
//! executable (ext/dashcraft, never linked here), opens the project it prints and loads every table with the
//! existing Power Query / calculation machinery. A table whose source cannot be read stays empty with its schema.

use super::App;
use serde_json::{json, Value as Json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_OUT: u64 = 64 << 20;

type E = (u16, String);

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "binam-data-convert.exe"
    } else {
        "binam-data-convert"
    }
}

/// Sufijo único de los temporales: el reloj solo puede repetirse entre dos hilos.
pub(crate) fn temp_stamp() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{nanos}_{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

static PINNED: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();

/// Conector MCP: el convertidor se fija al arrancar, solo desde la instalacion (junto al ejecutable) o desde
/// `BINAM_CONVERT` con ruta absoluta (configuracion del lanzador). Nunca se busca por carpetas de trabajo.
pub(crate) fn pin_convert() {
    let found = match std::env::var_os("BINAM_CONVERT") {
        Some(p) => Some(PathBuf::from(p)).filter(|p| p.is_absolute()),
        None => std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(exe_name()))),
    };
    let _ = PINNED.set(found.filter(|p| p.is_file()).ok_or_else(|| "No se encuentra el convertidor binam-data-convert.".to_string()));
}

/// `BINAM_CONVERT`, next to this executable, or `ext/dashcraft/target/{release,debug}` above it (debug builds: also the cwd).
pub fn find_convert() -> Result<PathBuf, String> {
    if let Some(pinned) = PINNED.get() {
        return pinned.clone();
    }
    if let Some(p) = std::env::var_os("BINAM_CONVERT") {
        let p = PathBuf::from(p);
        return if p.is_file() { Ok(p) } else { Err(format!("BINAM_CONVERT apunta a un archivo que no existe: {}", p.display())) };
    }
    let cwd = std::env::current_dir().ok().filter(|_| cfg!(debug_assertions));
    let cands = convert_candidates(std::env::current_exe().ok(), cwd);
    cands.into_iter().find(|p| p.is_file()).ok_or_else(|| "No se encuentra el convertidor binam-data-convert (junto al ejecutable, en la variable BINAM_CONVERT o en ext/dashcraft/target). Sin él no se pueden abrir proyectos de informe.".to_string())
}

/// `cwd` puede ser la carpeta de un archivo recibido: un programa instalado no busca ejecutables ahí.
fn convert_candidates(exe: Option<PathBuf>, cwd: Option<PathBuf>) -> Vec<PathBuf> {
    let mut cands = vec![];
    if let Some(d) = exe.as_deref().and_then(Path::parent) {
        cands.push(d.join(exe_name()));
    }
    let mut starts: Vec<PathBuf> = exe.iter().flat_map(|e| e.ancestors().skip(1).map(Path::to_path_buf).collect::<Vec<_>>()).collect();
    if let Some(c) = cwd {
        starts.extend(c.ancestors().map(Path::to_path_buf));
    }
    for a in starts {
        for prof in ["release", "debug"] {
            cands.push(a.join("ext").join("dashcraft").join("target").join(prof).join(exe_name()));
        }
    }
    cands
}

#[test]
fn the_converter_is_searched_in_the_cwd_only_when_asked() {
    let cwd = std::env::temp_dir().join("recibido");
    let exe = std::env::temp_dir().join("programa").join("BinamData.exe");
    assert!(convert_candidates(Some(exe.clone()), None).iter().all(|p| !p.starts_with(&cwd)));
    assert!(convert_candidates(Some(exe), Some(cwd.clone())).iter().any(|p| p.starts_with(&cwd)));
}

fn exit_msg(code: Option<i32>) -> String {
    match code {
        Some(2) => "uso incorrecto del convertidor",
        Some(3) => "formato no soportado (los .pbix y .zip aún no se abren; usa un .pbip, un .pbit, una carpeta TMDL o model.bim)",
        Some(4) => "el proyecto tiene errores de sintaxis o JSON",
        Some(5) => "el proyecto supera un límite de seguridad (tamaño, profundidad o enlaces simbólicos)",
        Some(6) => "no se pudo leer el proyecto (error de E/S)",
        Some(7) => "el modelo es remoto (conexión a un conjunto de datos publicado): no hay definición local que abrir",
        _ => "el convertidor terminó con error",
    }
    .to_string()
}

/// Run `binam-data-convert import-model <path>` without a shell: 60 s limit, 64 MiB of stdout.
fn run_convert(exe: &Path, path: &str) -> Result<Json, E> {
    run_convert_args(exe, &["import-model", path])
}

fn run_convert_args(exe: &Path, args: &[&str]) -> Result<Json, E> {
    run_convert_input(exe, args, None)
}

/// El proyecto para el convertidor: un temporal, o `-` y los bytes por la entrada estándar si el informe está protegido.
fn run_convert_project(exe: &Path, command: &str, rest: &[&str], project: &Json, tag: &str, protegido: bool) -> Result<Json, E> {
    let text = zeroize::Zeroizing::new(project.to_string().into_bytes());
    if protegido {
        return run_convert_input(exe, &[&[command, "-"], rest].concat(), Some(text));
    }
    let tmp = std::env::temp_dir().join(format!("binam_{tag}_{}_{}.json", std::process::id(), temp_stamp()));
    std::fs::write(&tmp, &*text).map_err(|e| (500, format!("no se pudo preparar la exportación: {e}")))?;
    let tmps = tmp.to_string_lossy().into_owned();
    let r = run_convert_input(exe, &[&[command, tmps.as_str()], rest].concat(), None);
    let _ = std::fs::remove_file(&tmp);
    r
}

fn run_convert_input(exe: &Path, args: &[&str], input: Option<zeroize::Zeroizing<Vec<u8>>>) -> Result<Json, E> {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| (500, format!("No se pudo ejecutar el convertidor {}: {e}", exe.display())))?;
    if let (Some(mut pipe), Some(input)) = (child.stdin.take(), input) {
        std::thread::spawn(move || std::io::Write::write_all(&mut pipe, &input));
    }
    let mut out = child.stdout.take().ok_or((500, "sin salida del convertidor".to_string()))?;
    let capped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = capped.clone();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut out).take(MAX_OUT + 1).read_to_end(&mut buf);
        flag.store(buf.len() as u64 > MAX_OUT, std::sync::atomic::Ordering::SeqCst);
        buf
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if start.elapsed() > TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err((504, "El convertidor superó el tiempo máximo (60 s)".into()));
                }
                // the cap was hit: the reader returned while the child still writes
                if capped.load(std::sync::atomic::Ordering::SeqCst) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err((413, "La salida del convertidor supera 64 MiB".into()));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err((500, format!("convertidor: {e}"))),
        }
    };
    let buf = reader.join().unwrap_or_default();
    if buf.len() as u64 > MAX_OUT {
        return Err((413, "La salida del convertidor supera 64 MiB".into()));
    }
    let j: Option<Json> = serde_json::from_slice(&buf).ok();
    if !status.success() {
        let detail = j.as_ref().and_then(|j| j["error"]["message"].as_str().or(j["error"].as_str()).or(j["message"].as_str())).map(|s| format!(": {s}")).unwrap_or_default();
        let exporting = matches!(args.first(), Some(&"export-pbip") | Some(&"export-pbit"));
        let st = if status.code() == Some(6) && !exporting { 404 } else { 422 };
        let what = if args.first() == Some(&"export-pbit") { "No se pudo guardar la plantilla de informe" } else if exporting { "No se pudo guardar el PBIP" } else { "No se pudo abrir el proyecto de informe" };
        let reason = if exporting && status.code() == Some(6) { "no se pudo escribir el archivo (el destino existe o no es accesible)".to_string() } else { exit_msg(status.code()) };
        return Err((st, format!("{what}: {reason}{detail}")));
    }
    let j = j.ok_or((422, "El convertidor no devolvió JSON válido".to_string()))?;
    if j["ok"] != true {
        return Err((422, format!("No se pudo abrir el proyecto de informe: {}", j["error"].as_str().unwrap_or("respuesta no válida"))));
    }
    Ok(j)
}

/// `[(name, m)]` of a project document, as `open_project` reads them.
pub(crate) fn queries_of(project: &Json) -> Vec<(String, String)> {
    project["queries"].as_array().map_or(vec![], |a| a.iter().filter_map(|q| Some((q["name"].as_str()?.to_string(), q["m"].as_str()?.to_string()))).collect())
}

impl App {
    /// Write the current project as a new PBIP (TMDL model + PBIR report) inside `dir`. Loopback only; never overwrites.
    pub fn export_pbip(&mut self, dir: &str, name: Option<&str>) -> Result<Json, E> {
        if !self.local {
            return Err((403, "Guardar como PBIP solo está permitido en un servidor local (loopback)".into()));
        }
        let dir = dir.trim();
        if dir.is_empty() || dir.starts_with('-') {
            return Err((400, "carpeta de destino no válida".into()));
        }
        if !super::trust::write_allowed(dir) {
            return Err((403, "Binam Data solo guarda en carpetas elegidas en el cuadro de diálogo de guardado".into()));
        }
        let exe = find_convert().map_err(|e| (501, e))?;
        let mut pj = self.export_project_json();
        if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
            pj["name"] = json!(n);
        }
        run_convert_project(&exe, "export-pbip", &[dir], &pj, "export", self.proteccion.is_some())
    }

    /// Write the current project as a Power BI template (`.pbit`: model, Power Query and report, no data) at `path`.
    /// Loopback only; the extension must be `.pbit`. An existing file is replaced only with `replace` (the native Save dialog already asked).
    pub fn export_pbit(&mut self, path: &str, replace: bool, description: &str) -> Result<Json, E> {
        if path.trim() == "-" {
            return Err((400, "ruta de destino no válida".into()));
        }
        if !super::trust::write_allowed(path.trim()) {
            return Err((403, "Binam Data solo guarda en carpetas elegidas en el cuadro de diálogo de guardado".into()));
        }
        self.check_unsaved(false)?;
        let r = self.export_pbit_unchecked(path, replace, description)?;
        // informe sin cambios desde que se abrio el .pbix: sus partes originales (Layout, temas, recursos) viajan intactas
        let fp = self.model_fingerprint();
        let parts = self.original_pbix.as_ref().map(|o| o.parts_for(&self.report, fp, false)).unwrap_or_default();
        if !parts.is_empty() {
            let path = path.trim();
            let bytes = std::fs::read(path).map_err(|e| (500, format!("{path}: {e}")))?;
            let original = self.original_pbix.as_ref().map(|o| &o.zip);
            let bytes = pbi_formats::pbix_write::pbit_with_original_report(&bytes, &parts, original).map_err(|e| (500, format!("no se pudo conservar el informe original: {e}")))?;
            std::fs::write(path, bytes).map_err(|e| (500, format!("{path}: {e}")))?;
        }
        Ok(r)
    }

    /// Sin comprobar las carpetas concedidas: lo usa `export_pbix` para su plantilla intermedia (ya comprobo su propio destino).
    pub(crate) fn export_pbit_unchecked(&mut self, path: &str, replace: bool, description: &str) -> Result<Json, E> {
        if !self.local {
            return Err((403, "Guardar como plantilla solo está permitido en un servidor local (loopback)".into()));
        }
        let path = path.trim();
        // "-" solo lo pide `export_pbix` con un informe protegido: la plantilla intermedia vuelve en memoria
        let memoria = path == "-";
        if path.is_empty() || (path.starts_with('-') && !memoria) {
            return Err((400, "ruta de destino no válida".into()));
        }
        if !memoria && !path.to_ascii_lowercase().ends_with(".pbit") {
            return Err((400, "la plantilla debe tener la extensión .pbit".into()));
        }
        let exe = find_convert().map_err(|e| (501, e))?;
        let mut pj = self.export_project_json();
        if let Some(stem) = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.is_empty()) {
            pj["name"] = json!(stem);
        }
        if !description.trim().is_empty() {
            pj["description"] = json!(description.trim());
        }
        let mut rest = vec![path];
        if replace {
            rest.push("--replace");
        }
        run_convert_project(&exe, "export-pbit", &rest, &pj, "pbit", self.proteccion.is_some())
    }

    /// Export only the semantic model as `bim` (one text file) or `tmdl` (folder layout). Returns `{files:[{path,text}]}`;
    /// with `dir` (loopback only) the TMDL files are written into a new folder `<dir>/<name>_TMDL` (never overwritten).
    pub fn export_model(&mut self, kind: &str, dir: &str) -> Result<Json, E> {
        if kind != "bim" && kind != "tmdl" {
            return Err((400, "tipo de exportación no válido (bim o tmdl)".into()));
        }
        let exe = find_convert().map_err(|e| (501, e))?;
        let pj = self.export_project_json();
        let mut r = run_convert_project(&exe, "export-model", &[kind], &pj, "model", self.proteccion.is_some())?;
        let dir = dir.trim();
        if kind == "tmdl" && !dir.is_empty() {
            if !self.local {
                return Err((403, "Guardar en una carpeta solo está permitido en un servidor local (loopback)".into()));
            }
            if dir.starts_with('-') {
                return Err((400, "carpeta de destino no válida".into()));
            }
            if !super::trust::write_allowed(dir) {
                return Err((403, "Binam Data solo guarda en carpetas elegidas en el cuadro de diálogo de guardado".into()));
            }
            let name = r["name"].as_str().unwrap_or("Modelo").to_string();
            let root = Path::new(dir).join(format!("{name}_TMDL"));
            if root.exists() {
                return Err((409, format!("{} ya existe; no se sobrescribe", root.display())));
            }
            for f in r["files"].as_array().cloned().unwrap_or_default() {
                let rel = f["path"].as_str().unwrap_or("");
                let ok = !rel.is_empty() && Path::new(rel).components().all(|c| matches!(c, std::path::Component::Normal(_)));
                if !ok {
                    return Err((500, format!("ruta de salida no válida: {rel}")));
                }
                let p = root.join(rel);
                if let Some(par) = p.parent() {
                    std::fs::create_dir_all(par).map_err(|e| (500, format!("{}: {e}", par.display())))?;
                }
                std::fs::write(&p, f["text"].as_str().unwrap_or("")).map_err(|e| (500, format!("{}: {e}", p.display())))?;
            }
            r["dir"] = json!(root.to_string_lossy());
            r["files"] = json!([]);
        }
        Ok(r)
    }

    /// Open a PBIP / TMDL / model.bim by path and load its data. Only on a loopback server (same policy as `File.Contents`).
    /// Abrir sin confirmacion previa: con rutas externas devuelve el estado pendiente (ver `import_pbip_checked`).
    pub fn import_pbip(&mut self, path: &str) -> Result<Json, E> {
        self.import_pbip_checked(path, None)
    }

    /// Con consultas M que leen fuera de la carpeta del proyecto devuelve `{ok:false, status:"pending_confirmation", external_paths}` sin abrir
    /// nada ni cargar datos; se abre solo cuando `confirmed` trae exactamente esa lista (decision 3, `trust.rs`).
    pub fn import_pbip_checked(&mut self, path: &str, confirmed: Option<&[String]>) -> Result<Json, E> {
        if !self.local {
            return Err((403, "Abrir proyectos de informe desde una ruta solo está permitido en un servidor local (loopback)".into()));
        }
        let path = path.trim();
        if path.is_empty() {
            return Err((400, "falta la ruta del proyecto".into()));
        }
        if path.starts_with('-') {
            return Err((400, "ruta no válida".into()));
        }
        if !Path::new(path).exists() {
            return Err((404, format!("No existe la ruta: {path}")));
        }
        if path.to_ascii_lowercase().ends_with(".pbix") {
            return self.import_pbix_checked(path, confirmed); // el DataModel lo lee pbi_formats (pbix.rs); el informe pasa por una plantilla .pbit intermedia
        }
        let exe = find_convert().map_err(|e| (501, e))?;
        let conv = run_convert(&exe, path)?;
        let project = conv["project"].clone();
        let root = super::trust::project_root(Path::new(path));
        let queries = queries_of(&project);
        let authorized = if let Some(pending) = super::trust::pending(&queries, path, &root, None) {
            let paths = super::trust::flat(pending["external"].as_array().map(Vec::as_slice).unwrap_or_default());
            if !super::trust::confirmed_matches(confirmed, &paths) {
                return Ok(pending);
            }
            true
        } else {
            false
        };
        self.open_project(&project).map_err(|e| (422, e))?;

        // which tables load from M, which are calculated, which cannot be loaded here
        let tables: Vec<String> = project["tables"].as_object().map_or(vec![], |o| o.keys().cloned().collect());
        let parts = conv["partitions"].as_array().cloned().unwrap_or_default();
        // contrato DirectQuery (T1): `meta.storage[tabla] = {mode, source}`; el convertidor ya lo emite y esto lo
        // respalda para fuentes que no lo traigan (p. ej. una particion `mode: directQuery` sin metadatos extra)
        {
            let mut storage = self.meta["storage"].as_object().cloned().unwrap_or_default();
            let mut changed = false;
            for t in &tables {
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
        let is_calc = |calcs: &Vec<Json>, t: &str| calcs.iter().any(|c| c["kind"] == "table" && c["name"] == t);
        let has_query = |app: &App, t: &str| app.queries.iter().any(|(n, m)| n == t && !super::pq_api::is_param(m) && app.qmeta.get(&n.to_lowercase()).map_or(true, |x| x["noload"] != true));
        let mut load: std::collections::BTreeMap<String, Json> = Default::default();
        for t in &tables {
            let mine: Vec<&Json> = parts.iter().filter(|p| p["table"] == t.as_str()).collect();
            let kind = |p: &&Json| p["kind"].as_str().unwrap_or("m").to_string();
            let pmode = |p: &&Json| p["mode"].as_str().unwrap_or("import").to_string();
            let remote = |p: &&Json| !matches!(kind(p).as_str(), "m" | "calculated" | "calculationGroup") || pmode(p).eq_ignore_ascii_case("directquery");
            let loadable = has_query(self, t) || is_calc(&self.calcs, t);
            let skip = if !mine.is_empty() && mine.iter().all(remote) {
                if mine.iter().all(|p| pmode(p).eq_ignore_ascii_case("directquery")) {
                    Some(("directquery", "Tabla DirectQuery: Binam Data aún no consulta en vivo".to_string()))
                } else {
                    Some(("skipped", format!("origen remoto, DirectQuery o de tipo «{}»: tabla vacía", kind(&mine[0]))))
                }
            } else if mine.iter().any(|p| kind(p) == "calculationGroup") {
                Some(("skipped", "grupo de cálculo: sus elementos son las filas".to_string()))
            } else if !loadable {
                Some(("skipped", "sin consulta M ni expresión DAX: tabla vacía".to_string()))
            } else {
                None
            };
            load.insert(
                t.clone(),
                match skip {
                    Some((st, m)) => json!({ "status": st, "message": m }),
                    None => json!({ "status": "error", "message": "sin cargar" }),
                },
            );
        }
        self.load = load;
        self.project_serial += 1;

        // M queries (parameters and functions resolve through the saved queries); a failure is recorded per table
        for (n, m) in self.queries.clone() {
            if super::pq_api::is_param(&m) || self.qmeta.get(&n.to_lowercase()).is_some_and(|x| x["noload"] == true) || self.load.get(&n).is_some_and(|x| matches!(x["status"].as_str(), Some("skipped" | "directquery"))) {
                continue;
            }
            if authorized {
                let _ = self.load_query(&n, &m);
            } else if super::trust::has_project_folder(path) {
                let _ = pq_m::with_local_root(&root, || self.load_query(&n, &m));
            } else {
                // sin rutas declaradas no hay lecturas (`source_grant`); OData y ODBC remotos los decide la política de red
                let _ = self.load_query(&n, &m);
            }
        }
        // calculated tables and columns
        let errs = self.recalc_all();
        let calc_tables: Vec<String> = self.calcs.iter().filter(|c| c["kind"] == "table").filter_map(|c| c["name"].as_str().map(str::to_string)).collect();
        for t in calc_tables {
            if self.load.get(&t).is_some_and(|x| x["status"] == "skipped") {
                continue;
            }
            if !errs.iter().any(|e| e.0 == t) {
                let rows = self.model.tables.iter().find(|x| x.name == t).map_or(0, |x| x.rows());
                self.load.insert(t, json!({ "status": "ok", "rows": rows }));
            }
        }
        for (t, e) in errs {
            self.load.insert(t, json!({ "status": "error", "message": e }));
        }

        let mut warnings: Vec<String> = conv["diagnostics"].as_array().map_or(vec![], |a| {
            a.iter().filter(|d| matches!(d["severity"].as_str(), Some("warning" | "error"))).map(|d| format!("[{}] {}", d["code"].as_str().unwrap_or("?"), d["message"].as_str().unwrap_or(""))).collect()
        });
        for (t, st) in &self.load {
            match st["status"].as_str() {
                Some("error") => warnings.push(format!("Datos no cargados en {t}: {}", st["message"].as_str().unwrap_or(""))),
                Some("skipped") | Some("directquery") => warnings.push(format!("{t}: {}", st["message"].as_str().unwrap_or("omitida"))),
                _ => {}
            }
        }
        Ok(json!({ "ok": true, "name": self.name, "summary": conv["summary"], "diagnostics": conv["diagnostics"], "warnings": warnings, "load": self.load, "model": self.model_json() }))
    }
}
