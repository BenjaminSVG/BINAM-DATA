#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Page format, tab order, slicer mode and bookmark options in PBIR, measured in Power BI Desktop 2.159 (notes/35-pbir-estructura.md).
//! The first test reads the .pbip saved from Desktop (C:/w/out/m35/pbip/f35.pbip) when it is on this machine; the second
//! builds the same shapes from Binam Data fields, exports them and imports the result again (round trip).
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str]) -> (i32, Value) {
    let o = Command::new(env!("CARGO_BIN_EXE_binam-data-convert")).args(args).output().unwrap();
    (o.status.code().unwrap(), serde_json::from_slice(&o.stdout).unwrap())
}
fn tmp(n: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("obpf_{n}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn files(dir: &Path, name: &str, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, name, out);
        } else if p.file_name().is_some_and(|n| n == name) {
            out.push(p);
        }
    }
}
fn page_doc(root: &Path, name: &str) -> Value {
    let mut v = vec![];
    files(root, "page.json", &mut v);
    v.into_iter().map(|p| serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).unwrap()).find(|j| j["name"] == name).expect("page exported")
}
fn page<'a>(p: &'a Value, name: &str) -> &'a Value {
    p["report"]["pages"].as_array().unwrap().iter().find(|g| g["name"] == name).unwrap_or_else(|| panic!("page {name}"))
}

#[test]
fn desktop_saved_pbip_pages_bookmarks_and_slicer() {
    let pbip = Path::new("C:/w/out/m35/pbip/f35.pbip");
    if !pbip.exists() {
        eprintln!("skipped: no Desktop-saved f35.pbip here");
        return;
    }
    let (c, j) = run(&["import-model", pbip.to_str().unwrap()]);
    assert_eq!(c, 0);
    let p = &j["project"];
    // 4:3 960x720 + Superior + background Rellenar 40 % + wallpaper Ampliar 25 %
    let p1 = page(p, "Página 1");
    assert_eq!(p1["size"], json!({ "type": "4:3", "w": 960.0, "h": 720.0, "va": "top" }));
    assert_eq!(p1["bg"]["fit"], "fill");
    assert_eq!(p1["bg"]["transp"], 40.0);
    assert_eq!(p1["wp"]["fit"], "stretch");
    assert_eq!(p1["wp"]["transp"], 25.0);
    assert!(p1["bg"]["img"].as_str().unwrap().starts_with("data:image/png;base64,"));
    // 16:9 HD, Carta, Tooltip, Personalizado: only the width/height pair is stored
    assert_eq!(page(p, "Página 2")["size"]["type"], "16:9");
    assert_eq!(page(p, "Página 3")["size"]["type"], "letter");
    assert_eq!(page(p, "Página 4")["size"]["type"], "tooltip");
    assert_eq!(page(p, "Página 5")["size"]["type"], "custom");
    assert_eq!(page(p, "Página 5")["size"]["w"], 1000.0);
    // tab order and slicer «Fecha relativa»
    let p5 = page(p, "Página 5");
    assert_eq!(p5["tabOrder"].as_array().unwrap().len(), 2);
    let sl = p5["visuals"].as_array().unwrap().iter().find(|v| v["type"] == "slicer").unwrap();
    assert_eq!(sl["format"]["slicer"]["style"], "relDate");
    // bookmarks: Datos off + Página actual off, Mostrar off + visuales seleccionados, group
    let bm = |n: &str| p["report"]["bookmarks"].as_array().unwrap().iter().find(|b| b["name"] == n).unwrap().clone();
    assert_eq!(bm("Marcador 3")["opts"]["data"], false);
    assert_eq!(bm("Marcador 3")["opts"]["page"], false);
    assert_eq!(bm("Marcador 3")["group"], "Grupo 1");
    assert_eq!(bm("Marcador 4")["opts"]["display"], false);
    assert_eq!(bm("Marcador 4")["opts"]["scope"], "selected");
    assert_eq!(bm("Marcador 5")["opts"], json!({ "data": true, "display": true, "page": true, "scope": "all", "targets": [] }));
}

