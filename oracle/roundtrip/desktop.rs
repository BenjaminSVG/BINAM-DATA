//! Comparación con guardados reales de Desktop 2.160.1151.0.
use super::*;

pub(super) struct Reference {
    pbit: PathBuf,
    pbip: PathBuf,
}

impl Reference {
    pub(super) fn find(spec: &str, stem: &str) -> Option<Self> {
        let (pbit, pbip) = ["A", "B", "C"].into_iter().find_map(|sample| {
            let prefix = format!("BINAM_RT_SAMPLE_{sample}");
            let source = std::env::var_os(format!("{prefix}_PBIX"))?;
            if Path::new(&source).file_stem()?.to_str()? != stem {
                return None;
            }
            Some((
                std::env::var_os(format!("{prefix}_PBIT"))?,
                std::env::var_os(format!("{prefix}_PBIP"))?,
            ))
        })?;
        spec.split(';').map(str::trim).find_map(|entry| {
            let path = Path::new(entry);
            let dir = if path.is_file() { path.parent()? } else { path };
            let pbit = dir.join(&pbit);
            let pbip = dir.join(&pbip);
            (pbit.exists() || pbip.exists()).then_some(Self { pbit, pbip })
        })
    }

    pub(super) fn compare_pbit(
        &self,
        order: &[String],
        parts: &BTreeMap<String, Part>,
        d: &mut Diffs,
    ) -> Result<Value, String> {
        let bytes =
            std::fs::read(&self.pbit).map_err(|e| format!("{}: {e}", self.pbit.display()))?;
        let (original_order, original) = zip_parts(&bytes)?;
        let prefix = "desktop.pbit";
        for name in original.keys().chain(parts.keys()).collect::<BTreeSet<_>>() {
            match (original.get(name), parts.get(name)) {
                (Some(a), Some(b)) => {
                    if a.method != b.method {
                        d.add(
                            "desktop.pbit.zip.compression",
                            format!("{name}: {} → {}", a.method, b.method),
                        );
                    }
                    if name == "Report/Layout" {
                        match (layout_of(&original), layout_of(parts)) {
                            (Some(x), Some(y)) => diff_layout("desktop.pbit.layout", &x, &y, d),
                            _ => compare_content(
                                d,
                                "desktop.pbit.Layout",
                                name,
                                &a.bytes,
                                &b.bytes,
                                true,
                            ),
                        }
                    } else {
                        let key = if name.starts_with("Report/definition/") {
                            report_category(
                                name.strip_prefix("Report/").unwrap(),
                                &a.bytes,
                                &b.bytes,
                            )
                        } else if name.starts_with("Report/StaticResources/") {
                            report_category(
                                name.strip_prefix("Report/").unwrap(),
                                &a.bytes,
                                &b.bytes,
                            )
                        } else if !name.contains('/') {
                            name
                        } else {
                            "report_parts"
                        };
                        let json = !matches!(name.as_str(), "DataMashup" | "SecurityBindings")
                            && (!name.contains('/') || name.ends_with(".json"));
                        compare_content(
                            d,
                            &format!("{prefix}.{key}"),
                            name,
                            &a.bytes,
                            &b.bytes,
                            json,
                        );
                    }
                }
                (Some(_), None) => d.add("desktop.pbit.zip.parts", format!("{name} [lost]")),
                (None, Some(_)) => d.add("desktop.pbit.zip.parts", format!("{name} [added]")),
                _ => unreachable!(),
            }
        }
        let a: Vec<_> = original_order
            .iter()
            .filter(|n| parts.contains_key(*n))
            .collect();
        let b: Vec<_> = order.iter().filter(|n| original.contains_key(*n)).collect();
        if a != b {
            d.add(
                "desktop.pbit.zip.order",
                format!(
                    "{} de {} partes comunes cambian de posición",
                    a.iter().zip(&b).filter(|(x, y)| x != y).count(),
                    a.len()
                ),
            );
        }
        let watched = [
            "DataModelSchema",
            "DataMashup",
            "Connections",
            "Version",
            "Settings",
            "Metadata",
            "DiagramLayout",
            "Report/Layout",
        ];
        let presence: BTreeMap<_, _> = watched
            .into_iter()
            .map(|n| (n, [original.contains_key(n), parts.contains_key(n)]))
            .collect();
        Ok(
            json!({"original": self.pbit.file_name().unwrap().to_string_lossy(), "parts": [original.len(), parts.len()], "presence_desktop_binam": presence}),
        )
    }

