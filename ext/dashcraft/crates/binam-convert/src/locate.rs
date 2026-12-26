//! Format detection and location of the semantic model inside a path.

use crate::diag::Diag;
use crate::error::{ConvError, Res};
use crate::safefs::{Guard, io_err};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Input formats this phase understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// A `.pbip` file.
    Pbip,
    /// A folder containing a `.pbip` file.
    PbipFolder,
    /// A `*.SemanticModel` folder.
    SemanticModelFolder,
    /// A bare TMDL `definition` folder (contains `model.tmdl`).
    TmdlFolder,
    /// A `model.bim` (TMSL) file.
    Bim,
    /// A `.pbit` template (zip: DataModelSchema, DataMashup, Report/Layout).
    Pbit,
}

impl Format {
    /// Name used in the JSON output.
    pub fn name(self) -> &'static str {
        match self {
            Format::Pbip => "pbip",
            Format::PbipFolder => "pbipFolder",
            Format::SemanticModelFolder => "semanticModelFolder",
            Format::TmdlFolder => "tmdlFolder",
            Format::Bim => "bim",
            Format::Pbit => "pbit",
        }
    }
}

/// Where the model text lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelSrc {
    /// Folder holding `model.tmdl` and friends.
    Tmdl(PathBuf),
    /// A TMSL JSON file.
    Bim(PathBuf),
}

/// Model availability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Model files found.
    Local,
    /// Report bound to a service model (`byConnection`).
    Remote(String),
    /// No model found.
    Missing,
}

impl Status {
    /// JSON in the shape of DashCraft's `ModelStatus`.
    pub fn to_json(&self) -> Value {
        match self {
            Status::Local => json!({ "status": "local" }),
            Status::Remote(d) => json!({ "status": "remote", "description": d }),
            Status::Missing => json!({ "status": "missing" }),
        }
    }
}

/// Result of locating the model.
#[derive(Debug)]
pub struct Located {
    /// Detected format.
    pub format: Format,
    /// Model availability.
    pub status: Status,
    /// Model source when local.
    pub model: Option<ModelSrc>,
    /// Relevant files, relative to the root, `/`-separated.
    pub entries: Vec<String>,
    /// Findings while locating.
    pub diagnostics: Vec<Diag>,
    /// The root every file must stay inside.
    pub root: PathBuf,
}

fn ext_of(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn ends_ci(name: &str, suffix: &str) -> bool {
    name.to_ascii_lowercase()
        .ends_with(&suffix.to_ascii_lowercase())
}

fn parse_json(bytes: &[u8], what: &str) -> Res<Value> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ConvError::syntax(format!("{what}: not valid UTF-8")))?;
    serde_json::from_str(text.trim_start_matches('\u{FEFF}'))
        .map_err(|e| ConvError::syntax(format!("{what}: invalid JSON: {e}")))
}

/// Detects the format of `path` and finds the model.
pub fn locate(path: &Path) -> Res<Located> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| io_err(path, &e))?;
    if meta.file_type().is_symlink() {
        return Err(ConvError::limit(format!(
            "symbolic link not followed: {}",
            path.display()
        )));
    }
    if meta.is_file() {
        return locate_file(path);
    }
    if !meta.is_dir() {
        return Err(ConvError::format(format!(
            "{}: not a file or folder",
            path.display()
        )));
    }
    locate_dir(path)
}

