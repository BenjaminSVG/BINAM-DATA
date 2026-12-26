#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tests of `binam-data-convert` against the DashCraft fixtures in `reference/` and temp projects.

use pbi_model::semantic::{Cardinality, ColumnKind};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn reference() -> PathBuf {
    std::env::var_os("DASHCRAFT_REFERENCE")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference"))
}
fn acme() -> PathBuf {
    reference().join("examples/acme-outfitters")
}
fn probe() -> PathBuf {
    reference().join("groundtruth/tmdl-probe")
}
fn bim() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../pbi-tmsl/tests/data/acme.bim")
}

/// Runs the real binary: (exit code, stdout, parsed stdout).
fn run(args: &[&str]) -> (i32, String, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_binam-data-convert"))
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.trim_end().lines().count(), 1, "stdout must be one JSON line: {stdout}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    (out.status.code().unwrap(), stdout, v)
}
fn run_p(cmd: &str, p: &Path) -> (i32, String, Value) {
    run(&[cmd, p.to_str().unwrap()])
}

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("binam-data-convert-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn write(&self, rel: &str, text: &str) -> PathBuf {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------- inspect

#[test]
fn inspect_recognises_every_supported_format() {
    let a = acme();
    let cases: Vec<(PathBuf, &str)> = vec![
        (a.join("AcmeOutfitters.pbip"), "pbip"),
        (a.clone(), "pbipFolder"),
        (a.join("AcmeOutfitters.SemanticModel"), "semanticModelFolder"),
        (probe(), "tmdlFolder"),
        (bim(), "bim"),
    ];
    for (p, fmt) in cases {
        let (code, _, v) = run_p("inspect", &p);
        assert_eq!(code, 0, "{}", p.display());
        assert_eq!(v["ok"], true);
        assert_eq!(v["format"], fmt, "{}", p.display());
        assert_eq!(v["model_status"]["status"], "local", "{}", p.display());
        assert!(!v["entries"].as_array().unwrap().is_empty());
        assert!(v["diagnostics"].is_array());
    }
    let (_, _, v) = run_p("inspect", &a.join("AcmeOutfitters.pbip"));
    let entries: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|e| e.as_str().unwrap()).collect();
    assert!(entries.contains(&"AcmeOutfitters.SemanticModel/definition/tables/Orders.tmdl"));
    assert!(entries.contains(&"AcmeOutfitters.pbip"));
}

// ---------------------------------------------------------------- import-model vs pbi-tmdl read directly