    pub(super) fn compare_pbip(
        &self,
        dir: &Path,
        stem: &str,
        d: &mut Diffs,
    ) -> Result<Value, String> {
        let name = self.pbip.file_stem().unwrap().to_string_lossy();
        let a = project(self.pbip.parent().unwrap(), &name)?;
        let b = project(dir, stem)?;
        for path in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            let x = a.get(path);
            let y = b.get(path);
            let empty = Vec::new();
            let xb = x.unwrap_or(&empty);
            let yb = y.unwrap_or(&empty);
            let key = if let Some(relative) = path.strip_prefix(".Report/") {
                report_category(relative, xb, yb)
            } else if path.ends_with(".tmdl") {
                "tmdl.files"
            } else if path.ends_with("/.platform") {
                "platform"
            } else {
                "project"
            };
            let category = format!("desktop.pbip.{key}");
            match (x, y) {
                (Some(_), None) => d.add(&category, format!("{path} [lost]")),
                (None, Some(_)) => d.add(&category, format!("{path} [added]")),
                (Some(x), Some(y)) if path.ends_with(".tmdl") => compare_tmdl(path, x, y, d),
                (Some(x), Some(y)) => {
                    let is_json = [".json", ".pbip", ".pbism", ".pbir", ".platform"]
                        .iter()
                        .any(|ext| path.ends_with(ext));
                    if matches!(path.as_str(), ".pbip" | ".Report/definition.pbir") {
                        let x = project_links(x, &name);
                        let y = project_links(y, stem);
                        compare_content(d, &category, path, &x, &y, true);
                    } else {
                        compare_content(d, &category, path, x, y, is_json);
                    }
                }
                _ => unreachable!(),
            }
        }
        let inventory = |files: &BTreeMap<String, Vec<u8>>| {
            let counts = ["bookmarks", "buttons", "themes"];
            let mut result = BTreeMap::new();
            for kind in counts {
                result.insert(
                    kind,
                    files
                        .iter()
                        .filter(|(p, b)| {
                            p.strip_prefix(".Report/")
                                .is_some_and(|p| report_category(p, b, &[]) == kind)
                                && (kind != "bookmarks" || p.ends_with(".bookmark.json"))
                        })
                        .count(),
                );
            }
            result
        };
        Ok(
            json!({"original": self.pbip.file_name().unwrap().to_string_lossy(), "files": [a.len(), b.len()], "desktop": inventory(&a), "binam": inventory(&b)}),
        )
    }
}

fn project(dir: &Path, stem: &str) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let descriptor = dir.join(format!("{stem}.pbip"));
    let mut files = BTreeMap::from([(
        ".pbip".into(),
        std::fs::read(&descriptor).map_err(|e| format!("{}: {e}", descriptor.display()))?,
    )]);
    for suffix in [".Report", ".SemanticModel"] {
        let root = dir.join(format!("{stem}{suffix}"));
        let mut children = BTreeMap::new();
        walk(&root, &root, &mut children);
        files.extend(
            children
                .into_iter()
                .filter(|(p, _)| !p.split('/').any(|c| c == ".pbi"))
                .map(|(path, bytes)| (format!("{suffix}/{path}"), bytes)),
        );
    }
    Ok(files)
}

// Normaliza solo el nombre del contenedor que Desktop pidió al guardar como.
fn project_links(bytes: &[u8], stem: &str) -> Vec<u8> {
    let Ok(mut value) = serde_json::from_str::<Value>(&decode(bytes)) else {
        return bytes.to_vec();
    };
    if value
        .pointer("/artifacts/0/report/path")
        .and_then(Value::as_str)
        == Some(&format!("{stem}.Report"))
    {
        value["artifacts"][0]["report"]["path"] = json!(".Report");
    }
    if value
        .pointer("/datasetReference/byPath/path")
        .and_then(Value::as_str)
        == Some(&format!("../{stem}.SemanticModel"))
    {
        value["datasetReference"]["byPath"]["path"] = json!("../.SemanticModel");
    }
    serde_json::to_vec(&value).unwrap()
}