fn locate_file(path: &Path) -> Res<Located> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = ext_of(path);
    let root = path
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    match ext.as_str() {
        "pbip" => {
            let mut g = Guard::new(&root);
            let mut diags = Vec::new();
            let (status, model, mut entries) = from_pbip(&mut g, path, &root, &mut diags)?;
            entries.insert(0, g.rel(path));
            Ok(Located {
                format: Format::Pbip,
                status,
                model,
                entries,
                diagnostics: diags,
                root,
            })
        }
        "bim" => Ok(Located {
            format: Format::Bim,
            status: Status::Local,
            model: Some(ModelSrc::Bim(path.to_path_buf())),
            entries: vec![name],
            diagnostics: vec![],
            root,
        }),
        "pbit" => Ok(Located {
            format: Format::Pbit,
            status: Status::Local,
            model: None,
            entries: crate::pbit::entries(path)?,
            diagnostics: vec![],
            root,
        }),
        "pbix" | "zip" | "pbids" | "vpax" => Err(ConvError::format(format!(
            "{name}: .{ext} files are not supported yet (this phase reads .pbip, *.SemanticModel, TMDL folders and model.bim)"
        ))),
        _ => Err(ConvError::format(format!(
            "{name}: unrecognised file (expected .pbip or model.bim)"
        ))),
    }
}

fn locate_dir(path: &Path) -> Res<Located> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut g = Guard::new(path);
    let top = g.list(path)?;
    let has = |n: &str| top.iter().any(|e| e.name.eq_ignore_ascii_case(n));
    let pbips: Vec<_> = top
        .iter()
        .filter(|e| !e.is_dir && ext_of(&e.path) == "pbip")
        .collect();
    let def_model = if has("definition") {
        g.list(&path.join("definition"))?
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case("model.tmdl"))
    } else {
        false
    };
    let sm_like = ends_ci(&name, ".SemanticModel")
        || has("definition.pbism")
        || def_model
        || (has("model.bim") && pbips.is_empty());
    if sm_like {
        let (model, entries, diagnostics) = sm_folder(&mut g, path)?;
        if model.is_none() {
            return Err(ConvError::format(format!(
                "{}: semantic model folder without definition/model.tmdl or model.bim",
                path.display()
            )));
        }
        return Ok(Located {
            format: Format::SemanticModelFolder,
            status: Status::Local,
            model,
            entries,
            diagnostics,
            root: path.to_path_buf(),
        });
    }
    if has("model.tmdl") {
        let mut entries: Vec<String> = g.walk(path)?.iter().map(|f| g.rel(f)).collect();
        entries.sort();
        return Ok(Located {
            format: Format::TmdlFolder,
            status: Status::Local,
            model: Some(ModelSrc::Tmdl(path.to_path_buf())),
            entries,
            diagnostics: vec![],
            root: path.to_path_buf(),
        });
    }
    if let Some(first) = pbips.first() {
        let mut diags = Vec::new();
        if pbips.len() > 1 {
            diags.push(Diag::warning(
                "OBC001",
                format!("{} .pbip files found; using {}", pbips.len(), first.name),
            ));
        }
        let pbip = first.path.clone();
        let (status, model, mut entries) = from_pbip(&mut g, &pbip, path, &mut diags)?;
        entries.insert(0, g.rel(&pbip));
        return Ok(Located {
            format: Format::PbipFolder,
            status,
            model,
            entries,
            diagnostics: diags,
            root: path.to_path_buf(),
        });
    }
    Err(ConvError::format(format!(
        "{}: not a PBIP project (no .pbip file, *.SemanticModel folder, model.tmdl or model.bim)",
        path.display()
    )))
}

/// Entries of a `*.SemanticModel` folder and where its model lives.
type SmFolder = (Option<ModelSrc>, Vec<String>, Vec<Diag>);

fn sm_folder(g: &mut Guard, dir: &Path) -> Res<SmFolder> {
    let mut diags = Vec::new();
    let mut entries: Vec<String> = g.walk(dir)?.iter().map(|f| g.rel(f)).collect();
    entries.sort();
    let top = g.list(dir)?;
    let def = dir.join("definition");
    let def_ok = top.iter().any(|e| e.is_dir && e.name.eq_ignore_ascii_case("definition"))
        && g.list(&def)?
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case("model.tmdl"));
    let bim = top
        .iter()
        .find(|e| !e.is_dir && e.name.eq_ignore_ascii_case("model.bim"))
        .map(|e| e.path.clone());
    let model = if def_ok {
        if bim.is_some() {
            diags.push(Diag::info(
                "OBC002",
                "both definition/ (TMDL) and model.bim found; reading the TMDL definition",
            ));
        }
        Some(ModelSrc::Tmdl(def))
    } else {
        bim.map(ModelSrc::Bim)
    };
    Ok((model, entries, diags))
}

