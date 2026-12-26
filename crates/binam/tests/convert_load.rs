//! End to end: the real `binam-data-convert` executable (ext/dashcraft, a separate workspace) + the server's
//! `/api/import_pbip`. Point `BINAM_CONVERT` at the executable (build it with
//! `CARGO_TARGET_DIR=C:\w\out\tgt_conv cargo build --release -p binam-convert` in ext/dashcraft);
//! without it every test prints SKIP and passes.
//!
//! Acme's M queries read Azure blobs (not reachable here, so those tables stay empty with status `error`),
//! except `Last Refreshed` (#table, loads) and the calculated tables (DAX). `tests/data/pbip_mini` is a tiny
//! PBIP whose M reads a local CSV: the template's `__DATA__` is replaced by a temp directory at run time.

use binam::App;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn exe() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("BINAM_CONVERT")?);
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

macro_rules! need_exe {
    () => {
        match exe() {
            Some(e) => e,
            None => {
                eprintln!("SKIP: define BINAM_CONVERT con la ruta de binam-data-convert(.exe) para ejecutar esta prueba");
                return;
            }
        }
    };
}

fn local_app() -> App {
    pq_m::allow_files(true);
    let mut a = App::new();
    a.local = true;
    a
}

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn dax_one(app: &mut App, q: &str) -> Value {
    let (st, j) = call(app, "POST", "/api/dax", json!({ "query": q }));
    assert_eq!(st, 200, "{q}: {j}");
    j["results"][0]["rows"][0][0].clone()
}

fn mini(tag: &str) -> (PathBuf, PathBuf) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/pbip_mini");
    let dst = std::env::temp_dir().join(format!("binam_pbip_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    let data = dst.to_string_lossy().replace('\\', "/");
    fn copy(from: &Path, to: &Path, data: &str) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let (p, t) = (e.path(), to.join(e.file_name()));
            if p.is_dir() {
                copy(&p, &t, data);
            } else {
                let s = std::fs::read(&p).unwrap();
                match String::from_utf8(s.clone()) {
                    Ok(txt) => std::fs::write(&t, txt.replace("__DATA__", data)).unwrap(),
                    Err(_) => std::fs::write(&t, s).unwrap(),
                }
            }
        }
    }
    copy(&src, &dst, &data);
    (dst.join("Mini.pbip"), dst)
}

#[test]
fn acme_opens_with_per_table_status() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let pbip = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ext/dashcraft/reference/examples/acme-outfitters/AcmeOutfitters.pbip");
    let mut app = local_app();
    let (st, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["summary"]["tables"], 11);
    let load = &r["load"];
    // M that cannot run (Azure blobs): empty table with its schema, error recorded, the rest opens
    for t in ["Orders", "Customers", "Products", "Stores", "Targets", "Returns", "Web Sessions"] {
        assert_eq!(load[t]["status"], "error", "{t}: {load}");
        assert!(!load[t]["message"].as_str().unwrap_or("").is_empty(), "{t}");
        let tab = app.model.tables.iter().find(|x| x.name == t).unwrap();
        assert_eq!(tab.rows(), 0, "{t}");
        assert!(tab.cols.len() >= 3, "{t} keeps its columns");
    }
    // self-contained M (#table) loads; calculated tables evaluate
    assert_eq!(load["Last Refreshed"]["status"], "ok");
    assert_eq!(load["Last Refreshed"]["rows"], 1);
    assert_eq!(load["Date"]["status"], "ok");
    assert_eq!(load["Date"]["rows"], 731);
    assert_eq!(load["Time Calc"]["status"], "skipped");
    // hand-computable: CALENDAR(2024-01-01, 2025-12-31) has 366 + 365 days
    assert_eq!(dax_one(&mut app, "EVALUATE ROW(\"n\", COUNTROWS('Date'))").as_f64(), Some(731.0));
    assert_eq!(dax_one(&mut app, "EVALUATE ROW(\"n\", COUNTROWS('Last Refreshed'))").as_f64(), Some(1.0));
    // a measure over an unloaded table is blank, not an error
    assert!(dax_one(&mut app, "EVALUATE ROW(\"t\", [Total Sales])").is_null());
    // warnings reach the client and name the failing tables
    let w: Vec<&str> = r["warnings"].as_array().unwrap().iter().filter_map(|x| x.as_str()).collect();
    assert!(w.iter().any(|x| x.starts_with("Datos no cargados en Orders")), "{w:?}");
    // /api/model carries the same status for the UI band
    let (_, m) = call(&mut app, "GET", "/api/model", Value::Null);
    assert_eq!(m["load"]["Orders"]["status"], "error");
}

