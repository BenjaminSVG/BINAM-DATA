#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Visual calculations and sparklines in PBIR (`NativeVisualCalculation`, `SparklineData`), measured in Power BI Desktop 2.159
//! (notes/25-medicion-vcalc2.md). The first test uses the .pbip saved from Desktop when it is on this machine (C:/w/out/m25/pbip);
//! the second builds a project and checks the structure Desktop writes.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str]) -> (i32, Value) {
    let o = Command::new(env!("CARGO_BIN_EXE_binam-data-convert")).args(args).output().unwrap();
    (o.status.code().unwrap(), serde_json::from_slice(&o.stdout).unwrap())
}
fn tmp(n: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("obvc_{n}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn visual_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            visual_files(&p, out);
        } else if p.file_name().is_some_and(|n| n == "visual.json") {
            out.push(p);
        }
    }
}
fn export(project: &Value, tag: &str) -> PathBuf {
    let t = tmp(tag);
    let pj = t.join("p.json");
    std::fs::write(&pj, serde_json::to_vec(project).unwrap()).unwrap();
    let out = t.join("out");
    let (c, e) = run(&["export-pbip", pj.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    out
}
fn find_visual(root: &Path, id: &str) -> Value {
    let mut v = vec![];
    visual_files(root, &mut v);
    v.into_iter().map(|p| serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).unwrap()).find(|j| j["name"] == id).expect("visual exported")
}
fn matrix<'a>(p: &'a mut Value) -> &'a mut Value {
    p["report"]["pages"].as_array_mut().into_iter().flatten().flat_map(|pg| pg["visuals"].as_array_mut().into_iter().flatten()).find(|v| v["vcalcs"].is_array()).expect("visual with vcalcs")
}

#[test]
fn desktop_saved_pbip_round_trips_calculations_and_sparklines() {
    let pbip = Path::new("C:/w/out/m25/pbip/vc.pbip");
    if !pbip.exists() {
        eprintln!("skipped: no Desktop-saved vc.pbip here");
        return;
    }
    let (c, mut j) = run(&["import-model", pbip.to_str().unwrap()]);
    assert_eq!(c, 0);
    let (labels, hide, sparks, id) = {
        let m = matrix(&mut j["project"]);
        (m["vcalcs"].clone(), m["vcalcHide"].clone(), m["sparks"].clone(), m["id"].as_str().unwrap().to_string())
    };
    assert_eq!(labels[0]["expr"], "DIVIDE([Revenue Won], COLLAPSE([Revenue Won], COLUMNS))");
    assert_eq!(labels[1]["expr"], "[Cálculo] * 100");
    assert_eq!(hide, json!(["Cálculo"]));
    assert_eq!(sparks[0]["x"]["column"], "Sales Stage");
    let out = export(&j["project"], "desk");
    let v = find_visual(&out, &id);
    let vals = v["visual"]["query"]["queryState"]["Values"]["projections"].as_array().unwrap();
    let calc = |n: &str| vals.iter().find(|p| p["field"]["NativeVisualCalculation"]["Name"] == n).unwrap().clone();
    assert_eq!(calc("Cálculo")["hidden"], true);
    assert_eq!(calc("Cálculo")["queryRef"], "select");
    assert_eq!(calc("Cálculo 1")["queryRef"], "select1");
    assert_eq!(calc("Cálculo 1")["field"]["NativeVisualCalculation"]["Language"], "dax");
    let sp = vals.iter().find(|p| p["field"]["SparklineData"].is_object()).unwrap();
    assert_eq!(sp["queryRef"], "SparklineData(Calculations.Revenue Won_[Opportunities.Sales Stage])");
    assert_eq!(sp["field"]["SparklineData"]["Groupings"][0]["Column"]["Property"], "Sales Stage");
    assert_eq!(vals.iter().filter(|p| p["field"]["NativeVisualCalculation"].is_object()).count(), 2, "no duplicates");
}

#[test]
fn project_calculations_export_as_native_visual_calculation() {
    let (c, mut j) = run(&["import-model", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/examples/acme-outfitters/AcmeOutfitters.pbip").to_str().unwrap()]);
    if c != 0 {
        eprintln!("skipped: no Acme fixture");
        return;
    }
    let p = &mut j["project"];
    let v = p["report"]["pages"].as_array_mut().unwrap().iter_mut().flat_map(|pg| pg["visuals"].as_array_mut().unwrap().iter_mut()).find(|v| v["type"] == "matrix" || v["type"] == "table").expect("a table or matrix");
    v["vcalcs"] = json!([{ "label": "Doble", "expr": "[X] * 2" }, { "label": "Acum", "expr": "RUNNINGSUM([X], COLUMNS)" }]);
    v["vcalcHide"] = json!(["Doble"]);
    // "Values" lo guardaba el dialogo antiguo: Desktop solo admite "Sparkline" o "Point"
    v["sparks"] = json!([{ "y": { "type": "measure", "name": "M" }, "x": { "table": "T", "column": "C" }, "apply": "Values" }]);
    let id = v["id"].as_str().unwrap().to_string();
    let out = export(p, "acme");
    let f = find_visual(&out, &id);
    assert!(f["$schema"].as_str().unwrap().contains("/2.15.0/"));
    let projs: Vec<&Value> = f["visual"]["query"]["queryState"].as_object().unwrap().values().flat_map(|r| r["projections"].as_array().unwrap()).collect();
    let n: Vec<&Value> = projs.iter().filter(|p| p["field"]["NativeVisualCalculation"].is_object()).copied().collect();
    assert_eq!(n.len(), 2);
    assert_eq!(n[0]["hidden"], true);
    assert_eq!(n[1]["field"]["NativeVisualCalculation"]["Expression"], "RUNNINGSUM([X], COLUMNS)");
    assert_eq!(n[1]["queryRef"], "select1");
    let sp = projs.iter().find(|p| p["field"]["SparklineData"].is_object()).unwrap();
    assert_eq!(sp["field"]["SparklineData"]["ApplyCalculationGroupTo"], "Point");
}
