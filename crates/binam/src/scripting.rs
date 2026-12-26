//! Settings and explicit, read-only interpreter discovery for the local API.
use pq_m::lib_script::{Interpreter, Language, ScriptPolicy};
use serde_json::{json, Value as Json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const WARNING: &str = "Ejecutará código arbitrario con tus permisos. El script puede acceder a tus archivos y a la red. La política de red de Binam Data no limita al intérprete.";

pub(crate) const SETTINGS: &str = "/api/scripting/settings";
pub(crate) const DETECT: &str = "/api/scripting/detect";
pub(crate) const VISUAL: &str = "/api/scripting/visual";
pub(crate) const MAX_VISUAL_BODY: usize = 51 << 20;
static SETTINGS_REVISION: AtomicU64 = AtomicU64::new(0);
const CONFIRM_QUERY: &str = "No evaluado: confirma la ejecución de scripts";

pub(crate) fn settings_revision() -> u64 {
    SETTINGS_REVISION.load(Ordering::Relaxed)
}

fn script_confirmation_required() -> crate::Resp {
    let mut response = crate::ok(json!({
        "code": "script_confirmation_required", "error": WARNING,
    }));
    response.status = 403;
    response
}

pub(crate) fn confirm_query_execution(body: &[u8], run: impl FnOnce() -> crate::Resp) -> crate::Resp {
    let confirmed = serde_json::from_slice::<Json>(body).ok().is_some_and(|j| j["confirm_run"] == true);
    let (response, blocked) = pq_m::lib_script::with_script_preview(confirmed, false, run);
    if blocked {
        script_confirmation_required()
    } else {
        response
    }
}

pub(crate) fn run_query(ctx: &crate::pq_api::Context, request: &Json) -> crate::Resp {
    let confirmed = request["confirm_run"].as_bool() == Some(true);
    let (result, blocked) = pq_m::lib_script::with_script_preview(confirmed, false, || {
        crate::pq_api::run(ctx, request)
    });
    if blocked {
        return script_confirmation_required();
    }
    match result {
        Ok(result) => crate::ok(result),
        Err(error) => crate::fail(400, error),
    }
}

pub(crate) fn query_steps(ctx: &crate::pq_api::Context, mut request: Json) -> Result<Json, String> {
    let confirmed = request["confirm_run"].as_bool() == Some(true);
    let names = request
        .as_object_mut()
        .and_then(|request| request.remove("steps"));
    let mut steps = Vec::new();
    if let Some(Json::Array(names)) = names {
        for name in names.iter().filter_map(Json::as_str) {
            request["steps"] = json!([name]);
            let (result, blocked) = pq_m::lib_script::with_script_preview(confirmed, true, || {
                crate::pq_api::steps(ctx, &request)
            });
            steps.push(if blocked {
                json!({"name": name, "status": "not_evaluated", "message": CONFIRM_QUERY})
            } else {
                result?["steps"][0].take()
            });
        }
    }
    Ok(json!({ "steps": steps }))
}

pub(crate) fn visual_error(status: u16, error: &str, stdout: &str, stderr: &str) -> crate::Resp {
    let mut response = crate::ok(json!({
        "ok": false, "error": error, "stdout": stdout, "stderr": stderr,
    }));
    response.status = status;
    response
}

pub(crate) fn visual(local: bool, method: &str, body: &[u8]) -> crate::Resp {
    use pq_m::lib_script::{run_visual, MAX_VISUAL_DIMENSION};

    let bad = |message| visual_error(400, message, "", "");
    let denied = |message| visual_error(403, message, "", "");
    if !local {
        return denied("Scripting disponible solo en el servidor local.");
    }
    if method != "POST" {
        return visual_error(405, "Método no admitido.", "", "");
    }
    if body.len() > MAX_VISUAL_BODY {
        return bad("Solicitud de visual superior a 51 MiB.");
    }
    let Ok(mut request) = serde_json::from_slice::<Json>(body) else {
        return bad("JSON inválido.");
    };
    let language = match request["language"].as_str() {
        Some("python") => Language::Python,
        Some("r") => Language::R,
        _ => return bad("language debe ser python o r."),
    };
    let policy = crate::network::NetworkSettings::load_scripts();
    let process_error =
        |e: pq_m::lib_script::VisualError| visual_error(e.status, &e.message, &e.stdout, &e.stderr);
    if let Err(e) = language.visual_policy(&policy) {
        return process_error(e);
    }
    // The payload has no trusted project provenance. Require an explicit grant for each POST.
    if request["confirm_run"].as_bool() != Some(true) {
        return denied(WARNING);
    }
    let Some(object) = request.as_object_mut() else {
        return bad("Se esperaba un objeto JSON.");
    };
    let Some(Json::String(script)) = object.remove("script") else {
        return bad("script debe ser texto.");
    };
    let size = |key: &str, max: u32| {
        object
            .get(key)?
            .as_u64()
            .filter(|n| (1..=u64::from(max)).contains(n))
            .map(|n| n as u32)
    };
    let (Some(width), Some(height)) = (
        size("width", MAX_VISUAL_DIMENSION),
        size("height", MAX_VISUAL_DIMENSION),
    ) else {
        return bad("width y height deben ser enteros de 1 a 4096 píxeles.");
    };
    let dpi = if object.contains_key("dpi") {
        let Some(dpi) = size("dpi", 600) else {
            return bad("dpi debe ser un entero de 1 a 600.");
        };
        dpi
    } else {
        72
    };
    let dataset = match dataset_table(object.remove("dataset").unwrap_or(Json::Null)) {
        Ok(dataset) => dataset,
        Err(message) => return bad(message),
    };
    match run_visual(&policy, language, &script, dataset, width, height, dpi) {
        Ok(image) => crate::ok(json!({
            "ok": true,
            "image_png_base64": pbi_formats::datamodel::vertipaq_write::base64(&image.png),
            "stdout": image.stdout,
            "stderr": image.stderr,
            "truncated": image.truncated,
            "millis": image.millis,
        })),
        Err(e) => process_error(e),
    }
}

fn dataset_table(dataset: Json) -> Result<pq_m::Table, &'static str> {
    use pq_m::{Table, Value};

    const SHAPE: &str = "dataset debe contener columns y rows como arreglos.";
    let mut dataset = match dataset {
        Json::Object(map) => map,
        _ => return Err(SHAPE),
    };
    let (Some(Json::Array(columns)), Some(Json::Array(rows))) =
        (dataset.remove("columns"), dataset.remove("rows"))
    else {
        return Err(SHAPE);
    };
    if rows.len() > pq_m::lib_script::MAX_VISUAL_ROWS {
        return Err("El dataset supera 150 000 filas.");
    }
    if (1 + columns.len()).saturating_mul(1 + rows.len()) > 1_000_000 {
        return Err("El dataset supera un millón de celdas y elementos de estructura.");
    }
    // The exchange has its own byte budget. Also reject JSON datasets larger
    // than 50 MiB, including numbers or escapes that encode differently in TSV.
    struct ByteBudget(usize);
    impl std::io::Write for ByteBudget {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or_else(|| std::io::Error::other("El dataset supera 50 MiB."))?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut budget = ByteBudget((50 << 20) - b"{\"columns\":,\"rows\":}".len());
    serde_json::to_writer(&mut budget, &columns)
        .and_then(|_| serde_json::to_writer(&mut budget, &rows))
        .map_err(|_| "El dataset supera 50 MiB.")?;
    let columns = columns
        .into_iter()
        .map(|column| match column {
            Json::String(name) => Ok(name),
            _ => Err("Los nombres de columna deben ser texto."),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let rows = rows
        .into_iter()
        .map(|row| {
            let Json::Array(cells) = row else {
                return Err("Cada fila del dataset debe ser un arreglo.");
            };
            if cells.len() != columns.len() {
                return Err("Cada fila debe tener exactamente una celda por columna.");
            }
            cells
                .into_iter()
                .map(|cell| match cell {
                    Json::Null => Ok(Value::Null),
                    Json::Bool(value) => Ok(Value::Bool(value)),
                    Json::Number(value) => value.as_f64().map(Value::Num).ok_or("Número inválido."),
                    Json::String(value) => Ok(Value::Text(value)),
                    _ => Err("Las celdas del dataset deben ser valores escalares."),
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Table::new(columns, rows))
}

pub(crate) fn read(saved: &Json) -> ScriptPolicy {
    update(&ScriptPolicy::default(), saved, true).unwrap_or_default()
}

fn public(settings: &ScriptPolicy) -> Json {
    let interpreter = |i: &Interpreter| json!({ "enabled": i.enabled, "home": i.home });
    json!({
        "python": interpreter(&settings.python),
        "r": interpreter(&settings.r),
        "timeout_seconds": settings.timeout_seconds,
        "cache_ttl_seconds": settings.cache_ttl_seconds,
        "warning": WARNING,
    })
}

fn absolute_local_path(value: &str) -> bool {
    Path::new(value).is_absolute()
        && !value
            .as_bytes()
            .get(..2)
            .is_some_and(|prefix| prefix.iter().all(|b| matches!(b, b'/' | b'\\')))
}

fn interpreter(
    old: &Interpreter,
    changes: &Json,
    confirm: bool,
) -> Result<Interpreter, (u16, &'static str)> {
    if !changes.is_object() {
        return Err((400, "Cada ajuste de lenguaje debe ser un objeto."));
    }
    let enabled = match changes.get("enabled") {
        Some(value) => value
            .as_bool()
            .ok_or((400, "enabled debe ser un booleano."))?,
        None => old.enabled,
    };
    let home = match changes.get("home") {
        Some(Json::Null) => None,
        Some(Json::String(path)) if absolute_local_path(path) => Some(PathBuf::from(path)),
        Some(_) => return Err((400, "home debe ser una ruta local absoluta o null.")),
        None => old.home.clone(),
    };
    if enabled && (!old.enabled || old.home != home) && !confirm {
        return Err((403, WARNING));
    }
    if enabled && home.is_none() {
        return Err((
            400,
            "Selecciona el directorio del intérprete antes de activar el lenguaje.",
        ));
    }
    Ok(Interpreter { enabled, home })
}

fn update(
    old: &ScriptPolicy,
    changes: &Json,
    confirm: bool,
) -> Result<ScriptPolicy, (u16, &'static str)> {
    if !changes.is_object() {
        return Err((400, "Los ajustes de scripts deben ser un objeto JSON."));
    }
    let timeout_seconds = match changes.get("timeout_seconds") {
        Some(value) => value
            .as_u64()
            .filter(|n| (1..=600).contains(n))
            .ok_or((400, "timeout_seconds debe estar entre 1 y 600."))?,
        None => old.timeout_seconds,
    };
    let cache_ttl_seconds = match changes.get("cache_ttl_seconds") {
        Some(value) => value
            .as_u64()
            .filter(|n| *n <= 600)
            .ok_or((400, "cache_ttl_seconds debe estar entre 0 y 600."))?,
        None => old.cache_ttl_seconds,
    };
    let language = |key, current: &Interpreter| {
        changes.get(key).map_or_else(
            || Ok(current.clone()),
            |value| interpreter(current, value, confirm),
        )
    };
    Ok(ScriptPolicy {
        python: language("python", &old.python)?,
        r: language("r", &old.r)?,
        timeout_seconds,
        cache_ttl_seconds,
    })
}

pub(crate) fn route(
    network: &crate::network::NetworkSettings,
    guard: bool,
    method: &str,
    path: &str,
    body: &[u8],
) -> crate::Resp {
    if !guard {
        return crate::fail(403, "Scripting disponible solo en el servidor local.");
    }
    let current = network.read_scripts();
    match (method, path) {
        ("GET", SETTINGS) => crate::ok(public(&current)),
        ("PUT", SETTINGS) => {
            if body.len() > 16 * 1024 {
                return crate::fail(413, "Los ajustes de scripts superan 16 KiB.");
            }
            let Ok(request) = serde_json::from_slice::<Json>(body) else {
                return crate::fail(400, "JSON inválido.");
            };
            let confirm = request["confirm_script_exec"].as_bool() == Some(true);
            let settings = match update(&current, &request, confirm) {
                Ok(settings) => settings,
                Err((status, message)) => return crate::fail(status, message),
            };
            for (language, i) in [
                (Language::Python, &settings.python),
                (Language::R, &settings.r),
            ] {
                if i.enabled
                    && i.home
                        .as_deref()
                        .and_then(|p| language.executable(p))
                        .is_none()
                {
                    return crate::fail(
                        400,
                        format!(
                            "No se encontró el intérprete de {} en el directorio seleccionado.",
                            language.label()
                        ),
                    );
                }
            }
            let mut stored = public(&settings);
            stored.as_object_mut().unwrap().remove("warning");
            match network.write(|root| root["scripting"] = stored) {
                Ok(()) => {
                    if settings != current {
                        SETTINGS_REVISION.fetch_add(1, Ordering::Relaxed);
                    }
                    crate::ok(public(&settings))
                }
                Err(_) => crate::fail(500, "No se pudieron guardar los ajustes de scripts."),
            }
        }
        ("POST", DETECT) => crate::ok(detect(&current)),
        _ => crate::fail(405, "Método no admitido."),
    }
}

fn add_children(candidates: &mut BTreeSet<PathBuf>, root: &Path, prefix: &str) {
    if let Ok(entries) = std::fs::read_dir(root) {
        candidates.extend(
            entries
                .take(128)
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
                .map(|entry| entry.path()),
        );
    }
}

#[cfg(windows)]
fn registry_homes(language: Language, candidates: &mut BTreeSet<PathBuf>) {
    let Some(system) = std::env::var_os("SystemRoot").map(PathBuf::from) else {
        return;
    };
    let exe = system.join("System32/reg.exe");
    let keys: &[(&str, &str)] = match language {
        Language::Python => &[
            (r"HKCU\Software\Python", "InstallPath"),
            (r"HKLM\Software\Python", "InstallPath"),
        ],
        Language::R => &[
            (r"HKLM\Software\R-core", "InstallPath"),
            (r"HKCU\Software\R-core", "InstallPath"),
        ],
    };
    for (key, selector) in keys {
        let args = match language {
            Language::Python => vec!["query", key, "/s", "/f", selector, "/k", "/e"],
            Language::R => vec!["query", key, "/s", "/v", selector],
        };
        let Some(output) = pq_m::lib_script::probe_output(&exe, &args) else {
            continue;
        };
        for line in output.lines() {
            if matches!(language, Language::Python) && line.trim_end().ends_with(r"\InstallPath") {
                if let Some(value) =
                    pq_m::lib_script::probe_output(&exe, &["query", line.trim(), "/ve"])
                {
                    add_registry_values(&value, candidates);
                }
            }
        }
        if matches!(language, Language::R) {
            add_registry_values(&output, candidates);
        }
    }
}

#[cfg(windows)]
fn add_registry_values(output: &str, candidates: &mut BTreeSet<PathBuf>) {
    for line in output.lines() {
        if let Some((_, path)) = line.split_once("REG_SZ") {
            let path = path.trim();
            if absolute_local_path(path) {
                candidates.insert(PathBuf::from(path));
            }
        }
    }
}

fn homes(language: Language, saved: &Interpreter) -> BTreeSet<PathBuf> {
    let mut candidates: BTreeSet<_> = saved.home.iter().cloned().collect();
    let path: Vec<_> = std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .filter(|p| p.to_str().is_some_and(absolute_local_path))
        .filter(|p| {
            !p.components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
        })
        .collect();
    candidates.extend(path.iter().cloned());
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            let Some(root) = std::env::var_os(var).map(PathBuf::from) else {
                continue;
            };
            if !root.to_str().is_some_and(absolute_local_path) {
                continue;
            }
            match language {
                Language::Python => {
                    add_children(&mut candidates, &root, "Python");
                    add_children(&mut candidates, &root.join("Programs/Python"), "Python");
                }
                Language::R => add_children(&mut candidates, &root.join("R"), "R-"),
            }
        }
    } else {
        candidates.extend(
            ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"]
                .into_iter()
                .map(PathBuf::from),
        );
    }
    #[cfg(windows)]
    {
        registry_homes(language, &mut candidates);
        if matches!(language, Language::Python) {
            let launchers = path
                .iter()
                .map(|p| p.join("py.exe"))
                .chain(std::env::var_os("SystemRoot").map(|p| PathBuf::from(p).join("py.exe")));
            if let Some(launcher) = launchers.into_iter().find(|p| p.is_file()) {
                if let Some(output) = pq_m::lib_script::probe_output(&launcher, &["-0p"]) {
                    for line in output.lines() {
                        if let Some((_, path)) = line.trim_start().split_once(char::is_whitespace) {
                            let path = path.trim().trim_start_matches('*').trim();
                            if absolute_local_path(path) {
                                if let Some(parent) = Path::new(path).parent() {
                                    candidates.insert(parent.to_path_buf());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    candidates
}

fn detect(settings: &ScriptPolicy) -> Json {
    let scan = |language: Language, saved: &Interpreter| {
        let mut seen = BTreeSet::new();
        homes(language, saved)
            .into_iter()
            .filter_map(|home| {
                let exe = language.executable(&home)?;
                // Keep the venv and its Scripts/bin spelling from appearing twice.
                let key = if cfg!(windows) {
                    exe.to_str()?.to_lowercase()
                } else {
                    exe.to_str()?.to_owned()
                };
                seen.insert(key).then_some(home)
            })
            .take(16)
            .filter_map(|home| {
                let version = language.version(&home)?;
                Some(json!({ "version": version, "home": home }))
            })
            .collect::<Vec<_>>()
    };
    json!({ "python": scan(Language::Python, &settings.python), "r": scan(Language::R, &settings.r) })
}

#[test]
fn applying_queries_requests_confirmation_before_running_a_script() {
    let mut policy = ScriptPolicy::default();
    policy.python.enabled = true;
    let response = pq_m::lib_script::with_script_policy(&policy, || {
        confirm_query_execution(b"{}", || {
            let _ = pq_m::eval_str(r#"Python.Execute("print(1)")"#);
            crate::ok(json!({"ok": true}))
        })
    });
    assert_eq!(response.status, 403);
    let payload: Json = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(payload["code"], "script_confirmation_required");
}
