#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `.pbit` export / import: container, DataMashup, legacy Layout and the round trip through the real binary.
//! Ground truth: `notes/36-pbit-medido.md`. Tests that need files from this machine say so and skip.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn reference() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference")
}
fn acme() -> PathBuf {
    reference().join("examples/acme-outfitters/AcmeOutfitters.pbip")
}

fn run(args: &[&str]) -> (i32, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_binam-data-convert")).args(args).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.trim_end().lines().count(), 1, "stdout must be one JSON line: {stdout}");
    (out.status.code().unwrap(), serde_json::from_str(&stdout).unwrap())
}

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("binam_pbit_{tag}_{}_{id}", std::process::id()));
            match std::fs::create_dir(&p) {
                Ok(()) => return Tmp(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{}: {e}", p.display()),
            }
        }
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn import(p: &Path) -> Value {
    let (c, v) = run(&["import-model", p.to_str().unwrap()]);
    assert_eq!(c, 0, "{v}");
    v
}

fn zip_names(p: &Path) -> Vec<String> {
    binam_convert::container::read_zip(p).unwrap().into_iter().map(|x| x.0).collect()
}

#[test]
fn plantillas_y_proyectos_recuperan_el_estado_local_del_informe() {
    use serde_json::json;
    let project = json!({
        "openbi": 1, "name": "Informe", "tables": { "T": { "columns": { "a": [1] } } },
        "report": {
            "pages": [{ "id": "p", "name": "Página", "visuals": [
                { "id": "s", "type": "slicer", "fields": { "groups": [{ "table": "T", "column": "a", "type": "column" }] } },
                { "id": "i", "type": "image" },
                { "id": "f", "type": "shape", "shape": "arrowr" }
            ] }],
            "bookmarks": [{ "id": "b", "name": "Selección", "state": {
                "page": "p", "slicers": { "s": { "selected": [], "range": [1, 2] } }, "hidden": { "f": true }
            } }]
        }
    });
    let dir = Tmp::new("estado");
    let pbit = dir.0.join("Informe.pbit");
    let pbip_dir = dir.0.join("pbip");
    binam_convert::pbit::export_pbit(&project, &pbit, false).unwrap();
    binam_convert::export::export_project(&project, &pbip_dir).unwrap();
    for path in [pbit, pbip_dir.join("Informe.pbip")] {
        let imported = binam_convert::import::import_model(&path).unwrap();
        let report = &imported["project"]["report"];
        let visuals = report["pages"][0]["visuals"].as_array().unwrap();
        let ids: Vec<_> = visuals.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["s", "i", "f"]);
        assert_eq!(visuals[2]["shape"], "arrowr");
        assert_eq!(report["bookmarks"][0]["state"], project["report"]["bookmarks"][0]["state"]);
    }
}

