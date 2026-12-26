//! PBIR report files <-> legacy `Report/Layout` (the report format inside `.pbit` / `.pbix`).
//!
//! Both directions are JSON-to-JSON transforms. The legacy layout stores the embedded `config`, `filters`,
//! `query` and `dataTransforms` as JSON *strings*; its queries use `From` aliases (`Source`) where PBIR uses
//! `Entity`. Mappings were measured against Desktop-written layouts (see `notes/36-pbit-medido.md`); what has no
//! verified form passes through unchanged and is reported as a diagnostic (`OBC4xx`).

use crate::diag::Diag;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub type Files = BTreeMap<String, Vec<u8>>;

const HOW_CREATED: [&str; 6] = ["Auto", "User", "Drill", "Include", "Exclude", "Drillthrough"];
const DISPLAY_OPTIONS: [&str; 5] = ["DeprecatedDynamic", "FitToPage", "FitToWidth", "ActualSize", "ActualSizeTopLeft"];
const INTERACTIONS: [&str; 4] = ["Default", "DataFilter", "HighlightFilter", "NoFilter"];
const GROUP_MODES: [&str; 2] = ["ScaleMode", "ScrollMode"];

fn s(v: &Value) -> Option<&str> {
    v.as_str()
}

fn json_file(files: &Files, path: &str) -> Option<Value> {
    files.get(path).and_then(|b| serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).ok())
}

fn str_json(v: &Value) -> Value {
    Value::String(v.to_string())
}

fn parse_str(v: &Value) -> Value {
    match v {
        Value::String(t) => serde_json::from_str(t).unwrap_or(Value::Null),
        other => other.clone(),
    }
}

// ---------------------------------------------------------------- PBIR -> legacy

