//! Binam Data project converter (Binam Data code; it uses the vendored DashCraft `pbi-*` crates).
//!
//! Phase 2: semantic model only. Subcommands (see `main.rs`): `inspect` and `import-model`.
//! Every command prints one JSON line on stdout; logs go to stderr.

/// Anotación TOM con la opción del desplegable de formato de Binam Data (`{t, d, s}`).
const FORMAT_ANNOTATION: &str = "OpenBI_Format";

pub mod container;
pub mod diag;
pub mod error;
/// Sufijo de cada medida oculta de un KPI y la propiedad TMSL que la define.
pub(crate) const KPI_PARTS: [(&str, &str); 3] = [(" Goal", "targetExpression"), (" Status", "statusExpression"), (" Trend", "trendExpression")];

/// Expresion TMSL: texto o lista de lineas.
pub(crate) fn kpi_text(v: &serde_json::Value) -> String {
    match v.as_array() {
        Some(a) => a.iter().filter_map(|l| l.as_str()).collect::<Vec<_>>().join("\n"),
        None => v.as_str().unwrap_or_default().to_string(),
    }
}

/// Propiedad de un KPI guardado desde TMSL (`json`) o desde TMDL (`object.properties`).
pub(crate) fn kpi_get<'a>(kpi: &'a serde_json::Value, field: &str) -> &'a serde_json::Value {
    if kpi["json"].is_object() {
        return &kpi["json"][field];
    }
    let p = &kpi["object"]["properties"][field];
    if p["expression"].is_null() {
        &p["text"]
    } else {
        &p["expression"]
    }
}

pub(crate) fn kpi_set(kpi: &mut serde_json::Value, field: &str, text: &str) {
    if kpi["json"].is_object() {
        kpi["json"][field] = text.into();
    } else {
        let kind = if field.ends_with("Expression") { "expression" } else { "text" };
        kpi["object"]["properties"][field] = serde_json::json!({ kind: text });
    }
}

pub mod export;
pub mod fidelity;
pub mod filters;
pub mod pagefmt;

/// Paquetes `.pbiviz` del informe: ningun formato tiene sitio para ellos, viajan en una anotacion del modelo.
pub(crate) const CUSTOM_VISUALS_ANNOTATION: &str = "OpenBI_CustomVisuals";
/// Columnas sensibles (`Tabla[col]` -> `true` o `"derived"`); el mismo nombre que usa Binam Data en los `.pbix`.
pub(crate) const SENSITIVE_ANNOTATION: &str = "OpenBI.SensitiveColumns";
pub mod report;
pub mod import;
pub mod layout;
pub mod locate;
pub mod mashup;
pub mod pbit;
pub mod safefs;

use diag::list_json;
use error::{ConvError, Res};
use serde_json::{Value, json};
use std::path::Path;

/// `inspect <path>`: format, files, model availability.
pub fn inspect(path: &Path) -> Res<Value> {
    let loc = locate::locate(path)?;
    Ok(json!({
        "ok": true,
        "format": loc.format.name(),
        "entries": loc.entries,
        "model_status": loc.status.to_json(),
        "diagnostics": list_json(&loc.diagnostics),
    }))
}

/// Usage text (stderr on misuse).
pub const USAGE: &str = "usage: binam-data-convert <inspect|import-model|export-pbip|export-model|export-pbit> ...\n\
  inspect <path>        format, entries and model status of a .pbip, *.SemanticModel, TMDL folder, model.bim or PBIP folder\n\
  import-model <path>   semantic model (+ report) as an Binam Data project (schema only, no data); also a .pbit template\n\
  export-pbit <project.json> <out.pbit> [--replace]   plantilla de informe (modelo, Binam Queries e informe). Para sobrescribir, usa --replace\n\
exit codes: 0 ok, 2 usage, 3 format not recognised/supported, 4 syntax/JSON, 5 security limit, 6 I/O, 7 remote model";

/// Runs a command line (without the program name); returns the JSON to print or the failure.
pub fn run(args: &[String]) -> Res<Value> {
    match args {
        [cmd, path] if cmd == "inspect" => inspect(Path::new(path)),
        [cmd, path] if cmd == "import-model" => import::import_model(Path::new(path)),
        [cmd, proj, out] if cmd == "export-pbip" => export::export_pbip(Path::new(proj), Path::new(out)),
        [cmd, proj, kind] if cmd == "export-model" => export::export_model(Path::new(proj), kind),
        [cmd, proj, out] if cmd == "export-pbit" => export::export_pbit_file(Path::new(proj), Path::new(out), false),
        [cmd, proj, out, flag] if cmd == "export-pbit" && flag == "--replace" => export::export_pbit_file(Path::new(proj), Path::new(out), true),
        [] => Err(ConvError::usage("missing subcommand")),
        [cmd, ..] if cmd != "inspect" && cmd != "import-model" && cmd != "export-pbip" && cmd != "export-model" && cmd != "export-pbit" => {
            Err(ConvError::usage(format!("unknown subcommand: {cmd}")))
        }
        _ => Err(ConvError::usage("expected exactly one <path> argument")),
    }
}