#[test]
fn a_real_measure_named_like_a_kpi_helper_is_not_absorbed() {
    use serde_json::json;
    let project = json!({
        "openbi": 1, "name": "kpi", "tables": { "T": { "columns": { "a": [1] } } }, "relationships": [],
        "measures": {
            "Ventas": { "home": "T", "expression": "SUM(T[a])" },
            "_Ventas Goal": { "home": "T", "expression": "123" }
        },
        "meta": { "measures": { "Ventas": { "extra": { "kpi": { "json": { "targetExpression": "[Ventas] * 2" } } } } } }
    });
    let tmp = Tmp::new("kpi-real");
    let source = tmp.0.join("kpi.json");
    std::fs::write(&source, project.to_string()).unwrap();
    let out = tmp.0.join("kpi.pbit");
    let (code, result) = run(&["export-pbit", source.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(code, 0, "{result}");
    let back = import(&out)["project"].clone();
    assert_eq!(back["measures"]["_Ventas Goal"]["expression"], "123", "{back}");
    assert_eq!(back["meta"]["measures"]["Ventas"]["extra"]["kpi"].to_string().contains("[Ventas] * 2"), true, "{back}");
}

#[test]
fn kpi_helper_measures_survive_save_and_reopen() {
    use serde_json::json;
    let kpi = json!({ "targetExpression": "[Antes]", "targetFormatString": "#,0", "statusExpression": "1", "statusGraphic": "Traffic Light - Single" });
    let project = json!({
        "openbi": 1, "name": "kpi", "tables": { "T": { "columns": { "a": [1] } } }, "relationships": [],
        "measures": {
            "Ventas": { "home": "T", "expression": "SUM(T[a])" },
            "_Ventas Goal": { "home": "T", "expression": "[Ventas]" },
            "_Ventas Status": { "home": "T", "expression": "1" }
        },
        "meta": { "measures": { "Ventas": { "extra": { "kpi": { "json": kpi } } }, "_Ventas Goal": { "hidden": true, "kpiHelper": true, "fmt": { "s": "0.0" } }, "_Ventas Status": { "hidden": true, "kpiHelper": true } } }
    });
    let tmp = Tmp::new("kpi");
    let source = tmp.0.join("kpi.json");
    std::fs::write(&source, project.to_string()).unwrap();
    let out = tmp.0.join("kpi.pbit");
    let (code, result) = run(&["export-pbit", source.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(code, 0, "{result}");
    let back = import(&out)["project"].clone();
    // lo editado en la medida oculta se guarda en el KPI
    assert_eq!(back["measures"]["_Ventas Goal"]["expression"], "[Ventas]", "{back}");
    assert_eq!(back["meta"]["measures"]["_Ventas Goal"]["fmt"]["s"], "0.0", "{back}");
    assert_eq!(back["measures"]["_Ventas Status"]["expression"], "1");
    assert_eq!(back["meta"]["measures"]["_Ventas Status"]["hidden"], true);
    assert_eq!(back["meta"]["kpiStatus"]["_Ventas Status"]["graphic"], "Traffic Light - Single");

    // por TMDL (.pbip) el KPI tiene otra forma y las ocultas tambien vuelven
    let folder = tmp.0.join("pbip");
    let (code, result) = run(&["export-pbip", source.to_str().unwrap(), folder.to_str().unwrap()]);
    assert_eq!(code, 0, "{result}");
    let tmdl = import(&folder.join("kpi.pbip"))["project"].clone();
    assert_eq!(tmdl["measures"]["_Ventas Goal"]["expression"], "[Ventas]", "{tmdl}");
    assert_eq!(tmdl["meta"]["kpiStatus"]["_Ventas Status"]["graphic"], "Traffic Light - Single", "{tmdl}");
    let again = tmp.0.join("again.json");
    std::fs::write(&again, tmdl.to_string()).unwrap();
    let out = tmp.0.join("again.pbit");
    let (code, result) = run(&["export-pbit", again.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(code, 0, "{result}");
    assert_eq!(import(&out)["project"]["measures"], back["measures"]);
}

#[test]
fn inactive_pbiviz_packages_survive_save_and_reopen() {
    use serde_json::json;
    let packages = json!({ "abc123": { "guid": "Formato69", "name": "Región", "hash": "abc123", "package": "UEsDBAoAAAAA".repeat(2000) } });
    let project = json!({
        "openbi": 1, "name": "viz", "tables": { "T": { "columns": [{ "name": "a", "dtype": "number", "values": [1] }] } }, "relationships": [], "measures": {},
        "report": { "pages": [], "meta": { "customVisuals": packages } }
    });
    let tmp = Tmp::new("pbiviz");
    let source = tmp.0.join("viz.json");
    std::fs::write(&source, project.to_string()).unwrap();
    for (cmd, dest, back) in [("export-pbit", "viz.pbit", "viz.pbit"), ("export-pbip", "pbip", "pbip/viz.pbip")] {
        let (code, result) = run(&[cmd, source.to_str().unwrap(), tmp.0.join(dest).to_str().unwrap()]);
        assert_eq!(code, 0, "{result}");
        let got = import(&tmp.0.join(back))["project"]["report"]["meta"]["customVisuals"].clone();
        assert_eq!(got, packages, "{cmd}");
    }
}

#[test]
fn empty_advanced_filter_card_survives_save_and_reopen() {
    use serde_json::json;
    let project = json!({
        "openbi": 1, "name": "adv", "tables": { "T": { "columns": [{ "name": "a", "dtype": "number", "values": [1] }] } }, "relationships": [], "measures": {},
        "report": { "pages": [{ "id": "p1", "name": "P", "visuals": [] }], "filters": [{ "table": "T", "column": "a", "kind": "adv", "values": [] }] }
    });
    let tmp = Tmp::new("advcard");
    let source = tmp.0.join("adv.json");
    std::fs::write(&source, project.to_string()).unwrap();
    let out = tmp.0.join("adv.pbit");
    let (code, result) = run(&["export-pbit", source.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(code, 0, "{result}");
    assert!(!result.to_string().contains("OBC305"), "{result}");
    let filter = import(&out)["project"]["report"]["filters"][0].clone();
    assert_eq!((filter["kind"].as_str(), filter["column"].as_str()), (Some("adv"), Some("a")), "{filter}");
}

#[test]
fn list_formats_without_string_survive_cli_export() {
    use serde_json::json;
    let project = json!({
        "openbi": 1, "name": "fmt", "tables": { "T": { "columns": [{ "name": "a", "dtype": "number", "values": [1] }, { "name": "b", "dtype": "number", "values": [2] }] } }, "relationships": [],
        "measures": { "Margen %": { "home": "T", "expression": "1" }, "Precio": { "home": "T", "expression": "2" } },
        "meta": { "cols": { "T[b]": { "fmt": { "t": "cur", "d": 2 } } }, "measures": { "Margen %": { "fmt": { "t": "pct", "d": 1 } }, "Precio": { "fmt": { "t": "cur", "d": 2 } } } }
    });
    let tmp = Tmp::new("fmtlist");
    let source = tmp.0.join("fmt.json");
    std::fs::write(&source, project.to_string()).unwrap();
    for (cmd, dest, back) in [("export-pbit", "fmt.pbit", "fmt.pbit"), ("export-pbip", "pbip", "pbip/fmt.pbip")] {
        let (code, result) = run(&[cmd, source.to_str().unwrap(), tmp.0.join(dest).to_str().unwrap()]);
        assert_eq!(code, 0, "{result}");
        let report = result.to_string();
        for object in ["column T[b]", "measure Precio"] {
            assert!(report.contains(&format!("{object}: the format chosen")), "{cmd} {report}");
        }
        let meta = import(&tmp.0.join(back))["project"]["meta"].clone();
        assert_eq!(meta["cols"]["T[b]"]["fmt"], json!({ "t": "cur", "d": 2 }), "{cmd} {meta}");
        let m = meta["measures"].clone();
        assert_eq!(m["Margen %"]["fmt"], json!({ "t": "pct", "d": 1, "s": "0.0%;-0.0%;0.0%" }), "{cmd} {m}");
        assert_eq!(m["Precio"]["fmt"], json!({ "t": "cur", "d": 2 }), "{cmd} {m}");
    }
}

#[test]
fn bim_hierarchy_level_names_survive_project_save_and_pbit_export() {
    use serde_json::json;
    let tmp = Tmp::new("hierarchy_levels");
    let bim = tmp.0.join("Dates.bim");
    let model = json!({
        "name": "Dates",
        "compatibilityLevel": 1601,
        "model": { "tables": [{
            "name": "Sales",
            "columns": [{ "name": "OrderDate", "dataType": "dateTime", "sourceColumn": "OrderDate" }],
            "hierarchies": [{ "name": "Calendar", "levels": [
                { "name": "Año", "ordinal": 0, "column": "OrderDate" },
                { "name": "Day", "ordinal": 1, "column": "OrderDate" }
            ] }]
        }] }
    });
    std::fs::write(&bim, serde_json::to_vec(&model).unwrap()).unwrap();
    let mut project = import(&bim)["project"].clone();
    let hierarchy = &project["meta"]["hierarchies"][0];
    assert_eq!(hierarchy["levels"], json!(["OrderDate", "OrderDate"]));
    assert_eq!(hierarchy["levelNames"], json!(["Año", "Day"]));
    assert_eq!(project["info_meta"]["LEVELS"][0]["Name"], "Año");
    assert_eq!(project["info_meta"]["LEVELS"][1]["Name"], "Day");

    project["meta"]["hierarchies"].as_array_mut().unwrap().push(json!({
        "table": "Sales", "name": "Legacy", "levels": ["OrderDate"]
    }));
    let source = tmp.0.join("Dates.binam");
    std::fs::write(&source, serde_json::to_vec(&project).unwrap()).unwrap();
    let out = tmp.0.join("Dates.pbit");
    let (code, result) = run(&["export-pbit", source.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(code, 0, "{result}");
    let schema = binam_convert::container::read_zip(&out).unwrap().into_iter()
        .find(|(name, _)| name == "DataModelSchema").unwrap().1;
    let schema: Value = serde_json::from_str(&binam_convert::container::decode_text(&schema).unwrap()).unwrap();
    let hierarchies = schema["model"]["tables"][0]["hierarchies"].as_array().unwrap();
    let levels = |name: &str| &hierarchies.iter().find(|h| h["name"] == name).unwrap()["levels"];
    assert_eq!(levels("Calendar"), &model["model"]["tables"][0]["hierarchies"][0]["levels"]);
    assert_eq!(levels("Legacy"), &json!([{ "name": "OrderDate", "ordinal": 0, "column": "OrderDate" }]));
}

#[test]
fn pbit_preserves_native_format_metadata() {
    use serde_json::json;
    let percent = r#"<Format Format="Percentage" Accuracy="2" />"#;
    let date = r#"<Format Format="DateTimeCustom" />"#;
    let mut project = json!({
        "tables": {"Time": {"columns": [{"name": "Month", "dtype": "datetime"}]}},
        "measures": {"Share": {"home": "Time", "expression": "0.5"}},
        "meta": {
            "measures": {"Share": {"fmt": {"s": "0.00%;-0.00%;0.00%"}}},
            "nativeAnnotations": [
                [4, "Time", "Month", "Format", date, null],
                [8, "Time", "Share", "Format", percent, "0.00%;-0.00%;0.00%"]
            ]
        }
    });
    let (_, parts) = binam_convert::pbit::build_parts(&project, &mut Vec::new()).unwrap();
    let bytes = &parts.iter().find(|(name, _)| name == "DataModelSchema").unwrap().1;
    let schema: Value = serde_json::from_str(&binam_convert::container::decode_text(bytes).unwrap()).unwrap();
    let table = &schema["model"]["tables"][0];
    let measure = &table["measures"][0];
    let column = &table["columns"][0];
    assert_eq!(measure["formatString"], "0.00%;-0.00%;0.00%");
    assert!(column.get("formatString").is_none());
    assert_eq!(measure["annotations"], json!([{"name": "Format", "value": percent}]));
    assert_eq!(column["annotations"], json!([{"name": "Format", "value": date}]));

    project["meta"]["measures"]["Share"]["fmt"]["s"] = json!("0.0%");
    project["meta"]["cols"]["Time[Month]"]["fmt"]["s"] = json!("yyyy-mm-dd");
    let model = binam_convert::export::build_model(&project, "Time", &mut Vec::new());
    assert_eq!(model.tables[0].measures[0].format_string.as_deref(), Some("0.0%"));
    assert!(model.tables[0].measures[0].annotations.is_empty());
    assert_eq!(model.tables[0].columns[0].format_string.as_deref(), Some("yyyy-mm-dd"));
    let (_, parts) = binam_convert::pbit::build_parts(&project, &mut Vec::new()).unwrap();
    let bytes = &parts.iter().find(|(name, _)| name == "DataModelSchema").unwrap().1;
    let schema: Value = serde_json::from_str(&binam_convert::container::decode_text(bytes).unwrap()).unwrap();
    assert_eq!(schema["model"]["tables"][0]["columns"][0]["formatString"], "yyyy-mm-dd");
}

fn fields(report: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for pg in report["pages"].as_array().unwrap() {
        for v in pg["visuals"].as_array().unwrap() {
            let mut f = vec![v["type"].as_str().unwrap_or("").to_string(), format!("{:.1},{:.1},{:.1},{:.1}", v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0), v["w"].as_f64().unwrap_or(0.0), v["h"].as_f64().unwrap_or(0.0))];
            f.push(v["fields"].to_string());
            f.push(v["format"].to_string());
            out.push(format!("{}|{}", pg["id"].as_str().unwrap_or(""), f.join("|")));
        }
    }
    out
}

#[test]
fn utf16_and_zip_helpers_round_trip() {
    use binam_convert::container::*;
    let t = "Año ñ 日本";
    assert_eq!(decode_text(&utf16le(t)).unwrap(), t);
    assert_eq!(decode_text("\u{FEFF}x".as_bytes()).unwrap(), "x");
    assert!(safe_name("Report/Layout"));
    assert!(!safe_name("../x") && !safe_name("/x") && !safe_name("a/../b") && !safe_name("a\\b") && !safe_name("C:x"));
}

#[test]
fn mashup_writes_and_reads_section_and_metadata() {
    use binam_convert::mashup::*;
    let qs = vec![
        Query { name: "Sales".into(), expr: "let\n  Source = #table({\"a\"}, {{1}})\nin\n  Source".into(), loaded: true, group: None },
        Query { name: "Base Url".into(), expr: "\"http://x/?a=1;b=2\" meta [IsParameterQuery=true, Type=\"Text\", IsParameterQueryRequired=true]".into(), loaded: false, group: Some("Params".into()) },
        Query { name: "fx".into(), expr: "(x as number) => x + 1 // ; trailing".into(), loaded: false, group: Some("Params".into()) },
    ];
    let dm = write(&qs, "es-ES").unwrap();
    assert_eq!(&dm[..4], &[0, 0, 0, 0]);
    let r = read(&dm).unwrap();
    assert!(r.section.starts_with("section Section1;"));
    let names: Vec<&str> = r.queries.iter().map(|q| q.0.as_str()).collect();
    assert_eq!(names, ["Sales", "Base Url", "fx"]);
    assert!(r.queries[1].1.contains("a=1;b=2"), "';' inside a string must not end the query: {:?}", r.queries[1]);
    assert!(r.metadata_xml.contains("Section1/Base%20Url"));
    assert!(r.metadata_xml.contains("LoadToReportDisabled\" Value=\"l1\""));
    assert!(r.package_xml.contains("<Culture>es-ES</Culture>"));
    assert!(r.permissions.contains("FirewallEnabled"));
}

#[test]
fn section_parser_handles_quoted_names_comments_and_nesting() {
    let t = "section Section1;\r\n// shared Fake = 1;\r\nshared #\"My \"\"Q\"\"\" = let a = \"x;y\" in a;\r\n/* shared Nope = 2; */\r\nshared B = 5;\r\n";
    let q = binam_convert::mashup::parse_section(t);
    assert_eq!(q.len(), 2, "{q:?}");
    assert_eq!(q[0].0, "My \"Q\"");
    assert_eq!(q[0].1, "let a = \"x;y\" in a");
    assert_eq!(q[1], ("B".to_string(), "5".to_string()));
}

#[test]
fn legacy_layout_round_trips_a_pbir_report() {
    use binam_convert::layout::*;
    let mut files = Files::new();
    let put = |f: &mut Files, p: &str, v: Value| {
        f.insert(p.to_string(), serde_json::to_vec(&v).unwrap());
    };
    put(&mut files, "definition/report.json", serde_json::json!({ "themeCollection": { "baseTheme": { "name": "CY24SU10", "type": "SharedResources" } } }));
    put(&mut files, "definition/pages/pages.json", serde_json::json!({ "pageOrder": ["p1", "p2"], "activePageName": "p2" }));
    put(&mut files, "definition/pages/p1/page.json", serde_json::json!({ "name": "p1", "displayName": "Uno", "displayOption": "FitToPage", "width": 1280, "height": 720,
        "type": "Drillthrough", "filterConfig": { "filters": [], "filterSortOrder": "Custom" },
        "visualInteractions": [{ "source": "v1", "target": "v2", "type": "NoFilter" }],
        "pageBinding": { "name": "Pod1", "type": "Drillthrough", "parameters": [{ "name": "P", "boundFilter": "f", "fieldExpr": { "Column": { "Expression": { "SourceRef": { "Entity": "Sales" } }, "Property": "Year" } } }], "acceptsFilterContext": "None" } }));
    put(&mut files, "definition/pages/p2/page.json", serde_json::json!({ "name": "p2", "displayName": "Dos", "displayOption": "ActualSize", "width": 1000, "height": 500, "visibility": "HiddenInViewMode",
        "filterConfig": { "filters": [{ "name": "f1", "field": { "Column": { "Expression": { "SourceRef": { "Entity": "Sales" } }, "Property": "Year" } }, "type": "Categorical", "howCreated": "User" }] } }));
    put(&mut files, "definition/pages/p1/visuals/v1/visual.json", serde_json::json!({
        "name": "v1", "position": { "x": 10, "y": 20, "z": 1000, "width": 300, "height": 200, "tabOrder": 1000 },
        "visual": { "visualType": "clusteredColumnChart", "drillFilterOtherVisuals": true,
            "query": { "queryState": {
                "Category": { "projections": [{ "field": { "Column": { "Expression": { "SourceRef": { "Entity": "Sales" } }, "Property": "Year" } }, "queryRef": "Sales.Year", "nativeQueryRef": "Year", "active": true }] },
                "Y": { "projections": [{ "field": { "Aggregation": { "Expression": { "Column": { "Expression": { "SourceRef": { "Entity": "Sales" } }, "Property": "Amount" } }, "Function": 0 } }, "queryRef": "Sum(Sales.Amount)", "nativeQueryRef": "Sum of Amount" }] } },
              "sortDefinition": { "sort": [{ "field": { "Measure": { "Expression": { "SourceRef": { "Entity": "Sales" } }, "Property": "Total" } }, "direction": "Descending" }], "isDefaultSort": true } },
            "objects": { "legend": [{ "properties": { "show": { "expr": { "Literal": { "Value": "false" } } } } }] },
            "visualContainerObjects": { "title": [{ "properties": { "text": { "expr": { "Literal": { "Value": "'Ventas'" } } } } }] } },
        "filterConfig": { "filters": [{ "name": "vf", "field": { "Column": { "Expression": { "SourceRef": { "Entity": "Sales" } }, "Property": "Year" } }, "type": "Categorical" }] } }));
    let mut d = Vec::new();
    let out = pbir_to_layout(&files, &mut d);
    let l = &out.layout;
    assert_eq!(l["sections"].as_array().unwrap().len(), 2);
    assert_eq!(l["sections"][1]["displayOption"], 3);
    // page-level features measured in Desktop layouts: config.relationships / type / filterSortOrder and pods
    let scfg: Value = serde_json::from_str(l["sections"][0]["config"].as_str().unwrap()).unwrap();
    assert_eq!(scfg["relationships"][0]["type"], 3);
    assert_eq!(scfg["type"], 2);
    assert_eq!(scfg["filterSortOrder"], 3);
    assert_eq!(l["pods"][0]["boundSection"], "p1");
    assert_eq!(l["pods"][0]["type"], 1);
    assert_eq!(l["pods"][0]["config"], "{\"acceptsFilterContext\":1}");
    let vc = &l["sections"][0]["visualContainers"][0];
    let cfg: Value = serde_json::from_str(vc["config"].as_str().unwrap()).unwrap();
    let sv = &cfg["singleVisual"];
    assert_eq!(sv["visualType"], "clusteredColumnChart");
    assert_eq!(sv["prototypeQuery"]["From"][0]["Entity"], "Sales");
    assert_eq!(sv["prototypeQuery"]["Select"][0]["Column"]["Expression"]["SourceRef"]["Source"], "s");
    assert_eq!(sv["projections"]["Y"][0]["queryRef"], "Sum(Sales.Amount)");
    assert_eq!(sv["prototypeQuery"]["OrderBy"][0]["Direction"], 2);
    assert_eq!(sv["vcObjects"]["title"][0]["properties"]["text"]["expr"]["Literal"]["Value"], "'Ventas'");
    // legacy -> PBIR again
    let back = layout_to_pbir(l, &Files::new(), &mut d);
    let v: Value = serde_json::from_slice(&back["definition/pages/p1/visuals/v1/visual.json"]).unwrap();
    assert_eq!(v["visual"]["query"]["queryState"]["Category"]["projections"][0]["field"]["Column"]["Expression"]["SourceRef"]["Entity"], "Sales");
    assert_eq!(v["visual"]["query"]["queryState"]["Y"]["projections"][0]["nativeQueryRef"], "Sum of Amount");
    assert_eq!(v["visual"]["query"]["sortDefinition"]["sort"][0]["direction"], "Descending");
    assert_eq!(v["position"]["tabOrder"], 1000);
    assert_eq!(v["filterConfig"]["filters"][0]["field"]["Column"]["Property"], "Year");
    let pg1: Value = serde_json::from_slice(&back["definition/pages/p1/page.json"]).unwrap();
    assert_eq!(pg1["type"], "Drillthrough");
    assert_eq!(pg1["filterConfig"]["filterSortOrder"], "Custom");
    assert_eq!(pg1["visualInteractions"][0]["type"], "NoFilter");
    assert_eq!(pg1["pageBinding"]["type"], "Drillthrough");
    assert_eq!(pg1["pageBinding"]["acceptsFilterContext"], "None");
    assert_eq!(pg1["pageBinding"]["parameters"][0]["boundFilter"], "f");
    let pg2: Value = serde_json::from_slice(&back["definition/pages/p2/page.json"]).unwrap();
    assert_eq!(pg2["displayOption"], "ActualSize");
    assert_eq!(pg2["visibility"], "HiddenInViewMode");
    assert_eq!(pg2["filterConfig"]["filters"][0]["howCreated"], "User");
    let meta: Value = serde_json::from_slice(&back["definition/pages/pages.json"]).unwrap();
    assert_eq!(meta["activePageName"], "p2");
}

#[test]
fn export_pbit_from_acme_has_the_template_parts_and_imports_back() {
    let acme = acme();
    if !acme.exists() {
        eprintln!("skipped: no Acme fixture");
        return;
    }
    let t = Tmp::new("acme");
    let proj = import(&acme);
    let pf = t.0.join("p.json");
    std::fs::write(&pf, proj.to_string()).unwrap();
    let out = t.0.join("Acme.pbit");
    let (c, v) = run(&["export-pbit", pf.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c, 0, "{v}");
    let names = zip_names(&out);
    for part in ["Version", "[Content_Types].xml", "DataModelSchema", "DiagramLayout", "Report/Layout", "Settings", "Metadata"] {
        assert!(names.iter().any(|n| n == part), "missing {part}: {names:?}");
    }
    // measured in Desktop 2.160: queries travel in the model; a hand-built DataMashup made Desktop skip the parameter dialog
    assert!(!names.iter().any(|n| n == "DataMashup"), "DataMashup is opt-in (BINAM_PBIT_MASHUP)");
    let version = binam_convert::container::decode_text(&binam_convert::container::read_zip(&out).unwrap().into_iter().find(|x| x.0 == "Version").unwrap().1).unwrap();
    assert_eq!(version, "1.28");
    // never overwrites; --replace does
    let (c2, v2) = run(&["export-pbit", pf.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c2, 6, "{v2}");
    let (c3, _) = run(&["export-pbit", pf.to_str().unwrap(), out.to_str().unwrap(), "--replace"]);
    assert_eq!(c3, 0);
    // inspect sees the package
    let (ci, vi) = run(&["inspect", out.to_str().unwrap()]);
    assert_eq!(ci, 0, "{vi}");
    assert_eq!(vi["format"], "pbit");
    // import: same model, same report content as through a PBIP
    let back = import(&out);
    for k in ["tables", "relationships", "measures", "calc_groups", "queries", "calcs"] {
        assert_eq!(proj["project"][k], back["project"][k], "project.{k} differs after PBIT round trip");
    }
    assert_eq!(back["project"]["report"]["pages"].as_array().unwrap().len(), proj["project"]["report"]["pages"].as_array().unwrap().len());
    // a PBIT carries no data
    let schema = binam_convert::container::read_zip(&out).unwrap().into_iter().find(|x| x.0 == "DataModelSchema").unwrap().1;
    let text = binam_convert::container::decode_text(&schema).unwrap();
    assert!(text.contains("\"partitions\"") && !text.contains("\"values\""));
    let schema: Value = serde_json::from_str(&text).unwrap();
    let tables = schema["model"]["tables"].as_array().unwrap();
    assert_eq!(tables.len(), 11);
    let orders = tables.iter().find(|table| table["name"] == "Orders").unwrap();
    let scaled = orders["measures"].as_array().unwrap().iter()
        .find(|measure| measure["name"] == "Sales (Scaled)").unwrap();
    assert!(scaled["formatStringDefinition"]["expression"].as_str().unwrap().contains("SELECTEDMEASURE()"));
}

#[test]
fn pbit_report_matches_pbip_report_for_the_same_project() {
    let acme = acme();
    if !acme.exists() {
        eprintln!("skipped: no Acme fixture");
        return;
    }
    let t = Tmp::new("same");
    let proj = import(&acme);
    let pf = t.0.join("p.json");
    std::fs::write(&pf, proj.to_string()).unwrap();
    let dir = t.0.join("pbip");
    let (c, v) = run(&["export-pbip", pf.to_str().unwrap(), dir.to_str().unwrap()]);
    assert_eq!(c, 0, "{v}");
    let via_pbip = import(&dir.join(format!("{}.pbip", proj["project"]["name"].as_str().unwrap())));
    let out = t.0.join("A.pbit");
    assert_eq!(run(&["export-pbit", pf.to_str().unwrap(), out.to_str().unwrap()]).0, 0);
    let via_pbit = import(&out);
    assert_eq!(fields(&via_pbip["project"]["report"]), fields(&via_pbit["project"]["report"]), "visuals (type, position, fields, format) must survive the legacy Layout");
}

#[test]
fn imports_the_microsoft_covid_template_when_present() {
    let Some(sample) = std::env::var_os("BINAM_SAMPLE_D_PBIT") else { return };
    let p = Path::new(&sample);
    if !p.exists() {
        eprintln!("skipped: BINAM_SAMPLE_D_PBIT does not exist");
        return;
    }
    let v = import(p);
    let tables = v["project"]["tables"].as_object().unwrap();
    for t in ["COVID", "StateDim", "Table", "COVID measures"] {
        assert!(tables.contains_key(t), "table {t} missing: {:?}", tables.keys().collect::<Vec<_>>());
    }
    assert_eq!(v["project"]["measures"].as_object().unwrap().len(), 10);
    let queries = v["project"]["queries"].as_array().unwrap();
    assert!(queries.iter().any(|q| q["name"] == "fxGetReportDetails"), "functions come from the DataMashup/expressions");
    assert!(queries.iter().any(|q| q["name"] == "Start Date"));
    let pages = v["project"]["report"]["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 2);
    assert!(pages.iter().map(|p| p["visuals"].as_array().unwrap().len()).sum::<usize>() >= 10);
}

#[test]
fn rejects_unsafe_and_broken_packages() {
    let t = Tmp::new("bad");
    let p = t.0.join("x.pbit");
    std::fs::write(&p, b"not a zip").unwrap();
    assert_eq!(run(&["import-model", p.to_str().unwrap()]).0, 3);
    // zip with a path escape
    let evil = t.0.join("evil.pbit");
    let bytes = binam_convert::container::zip_bytes(&[("ok".to_string(), b"1".to_vec())]).unwrap();
    std::fs::write(&evil, bytes).unwrap();
    let (c, _) = run(&["import-model", evil.to_str().unwrap()]);
    assert_eq!(c, 3, "a package without DataModelSchema is not a .pbit");
    assert!(binam_convert::container::zip_bytes(&[("../x".to_string(), vec![])]).is_err());
}

const MIN_SCHEMA: &str = r#"{"name":"x","compatibilityLevel":1600,"model":{"culture":"es-ES","tables":[]}}"#;

fn pbit_with(extra: Vec<(String, Vec<u8>)>, path: &Path) {
    let version = pbi_formats::validate::package_version(extra.iter().map(|p| p.0.as_str()), false);
    let mut parts = vec![
        ("Version".into(), binam_convert::container::utf16le(&version)),
        ("[Content_Types].xml".into(), br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#.to_vec()),
        ("DataModelSchema".into(), binam_convert::container::utf16le(MIN_SCHEMA)),
    ];
    parts.extend(extra);
    std::fs::write(path, binam_convert::container::zip_bytes(&parts).unwrap()).unwrap();
}

fn diag_codes(v: &Value) -> Vec<(String, String)> {
    v["diagnostics"].as_array().unwrap().iter().map(|d| (d["code"].as_str().unwrap_or("").to_string(), d["severity"].as_str().unwrap_or("").to_string())).collect()
}

#[test]
fn pbix_with_pbir_definition_is_read_like_layout() {
    let t = Tmp::new("pbir_in_pbix");
    let j = |v: Value| serde_json::to_vec(&v).unwrap();
    let p = t.0.join("a.pbit");
    pbit_with(
        vec![
            ("Report/definition/version.json".into(), j(serde_json::json!({ "version": "2.0.0" }))),
            ("Report/definition/report.json".into(), j(serde_json::json!({}))),
            ("Report/definition/pages/pages.json".into(), j(serde_json::json!({ "pageOrder": ["p1"], "activePageName": "p1" }))),
            ("Report/definition/pages/p1/page.json".into(), j(serde_json::json!({ "name": "p1", "displayName": "Categoría — Ñ", "displayOption": "FitToPage", "width": 1920, "height": 1080 }))),
            ("Report/definition/pages/p1/visuals/t1/visual.json".into(), j(serde_json::json!({ "name": "t1", "position": { "x": 960, "y": 540, "z": 1, "width": 480, "height": 270 }, "visual": { "visualType": "textbox", "objects": {} } }))),
        ],
        &p,
    );
    let v = import(&p);
    let pages = v["project"]["report"]["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0]["name"], "Categoría — Ñ", "UTF-8 sin mojibake");
    assert_eq!(pages[0]["visuals"].as_array().unwrap().len(), 1);
    assert_eq!(pages[0]["pbi"]["width"], 1920.0);
    // (10) tamaño de página propio y posición exacta (sin redondear a columnas enteras): 960/64, 540/32, 480/64, 270/32
    assert_eq!(pages[0]["size"]["w"], 1920.0);
    assert_eq!(pages[0]["size"]["h"], 1080.0);
    let tb = &pages[0]["visuals"][0];
    assert_eq!((tb["x"].as_f64(), tb["y"].as_f64(), tb["w"].as_f64(), tb["h"].as_f64()), (Some(15.0), Some(16.875), Some(7.5), Some(8.4375)));
    assert!(diag_codes(&v).iter().any(|(c, _)| c == "OBC221"), "{:?}", diag_codes(&v));
}

#[test]
fn package_without_any_report_warns_instead_of_silent_empty_page() {
    let t = Tmp::new("no_report");
    let p = t.0.join("b.pbit");
    pbit_with(vec![], &p);
    let v = import(&p);
    assert!(diag_codes(&v).iter().any(|(c, s)| c == "OBC200" && s == "warning"), "{:?}", diag_codes(&v));
}

/// Muestras reales de Desktop (COPIAS en D:\obi-build\xp9\samples): sin ellas la prueba se omite.
#[test]
fn real_desktop_pbix_samples_have_pages_and_visuals() {
    for (f, min_pages, min_vis) in [("BINAM_SAMPLE_B_PBIX", 1, 10), ("BINAM_SAMPLE_E_PBIX", 5, 30)] {
        let Some(src) = std::env::var_os(f).map(PathBuf::from) else { continue };
        if !src.exists() {
            eprintln!("omitida: falta {}", src.display());
            continue;
        }
        let mut parts: Vec<(String, Vec<u8>)> = binam_convert::container::read_zip(&src).unwrap().into_iter().filter(|(n, _)| n != "DataModel").collect();
        let definition: std::collections::HashMap<_, Value> = parts.iter()
            .filter(|(name, _)| name.starts_with("Report/definition/pages/") && (name.ends_with("/page.json") || name.ends_with("/visual.json")))
            .map(|(name, bytes)| (name.clone(), serde_json::from_slice(bytes).unwrap()))
            .collect();
        parts.push(("DataModelSchema".into(), binam_convert::container::utf16le(MIN_SCHEMA)));
        let t = Tmp::new("real");
        let p = t.0.join("s.pbit");
        std::fs::write(&p, binam_convert::container::zip_bytes(&parts).unwrap()).unwrap();
        let v = import(&p);
        let pages = v["project"]["report"]["pages"].as_array().unwrap();
        let vis: usize = pages.iter().map(|p| p["visuals"].as_array().unwrap().len()).sum();
        assert!(pages.len() >= min_pages && vis >= min_vis, "{f}: {} páginas, {vis} visuales", pages.len());
        eprintln!("{f}: {} páginas, {vis} visuales", pages.len());
        for page in pages {
            let id = page["pbi"]["name"].as_str().unwrap();
            let prefix = format!("Report/definition/pages/{id}");
            let source = &definition[&format!("{prefix}/page.json")];
            for (size, pbir) in [("w", "width"), ("h", "height")] {
                assert_eq!(page["size"][size].as_f64(), source[pbir].as_f64(), "{f}: {id}/{size}");
            }
            for visual in page["visuals"].as_array().unwrap() {
                let visual_id = visual["pbi"]["name"].as_str().unwrap();
                let position = &definition[&format!("{prefix}/visuals/{visual_id}/visual.json")]["position"];
                for (cell, pixel, scale) in [("x", "x", 64.0), ("y", "y", 32.0), ("w", "width", 64.0), ("h", "height", 32.0)] {
                    assert_eq!(visual[cell].as_f64().map(|n| n * scale), position[pixel].as_f64(), "{f}: {id}/{visual_id}/{cell}");
                }
            }
        }
    }
}

fn sample_report(f: &str) -> Option<Value> {
    let Some(src) = std::env::var_os(f).map(PathBuf::from) else { return None };
    if !src.exists() {
        eprintln!("omitida: falta {}", src.display());
        return None;
    }
    let mut parts: Vec<(String, Vec<u8>)> = binam_convert::container::read_zip(&src).unwrap().into_iter().filter(|(n, _)| n != "DataModel").collect();
    parts.push(("DataModelSchema".into(), binam_convert::container::utf16le(MIN_SCHEMA)));
    let t = Tmp::new(&format!("fidd_{}", f.len()));
    let p = t.0.join("s.pbit");
    std::fs::write(&p, binam_convert::container::zip_bytes(&parts).unwrap()).unwrap();
    Some(import(&p))
}

/// Tarea D (a): los visuales de muestra F no pierden campos (agregaciones implícitas incluidas) ni quedan sin tipo.
#[test]
fn medidas_dax_keeps_every_field_including_implicit_aggregations() {
    let Some(v) = sample_report("BINAM_SAMPLE_F_PBIX") else { return };
    let vis: Vec<&Value> = v["project"]["report"]["pages"].as_array().unwrap().iter().flat_map(|p| p["visuals"].as_array().unwrap()).collect();
    assert_eq!(vis.len(), 10);
    for x in &vis {
        assert!(x["type"].is_string(), "visual sin tipo (OBC201): {x}");
        let n: usize = x["fields"].as_object().unwrap().values().map(|w| w.as_array().map_or(0, Vec::len)).sum();
        assert!(n > 0, "visual sin campos: {} {}", x["id"], x["type"]);
    }
    let col = vis.iter().find(|x| x["pbi"]["visualType"] == "columnChart" || x["type"] == "column" || x["type"] == "stackcol").expect("el gráfico de columnas");
    let agg = &col["fields"]["values"][0];
    assert_eq!((agg["type"].as_str(), agg["agg"].as_str(), agg["table"].as_str(), agg["column"].as_str()), (Some("agg"), Some("COUNTA"), Some("BD"), Some("MARCA")), "{col}");
    assert!(col["pbi"]["dropped"].is_null(), "{col}");
    let codes = diag_codes(&v);
    assert!(!codes.iter().any(|(c, _)| matches!(c.as_str(), "OBC201" | "OBC204")), "{codes:?}");
}

/// Tarea D (b, c): barChart/advancedSlicer/shape/actionButton/pageNavigator se abren con su tipo de Binam Data y OBC207 solo nombra lo no aplicado.
#[test]
fn terminado_maps_close_equivalents_and_narrows_obc207() {
    let Some(v) = sample_report("BINAM_SAMPLE_E_PBIX") else { return };
    let vis: Vec<&Value> = v["project"]["report"]["pages"].as_array().unwrap().iter().flat_map(|p| p["visuals"].as_array().unwrap()).collect();
    let count = |t: &str| vis.iter().filter(|x| x["type"] == t).count();
    assert!(count("stackbar") >= 8, "barChart -> stackbar");
    assert!(count("navigator") >= 4 && count("shape") >= 1 && count("button") >= 1);
    assert!(vis.iter().filter(|x| x["pbi"]["visualType"] == "advancedSlicerVisual").all(|x| x["type"] == "slicer"));
    let codes = diag_codes(&v);
    assert!(!codes.iter().any(|(c, _)| c == "OBC201"), "{codes:?}");
    let obc207 = v["diagnostics"].as_array().unwrap().iter().filter(|d| d["code"] == "OBC207").count();
    assert!(obc207 < 22, "OBC207 sigue avisando de todo: {obc207}");
}

/// La agregación implícita importada vuelve a escribirse como `Aggregation` (ida y vuelta).
#[test]
fn imported_aggregation_is_written_back_as_pbir_aggregation() {
    let Some(v) = sample_report("BINAM_SAMPLE_F_PBIX") else { return };
    let mut diags = Vec::new();
    let files = binam_convert::report::write_report(&v["project"]["report"], "X", "X.SemanticModel", &|_m: &str| "BD".to_string(), &mut diags);
    let hit = files.iter().filter(|(n, _)| n.ends_with("visual.json")).any(|(_, b)| {
        let d: Value = serde_json::from_slice(b).unwrap();
        d["visual"]["query"]["queryState"]["Y"]["projections"].as_array().is_some_and(|a| a.iter().any(|p| p["field"]["Aggregation"]["Function"] == 5 && p["queryRef"] == "CountNonNull(BD.MARCA)"))
    });
    assert!(hit, "{:?}", diags.iter().map(|d| d.to_json()).collect::<Vec<_>>());
}

#[test]
fn legacy_base_theme_is_available_after_template_round_trip() {
    use binam_convert::{container, pbit};
    use serde_json::json;
    let tmp = Tmp::new("base_theme");
    let path = tmp.0.join("sample.pbit");
    let theme_path = "Report/StaticResources/SharedResources/BaseThemes/Example.json";
    let theme = br##"{"name":"Example","dataColors":["#118DFF","#12239E"],"visualStyles":{"page":{"*":{"background":[{"color":{"solid":{"color":"#FAFAFA"}},"transparency":14}]}}}}"##;
    let layout = json!({
        "config": json!({"themeCollection":{"baseTheme":{"name":"Example","type":2}}}).to_string(),
        "resourcePackages":[{"resourcePackage":{"type":2,"items":[{"type":202,"name":"Example","path":"BaseThemes/Example.json"}]}}],
        "sections":[{"name":"page","displayName":"Page","width":1280,"height":720,"visualContainers":[]}]
    });
    let schema = r#"{"name":"Sample","compatibilityLevel":1600,"model":{"culture":"es-ES","tables":[]}}"#;
    container::write_zip(&path, &[
        ("Version".into(), container::utf16le("1.28")),
        ("[Content_Types].xml".into(), br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#.to_vec()),
        ("DataModelSchema".into(), container::utf16le(schema)),
        ("Report/Layout".into(), container::utf16le(&layout.to_string())),
        (theme_path.into(), theme.to_vec()),
    ], false).unwrap();
    let project = import(&path)["project"].clone();
    assert_eq!(project["report"]["pbi"]["baseThemeDefaults"]["dataColors"][0], "#118DFF");
    let (_, parts) = pbit::build_parts(&project, &mut Vec::new()).unwrap();
    assert_eq!(parts.iter().find(|(n, _)| n == theme_path).unwrap().1, theme);
    let saved = tmp.0.join("saved.pbit");
    container::write_zip(&saved, &parts, false).unwrap();
    let reopened = import(&saved);
    assert_eq!(reopened["project"]["report"]["pbi"]["baseThemeDefaults"], project["report"]["pbi"]["baseThemeDefaults"]);
    assert!(reopened["project"]["report"].get("themeCustom").is_none());
}