/// Replaces every `SourceRef.Entity` by a `SourceRef.Source` alias, collecting `(alias, entity)` in `from`.
fn to_alias(v: &mut Value, from: &mut Vec<(String, String)>) {
    match v {
        Value::Object(m) => {
            if let Some(Value::Object(sr)) = m.get_mut("SourceRef") {
                if let Some(e) = sr.get("Entity").and_then(|e| e.as_str()).map(String::from) {
                    let alias = match from.iter().find(|(_, ent)| *ent == e) {
                        Some((a, _)) => a.clone(),
                        None => {
                            let base: String = e.chars().find(|c| c.is_alphabetic()).map_or('t', |c| c.to_ascii_lowercase()).to_string();
                            let mut a = base.clone();
                            let mut n = 1;
                            while from.iter().any(|(x, _)| *x == a) {
                                a = format!("{base}{n}");
                                n += 1;
                            }
                            from.push((a.clone(), e.clone()));
                            a
                        }
                    };
                    sr.clear();
                    sr.insert("Source".into(), Value::String(alias));
                }
            }
            for (_, x) in m.iter_mut() {
                to_alias(x, from);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| to_alias(x, from)),
        _ => {}
    }
}

fn from_json(from: &[(String, String)]) -> Value {
    Value::Array(from.iter().map(|(a, e)| json!({ "Name": a, "Entity": e, "Type": 0 })).collect())
}

/// PBIR filter list -> legacy filter array (field -> expression, `howCreated` name -> number).
fn filters_to_legacy(cfg: &Value) -> Value {
    let list = cfg["filters"].as_array().cloned().unwrap_or_default();
    Value::Array(
        list.into_iter()
            .map(|mut f| {
                if let Some(o) = f.as_object_mut() {
                    if let Some(field) = o.remove("field") {
                        // keep the legacy key order: name, expression, filter, type, howCreated...
                        let mut out = Map::new();
                        for (k, v) in std::mem::take(o) {
                            if k == "name" {
                                out.insert(k, v);
                                out.insert("expression".into(), field.clone());
                            } else {
                                out.insert(k, v);
                            }
                        }
                        if !out.contains_key("expression") {
                            out.insert("expression".into(), field);
                        }
                        *o = out;
                    }
                    if let Some(h) = o.get("howCreated").and_then(|h| h.as_str()).and_then(|h| HOW_CREATED.iter().position(|x| *x == h)) {
                        o.insert("howCreated".into(), json!(h));
                    }
                }
                f
            })
            .collect(),
    )
}

/// One PBIR `visual.json` -> legacy visual container.
fn visual_to_legacy(doc: &Value, diags: &mut Vec<Diag>) -> Value {
    let name = s(&doc["name"]).unwrap_or("visual").to_string();
    let pos = &doc["position"];
    let mut position = json!({ "x": pos["x"], "y": pos["y"], "z": pos["z"], "width": pos["width"], "height": pos["height"] });
    if let Some(t) = pos.get("tabOrder") {
        position["tabOrder"] = t.clone();
    }
    let mut config = Map::new();
    config.insert("name".into(), json!(name));
    config.insert("layouts".into(), json!([{ "id": 0, "position": position }]));
    if let Some(g) = doc.get("visualGroup") {
        let mut grp = json!({ "displayName": g["displayName"], "groupMode": GROUP_MODES.iter().position(|m| Some(*m) == s(&g["groupMode"])).unwrap_or(0), "isHidden": doc["isHidden"].as_bool().unwrap_or(false) });
        if let Some(o) = g.get("objects") {
            grp["objects"] = o.clone();
        }
        config.insert("singleVisualGroup".into(), grp);
    }
    if let Some(vis) = doc.get("visual") {
        let mut sv = Map::new();
        sv.insert("visualType".into(), vis["visualType"].clone());
        let mut from: Vec<(String, String)> = Vec::new();
        let mut projections = Map::new();
        let mut select: Vec<Value> = Vec::new();
        // renombre de campo: Desktop lo repite en `columnProperties[queryRef].displayName` (medido en muestra A, matriz con «D» por DayShort)
        let mut col_props = Map::new();
        if let Some(qs) = vis["query"]["queryState"].as_object() {
            for (role, st) in qs {
                let mut plist = Vec::new();
                for p in st["projections"].as_array().into_iter().flatten() {
                    let qref = s(&p["queryRef"]).unwrap_or("").to_string();
                    let mut field = p["field"].clone();
                    if field.get("NativeVisualCalculation").is_some() || field.get("SparklineData").is_some() {
                        diags.push(Diag::warning("OBC410", format!("visual {name}: calculation/sparkline field {qref} has no verified legacy Layout form; written unchanged")));
                    }
                    to_alias(&mut field, &mut from);
                    if let Some(o) = field.as_object_mut() {
                        o.insert("Name".into(), json!(qref));
                        let native = s(&p["displayName"]).or(s(&p["nativeQueryRef"]));
                        if let Some(n) = native {
                            o.insert("NativeReferenceName".into(), json!(n));
                        }
                    }
                    select.push(field);
                    if let Some(d) = s(&p["displayName"]).filter(|d| !d.is_empty()) {
                        col_props.insert(qref.clone(), json!({ "displayName": d }));
                    }
                    let mut pr = json!({ "queryRef": qref });
                    if let Some(a) = p["active"].as_bool() {
                        pr["active"] = json!(a);
                    }
                    plist.push(pr);
                }
                projections.insert(role.clone(), Value::Array(plist));
            }
        }
        sv.insert("projections".into(), Value::Object(projections));
        if !col_props.is_empty() {
            sv.insert("columnProperties".into(), Value::Object(col_props));
        }
        let mut order: Vec<Value> = Vec::new();
        for it in vis["query"]["sortDefinition"]["sort"].as_array().into_iter().flatten() {
            let mut f = it["field"].clone();
            to_alias(&mut f, &mut from);
            order.push(json!({ "Direction": if s(&it["direction"]) == Some("Descending") { 2 } else { 1 }, "Expression": f }));
        }
        let mut pq = json!({ "Version": 2, "From": from_json(&from), "Select": select });
        if !order.is_empty() {
            pq["OrderBy"] = Value::Array(order);
        }
        if !from.is_empty() {
            sv.insert("prototypeQuery".into(), pq);
        }
        for k in ["drillFilterOtherVisuals", "syncGroup", "expansionStates", "autoSelectVisualType"] {
            if let Some(v) = vis.get(k) {
                sv.insert(k.into(), v.clone());
            }
        }
        if vis["query"]["sortDefinition"]["isDefaultSort"].as_bool() == Some(true) {
            sv.insert("hasDefaultSort".into(), json!(true));
        }
        if let Some(o) = vis.get("objects") {
            sv.insert("objects".into(), o.clone());
        }
        if let Some(o) = vis.get("visualContainerObjects") {
            sv.insert("vcObjects".into(), o.clone());
        }
        config.insert("singleVisual".into(), Value::Object(sv));
    }
    if let Some(g) = doc.get("parentGroupName") {
        config.insert("parentGroupName".into(), g.clone());
    }
    let mut vc = json!({ "x": pos["x"], "y": pos["y"], "z": pos["z"], "width": pos["width"], "height": pos["height"], "config": str_json(&Value::Object(config)) });
    if let Some(f) = doc.get("filterConfig") {
        vc["filters"] = str_json(&filters_to_legacy(f));
    } else if doc.get("visual").is_some() {
        vc["filters"] = json!("[]");
    }
    if let Some(t) = pos.get("tabOrder") {
        vc["tabOrder"] = t.clone();
    }
    vc
}

#[derive(Debug)]
pub struct LayoutOut {
    pub layout: Value,
    /// `(path inside the package, bytes)` for `Report/StaticResources/...`
    pub resources: Vec<(String, Vec<u8>)>,
}

/// PBIR files (paths relative to the `.Report` folder) -> legacy layout + static resources.
pub fn pbir_to_layout(files: &Files, diags: &mut Vec<Diag>) -> LayoutOut {
    let rj = json_file(files, "definition/report.json").unwrap_or(json!({}));
    let meta = json_file(files, "definition/pages/pages.json").unwrap_or(json!({}));
    let mut order: Vec<String> = meta["pageOrder"].as_array().into_iter().flatten().filter_map(|x| s(x).map(String::from)).collect();
    for p in files.keys() {
        if let Some(n) = p.strip_prefix("definition/pages/").and_then(|r| r.strip_suffix("/page.json")) {
            if !order.iter().any(|o| o == n) {
                order.push(n.to_string());
            }
        }
    }
    let mut sections = Vec::new();
    let mut next_id: i64 = 1;
    let mut pods = Vec::new();
    for (i, pname) in order.iter().enumerate() {
        let Some(pg) = json_file(files, &format!("definition/pages/{pname}/page.json")) else { continue };
        let prefix = format!("definition/pages/{pname}/visuals/");
        let mut vnames: Vec<&str> = files.keys().filter_map(|p| p.strip_prefix(&prefix).and_then(|r| r.strip_suffix("/visual.json"))).collect();
        vnames.sort_unstable();
        let mut vcs: Vec<(f64, Value)> = Vec::new();
        for v in vnames {
            let Some(doc) = json_file(files, &format!("{prefix}{v}/visual.json")) else { continue };
            next_id += 1;
            let z = doc["position"]["z"].as_f64().unwrap_or(0.0);
            vcs.push((z, visual_to_legacy(&doc, diags)));
        }
        vcs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let hidden = s(&pg["visibility"]) == Some("HiddenInViewMode");
        let mut sec_cfg = json!({});
        // visual interactions: `type` 0 Default, 1 DataFilter, 2 HighlightFilter, 3 NoFilter (measured in Desktop 2.160 layouts)
        let rels: Vec<Value> = pg["visualInteractions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| json!({ "source": r["source"], "target": r["target"], "type": INTERACTIONS.iter().position(|t| Some(*t) == s(&r["type"])).unwrap_or(0) }))
            .collect();
        if !rels.is_empty() {
            sec_cfg["relationships"] = Value::Array(rels);
        }
        if let Some(o) = pg.get("objects") {
            sec_cfg["objects"] = o.clone();
        }
        if hidden {
            sec_cfg["visibility"] = json!(1);
        }
        match s(&pg["type"]) {
            Some("Tooltip") => sec_cfg["type"] = json!(1),
            Some("Drillthrough") => sec_cfg["type"] = json!(2),
            _ => {}
        }
        if s(&pg["filterConfig"]["filterSortOrder"]) == Some("Custom") {
            sec_cfg["filterSortOrder"] = json!(3);
        }
        if let Some(pb) = pg.get("pageBinding").filter(|b| b.is_object()) {
            let drill = s(&pb["type"]) == Some("Drillthrough");
            let mut pod = json!({ "id": 5000 + i as i64, "name": pb["name"], "boundSection": pg["name"] });
            if let Some(ps) = pb["parameters"].as_array().filter(|p| !p.is_empty()) {
                pod["parameters"] = str_json(&Value::Array(ps.clone()));
            }
            if drill {
                pod["type"] = json!(1);
            }
            pod["config"] = if s(&pb["acceptsFilterContext"]) == Some("None") { json!("{\"acceptsFilterContext\":1}") } else { json!("{}") };
            pods.push(pod);
        }
        let disp = DISPLAY_OPTIONS.iter().position(|d| Some(*d) == s(&pg["displayOption"])).unwrap_or(1);
        let sec = json!({
            "id": next_id, "name": pg["name"], "displayName": pg["displayName"],
            "filters": str_json(&filters_to_legacy(&pg["filterConfig"])),
            "ordinal": i,
            "visualContainers": vcs.into_iter().map(|x| x.1).collect::<Vec<_>>(),
            "config": str_json(&sec_cfg),
            "displayOption": disp, "width": pg["width"], "height": pg["height"],
        });
        next_id += 1;
        sections.push(sec);
    }
    let active = s(&meta["activePageName"]).and_then(|a| order.iter().position(|o| o == a)).unwrap_or(0);
    // bookmarks
    let mut bookmarks = Vec::new();
    let bm_order: Vec<String> = json_file(files, "definition/bookmarks/bookmarks.json").map(|j| j["items"].as_array().into_iter().flatten().filter_map(|i| s(&i["name"]).map(String::from)).collect()).unwrap_or_default();
    let mut bm_names: Vec<String> = files.keys().filter_map(|p| p.strip_prefix("definition/bookmarks/").and_then(|r| r.strip_suffix(".bookmark.json")).map(String::from)).collect();
    bm_names.sort_by_key(|n| bm_order.iter().position(|o| o == n).unwrap_or(usize::MAX));
    for n in bm_names {
        if let Some(mut b) = json_file(files, &format!("definition/bookmarks/{n}.bookmark.json")) {
            if let Some(o) = b.as_object_mut() {
                o.remove("$schema");
            }
            bookmarks.push(b);
        }
    }
    // resources (custom theme, images)
    let mut resources: Vec<(String, Vec<u8>)> = files.iter()
        .filter(|(path, _)| crate::report::custom_resource_path(path))
        .map(|(path, bytes)| (format!("Report/{path}"), bytes.clone())).collect();
    let mut packages = Vec::new();
    let mut theme_collection = json!({ "baseTheme": { "name": "CY24SU10", "version": "5.61", "type": 2 } });
    if let Some(b) = rj["themeCollection"]["baseTheme"].as_object() {
        theme_collection = json!({ "baseTheme": {
            "name": b.get("name").cloned().unwrap_or(json!("CY24SU10")),
            "version": b.get("reportVersionAtImport").cloned().unwrap_or(json!("5.61")),
            "type": 2,
        } });
    }
    let mut pkg_id = 1000i64;
    for p in rj["resourcePackages"].as_array().into_iter().flatten() {
        let ptype = s(&p["type"]).unwrap_or("");
        if ptype == "CustomVisual" {
            let items: Vec<_> = p["items"].as_array().into_iter().flatten()
                .filter(|item| item["type"] == "CustomVisualMetadata")
                .map(|item| json!({ "name": item["name"], "path": item["path"], "type": 5 })).collect();
            packages.push(json!({ "resourcePackage": { "name": p["name"], "type": 0, "items": items } }));
            continue;
        }
        if ptype == "SharedResources" {
            let mut items = Vec::new();
            for it in p["items"].as_array().into_iter().flatten().filter(|it| it["type"] == "BaseTheme") {
                let path = s(&it["path"]).unwrap_or("");
                let relative = format!("StaticResources/SharedResources/{path}");
                let Some(bytes) = files.get(&relative).filter(|_| base_theme_path(&relative)) else { continue };
                items.push(json!({ "type": 202, "path": path, "name": s(&it["name"]).unwrap_or(path) }));
                resources.push((format!("Report/{relative}"), bytes.clone()));
            }
            if !items.is_empty() {
                packages.push(json!({ "resourcePackage": { "name": "SharedResources", "type": 2, "items": items, "disabled": false } }));
            }
            continue;
        }
        if ptype != "RegisteredResources" {
            diags.push(Diag::warning("OBC411", format!("resource package {} ({ptype}) is not written to the .pbit (no verified form)", s(&p["name"]).unwrap_or(""))));
            continue;
        }
        pkg_id += 1;
        let mut items = Vec::new();
        for it in p["items"].as_array().into_iter().flatten() {
            let path = s(&it["path"]).unwrap_or("");
            let Some(bytes) = files.get(&format!("StaticResources/RegisteredResources/{path}")) else { continue };
            pkg_id += 1;
            let ty = if s(&it["type"]) == Some("CustomTheme") { 201 } else { 100 };
            items.push(json!({ "id": pkg_id, "resourcePackageId": pkg_id - 1, "type": ty, "path": path, "name": s(&it["name"]).unwrap_or(path) }));
            resources.push((format!("Report/StaticResources/RegisteredResources/{path}"), bytes.clone()));
        }
        packages.push(json!({ "resourcePackage": { "id": pkg_id, "name": "RegisteredResources", "type": 1, "items": items, "disabled": false } }));
    }
    if let Some(ct) = rj["themeCollection"]["customTheme"].as_object() {
        theme_collection["customTheme"] = json!({ "name": ct.get("name").cloned().unwrap_or(Value::Null), "version": "5.61", "type": 1 });
    }
    let mut cfg = json!({
        "version": "5.61",
        "themeCollection": theme_collection,
        "activeSectionIndex": active,
        "defaultDrillFilterOtherVisuals": true,
        "settings": { "useNewFilterPaneExperience": true, "allowChangeFilterTypes": true, "useStylableVisualContainerHeader": true, "exportDataMode": 1 },
    });
    if !bookmarks.is_empty() {
        cfg["bookmarks"] = Value::Array(bookmarks);
    }
    if let Some(o) = rj.get("objects") {
        cfg["objects"] = o.clone();
    }
    let mut layout = json!({
        "id": 0,
        "resourcePackages": packages,
        "sections": sections,
        "config": str_json(&cfg),
        "layoutOptimization": 0,
        "publicCustomVisuals": rj["publicCustomVisuals"].as_array().cloned().unwrap_or_default(),
        "pods": pods,
    });
    if rj.get("filterConfig").is_some() {
        layout["filters"] = str_json(&filters_to_legacy(&rj["filterConfig"]));
    }
    LayoutOut { layout, resources }
}

/// Retiene los metadatos legacy del informe que PBIR no representa.
pub(crate) fn legacy_metadata(layout: &Value, resources: &Files) -> Value {
    let cfg = parse_str(&layout["config"]);
    let mut files = Map::new();
    let mut remaining = 2 << 20;
    for (path, bytes) in resources {
        if base_theme_path(path) && bytes.len() <= remaining {
            remaining -= bytes.len();
            files.insert(path.clone(), json!(crate::pagefmt::b64_encode(bytes)));
        }
    }
    let positions: Map<String, Value> = layout["sections"].as_array().into_iter().flatten().filter_map(|section| {
        let name = section["name"].as_str()?;
        let visuals: Vec<Value> = section["visualContainers"].as_array().into_iter().flatten().filter_map(|visual| {
            let config = parse_str(&visual["config"]);
            let pos = &config["layouts"][0]["position"];
            let mut old = json!({ "name": config["name"].as_str()? });
            for key in ["x", "y", "z", "width", "height"] {
                if let Some(value) = pos.get(key) {
                    old[key] = value.clone();
                } else if let Some(value) = visual.get(key) {
                    old[key] = value.clone();
                }
                if let Some(outer) = visual.get(key).filter(|value| *value != &old[key]) {
                    old["outer"][key] = outer.clone();
                }
            }
            Some(old)
        }).collect();
        Some((name.to_string(), Value::Array(visuals)))
    }).collect();
    json!({
        "settings": cfg["settings"], "version": cfg["version"], "baseTheme": cfg["themeCollection"]["baseTheme"],
        "configLinguisticSchemaSyncVersion": cfg["linguisticSchemaSyncVersion"],
        "theme": layout["theme"], "customTheme": cfg["themeCollection"]["customTheme"], "hadFilters": layout.get("filters").is_some(),
        "linguisticSchemaSyncVersion": layout["linguisticSchemaSyncVersion"], "publicCustomVisuals": layout["publicCustomVisuals"],
        "packages": layout["resourcePackages"].as_array().into_iter().flatten().filter(|p| p["resourcePackage"]["type"] == 2).collect::<Vec<_>>(),
        "baseFiles": files, "positions": positions,
        "podOrder": layout["pods"].as_array().into_iter().flatten().map(|pod| &pod["boundSection"]).collect::<Vec<_>>(),
    })
}

pub(crate) fn base_theme_path(path: &str) -> bool {
    path.strip_prefix("StaticResources/SharedResources/BaseThemes/").is_some_and(|name| {
        name.ends_with(".json") && !name.contains(['/', '\\', ':'])
    })
}

pub(crate) fn apply_legacy_metadata(out: &mut LayoutOut, legacy: &Value) {
    if !legacy.is_object() {
        return;
    }
    let mut config = parse_str(&out.layout["config"]);
    for key in ["settings", "version"] {
        if !legacy[key].is_null() {
            config[key] = legacy[key].clone();
        }
    }
    if legacy["baseTheme"].is_object() {
        config["themeCollection"]["baseTheme"] = legacy["baseTheme"].clone();
    } else if let Some(themes) = config["themeCollection"].as_object_mut() {
        // el informe de origen no llevaba tema base: añadir uno cambia sus colores (R76: el enlace salía azul y no verde)
        themes.remove("baseTheme");
    }
    let custom = &config["themeCollection"]["customTheme"]["name"];
    if custom.is_string() && custom == &legacy["customTheme"]["name"] {
        if custom == &legacy["theme"] {
            out.layout["theme"] = custom.clone();
        }
        config["themeCollection"]["customTheme"] = legacy["customTheme"].clone();
    }
    if !legacy["configLinguisticSchemaSyncVersion"].is_null() {
        config["linguisticSchemaSyncVersion"] = legacy["configLinguisticSchemaSyncVersion"].clone();
    }
    out.layout["config"] = str_json(&config);
    for key in ["linguisticSchemaSyncVersion", "publicCustomVisuals"] {
        if !legacy[key].is_null() {
            out.layout[key] = legacy[key].clone();
        }
    }
    if out.layout.get("filters").is_none() && legacy["hadFilters"] == true {
        out.layout["filters"] = json!("[]");
    }
    if legacy["publicCustomVisuals"].is_null() {
        if let Some(layout) = out.layout.as_object_mut() {
            layout.remove("publicCustomVisuals");
        }
    }
    if let Some(packages) = out.layout["resourcePackages"].as_array_mut() {
        packages.retain(|p| p["resourcePackage"]["type"] != 2);
        packages.extend(legacy["packages"].as_array().into_iter().flatten().cloned());
    }
    if let (Some(order), Some(pods)) = (legacy["podOrder"].as_array(), out.layout["pods"].as_array_mut()) {
        pods.sort_by_cached_key(|pod| order.iter().position(|name| name == &pod["boundSection"]).unwrap_or(usize::MAX));
    }
    let mut remaining = 2 << 20;
    for (path, value) in legacy["baseFiles"].as_object().into_iter().flatten() {
        if let Some(bytes) = value.as_str().filter(|s| base_theme_path(path) && s.len() <= 2 * remaining).and_then(crate::pagefmt::b64_decode) {
            if bytes.len() <= remaining {
                remaining -= bytes.len();
                let part = format!("Report/{path}");
                out.resources.retain(|(name, _)| name != &part);
                out.resources.push((part, bytes));
            }
        }
    }
    for section in out.layout["sections"].as_array_mut().into_iter().flatten() {
        let name = section["name"].as_str().unwrap_or("");
        let Some(old) = legacy["positions"][name].as_array() else { continue };
        let Some(visuals) = section["visualContainers"].as_array_mut() else { continue };
        for visual in &mut *visuals {
            let mut cfg = parse_str(&visual["config"]);
            let Some(original) = old.iter().find(|item| item["name"] == cfg["name"]) else { continue };
            for key in ["x", "y", "z", "width", "height"] {
                if let (Some(a), Some(b)) = (original[key].as_f64(), visual[key].as_f64()) {
                    if (a - b).abs() <= 1e-9 {
                        visual[key] = original["outer"].get(key).unwrap_or(&original[key]).clone();
                        cfg["layouts"][0]["position"][key] = original[key].clone();
                    }
                }
            }
            visual["config"] = str_json(&cfg);
        }
        // Recupera el orden original para visuales existentes. Los nuevos conservan su orden relativo.
        visuals.sort_by_cached_key(|visual| {
            let cfg = parse_str(&visual["config"]);
            old.iter().position(|item| item["name"] == cfg["name"]).unwrap_or(usize::MAX)
        });
    }
}

#[cfg(test)]
mod legacy_metadata_tests {
    use super::*;

    #[test]
    fn edited_layout_keeps_original_theme_settings_and_precision() {
        let original = json!({
            "config": "{\"version\":\"5.55\",\"settings\":{\"queryLimitOption\":1},\"linguisticSchemaSyncVersion\":2,\"themeCollection\":{\"baseTheme\":{\"name\":\"Classic\",\"version\":{\"visual\":\"2.0.0\"}}}}",
            "resourcePackages": [{ "resourcePackage": { "type": 2, "name": "SharedResources" } }],
            "sections": [{ "name": "p", "visualContainers": [
                { "config": "{\"name\":\"v\"}", "x": 62.386000000000036, "y": 7.25 },
            ] }],
        });
        let path = "StaticResources/SharedResources/BaseThemes/Classic.json";
        let files = Files::from([(path.into(), b"{}".to_vec())]);
        let mut output = LayoutOut {
            layout: json!({
                "config": "{\"activeSectionIndex\":1}",
                "resourcePackages": [],
                "sections": [{ "name": "p", "visualContainers": [
                    { "config": "{\"name\":\"v\",\"layouts\":[{\"position\":{}}]}", "x": 62.386, "y": 12.0 },
                ] }],
            }),
            resources: vec![],
        };
        apply_legacy_metadata(&mut output, &legacy_metadata(&original, &files));
        let config = parse_str(&output.layout["config"]);
        assert_eq!(config["settings"]["queryLimitOption"], 1);
        assert_eq!(config["linguisticSchemaSyncVersion"], 2);
        assert_eq!(config["themeCollection"]["baseTheme"]["version"]["visual"], "2.0.0");
        assert_eq!(config["activeSectionIndex"], 1);
        let visual = &output.layout["sections"][0]["visualContainers"][0];
        assert_eq!(visual["x"], original["sections"][0]["visualContainers"][0]["x"]);
        assert_eq!(visual["y"], 12.0);
        assert!(output.layout.get("filters").is_none());
        assert_eq!(output.resources, [(format!("Report/{path}"), b"{}".to_vec())]);
    }
}

// ---------------------------------------------------------------- legacy -> PBIR

/// Replaces every `SourceRef.Source` alias by its `Entity` using `from` (`Name` -> `Entity`).
fn from_alias(v: &mut Value, from: &BTreeMap<String, String>) {
    match v {
        Value::Object(m) => {
            if let Some(Value::Object(sr)) = m.get_mut("SourceRef") {
                if let Some(e) = sr.get("Source").and_then(|a| a.as_str()).and_then(|a| from.get(a)).cloned() {
                    sr.clear();
                    sr.insert("Entity".into(), Value::String(e));
                }
            }
            for (_, x) in m.iter_mut() {
                from_alias(x, from);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| from_alias(x, from)),
        _ => {}
    }
}

fn filters_from_legacy(list: &Value) -> Option<Value> {
    let arr = parse_str(list);
    let arr = arr.as_array()?;
    if arr.is_empty() {
        return None;
    }
    let out: Vec<Value> = arr
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mut o = Map::new();
            if let Some(m) = f.as_object() {
                for (k, v) in m {
                    match k.as_str() {
                        "expression" => {
                            o.insert("field".into(), v.clone());
                        }
                        "howCreated" => {
                            let name = v.as_i64().and_then(|n| HOW_CREATED.get(n as usize).map(|x| json!(x))).unwrap_or_else(|| v.clone());
                            o.insert(k.clone(), name);
                        }
                        _ => {
                            o.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
            if !o.contains_key("ordinal") {
                o.insert("ordinal".into(), json!(i));
            }
            Value::Object(o)
        })
        .collect();
    Some(json!({ "filters": out }))
}

const SCHEMA: &str = "https://developer.microsoft.com/json-schemas/fabric/item/report/definition";

#[test]
fn legacy_textbox_background() {
    let cfg = json!({"name":"caption","singleVisual":{"visualType":"textbox","background":{"show":true,"color":"#000000","transparency":"0"}}});
    let (_, doc) = visual_from_legacy(&json!({"config":cfg.to_string()}), &mut vec![], 0).unwrap();
    let mut format = Map::new();
    crate::filters::import_format(&doc["visual"]["visualContainerObjects"], &mut format);
    assert_eq!(format["background"],json!({"show":true,"color":"#000000","transparency":0}));
}

#[test]
fn legacy_title() {
    let import = |sv: Value| {
        let (_, doc) = visual_from_legacy(&json!({"config":json!({"name":"v","singleVisual":sv}).to_string()}), &mut vec![], 0).unwrap();
        let mut format = Map::new();
        crate::filters::import_format(&doc["visual"]["visualContainerObjects"], &mut format);
        format.get("title").cloned().unwrap_or_default()
    };
    assert_eq!(import(json!({"visualType":"slicer","title":{"show":true,"text":"Manager's area","fontColor":"#000000"}})), json!({"show":true,"text":"Manager's area","color":"#000000"}));
    assert_eq!(import(json!({"visualType":"pieChart","title":{"show":true}})), json!({"show":true}));
    // el formato nuevo manda sobre el antiguo
    let vc = json!({"title":[{"properties":{"text":{"expr":{"Literal":{"Value":"'Nuevo'"}}}}}]});
    assert_eq!(import(json!({"visualType":"pieChart","title":{"show":true,"text":"Viejo"},"vcObjects":vc})), json!({"text":"Nuevo"}));
}

fn is_hex_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|x| x.is_ascii_hexdigit())
}

fn visual_from_legacy(vc: &Value, diags: &mut Vec<Diag>, pos_in_page: usize) -> Option<(String, Value)> {
    let cfg = parse_str(&vc["config"]);
    let name = s(&cfg["name"]).map(String::from).unwrap_or_else(|| format!("visual{pos_in_page}"));
    let lp = cfg["layouts"][0]["position"].clone();
    let g = |k: &str| if lp[k].is_null() { vc[k].clone() } else { lp[k].clone() };
    let mut position = json!({ "x": g("x"), "y": g("y"), "z": g("z"), "height": g("height"), "width": g("width") });
    if !lp["tabOrder"].is_null() {
        position["tabOrder"] = lp["tabOrder"].clone();
    } else if !vc["tabOrder"].is_null() {
        position["tabOrder"] = vc["tabOrder"].clone();
    }
    let mut doc = json!({ "$schema": format!("{SCHEMA}/visualContainer/2.4.0/schema.json"), "name": name, "position": position });
    if let Some(grp) = cfg.get("singleVisualGroup").filter(|g| g.is_object()) {
        let mut vg = json!({ "displayName": grp["displayName"], "groupMode": grp["groupMode"].as_i64().and_then(|n| GROUP_MODES.get(n as usize)).copied().unwrap_or("ScaleMode") });
        if let Some(o) = grp.get("objects") {
            vg["objects"] = o.clone();
        }
        doc["visualGroup"] = vg;
        if grp["isHidden"].as_bool() == Some(true) {
            doc["isHidden"] = json!(true);
        }
    }
    if let Some(sv) = cfg.get("singleVisual").filter(|v| v.is_object()) {
        let mut visual = Map::new();
        visual.insert("visualType".into(), sv["visualType"].clone());
        let mut from: BTreeMap<String, String> = BTreeMap::new();
        for f in sv["prototypeQuery"]["From"].as_array().into_iter().flatten() {
            if let (Some(n), Some(e)) = (s(&f["Name"]), s(&f["Entity"])) {
                from.insert(n.to_string(), e.to_string());
            }
        }
        let selects: BTreeMap<String, Value> = sv["prototypeQuery"]["Select"].as_array().into_iter().flatten().filter_map(|x| s(&x["Name"]).map(|n| (n.to_string(), x.clone()))).collect();
        let mut qs = Map::new();
        for (role, list) in sv["projections"].as_object().into_iter().flatten() {
            let mut projs = Vec::new();
            for p in list.as_array().into_iter().flatten() {
                let qref = s(&p["queryRef"]).unwrap_or("");
                let Some(sel) = selects.get(qref) else {
                    diags.push(Diag::warning("OBC420", format!("visual {name}: projection {qref} has no matching select; dropped")));
                    continue;
                };
                let mut field = sel.clone();
                let mut native = None;
                if let Some(o) = field.as_object_mut() {
                    o.remove("Name");
                    native = o.remove("NativeReferenceName");
                    o.remove("DisplayName");
                }
                from_alias(&mut field, &from);
                let mut pj = Map::new();
                // legacy keeps the (possibly renamed) label in NativeReferenceName: for a plain column/measure a label that
                // differs from the property name is a rename (PBIR displayName)
                let prop = field.get("Column").or(field.get("Measure")).and_then(|f| f["Property"].as_str()).map(String::from);
                let rename = match (&prop, native.as_ref().and_then(|n| n.as_str())) {
                    (Some(p), Some(n)) if p != n && (sv["columnProperties"][qref]["displayName"].is_string() || !n.strip_prefix(p.as_str()).is_some_and(|d| d.bytes().all(|b| b.is_ascii_digit()))) => Some(n.to_string()),
                    _ => None,
                };
                pj.insert("field".into(), field);
                pj.insert("queryRef".into(), json!(qref));
                match (&prop, rename) {
                    (Some(p), Some(r)) => {
                        pj.insert("nativeQueryRef".into(), json!(p));
                        pj.insert("displayName".into(), json!(r));
                    }
                    _ => {
                        if let Some(n) = native {
                            pj.insert("nativeQueryRef".into(), n);
                        }
                    }
                }
                if let Some(a) = p["active"].as_bool() {
                    pj.insert("active".into(), json!(a));
                }
                projs.push(Value::Object(pj));
            }
            qs.insert(role.clone(), json!({ "projections": projs }));
        }
        let mut query = Map::new();
        if !qs.is_empty() {
            query.insert("queryState".into(), Value::Object(qs));
        }
        if let Some(ob) = sv["prototypeQuery"]["OrderBy"].as_array().filter(|a| !a.is_empty()) {
            let sort: Vec<Value> = ob
                .iter()
                .map(|o| {
                    let mut e = o["Expression"].clone();
                    from_alias(&mut e, &from);
                    json!({ "field": e, "direction": if o["Direction"].as_i64() == Some(2) { "Descending" } else { "Ascending" } })
                })
                .collect();
            let mut sd = json!({ "sort": sort });
            if sv["hasDefaultSort"].as_bool() == Some(true) {
                sd["isDefaultSort"] = json!(true);
            }
            query.insert("sortDefinition".into(), sd);
        }
        if !query.is_empty() {
            visual.insert("query".into(), Value::Object(query));
        }
        if let Some(o) = sv.get("objects") {
            visual.insert("objects".into(), o.clone());
        }
        if let Some(o) = sv.get("vcObjects") {
            visual.insert("visualContainerObjects".into(), o.clone());
        }
        if let Some(bg) = sv.get("background").filter(|b| b["show"].is_boolean() && sv["vcObjects"]["background"].is_null()) {
            let mut props = json!({"show":{"expr":{"Literal":{"Value":bg["show"].to_string()}}}});
            if let Some(c) = bg["color"].as_str().filter(|c| is_hex_color(c)) {
                props["color"] = json!({"solid":{"color":{"expr":{"Literal":{"Value":format!("'{c}'")}}}}});
            }
            if let Ok(t) = bg["transparency"].as_str().unwrap_or_default().parse::<u8>() {
                props["transparency"] = json!({"expr":{"Literal":{"Value":format!("{}D",t.min(100))}}});
            }
            visual.entry("visualContainerObjects").or_insert_with(|| json!({}))["background"] = json!([{"properties":props}]);
        }
        // títulos escritos antes de vcObjects: `singleVisual.title` {show, text, fontColor}
        if let Some(old) = sv.get("title").filter(|t| t.is_object() && sv["vcObjects"]["title"].is_null()) {
            let mut props = Map::new();
            if let Some(show) = old["show"].as_bool() {
                props.insert("show".into(), json!({"expr":{"Literal":{"Value":show.to_string()}}}));
            }
            if let Some(text) = old["text"].as_str() {
                props.insert("text".into(), json!({"expr":{"Literal":{"Value":format!("'{}'", text.replace('\'', "''"))}}}));
            }
            if let Some(c) = old["fontColor"].as_str().filter(|c| is_hex_color(c)) {
                props.insert("fontColor".into(), json!({"solid":{"color":{"expr":{"Literal":{"Value":format!("'{c}'")}}}}}));
            }
            if !props.is_empty() {
                visual.entry("visualContainerObjects").or_insert_with(|| json!({}))["title"] = json!([{"properties":props}]);
            }
        }
        for k in ["syncGroup", "expansionStates", "autoSelectVisualType"] {
            if let Some(v) = sv.get(k) {
                visual.insert(k.into(), v.clone());
            }
        }
        if let Some(d) = sv.get("drillFilterOtherVisuals") {
            visual.insert("drillFilterOtherVisuals".into(), d.clone());
        }
        doc["visual"] = Value::Object(visual);
    } else if doc.get("visualGroup").is_none() {
        diags.push(Diag::warning("OBC421", format!("visual {name}: container without singleVisual or group; skipped")));
        return None;
    }
    if let Some(p) = s(&cfg["parentGroupName"]) {
        doc["parentGroupName"] = json!(p);
    }
    if let Some(f) = filters_from_legacy(&vc["filters"]) {
        doc["filterConfig"] = f;
    }
    Some((name, doc))
}

fn put(files: &mut Files, path: String, v: &Value) {
    files.insert(path, serde_json::to_vec_pretty(v).unwrap_or_default());
}

/// Legacy layout (+ the package's `Report/StaticResources/...` files, keyed by path inside `Report/`) -> PBIR files.
pub fn layout_to_pbir(layout: &Value, resources: &Files, diags: &mut Vec<Diag>) -> Files {
    let mut files = Files::new();
    let cfg = parse_str(&layout["config"]);
    let mut page_order = Vec::new();
    for (i, sec) in layout["sections"].as_array().into_iter().flatten().enumerate() {
        let pname = s(&sec["name"]).map(String::from).unwrap_or_else(|| format!("ReportSection{i}"));
        page_order.push(pname.clone());
        let scfg = parse_str(&sec["config"]);
        let disp = sec["displayOption"].as_i64().and_then(|n| DISPLAY_OPTIONS.get(n as usize)).copied().unwrap_or("FitToPage");
        let mut page = json!({
            "$schema": format!("{SCHEMA}/page/2.1.0/schema.json"),
            "name": pname, "displayName": sec["displayName"], "displayOption": disp,
            "height": sec["height"], "width": sec["width"],
        });
        let mut fc = filters_from_legacy(&sec["filters"]);
        if scfg["filterSortOrder"].as_i64() == Some(3) {
            let f = fc.get_or_insert_with(|| json!({ "filters": [] }));
            f["filterSortOrder"] = json!("Custom");
        }
        if let Some(f) = fc {
            page["filterConfig"] = f;
        }
        if scfg["visibility"].as_i64() == Some(1) {
            page["visibility"] = json!("HiddenInViewMode");
        }
        match scfg["type"].as_i64().or(sec["type"].as_i64()) {
            Some(1) => page["type"] = json!("Tooltip"),
            Some(2) => page["type"] = json!("Drillthrough"),
            _ => {}
        }
        let vi: Vec<Value> = scfg["relationships"].as_array().into_iter().flatten().map(|r| json!({ "source": r["source"], "target": r["target"], "type": r["type"].as_i64().and_then(|n| INTERACTIONS.get(n as usize)).copied().unwrap_or("Default") })).collect();
        if !vi.is_empty() {
            page["visualInteractions"] = Value::Array(vi);
        }
        if let Some(pod) = layout["pods"].as_array().into_iter().flatten().find(|p| p["boundSection"] == page["name"]) {
            let params = parse_str(&pod["parameters"]);
            let mut pb = json!({ "name": pod["name"], "type": if pod["type"].as_i64() == Some(1) { "Drillthrough" } else { "Default" }, "parameters": if params.is_array() { params } else { json!([]) } });
            if parse_str(&pod["config"])["acceptsFilterContext"].as_i64() == Some(1) {
                pb["acceptsFilterContext"] = json!("None");
            }
            page["pageBinding"] = pb;
        }
        if let Some(o) = scfg.get("objects") {
            page["objects"] = o.clone();
        }
        put(&mut files, format!("definition/pages/{pname}/page.json"), &page);
        for (j, vc) in sec["visualContainers"].as_array().into_iter().flatten().enumerate() {
            if let Some((n, doc)) = visual_from_legacy(vc, diags, j) {
                put(&mut files, format!("definition/pages/{pname}/visuals/{n}/visual.json"), &doc);
            }
        }
    }
    let active = cfg["activeSectionIndex"].as_u64().and_then(|i| page_order.get(i as usize)).or(page_order.first()).cloned();
    put(&mut files, "definition/pages/pages.json".into(), &json!({ "$schema": format!("{SCHEMA}/pagesMetadata/1.1.0/schema.json"), "pageOrder": page_order, "activePageName": active }));
    let mut rj = json!({ "$schema": format!("{SCHEMA}/report/3.3.0/schema.json") });
    if let Some(public) = layout["publicCustomVisuals"].as_array().filter(|a| !a.is_empty()) {
        rj["publicCustomVisuals"] = json!(public);
    }
    files.extend(resources.iter().filter(|(path, _)| crate::report::custom_resource_path(path) || base_theme_path(path))
        .map(|(path, bytes)| (path.clone(), bytes.clone())));
    let base = cfg["themeCollection"]["baseTheme"]["name"].clone();
    let rv = json!({ "visual": "2.4.0", "report": "3.3.0", "page": "2.1.0" });
    rj["themeCollection"] = json!({ "baseTheme": { "name": if base.is_null() { json!("CY24SU10") } else { base }, "reportVersionAtImport": rv, "type": "SharedResources" } });
    let mut res_items = Vec::new();
    for pk in layout["resourcePackages"].as_array().into_iter().flatten() {
        let p = &pk["resourcePackage"];
        if p["type"].as_i64() != Some(1) {
            continue;
        }
        for it in p["items"].as_array().into_iter().flatten() {
            let path = s(&it["path"]).unwrap_or("");
            let Some(b) = resources.get(&format!("StaticResources/RegisteredResources/{path}")) else { continue };
            files.insert(format!("StaticResources/RegisteredResources/{path}"), b.clone());
            let ty = if it["type"].as_i64() == Some(201) { "CustomTheme" } else { "Image" };
            res_items.push(json!({ "name": s(&it["name"]).unwrap_or(path), "path": path, "type": ty }));
            if ty == "CustomTheme" {
                rj["themeCollection"]["customTheme"] = json!({ "name": path, "reportVersionAtImport": rv, "type": "RegisteredResources" });
            }
        }
    }
    if !res_items.is_empty() {
        rj["resourcePackages"] = json!([{ "name": "RegisteredResources", "type": "RegisteredResources", "items": res_items }]);
    }
    let mut packages = rj["resourcePackages"].as_array().cloned().unwrap_or_default();
    for pk in layout["resourcePackages"].as_array().into_iter().flatten() {
        let p = &pk["resourcePackage"];
        if p["type"] != 0 { continue; }
        let items: Vec<_> = p["items"].as_array().into_iter().flatten().filter(|item| item["type"] == 5)
            .map(|item| json!({ "name": item["name"], "path": item["path"], "type": "CustomVisualMetadata" })).collect();
        if !items.is_empty() {
            packages.push(json!({ "name": p["name"], "type": "CustomVisual", "items": items }));
        }
    }
    if !packages.is_empty() {
        rj["resourcePackages"] = json!(packages);
    }
    if let Some(f) = filters_from_legacy(&layout["filters"]) {
        rj["filterConfig"] = f;
    }
    if let Some(o) = cfg.get("objects") {
        rj["objects"] = o.clone();
    }
    put(&mut files, "definition/report.json".into(), &rj);
    put(&mut files, "definition/version.json".into(), &json!({ "$schema": format!("{SCHEMA}/versionMetadata/1.0.0/schema.json"), "version": "2.0.0" }));
    let mut bm_items = Vec::new();
    for b in cfg["bookmarks"].as_array().into_iter().flatten() {
        let n = s(&b["name"]).unwrap_or("bookmark");
        let mut doc = json!({ "$schema": "https://developer.microsoft.com/json-schemas/fabric/item/report/definition/bookmark/1.4.0/schema.json" });
        if let (Some(o), Some(src)) = (doc.as_object_mut(), b.as_object()) {
            for (k, v) in src {
                o.insert(k.clone(), v.clone());
            }
        }
        put(&mut files, format!("definition/bookmarks/{n}.bookmark.json"), &doc);
        bm_items.push(json!({ "name": n }));
    }
    if !bm_items.is_empty() {
        put(&mut files, "definition/bookmarks/bookmarks.json".into(), &json!({ "$schema": "https://developer.microsoft.com/json-schemas/fabric/item/report/definition/bookmarksMetadata/1.0.0/schema.json", "items": bm_items }));
    }
    files
}