#[test]
fn import_acme_matches_the_model_read_with_pbi_tmdl() {
    let sm = acme().join("AcmeOutfitters.SemanticModel");
    let direct = pbi_tmdl::load_model_from_dir(&sm).unwrap().model;
    let (code, _, v) = run_p("import-model", &acme().join("AcmeOutfitters.pbip"));
    assert_eq!(code, 0);
    assert_eq!(v["ok"], true);
    let p = &v["project"];

    let tables = p["tables"].as_object().unwrap();
    assert_eq!(tables.len(), direct.tables.len());
    assert_eq!(tables.len(), 11);
    for t in &direct.tables {
        let cols = tables[&t.name]["columns"].as_array().unwrap();
        let expect: Vec<&str> = t.columns.iter().filter(|c| !matches!(c.kind, ColumnKind::RowNumber)).map(|c| c.name.as_str()).collect();
        let got: Vec<&str> = cols.iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(got, expect, "columns of {}", t.name);
        for c in cols {
            assert!(["number", "datetime", "bool", "string"].contains(&c["dtype"].as_str().unwrap()));
            if t.calculation_group.is_none() {
                assert_eq!(c["values"].as_array().unwrap().len(), 0, "{}", t.name);
            }
        }
    }
    let direct_measures: usize = direct.tables.iter().map(|t| t.measures.len()).sum();
    assert_eq!(p["measures"].as_object().unwrap().len(), direct_measures);
    assert_eq!(direct_measures, 33);
    let tm = &p["measures"]["Total Sales"];
    assert_eq!(tm["home"], "Orders");
    assert_eq!(tm["expression"], "SUM(Orders[Line Amount])");
    assert_eq!(p["relationships"].as_array().unwrap().len(), direct.relationships.len());
    assert_eq!(v["summary"]["columns"].as_u64().unwrap() as usize, tables.values().map(|t| t["columns"].as_array().unwrap().len()).sum::<usize>());

    // dtype correspondence
    let dt = |t: &str, c: &str| tables[t]["columns"].as_array().unwrap().iter().find(|x| x["name"] == c).unwrap()["dtype"].as_str().unwrap().to_string();
    for t in &direct.tables {
        for c in &t.columns {
            let want = match c.data_type.as_str() {
                "int64" | "double" | "decimal" => "number",
                "dateTime" => "datetime",
                "boolean" => "bool",
                _ => "string",
            };
            assert_eq!(dt(&t.name, &c.name), want, "{}[{}] {}", t.name, c.name, c.data_type.as_str());
        }
    }

    // relationships: orientation, active, both and cardinality in meta.rels
    let rels = p["relationships"].as_array().unwrap();
    let (mut n_both, mut n_one, mut n_mm, mut n_inactive) = (0, 0, 0, 0);
    for r in &direct.relationships {
        let (many_side, one_side) = match (&r.from_cardinality, &r.to_cardinality) {
            (Cardinality::One, Cardinality::Many) => (&r.to, &r.from),
            _ => (&r.from, &r.to),
        };
        let o = rels
            .iter()
            .find(|x| x["from"][0] == many_side.table.as_str() && x["from"][1] == many_side.column.as_str() && x["to"][0] == one_side.table.as_str() && x["to"][1] == one_side.column.as_str())
            .unwrap_or_else(|| panic!("relationship {} missing", r.name));
        let one_one = matches!((&r.from_cardinality, &r.to_cardinality), (Cardinality::One, Cardinality::One));
        let many_many = matches!((&r.from_cardinality, &r.to_cardinality), (Cardinality::Many, Cardinality::Many));
        assert_eq!(o["active"], r.is_active, "{}", r.name);
        assert_eq!(o["both"], r.is_bidirectional() || one_one, "{}", r.name);
        let key = format!("{}[{}]>{}[{}]", many_side.table, many_side.column, one_side.table, one_side.column);
        let card = p["meta"]["rels"][&key]["card"].as_str().unwrap();
        assert_eq!(card, if one_one { "one-one" } else if many_many { "many-many" } else { "many-one" }, "{key}");
        n_both += usize::from(o["both"] == true);
        n_one += usize::from(one_one);
        n_mm += usize::from(many_many);
        n_inactive += usize::from(o["active"] == false);
    }
    assert_eq!((n_both, n_one, n_mm, n_inactive), (2, 1, 1, 1), "Acme has 2 bidirectional (one is 1:1), 1 one-to-one, 1 many-to-many, 1 inactive");
    assert_eq!(p["meta"]["rels"]["Returns[Order ID]>Orders[Order ID]"]["sec"], true);

    // calculation group, calculated tables, hierarchies, roles, date table, parameters, queries
    assert_eq!(p["calc_groups"]["Time Calc"]["items"].as_object().unwrap().len(), 4);
    assert_eq!(p["calc_groups"]["Time Calc"]["col"], "Time Calculation");
    let calcs = p["calcs"].as_array().unwrap();
    assert!(calcs.iter().any(|c| c["kind"] == "table" && c["name"] == "Date"));
    assert_eq!(p["meta"]["tables"]["Date"]["date"], "Date");
    // display folders and data categories reach the project meta
    assert!(p["meta"]["measures"].as_object().unwrap().values().any(|m| m["folder"] == "Sales"), "measure displayFolder");
    let cats: Vec<&str> = p["meta"]["cols"].as_object().unwrap().values().filter_map(|c| c["cat"].as_str()).collect();
    assert!(cats.contains(&"City") && cats.contains(&"StateOrProvince"), "column dataCategory: {cats:?}");
    assert_eq!(p["meta"]["hierarchies"].as_array().unwrap().len(), direct.tables.iter().map(|t| t.hierarchies.len()).sum::<usize>());
    assert_eq!(p["meta"]["roles"].as_array().unwrap().len(), direct.roles.len());
    assert_eq!(v["parameters"][0]["name"], "StorageContainerUrl");
    assert_eq!(v["parameters"][0]["type"], "Text");
    assert!(p["queries"].as_array().unwrap().iter().any(|q| q["name"] == "Orders" && q["noload"] == false));
    assert!(v["partitions"].as_array().unwrap().iter().any(|q| q["table"] == "Orders" && q["kind"] == "m" && q["m"].is_string()));
    assert_eq!(v["ext"]["source"]["format"], "pbip");
    assert!(v["ext"]["dc_model"]["tables"].is_array());
    assert_eq!(v["ext"]["relationships"].as_array().unwrap().len(), direct.relationships.len());
    // DashCraft diagnostics are forwarded
    assert!(v["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "TMDL001"));
}

#[test]
fn import_probe_and_bim_match_their_direct_readers() {
    let direct = pbi_tmdl::load_model_from_dir(&probe()).unwrap().model;
    let (code, _, v) = run_p("import-model", &probe());
    assert_eq!(code, 0);
    assert_eq!(v["project"]["tables"].as_object().unwrap().len(), direct.tables.len());
    assert_eq!(v["project"]["relationships"].as_array().unwrap().len(), direct.relationships.len());
    assert_eq!(v["project"]["measures"].as_object().unwrap().len(), direct.tables.iter().map(|t| t.measures.len()).sum::<usize>());
    // `column K` has no dataType: string with an info diagnostic
    assert!(v["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "OBC101"));

    let text = std::fs::read_to_string(bim()).unwrap();
    let direct = pbi_tmsl::read_bim(&text).unwrap().model;
    let (code, _, v) = run_p("import-model", &bim());
    assert_eq!(code, 0);
    let p = &v["project"];
    assert_eq!(v["ext"]["source"]["format"], "bim");
    assert_eq!(p["tables"].as_object().unwrap().len(), direct.tables.len());
    assert_eq!(p["relationships"].as_array().unwrap().len(), direct.relationships.len());
    assert_eq!(p["measures"].as_object().unwrap().len(), direct.tables.iter().map(|t| t.measures.len()).sum::<usize>());
    assert_eq!(v["summary"]["relationships"].as_u64().unwrap() as usize, direct.relationships.len());
}

#[test]
fn import_through_every_container_gives_the_same_project() {
    let a = acme();
    let reference = run_p("import-model", &a.join("AcmeOutfitters.pbip")).2["project"].clone();
    for p in [a.clone(), a.join("AcmeOutfitters.SemanticModel"), a.join("AcmeOutfitters.SemanticModel/definition")] {
        let (code, _, v) = run_p("import-model", &p);
        assert_eq!(code, 0, "{}", p.display());
        let mut got = v["project"].clone();
        let mut want = reference.clone();
        // the project name comes from the container
        got["name"] = Value::Null;
        want["name"] = Value::Null;
        // model-only containers carry no report
        if got.get("report").is_none() {
            want.as_object_mut().unwrap().remove("report");
            want.as_object_mut().unwrap().remove("reports_extra");
        }
        assert_eq!(got, want, "{}", p.display());
    }
}

// ---------------------------------------------------------------- errors

#[test]
fn missing_path_is_an_io_error() {
    for cmd in ["inspect", "import-model"] {
        let (code, _, v) = run_p(cmd, Path::new("definitely/not/here.pbip"));
        assert_eq!(code, 6);
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], 6);
    }
}

#[test]
fn folder_that_is_not_a_project_is_format_error() {
    let t = Tmp::new("notproj");
    t.write("readme.txt", "hello");
    for cmd in ["inspect", "import-model"] {
        assert_eq!(run_p(cmd, &t.0).0, 3);
    }
}

#[test]
fn pbix_zip_are_not_supported_yet_and_a_broken_pbit_is_a_format_error() {
    let t = Tmp::new("zips");
    for n in ["a.pbix", "c.zip"] {
        let p = t.write(n, "PK\u{3}\u{4}");
        let (code, _, v) = run_p("inspect", &p);
        assert_eq!(code, 3, "{n}");
        assert!(v["error"]["message"].as_str().unwrap().contains("not supported yet"));
        assert_eq!(run_p("import-model", &p).0, 3);
    }
    // .pbit is supported: a file that is not a zip package is a format error (exit 3), not "unsupported"
    let p = t.write("b.pbit", "PK\u{3}\u{4}");
    let (code, _, v) = run_p("inspect", &p);
    assert_eq!(code, 3);
    assert!(v["error"]["message"].as_str().unwrap().contains("not a zip package"));
    assert_eq!(run_p("import-model", &p).0, 3);
    assert_eq!(run_p("inspect", &t.write("d.txt", "x")).0, 3);
}

#[test]
fn broken_tmdl_syntax_is_exit_4() {
    let t = Tmp::new("badtmdl");
    t.write("model.tmdl", "model M\n\t\t\tfoo\n");
    let (code, _, v) = run_p("import-model", &t.0);
    assert_eq!(code, 4);
    assert!(v["error"]["message"].as_str().unwrap().contains("model.tmdl:2"));
    // inspect only locates, it does not parse
    assert_eq!(run_p("inspect", &t.0).0, 0);
}

#[test]
fn invalid_json_is_exit_4() {
    let t = Tmp::new("badjson");
    let p = t.write("model.bim", "{ not json");
    assert_eq!(run_p("import-model", &p).0, 4);
    let t2 = Tmp::new("badpbip");
    let p = t2.write("x.pbip", "{ nope");
    assert_eq!(run_p("inspect", &p).0, 4);
}

#[test]
fn remote_model_is_exit_7() {
    let t = Tmp::new("remote");
    let p = t.write("R.pbip", r#"{"version":"1.0","artifacts":[{"report":{"path":"R.Report"}}]}"#);
    t.write("R.Report/definition.pbir", r#"{"version":"4.0","datasetReference":{"byConnection":{"connectionString":"Data Source=powerbi://x","pbiModelDatabaseName":"abc"}}}"#);
    let (code, _, v) = run_p("inspect", &p);
    assert_eq!(code, 0);
    assert_eq!(v["model_status"]["status"], "remote");
    let (code, _, v) = run_p("import-model", &p);
    assert_eq!(code, 7);
    assert_eq!(v["error"]["kind"], "remote");
}

#[test]
fn pbir_path_outside_the_root_is_rejected() {
    let t = Tmp::new("escape");
    let outside = Tmp::new("escape-outside");
    outside.write("Evil.SemanticModel/definition/model.tmdl", "model M\n");
    let rel = format!("../{}/Evil.SemanticModel", outside.0.file_name().unwrap().to_string_lossy());
    let p = t.write("P.pbip", r#"{"artifacts":[{"report":{"path":"P.Report"}}]}"#);
    t.write("P.Report/definition.pbir", &format!(r#"{{"datasetReference":{{"byPath":{{"path":"../{rel}"}}}}}}"#));
    let (code, _, v) = run_p("import-model", &p);
    assert_eq!(code, 5, "{v}");
    // absolute references too
    t.write("P.Report/definition.pbir", r#"{"datasetReference":{"byPath":{"path":"C:/Windows"}}}"#);
    assert_eq!(run_p("import-model", &p).0, 5);
}

#[test]
fn oversized_file_is_exit_5() {
    let t = Tmp::new("big");
    let p = t.0.join("model.bim");
    std::fs::write(&p, vec![b' '; 16 * 1024 * 1024 + 1]).unwrap();
    assert_eq!(run_p("import-model", &p).0, 5);
}

#[test]
fn total_size_limit_is_exit_5() {
    let t = Tmp::new("total");
    // 5 files of 15 MiB = 75 MiB > 64 MiB, each under the per-file cap
    for i in 0..5 {
        t.write(&format!("definition/tables/t{i}.tmdl"), &format!("table T{i}\n{}", "\n".repeat(15 * 1024 * 1024)));
    }
    t.write("definition/model.tmdl", "model M\n");
    let (code, _, v) = run_p("import-model", &t.0);
    assert_eq!(code, 5, "{v}");
}

#[test]
fn too_deep_directories_are_exit_5() {
    let t = Tmp::new("deep");
    let mut rel = String::from("definition");
    t.write("definition/model.tmdl", "model M\n");
    for i in 0..20 {
        rel.push_str(&format!("/d{i}"));
    }
    t.write(&format!("{rel}/x.tmdl"), "");
    assert_eq!(run_p("import-model", &t.0).0, 5);
}

#[test]
fn usage_errors_are_exit_2() {
    assert_eq!(run(&[]).0, 2);
    assert_eq!(run(&["frobnicate", "x"]).0, 2);
    assert_eq!(run(&["inspect"]).0, 2);
    assert_eq!(run(&["inspect", "a", "b"]).0, 2);
}

#[cfg(windows)]
fn symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}
#[cfg(unix)]
fn symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// A symbolic link inside the project that points outside it is refused (exit 5). Creating a symlink on
/// Windows needs Developer Mode or admin rights; without them the test cannot run and says so (documented skip).
#[test]
fn symlink_outside_the_root_is_exit_5() {
    let t = Tmp::new("link");
    let outside = Tmp::new("link-outside");
    outside.write("model.tmdl", "model M\n");
    t.write("definition/model.tmdl", "model M\n");
    let link = t.0.join("definition/tables");
    if let Err(e) = symlink_dir(&outside.0, &link) {
        eprintln!("SKIP symlink_outside_the_root_is_exit_5: cannot create a symbolic link here ({e}); needs Developer Mode/admin on Windows");
        return;
    }
    let (code, _, v) = run_p("import-model", &t.0);
    assert_eq!(code, 5, "{v}");
    assert!(v["error"]["message"].as_str().unwrap().contains("symbolic link"));
    // the input path itself being a link is refused as well
    let top = t.0.join("top-link");
    if symlink_dir(&t.0, &top).is_ok() {
        assert_eq!(run_p("inspect", &top).0, 5);
    }
}

#[test]
fn import_preserves_automatic_date_categories() {
    let t = Tmp::new("date-category");
    let file = t.write("date.bim", r#"{"name":"Calendar","compatibilityLevel":1600,"model":{"tables":[{"name":"LocalDateTable_x","columns":[{"name":"Year","dataType":"int64","dataCategory":"Years"},{"name":"Date","dataType":"dateTime","dataCategory":"PaddedDateTableDates"}]}]}}"#);
    let (code, _, v) = run_p("import-model", &file);
    assert_eq!(code, 0);
    let cols = &v["project"]["meta"]["cols"];
    assert_eq!(cols["LocalDateTable_x[Year]"]["cat"], "Years");
    assert_eq!(cols["LocalDateTable_x[Date]"]["cat"], "PaddedDateTableDates");

    let project = t.write("date.binam", &v["project"].to_string());
    let (code, _, exported) = run(&["export-model", project.to_str().unwrap(), "bim"]);
    assert_eq!(code, 0);
    let files = exported["files"].as_array().unwrap();
    assert!(files.iter().any(|file| file.to_string().contains("PaddedDateTableDates")));
}