#[test]
fn synthetic_pbip_loads_real_csv_and_survives_a_broken_source() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let (pbip, dir) = mini("a");
    let mut app = local_app();
    let (st, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["load"]["Sales"], json!({ "status": "ok", "rows": 3 }));
    assert_eq!(r["load"]["Broken"]["status"], "error");
    assert_eq!(dax_one(&mut app, "EVALUATE ROW(\"t\", [Total Qty])").as_f64(), Some(10.0));
    assert!(dax_one(&mut app, "EVALUATE ROW(\"t\", [Broken Total])").is_null());
    assert_eq!(dax_one(&mut app, "EVALUATE ROW(\"t\", SUMX(Sales, Sales[Qty] * Sales[Price]))").as_f64(), Some(2.0 * 10.0 + 3.0 * 20.0 + 5.0 * 5.0));

    // fix the broken source: an ordinary reload clears the error
    let fixed = std::fs::read_to_string(dir.join("sales.csv")).unwrap().replace("Region,Qty,Price", "Name,Value,Price");
    std::fs::write(dir.join("other.csv"), fixed).unwrap();
    let m = format!("let\n    Source = Csv.Document(File.Contents(\"{}/other.csv\"), [Delimiter=\",\", Columns=3, QuoteStyle=QuoteStyle.None]),\n    P = Table.PromoteHeaders(Source, [PromoteAllScalars=true]),\n    T = Table.TransformColumnTypes(P, {{{{\"Name\", type text}}, {{\"Value\", Int64.Type}}}})\nin\n    T", dir.to_string_lossy().replace('\\', "/"));
    let (st, mj) = call(&mut app, "POST", "/api/queries", json!({ "name": "Broken", "m": m, "load": true }));
    assert_eq!(st, 200, "{mj}");
    assert_eq!(mj["load"]["Broken"]["status"], "ok");
    assert_eq!(dax_one(&mut app, "EVALUATE ROW(\"t\", [Broken Total])").as_f64(), Some(10.0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn refusals_and_errors() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    // not a loopback server: refused before anything runs
    let mut remote = App::new();
    let (st, r) = call(&mut remote, "POST", "/api/import_pbip", json!({ "path": "C:/x" }));
    assert_eq!(st, 403, "{r}");
    let mut app = local_app();
    assert_eq!(call(&mut app, "POST", "/api/import_pbip", json!({ "path": "Z:/no/existe.pbip" })).0, 404);
    assert_eq!(call(&mut app, "POST", "/api/import_pbip", json!({ "path": "" })).0, 400);
    assert_eq!(call(&mut app, "POST", "/api/import_pbip", json!({ "path": "--help" })).0, 400);
    // unsupported format (exit code 3)
    // (.pbix ya no es un formato no soportado: lo lee `import_pbix`; un .pbix que no es zip responde 422 con su propio motivo)
    let g = std::env::temp_dir().join(format!("binam_x_{}.pbix", std::process::id()));
    std::fs::write(&g, b"PK").unwrap();
    let (st, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": g.to_string_lossy() }));
    assert_eq!(st, 422, "{r}");
    assert!(r["error"].as_str().unwrap().contains(".pbix"), "{r}");
    let _ = std::fs::remove_file(g);
    let f = std::env::temp_dir().join(format!("binam_x_{}.zip", std::process::id()));
    std::fs::write(&f, b"PK\x03\x04").unwrap();
    let (st, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 422, "{r}");
    assert!(r["error"].as_str().unwrap().contains("formato no soportado"), "{r}");
    let _ = std::fs::remove_file(f);
}

#[test]
fn acme_report_imports_and_exports_as_pbip() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let pbip = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ext/dashcraft/reference/examples/acme-outfitters/AcmeOutfitters.pbip");
    let mut app = local_app();
    let (st, _) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200);
    let (_, rep) = call(&mut app, "GET", "/api/report", json!({}));
    assert_eq!(rep["pages"].as_array().unwrap().len(), 3);
    let out = std::env::temp_dir().join(format!("binam_exp_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let (st, r) = call(&mut app, "POST", "/api/export_pbip", json!({ "dir": out.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert!(Path::new(r["pbip"].as_str().unwrap()).is_file());
    // the two sibling reports travel with the project (saved .binam included) and come back in the export
    assert_eq!(r["summary"]["reports"], 3);
    assert_eq!(rep["filters"].as_array().unwrap().len(), 1, "report-level filter is in the editable report");
    let (_, proj) = call(&mut app, "GET", "/api/project", json!(null));
    assert_eq!(proj["reports_extra"].as_array().unwrap().len(), 2);
    let (st, _) = call(&mut app, "POST", "/api/export_pbip", json!({ "dir": out.to_string_lossy() }));
    assert_ne!(st, 200, "must not overwrite");
    let mut remote = App::new();
    let (st, _) = call(&mut remote, "POST", "/api/export_pbip", json!({ "dir": out.to_string_lossy() }));
    assert_eq!(st, 403);
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn per_table_load_status_is_saved_with_the_project_and_restored() {
    let mut app = local_app();
    app.load_sample();
    app.load.insert("Sales".into(), json!({ "status": "ok", "rows": 3 }));
    app.load.insert("Broken".into(), json!({ "status": "error", "message": "boom" }));
    app.load.insert("Calc".into(), json!({ "status": "skipped" }));
    let (st, proj) = call(&mut app, "GET", "/api/project", json!(null));
    assert_eq!(st, 200);
    assert_eq!(proj["load"]["Broken"], json!({ "status": "error", "message": "boom" }));
    // reopen in a fresh app (what a .binam file does): the status comes back and /api/model shows it
    let mut app2 = local_app();
    let (st, r) = call(&mut app2, "POST", "/api/project", proj.clone());
    assert_eq!(st, 200, "{r}");
    let (_, m) = call(&mut app2, "GET", "/api/model", json!(null));
    assert_eq!(m["load"]["Sales"], json!({ "status": "ok", "rows": 3 }));
    assert_eq!(m["load"]["Broken"]["message"], "boom");
    assert_eq!(m["load"]["Calc"]["status"], "skipped");
    // a project without the field (older files) opens with an empty status
    let mut old = proj;
    old.as_object_mut().unwrap().remove("load");
    let (st, _) = call(&mut app2, "POST", "/api/project", old);
    assert_eq!(st, 200);
    let (_, m) = call(&mut app2, "GET", "/api/model", json!(null));
    assert_eq!(m["load"], json!({}));
}

#[test]
fn model_exports_as_bim_and_tmdl_and_reopens() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let mut app = local_app();
    app.load_sample();
    let (st, r) = call(&mut app, "POST", "/api/export_model", json!({ "kind": "bim" }));
    assert_eq!(st, 200, "{r}");
    let f = &r["files"][0];
    assert!(f["path"].as_str().unwrap().ends_with(".bim"));
    let bim: Value = serde_json::from_str(f["text"].as_str().unwrap()).expect("model.bim is JSON");
    assert!(bim["model"]["tables"].as_array().unwrap().len() >= 1);
    // the .bim re-opens through import_pbip
    let tmp = std::env::temp_dir().join(format!("binam_bim_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("model.bim");
    std::fs::write(&file, f["text"].as_str().unwrap()).unwrap();
    let mut app2 = local_app();
    let (st, r2) = call(&mut app2, "POST", "/api/import_pbip", json!({ "path": file.to_string_lossy() }));
    assert_eq!(st, 200, "{r2}");
    // tmdl: folder write, refuses to overwrite, loopback only
    let (st, r) = call(&mut app, "POST", "/api/export_model", json!({ "kind": "tmdl", "dir": tmp.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert!(Path::new(r["dir"].as_str().unwrap()).join("model.tmdl").is_file());
    let (st, _) = call(&mut app, "POST", "/api/export_model", json!({ "kind": "tmdl", "dir": tmp.to_string_lossy() }));
    assert_eq!(st, 409);
    let (st, r3) = call(&mut app2, "POST", "/api/import_pbip", json!({ "path": r["dir"].as_str().unwrap() }));
    assert_eq!(st, 200, "{r3}");
    let (st, _) = call(&mut app, "POST", "/api/export_model", json!({ "kind": "xml" }));
    assert_eq!(st, 400);
    let mut remote = App::new();
    remote.load_sample();
    let (st, _) = call(&mut remote, "POST", "/api/export_model", json!({ "kind": "tmdl", "dir": tmp.to_string_lossy() }));
    assert_eq!(st, 403);
    let _ = std::fs::remove_dir_all(&tmp);
}