/// Resolves the semantic model of a `.pbip` through its reports' `definition.pbir`.
fn from_pbip(
    g: &mut Guard,
    pbip: &Path,
    root: &Path,
    diags: &mut Vec<Diag>,
) -> Res<(Status, Option<ModelSrc>, Vec<String>)> {
    let pj = parse_json(&g.read(pbip)?, &g.rel(pbip))?;
    let top = g.list(root)?;
    // report folders: the ones the .pbip names, else every *.Report folder
    let mut reports: Vec<PathBuf> = Vec::new();
    for a in pj["artifacts"].as_array().into_iter().flatten() {
        if let Some(p) = a["report"]["path"].as_str() {
            let r = g.resolve(root, p)?;
            if r.is_dir() {
                reports.push(r);
            } else {
                diags.push(Diag::warning(
                    "OBC003",
                    format!("report folder {p} named in the .pbip does not exist"),
                ));
            }
        }
    }
    if reports.is_empty() {
        reports = top
            .iter()
            .filter(|e| e.is_dir && ends_ci(&e.name, ".Report"))
            .map(|e| e.path.clone())
            .collect();
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut remote: Option<String> = None;
    let mut entries = Vec::new();
    for r in &reports {
        let pbir = r.join("definition.pbir");
        if !pbir.is_file() {
            diags.push(Diag::warning("OBC004", "report without definition.pbir").at(&g.rel(r)));
            continue;
        }
        entries.push(g.rel(&pbir));
        let j = parse_json(&g.read(&pbir)?, &g.rel(&pbir))?;
        let ds = &j["datasetReference"];
        if let Some(p) = ds["byPath"]["path"].as_str() {
            let sm = g.resolve(r, p)?;
            if sm.is_dir() {
                if !candidates.contains(&sm) {
                    candidates.push(sm);
                }
            } else {
                diags.push(
                    Diag::warning(
                        "OBC005",
                        format!("datasetReference.byPath points to a missing folder: {p}"),
                    )
                    .at(&g.rel(&pbir)),
                );
            }
        } else if ds["byConnection"].is_object() {
            let c = &ds["byConnection"];
            let d = c["connectionString"]
                .as_str()
                .or_else(|| c["pbiModelDatabaseName"].as_str())
                .unwrap_or("byConnection");
            remote = Some(d.to_string());
        }
    }
    if candidates.is_empty() && remote.is_none() {
        candidates = top
            .iter()
            .filter(|e| e.is_dir && ends_ci(&e.name, ".SemanticModel"))
            .map(|e| e.path.clone())
            .collect();
    }
    let Some(sm) = candidates.first().cloned() else {
        return Ok(match remote {
            Some(d) => (Status::Remote(d), None, entries),
            None => (Status::Missing, None, entries),
        });
    };
    if candidates.len() > 1 {
        diags.push(Diag::warning(
            "OBC006",
            format!("{} semantic models referenced; using {}", candidates.len(), g.rel(&sm)),
        ));
    }
    let (model, mut sm_entries, mut d2) = sm_folder(g, &sm)?;
    diags.append(&mut d2);
    entries.append(&mut sm_entries);
    entries.sort();
    entries.dedup();
    if model.is_none() {
        diags.push(
            Diag::warning(
                "OBC007",
                "semantic model folder has neither definition/model.tmdl nor model.bim",
            )
            .at(&g.rel(&sm)),
        );
        return Ok((Status::Missing, None, entries));
    }
    Ok((Status::Local, model, entries))
}
