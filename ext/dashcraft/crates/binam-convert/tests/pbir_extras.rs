#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bookmarks, interactions between visuals, custom theme and the extra visual formatting, on the Acme fixtures:
//! what is verified is mapped, the rest is diagnosed or kept verbatim, and import -> export -> import loses nothing.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn acme() -> PathBuf {
    std::env::var_os("DASHCRAFT_REFERENCE").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference")).join("examples/acme-outfitters")
}
fn run(args: &[&str]) -> (i32, Value) {
    let o = Command::new(env!("CARGO_BIN_EXE_binam-data-convert")).args(args).output().unwrap();
    (o.status.code().unwrap(), serde_json::from_slice(&o.stdout).unwrap())
}
fn tmp(n: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("obcx_{n}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn read_json(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}
fn import(pbip: &str) -> Value {
    let (c, j) = run(&["import-model", pbip]);
    assert_eq!(c, 0, "{j}");
    j
}
fn import_acme() -> Value {
    import(acme().join("AcmeOutfitters.pbip").to_str().unwrap())
}
fn export(project: &Value, tag: &str) -> (PathBuf, Value) {
    let t = tmp(tag);
    let pj = t.join("p.json");
    std::fs::write(&pj, serde_json::to_vec(project).unwrap()).unwrap();
    let (c, e) = run(&["export-pbip", pj.to_str().unwrap(), t.join("out").to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    (t, e)
}
/// The exported report folder whose name ends with `folder_ends`.
fn out_report(t: &Path, folder_ends: &str) -> PathBuf {
    std::fs::read_dir(t.join("out")).unwrap().flatten().map(|d| d.path()).find(|p| p.to_string_lossy().ends_with(folder_ends)).unwrap()
}
fn codes(j: &Value) -> Vec<String> {
    j["diagnostics"].as_array().unwrap().iter().map(|d| d["code"].as_str().unwrap().to_string()).collect()
}
fn all_reports(j: &Value) -> Vec<&Value> {
    let mut v = vec![&j["project"]["report"]];
    v.extend(j["project"]["reports_extra"].as_array().into_iter().flatten().map(|e| &e["report"]));
    v
}

#[test]
fn bookmarks_are_imported_with_page_and_slicer_selection() {
    let j = import_acme();
    let stores = all_reports(&j).into_iter().find(|r| r["bookmarks"].is_array()).expect("the Stores report has bookmarks");
    let bms = stores["bookmarks"].as_array().unwrap();
    assert_eq!(bms.len(), 2);
    // bookmarks.json order: West region first
    assert_eq!(bms[0]["name"], "West region");
    assert_eq!(bms[0]["state"]["page"], "ef3ce6b6fadf22960137");
    assert_eq!(bms[0]["state"]["slicers"]["ba3b1b7c5a9cede8452c"]["selected"], json!(["West"]));
    assert_eq!(bms[1]["name"], "All regions");
    assert_eq!(bms[1]["state"]["slicers"]["ba3b1b7c5a9cede8452c"]["selected"], json!([]));
    // `applyOnlyToTargetVisuals` is now measured (notes/35): it becomes `opts.scope = "selected"`, and the raw file is kept
    assert_eq!(bms[0]["opts"]["scope"], "selected");
    assert_eq!(bms[0]["pbi"]["raw"]["options"]["applyOnlyToTargetVisuals"], true);
}

#[test]
fn interactions_map_to_the_binam_modes() {
    let j = import_acme();
    let mut seen = std::collections::BTreeSet::new();
    let mut n = 0;
    for r in all_reports(&j) {
        for p in r["pages"].as_array().unwrap() {
            let list = p["pbi"]["extra"]["visualInteractions"].as_array().cloned().unwrap_or_default();
            for e in &list {
                let (s, t) = (e["source"].as_str().unwrap(), e["target"].as_str().unwrap());
                let sv = p["visuals"].as_array().unwrap().iter().find(|v| v["id"] == s);
                let mode = sv.and_then(|v| v["interactions"]["to"][t].as_str());
                let want = match e["type"].as_str().unwrap() {
                    "DataFilter" => "filter",
                    "HighlightFilter" => "highlight",
                    "NoFilter" => "none",
                    o => panic!("{o}"),
                };
                assert_eq!(mode, Some(want), "{s} -> {t}");
                seen.insert(want);
                n += 1;
            }
        }
    }
    assert!(n >= 19, "fixture interactions mapped: {n}");
    assert_eq!(seen.len(), 3, "filter, highlight and none all occur in the fixtures");
}

#[test]
fn custom_theme_colours_become_the_binam_theme() {
    let j = import_acme();
    let online = all_reports(&j).into_iter().find(|r| r["themeCustom"].is_object()).expect("Online has a custom theme");
    let t = &online["themeCustom"];
    assert_eq!(t["n"], "Acme Outfitters");
    assert_eq!(t["bg"], "#FFFFFF");
    assert_eq!(t["c"], json!(["#2F6B4F", "#D9822B", "#4A90A4", "#8E4A6B", "#8FA857"]));
    assert!(codes(&j).iter().any(|c| c == "OBC215"));
}

#[test]
fn extra_visual_formatting_is_imported() {
    let j = import_acme();
    let vs: Vec<&Value> = all_reports(&j).into_iter().flat_map(|r| r["pages"].as_array().unwrap()).flat_map(|p| p["visuals"].as_array().unwrap()).collect();
    assert!(vs.iter().any(|v| v["format"]["title"]["size"] == 11), "title font size");
    assert!(vs.iter().any(|v| v["format"]["shadow"]["show"] == true), "drop shadow");
    assert!(vs.iter().any(|v| v["format"]["legend"]["position"] == "top" && v["format"]["legend"]["show"] == true), "legend");
    assert!(vs.iter().any(|v| v["format"]["labels"]["show"] == false), "data labels");
}

/// Everything compared after import -> export -> import, plus the files themselves where they must be verbatim.
#[test]
fn round_trip_keeps_bookmarks_interactions_theme_and_formatting() {
    let a = import_acme();
    let (t, e) = export(&a["project"], "rt");
    let b = import(e["pbip"].as_str().unwrap());
    let (ra, rb) = (all_reports(&a), all_reports(&b));
    assert_eq!(ra.len(), rb.len());
    for (x, y) in ra.iter().zip(&rb) {
        assert_eq!(x["bookmarks"], y["bookmarks"], "bookmarks");
        assert_eq!(x["themeCustom"], y["themeCustom"], "theme");
        assert_eq!(x["pbi"]["theme"], y["pbi"]["theme"], "theme resource");
        for (p, q) in x["pages"].as_array().unwrap().iter().zip(y["pages"].as_array().unwrap()) {
            assert_eq!(p["pbi"]["extra"]["visualInteractions"], q["pbi"]["extra"]["visualInteractions"], "visualInteractions");
            for (u, v) in p["visuals"].as_array().unwrap().iter().zip(q["visuals"].as_array().unwrap()) {
                assert_eq!(u["interactions"], v["interactions"], "interactions of {}", u["id"]);
                assert_eq!(u["format"], v["format"], "format of {}", u["id"]);
            }
        }
    }
    // files: the bookmark files and the theme resource come back equal
    let stores = out_report(&t, "Stores.Report");
    for f in ["1d7aa4f39d8a8805d20b.bookmark.json", "831d0f1adb1c9f2ed1d0.bookmark.json", "bookmarks.json"] {
        let src = read_json(&acme().join("Acme Outfitters - Stores.Report/definition/bookmarks").join(f));
        assert_eq!(src, read_json(&stores.join("definition/bookmarks").join(f)), "{f}");
    }
    let online = out_report(&t, "Online.Report");
    assert_eq!(
        std::fs::read(acme().join("Acme Outfitters - Online.Report/StaticResources/RegisteredResources/AcmeOutfitters.json")).unwrap(),
        std::fs::read(online.join("StaticResources/RegisteredResources/AcmeOutfitters.json")).unwrap()
    );
    let (rs, rd) = (read_json(&acme().join("Acme Outfitters - Online.Report/definition/report.json")), read_json(&online.join("definition/report.json")));
    assert_eq!(rs["themeCollection"], rd["themeCollection"]);
    assert_eq!(rs["resourcePackages"], rd["resourcePackages"]);
    let _ = std::fs::remove_dir_all(&t);
}

#[test]
fn edited_interactions_bookmarks_theme_and_format_are_exported() {
    let a = import_acme();
    let mut proj = a["project"].clone();
    // reports by index: 0 is the one Binam Data edits, the rest are project.reports_extra
    let snapshot: Vec<Value> = all_reports(&a).into_iter().cloned().collect();
    fn rep_mut(proj: &mut Value, i: usize) -> &mut Value {
        if i == 0 { &mut proj["report"] } else { &mut proj["reports_extra"][i - 1]["report"] }
    }
    // Stores (bookmarks): rename one, change its selection, add a new bookmark made in Binam Data
    let ex = snapshot.iter().position(|r| r["bookmarks"].is_array()).unwrap();
    let rep = rep_mut(&mut proj, ex);
    rep["bookmarks"][0]["name"] = json!("Oeste");
    rep["bookmarks"][1]["name"] = json!("Este renombrado");
    rep["bookmarks"][0]["state"]["slicers"]["ba3b1b7c5a9cede8452c"]["selected"] = json!(["West", "East"]);
    rep["bookmarks"].as_array_mut().unwrap().push(json!({
        "id": "nuevo", "name": "Nuevo",
        "state": { "page": "ef3ce6b6fadf22960137", "cross": null, "slicers": { "ba3b1b7c5a9cede8452c": { "selected": ["East"] } }, "hidden": { "x": true }, "vf": {}, "pf": [], "rf": [] }
    }));
    // Overview: flip the first interaction of a page to highlight
    let ov = snapshot.iter().position(|r| r["pages"].as_array().unwrap().iter().any(|p| p["pbi"]["extra"]["visualInteractions"].is_array())).unwrap();
    let pg = snapshot[ov]["pages"].as_array().unwrap().iter().position(|p| p["pbi"]["extra"]["visualInteractions"].is_array()).unwrap();
    let p = &mut rep_mut(&mut proj, ov)["pages"][pg];
    let e0 = p["pbi"]["extra"]["visualInteractions"][0].clone();
    let (src, tgt) = (e0["source"].as_str().unwrap().to_string(), e0["target"].as_str().unwrap().to_string());
    let vi = p["visuals"].as_array().unwrap().iter().position(|v| v["id"] == src.as_str()).unwrap();
    p["visuals"][vi]["interactions"]["to"][tgt.as_str()] = json!("highlight");
    // Online (custom theme): a new colour set, and a chart with legend off, a bottom legend position and a bigger title
    let on = snapshot.iter().position(|r| r["themeCustom"].is_object() && r["pbi"]["displayName"].as_str().is_some_and(|n| n.ends_with("Online"))).unwrap();
    let rep = rep_mut(&mut proj, on);
    rep["themeCustom"] = json!({ "n": "Mi tema", "bg": "#FAFAFA", "c": ["#111111", "#222222", "#333333", "#444444", "#555555"] });
    let mut found = None;
    'o: for (i, p) in rep["pages"].as_array().unwrap().iter().enumerate() {
        for (k, v) in p["visuals"].as_array().unwrap().iter().enumerate() {
            if ["column", "bar", "line"].contains(&v["type"].as_str().unwrap()) {
                found = Some((i, k));
                break 'o;
            }
        }
    }
    let (pi, vj) = found.unwrap();
    rep["pages"][pi]["visuals"][vj]["format"]["legend"] = json!({ "show": false, "position": "bottom" });
    rep["pages"][pi]["visuals"][vj]["format"]["title"]["size"] = json!(16);
    let (t, e) = export(&proj, "ed");
    let cs = codes(&e);
    assert!(cs.iter().any(|c| c == "OBC306"), "legend position bottom has no verified form: diagnosed");
    assert!(cs.iter().any(|c| c == "OBC307") && cs.iter().any(|c| c == "OBC308"), "{cs:?}");
    // bookmark files
    let stores = out_report(&t, "Stores.Report");
    let b0 = read_json(&stores.join("definition/bookmarks/831d0f1adb1c9f2ed1d0.bookmark.json"));
    assert_eq!(b0["displayName"], "Oeste");
    let vals = &b0["explorationState"]["sections"]["ef3ce6b6fadf22960137"]["visualContainers"]["ba3b1b7c5a9cede8452c"]["singleVisual"]["objects"]["merge"]["general"][0]["properties"]["filter"]["filter"]["Where"][0]["Condition"]["In"]["Values"];
    assert_eq!(vals.as_array().unwrap().len(), 2);
    let b1 = read_json(&stores.join("definition/bookmarks/1d7aa4f39d8a8805d20b.bookmark.json"));
    let mut original = snapshot[ex]["bookmarks"][1]["pbi"]["raw"].clone();
    original["displayName"] = json!("Este renombrado");
    assert_eq!(b1, original, "renaming preserves the original bookmark state and options");
    let meta = read_json(&stores.join("definition/bookmarks/bookmarks.json"));
    assert_eq!(meta["items"].as_array().unwrap().len(), 3);
    // interaction flipped
    let main_dir = format!("{}.Report", e["name"].as_str().unwrap());
    let ovr = out_report(&t, if ov == 0 { main_dir.as_str() } else { "Overview.Report" });
    let mut pagefiles = Vec::new();
    for d in std::fs::read_dir(ovr.join("definition/pages")).unwrap().flatten() {
        let f = d.path().join("page.json");
        if f.is_file() {
            pagefiles.push(read_json(&f));
        }
    }
    let flipped = pagefiles.iter().flat_map(|p| p["visualInteractions"].as_array().cloned().unwrap_or_default()).find(|x| x["source"] == src.as_str() && x["target"] == tgt.as_str()).unwrap();
    assert_eq!(flipped["type"], "HighlightFilter");
    // the theme file is a valid JSON theme and the report points at it
    let online = out_report(&t, "Online.Report");
    let th = read_json(&online.join("StaticResources/RegisteredResources/AcmeOutfitters.json"));
    assert_eq!(th["name"], "Mi tema");
    assert_eq!(th["dataColors"].as_array().unwrap().len(), 5);
    assert_eq!(th["background"], "#FAFAFA");
    // and everything reads back
    let b = import(e["pbip"].as_str().unwrap());
    let rb = all_reports(&b);
    assert!(rb.iter().any(|r| r["themeCustom"]["n"] == "Mi tema" && r["themeCustom"]["c"][0] == "#111111"));
    let bm = rb.iter().find_map(|r| r["bookmarks"].as_array()).unwrap();
    assert_eq!(bm.len(), 3);
    assert_eq!(bm[0]["state"]["slicers"]["ba3b1b7c5a9cede8452c"]["selected"], json!(["West", "East"]));
    assert_eq!(bm[2]["state"]["slicers"]["ba3b1b7c5a9cede8452c"]["selected"], json!(["East"]));
    let v = rb.iter().flat_map(|r| r["pages"].as_array().unwrap()).flat_map(|p| p["visuals"].as_array().unwrap()).find(|v| v["format"]["title"]["size"] == 16 && v["format"]["legend"]["show"] == false);
    assert!(v.is_some(), "edited legend/title size read back");
    let _ = std::fs::remove_dir_all(&t);
}
