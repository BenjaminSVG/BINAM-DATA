#![allow(clippy::unwrap_used, clippy::expect_used)]
//! PBIR filters (report/page/visual), basic formatting, several reports per project, and verbatim
//! round trip of what Binam Data cannot edit, on the Acme fixtures.
use serde_json::{Value, json};
use std::collections::BTreeMap;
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
    let p = std::env::temp_dir().join(format!("obcf_{n}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn read_json(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}
fn report_dirs(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir() && p.to_string_lossy().ends_with(".Report")).collect();
    v.sort();
    v
}
fn files_named(dir: &Path, name: &str, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files_named(&p, name, out);
        } else if p.file_name().is_some_and(|n| n == name) {
            out.push(p);
        }
    }
}
fn by_name(dir: &Path, file: &str) -> BTreeMap<String, Value> {
    let mut v = Vec::new();
    files_named(&dir.join("definition"), file, &mut v);
    v.into_iter().map(|p| read_json(&p)).map(|j| (j["name"].as_str().unwrap_or("report").to_string(), j)).collect()
}
fn export(project: &Value, tag: &str) -> (PathBuf, Value) {
    let t = tmp(tag);
    let pj = t.join("p.json");
    std::fs::write(&pj, serde_json::to_vec(project).unwrap()).unwrap();
    let out = t.join("out");
    let (c, e) = run(&["export-pbip", pj.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    (t, e)
}
fn import_acme() -> Value {
    let pbip = acme().join("AcmeOutfitters.pbip");
    let (c, j) = run(&["import-model", pbip.to_str().unwrap()]);
    assert_eq!(c, 0);
    j
}

#[test]
fn imports_filters_formatting_and_all_reports() {
    let j = import_acme();
    let rep = &j["project"]["report"];
    // report-level filter: Orders[Status] not in ('Cancelled') -> advanced "is not"
    let rf = rep["filters"].as_array().unwrap();
    assert_eq!(rf.len(), 1);
    assert_eq!(rf[0]["table"], "Orders");
    assert_eq!(rf[0]["kind"], "adv");
    assert_eq!(rf[0]["conds"][0], json!({ "op": "ne", "value": "Cancelled" }));
    // visual-level categorical filters are imported; TopN / relative date are kept raw and diagnosed
    let all_visuals = || rep["pages"].as_array().unwrap().iter().flat_map(|p| p["visuals"].as_array().unwrap());
    assert!(all_visuals().any(|v| v["filters"].as_array().is_some_and(|f| !f.is_empty())), "categorical visual filters are imported");
    let d = j["diagnostics"].as_array().unwrap();
    assert!(d.iter().any(|x| x["code"] == "OBC208"), "unverified visual filters are diagnosed");
    // formatting from visualContainerObjects
    let v0 = all_visuals().find(|v| v["type"] != "textbox").unwrap();
    assert_eq!(v0["format"]["border"]["radius"], 8);
    assert_eq!(v0["format"]["border"]["color"], "#D9D4C7");
    assert!(all_visuals().any(|v| v["format"]["title"]["color"].is_string() && v["format"]["title"]["bold"] == true));
    assert!(all_visuals().any(|v| v["format"]["background"]["color"] == "#FFFFFF"));
    // the other two reports are kept
    let extra = j["project"]["reports_extra"].as_array().unwrap();
    assert_eq!(extra.len(), 2);
    assert!(extra.iter().all(|e| e["report"]["pages"].as_array().is_some_and(|p| !p.is_empty())));
    assert!(d.iter().any(|x| x["code"] == "OBC213"));
    // tooltip and drillthrough pages of Stores keep their binding
    let stores = extra.iter().find(|e| e["folder"].as_str().unwrap().ends_with("Stores")).unwrap();
    assert!(stores["report"]["pages"].as_array().unwrap().iter().any(|p| p["pbi"]["extra"]["pageBinding"].is_object()));
}

#[test]
fn export_keeps_filters_page_binding_and_every_report_verbatim() {
    let a = import_acme();
    let (t, e) = export(&a["project"], "verb");
    let out = t.join("out");
    assert_eq!(e["summary"]["reports"], 3);
    let src = report_dirs(&acme());
    let dst = report_dirs(&out);
    assert_eq!((src.len(), dst.len()), (3, 3));
    let name = e["name"].as_str().unwrap();
    let pbip_out = read_json(&out.join(format!("{name}.pbip")));
    assert_eq!(pbip_out["artifacts"].as_array().unwrap().len(), 3);
    let first_src = a["project"]["report"]["pbi"]["displayName"].as_str().unwrap().to_string();
    for s in &src {
        let sn = s.file_name().unwrap().to_string_lossy().into_owned();
        // the first report is written as <project>.Report, the others under their own folder name
        let main = sn.starts_with(&first_src);
        let d = if main { dst.iter().find(|d| d.file_name().unwrap().to_string_lossy() == format!("{name}.Report")) } else { dst.iter().find(|d| d.file_name().unwrap().to_string_lossy() == sn) }.unwrap();
        let (rs, rd) = (read_json(&s.join("definition/report.json")), read_json(&d.join("definition/report.json")));
        assert_eq!(rs["filterConfig"], rd["filterConfig"], "{sn}: report filters");
        assert_eq!(rs["settings"], rd["settings"], "{sn}: report settings");
        let (ps, pd) = (by_name(s, "page.json"), by_name(d, "page.json"));
        assert_eq!(ps.keys().collect::<Vec<_>>(), pd.keys().collect::<Vec<_>>(), "{sn}: pages");
        for (n, p) in &ps {
            for k in ["filterConfig", "pageBinding", "type", "visibility", "visualInteractions", "objects", "width", "height", "displayName"] {
                assert_eq!(p[k], pd[n][k], "{sn}/{n}: page {k}");
            }
        }
        let (vs, vd) = (by_name(s, "visual.json"), by_name(d, "visual.json"));
        assert_eq!(vs.keys().collect::<Vec<_>>(), vd.keys().collect::<Vec<_>>(), "{sn}: visuals");
        for (n, v) in &vs {
            let (x, y) = (&v["visual"], &vd[n]["visual"]);
            assert_eq!(v["filterConfig"], vd[n]["filterConfig"], "{sn}/{n}: visual filters");
            assert_eq!(x["query"]["sortDefinition"], y["query"]["sortDefinition"], "{sn}/{n}: sort");
            assert_eq!(x["visualType"], y["visualType"]);
            assert_eq!(x["drillFilterOtherVisuals"], y["drillFilterOtherVisuals"], "{sn}/{n}: drill");
            assert_eq!(x["visualContainerObjects"], y["visualContainerObjects"], "{sn}/{n}: container (title, background, border)");
            assert_eq!(x["objects"], y["objects"], "{sn}/{n}: objects");
            assert_eq!(v["position"]["tabOrder"], vd[n]["position"]["tabOrder"]);
            // every projection comes back (mapped or kept raw) in the same role and order
            let roles = |q: &Value| -> BTreeMap<String, Vec<Value>> {
                q["query"]["queryState"].as_object().map(|o| o.iter().map(|(r, s)| (r.clone(), s["projections"].as_array().unwrap().iter().map(|p| p["queryRef"].clone()).collect())).collect()).unwrap_or_default()
            };
            assert_eq!(roles(x), roles(y), "{sn}/{n}: projections");
        }
    }
    let _ = std::fs::remove_dir_all(&t);
}

#[test]
fn edited_filter_and_format_are_written_to_pbir() {
    let a = import_acme();
    let mut proj = a["project"].clone();
    proj["reports_extra"] = Value::Null;
    // a new page filter, an edited title colour and background transparency, and a filter PBIR cannot take from Binam Data
    proj["report"]["pages"][0]["filters"] = json!([
        { "table": "Customers", "column": "Segment", "kind": "basic", "values": ["Corporate", "Consumer"] },
        { "table": "Customers", "column": "Segment", "kind": "topn", "n": 3, "dir": "top", "by": {} },
    ]);
    let vis = proj["report"]["pages"][0]["visuals"].as_array().unwrap().iter().position(|v| v["type"] != "textbox").unwrap();
    proj["report"]["pages"][0]["visuals"][vis]["format"]["title"]["color"] = json!("#112233");
    proj["report"]["pages"][0]["visuals"][vis]["format"]["background"]["transparency"] = json!(40);
    let (t, e) = export(&proj, "edit");
    assert!(e["diagnostics"].as_array().unwrap().iter().any(|x| x["code"] == "OBC305"), "inexpressible filter is diagnosed, not invented");
    let main = t.join("out").join(format!("{}.Report", e["name"].as_str().unwrap()));
    let pid = proj["report"]["pages"][0]["pbi"]["name"].as_str().unwrap();
    let page = read_json(&main.join(format!("definition/pages/{pid}/page.json")));
    let f = page["filterConfig"]["filters"].as_array().unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0]["type"], "Categorical");
    assert_eq!(f[0]["filter"]["Where"][0]["Condition"]["In"]["Values"].as_array().unwrap().len(), 2);
    // and the exported project reads back with that filter and format
    let (c2, b) = run(&["import-model", e["pbip"].as_str().unwrap()]);
    assert_eq!(c2, 0, "{b}");
    assert_eq!(b["project"]["report"]["pages"][0]["filters"][0]["values"], json!(["Corporate", "Consumer"]));
    let v = &b["project"]["report"]["pages"][0]["visuals"][vis];
    assert_eq!(v["format"]["title"]["color"], "#112233");
    assert_eq!(v["format"]["background"]["transparency"], 40);
    let _ = std::fs::remove_dir_all(&t);
}