#[test]
fn page_format_tab_order_slicer_and_bookmark_options_round_trip() {
    let acme = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/examples/acme-outfitters/AcmeOutfitters.pbip");
    let (c, mut j) = run(&["import-model", acme.to_str().unwrap()]);
    if c != 0 {
        eprintln!("skipped: no Acme fixture");
        return;
    }
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let report = &mut j["project"]["report"];
    let pg = &mut report["pages"][0];
    let page_id = pg["pbi"]["name"].as_str().unwrap().to_string();
    pg["size"] = json!({ "type": "4:3", "w": 960, "h": 720, "va": "top" });
    pg["bg"] = json!({ "color": "#ffeedd", "img": format!("data:image/png;base64,{png}"), "name": "fondo.png", "fit": "fill", "transp": 40 });
    pg["wp"] = json!({ "img": format!("data:image/png;base64,{png}"), "name": "tapiz.png", "fit": "stretch", "transp": 25 });
    let ids: Vec<String> = pg["visuals"].as_array().unwrap().iter().map(|v| v["id"].as_str().unwrap().to_string()).collect();
    let rev: Vec<String> = ids.iter().rev().cloned().collect();
    pg["tabOrder"] = json!(rev);
    if let Some(sl) = pg["visuals"].as_array_mut().unwrap().iter_mut().find(|v| v["type"] == "slicer") {
        sl["format"]["slicer"] = json!({ "style": "relDate" });
    }
    let first = pg["id"].clone();
    report["bookmarks"] = json!([
        { "id": "b1", "name": "Uno", "group": "Grupo 1", "opts": { "data": false, "display": true, "page": false, "scope": "all", "targets": [] }, "state": { "page": first, "cross": null, "slicers": {}, "hidden": {}, "vf": {}, "pf": [], "rf": [] } },
        { "id": "b2", "name": "Dos", "opts": { "data": true, "display": false, "page": true, "scope": "selected", "targets": ["x1"] }, "state": { "page": first, "cross": null, "slicers": {}, "hidden": {}, "vf": {}, "pf": [], "rf": [] } },
    ]);
    let t = tmp("rt");
    let pj = t.join("p.json");
    std::fs::write(&pj, serde_json::to_vec(&j["project"]).unwrap()).unwrap();
    let out = t.join("out");
    let (c, e) = run(&["export-pbip", pj.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    // what Desktop writes
    let pd = page_doc(&out, &page_id);
    assert_eq!((pd["width"].clone(), pd["height"].clone()), (json!(960), json!(720)));
    assert!(pd.get("type").is_none());
    assert_eq!(pd["objects"]["displayArea"][0]["properties"]["verticalAlignment"]["expr"]["Literal"]["Value"], "'Top'");
    let bg = &pd["objects"]["background"][0]["properties"];
    assert_eq!(bg["image"]["image"]["scaling"]["expr"]["Literal"]["Value"], "'Fill'");
    assert_eq!(bg["transparency"]["expr"]["Literal"]["Value"], "40D");
    assert_eq!(bg["image"]["image"]["url"]["expr"]["ResourcePackageItem"]["PackageName"], "RegisteredResources");
    assert_eq!(pd["objects"]["outspace"][0]["properties"]["image"]["image"]["scaling"]["expr"]["Literal"]["Value"], "'Fit'");
    let item = bg["image"]["image"]["url"]["expr"]["ResourcePackageItem"]["ItemName"].as_str().unwrap();
    assert!(out.read_dir().unwrap().flatten().any(|d| d.path().join("StaticResources/RegisteredResources").join(item).exists()), "image resource written");
    let mut bms = vec![];
    files(&out, "bookmarks.json", &mut bms);
    let meta = bms.iter().map(|p| serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).unwrap()).find(|m| m["items"][0]["displayName"] == "Grupo 1").expect("group written in bookmarks.json");
    assert_eq!(meta["items"][0]["displayName"], "Grupo 1");
    assert!(meta["items"][0]["children"][0].is_string());
    let mut b1 = vec![];
    files(out.as_path(), "b1.bookmark.json", &mut b1);
    let b1: Value = serde_json::from_slice(&std::fs::read(&b1[0]).unwrap()).unwrap();
    assert_eq!(b1["options"], json!({ "targetVisualNames": [], "suppressActiveSection": true, "suppressData": true }));
    // and back in
    let (c, back) = run(&["import-model", out.read_dir().unwrap().flatten().map(|d| d.path()).find(|p| p.extension().is_some_and(|e| e == "pbip")).unwrap().to_str().unwrap()]);
    assert_eq!(c, 0);
    let q = &back["project"]["report"];
    let pg2 = q["pages"].as_array().unwrap().iter().find(|g| g["pbi"]["name"] == page_id.as_str()).unwrap();
    assert_eq!(pg2["size"]["type"], "4:3");
    assert_eq!(pg2["size"]["va"], "top");
    assert_eq!(pg2["bg"]["fit"], "fill");
    assert_eq!(pg2["bg"]["color"], "#ffeedd");
    assert_eq!(pg2["wp"]["fit"], "stretch");
    assert_eq!(pg2["tabOrder"], json!(rev));
    assert_eq!(q["bookmarks"][0]["opts"], json!({ "data": false, "display": true, "page": false, "scope": "all", "targets": [] }));
    assert_eq!(q["bookmarks"][0]["group"], "Grupo 1");
    assert_eq!(q["bookmarks"][1]["opts"]["scope"], "selected");
    // an unedited bookmark keeps its original file, minus the option Desktop rejects (R171)
    let mut old = back["project"].clone();
    old["report"]["bookmarks"][0]["pbi"]["raw"]["options"]["preserveNewVisualVisibility"] = json!(true);
    std::fs::write(&pj, serde_json::to_vec(&old).unwrap()).unwrap();
    let again = t.join("again");
    let (c, e) = run(&["export-pbip", pj.to_str().unwrap(), again.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    let mut kept = vec![];
    files(&again, "b1.bookmark.json", &mut kept);
    assert!(!std::fs::read_to_string(&kept[0]).unwrap().contains("preserveNewVisualVisibility"));
}