fn report_category(path: &str, a: &[u8], b: &[u8]) -> &'static str {
    if path.starts_with("definition/bookmarks/") {
        "bookmarks"
    } else if path.ends_with("/visual.json") {
        if [a, b].iter().any(|bytes| {
            serde_json::from_str::<Value>(&decode(bytes))
                .ok()
                .and_then(|j| {
                    j.pointer("/visual/visualType")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .is_some_and(|kind| {
                    matches!(
                        kind.as_str(),
                        "actionButton" | "button" | "bookmarkNavigator" | "pageNavigator"
                    )
                })
        }) {
            "buttons"
        } else {
            "visuals"
        }
    } else if path.starts_with("definition/pages/") {
        "pages"
    } else if path.starts_with("StaticResources/")
        && path.ends_with(".json")
        && (path.contains("/BaseThemes/") || path.contains("/RegisteredResources/"))
    {
        "themes"
    } else if path.starts_with("StaticResources/") {
        "static_resources"
    } else {
        match path {
            "definition/report.json" => "report",
            "definition.pbir" => "definition_pbir",
            ".platform" => "platform",
            _ => "report_other",
        }
    }
}

fn compare_content(d: &mut Diffs, category: &str, file: &str, a: &[u8], b: &[u8], json: bool) {
    if a == b {
        return;
    }
    if json {
        let (x, y) = (decode(a), decode(b));
        if let (Ok(mut x), Ok(mut y)) = (
            serde_json::from_str::<Value>(&x),
            serde_json::from_str::<Value>(&y),
        ) {
            if file == "DataModelSchema" {
                normalize_schema(&mut x);
                normalize_schema(&mut y);
            }
            let mut diffs = vec![];
            jdiff(&x, &y, "", &mut diffs);
            for (path, kind, detail) in diffs {
                d.add(category, format!("{file} :: {path} [{kind}] {detail}"));
            }
            return;
        }
        if file == "Version" && x.trim() == y.trim() {
            return;
        }
        if file == "Version" {
            d.add(
                category,
                format!("{file} [changed] {} → {}", x.trim(), y.trim()),
            );
            return;
        }
    }
    d.add(
        category,
        format!("{file} [changed] {} → {} bytes", a.len(), b.len()),
    );
}

// TMSL admite expresiones serializadas como texto o como una lista de líneas.
fn normalize_schema(value: &mut Value) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                if matches!(key.as_str(), "expression" | "query") {
                    let text = match child {
                        Value::String(text) => Some(text.clone()),
                        Value::Array(lines) => lines
                            .iter()
                            .map(Value::as_str)
                            .collect::<Option<Vec<_>>>()
                            .map(|lines| lines.join("\n")),
                        _ => None,
                    };
                    if let Some(text) = text {
                        *child = Value::String(text.replace("\r\n", "\n"));
                    }
                }
                normalize_schema(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(normalize_schema),
        _ => {}
    }
}

// Conserva contenido y anidación. Usa claves por ámbito para no desplazar
// todas las líneas al insertar una propiedad. El orden de ref table se mide aparte.
fn tmdl_lines(bytes: &[u8]) -> (BTreeMap<String, String>, Vec<String>) {
    let mut scopes: Vec<(usize, String)> = Vec::new();
    let mut entries = BTreeMap::new();
    let mut references = Vec::new();
    for raw in decode(bytes).lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let indent = raw[..raw.len() - raw.trim_start().len()]
            .chars()
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>();
        while scopes.last().is_some_and(|(level, _)| *level >= indent) {
            scopes.pop();
        }
        let key = if let Some(reference) = line.strip_prefix("ref table ") {
            references.push(reference.trim_matches('\'').to_owned());
            line
        } else if indent == 0 && line.starts_with("model ") {
            "model"
        } else if let Some((verb, body)) = line.split_once(' ').filter(|(verb, _)| {
            matches!(
                *verb,
                "table"
                    | "column"
                    | "measure"
                    | "partition"
                    | "hierarchy"
                    | "level"
                    | "relationship"
                    | "role"
                    | "expression"
                    | "annotation"
                    | "ref"
            )
        }) {
            let name = body
                .split_once(" =")
                .map_or(body, |(name, _)| name)
                .trim()
                .trim_matches('\'');
            let scope = scopes
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join("/");
            let object = format!("{verb} {name}");
            let key = format!("{scope}/{object}");
            scopes.push((indent, object));
            entries.insert(key, line.to_owned());
            continue;
        } else {
            line.split_once(':').map_or(line, |(key, _)| key)
        };
        let scope = scopes
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join("/");
        let key = format!("{scope}/{key}");
        let mut unique = key.clone();
        let mut n = 2;
        while entries.contains_key(&unique) {
            unique = format!("{key}#{n}");
            n += 1;
        }
        entries.insert(unique, line.to_owned());
        scopes.push((indent, key.rsplit('/').next().unwrap_or_default().into()));
    }
    (entries, references)
}

fn compare_tmdl(path: &str, a: &[u8], b: &[u8], d: &mut Diffs) {
    let (x, old_order) = tmdl_lines(a);
    let (y, new_order) = tmdl_lines(b);
    let common_old: Vec<_> = old_order.iter().filter(|r| new_order.contains(r)).collect();
    let common_new: Vec<_> = new_order.iter().filter(|r| old_order.contains(r)).collect();
    if common_old != common_new {
        d.add(
            "desktop.pbip.tmdl.order",
            format!("{path} :: ref table [changed] {common_old:?} → {common_new:?}"),
        );
    }
    for key in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
        let (a, b) = (x.get(key), y.get(key));
        if a == b {
            continue;
        }
        let category = if key.ends_with("/lineageTag") {
            "lineageTag"
        } else if matches!((a, b), (Some(a), Some(b)) if a.replace('\'', "") == b.replace('\'', ""))
        {
            "quotes"
        } else {
            "properties"
        };
        let (kind, detail) = match (a, b) {
            (Some(a), Some(b)) => (
                "changed",
                format!("{} → {}", short(&json!(a)), short(&json!(b))),
            ),
            (Some(a), None) => ("lost", short(&json!(a))),
            (None, Some(b)) => ("added", short(&json!(b))),
            _ => unreachable!(),
        };
        d.add(
            &format!("desktop.pbip.tmdl.{category}"),
            format!("{path} :: {key} [{kind}] {detail}"),
        );
    }
}
