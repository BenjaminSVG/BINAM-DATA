#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Phases 4-5: PBIR import, PBIP export and the import -> export -> import round trip on the Acme fixtures.
use serde_json::Value;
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
    let p = std::env::temp_dir().join(format!("obc_{n}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
/// Report with ids/names that legitimately change dropped: structural content only.
fn shape(r: &Value) -> Value {
    let pages: Vec<Value> = r["pages"].as_array().unwrap().iter().map(|p| {
        let vs: Vec<Value> = p["visuals"].as_array().unwrap().iter().map(|v| serde_json::json!({
            "id": v["id"], "type": v["type"], "x": v["x"], "y": v["y"], "w": v["w"], "h": v["h"], "fields": v["fields"], "html": v["html"], "format": v["format"], "filters": v["filters"],
        })).collect();
        serde_json::json!({ "id": p["id"], "name": p["name"], "filters": p["filters"], "visuals": vs })
    }).collect();
    serde_json::json!(pages)
}

#[test]
fn imports_pages_visuals_and_logs_what_it_cannot_map() {
    let pbip = acme().join("AcmeOutfitters.pbip");
    let (c, j) = run(&["import-model", pbip.to_str().unwrap()]);
    assert_eq!(c, 0);
    let pages = j["project"]["report"]["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 3);
    let n: usize = pages.iter().map(|p| p["visuals"].as_array().unwrap().len()).sum();
    assert!(n >= 20, "visuals imported: {n}");
    let types: Vec<&str> = pages.iter().flat_map(|p| p["visuals"].as_array().unwrap()).filter_map(|v| v["type"].as_str()).collect();
    assert!(types.contains(&"scatter") && types.contains(&"slicer"));
    // unmapped kinds are reported, never invented
    let d = j["diagnostics"].as_array().unwrap();
    assert!(d.iter().any(|x| x["code"] == "OBC201"), "unmapped visuals must be diagnosed");
}

#[test]
fn round_trip_import_export_import_is_lossless() {
    let pbip = acme().join("AcmeOutfitters.pbip");
    let (_, a) = run(&["import-model", pbip.to_str().unwrap()]);
    let t = tmp("rt");
    let pj = t.join("p.json");
    std::fs::write(&pj, serde_json::to_vec(&a["project"]).unwrap()).unwrap();
    let out = t.join("out");
    let (c, e) = run(&["export-pbip", pj.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    let np = e["pbip"].as_str().unwrap().to_string();
    let model_path = Path::new(&np).with_extension("SemanticModel").join("definition/model.tmdl");
    let model_tmdl = std::fs::read_to_string(model_path).unwrap();
    assert!(model_tmdl.lines().any(|line| line.trim() == "defaultPowerBIDataSourceVersion: powerBI_V3"));
    let (c2, b) = run(&["import-model", &np]);
    assert_eq!(c2, 0, "{b}");
    assert_eq!(a["project"]["tables"], b["project"]["tables"]);
    assert_eq!(a["project"]["measures"], b["project"]["measures"]);
    assert_eq!(a["project"]["relationships"], b["project"]["relationships"]);
    assert_eq!(a["project"]["calc_groups"], b["project"]["calc_groups"]);
    assert_eq!(shape(&a["project"]["report"]), shape(&b["project"]["report"]));
    // refuses to overwrite
    let (c3, _) = run(&["export-pbip", pj.to_str().unwrap(), out.to_str().unwrap()]);
    assert_ne!(c3, 0);
    let _ = std::fs::remove_dir_all(&t);
}

/// `export-model` (bim / tmdl): the model alone, and it re-imports with the same tables, measures and relationships.
#[test]
fn export_model_bim_and_tmdl_round_trip() {
    let pbip = acme().join("AcmeOutfitters.pbip");
    let (_, a) = run(&["import-model", pbip.to_str().unwrap()]);
    let t = tmp("expmodel");
    let pj = t.join("p.json");
    std::fs::write(&pj, serde_json::to_vec(&a["project"]).unwrap()).unwrap();
    for kind in ["bim", "tmdl"] {
        let (c, e) = run(&["export-model", pj.to_str().unwrap(), kind]);
        assert_eq!(c, 0, "{e}");
        let files = e["files"].as_array().unwrap();
        assert!(!files.is_empty());
        if kind == "bim" {
            assert_eq!(files.len(), 1);
            assert!(files[0]["path"].as_str().unwrap().ends_with(".bim"));
        } else {
            assert!(files.iter().any(|f| f["path"] == "model.tmdl"));
        }
        let dir = t.join(kind);
        for f in files {
            let p = dir.join(f["path"].as_str().unwrap());
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, f["text"].as_str().unwrap()).unwrap();
        }
        let target = if kind == "bim" { dir.join(files[0]["path"].as_str().unwrap()) } else { dir.clone() };
        let (c2, b) = run(&["import-model", target.to_str().unwrap()]);
        assert_eq!(c2, 0, "{kind}: {b}");
        assert_eq!(a["project"]["tables"], b["project"]["tables"], "{kind}");
        assert_eq!(a["project"]["measures"], b["project"]["measures"], "{kind}");
        assert_eq!(a["project"]["relationships"], b["project"]["relationships"], "{kind}");
    }
    let (c, _) = run(&["export-model", pj.to_str().unwrap(), "xml"]);
    assert_eq!(c, 2);
    let _ = std::fs::remove_dir_all(&t);
}
