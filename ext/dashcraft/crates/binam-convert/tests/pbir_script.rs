#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Visuales de script de Python (`pythonVisual`) y R (`scriptVisual`) en PBIR, medidos en Desktop 2.160 (notes/47-script-visual-pbir.md):
//! el script viaja en `objects.script[0].properties.source` (literal entre comillas simples, comillas simples duplicadas) y `provider`.
//! La prueba con el proyecto medido (`D:/obi-build/m7/Proy`) se salta si no está en esta máquina.
use binam_convert::report::{script_quote, script_unquote};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str]) -> (i32, Value) {
    let o = Command::new(env!("CARGO_BIN_EXE_binam-data-convert")).args(args).output().unwrap();
    (o.status.code().unwrap(), serde_json::from_slice(&o.stdout).unwrap_or(Value::Null))
}
fn tmp(n: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("obscr_{n}_{}", std::process::id()));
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
fn find_visual(root: &Path, id: &str) -> Value {
    let mut v = vec![];
    visual_files(root, &mut v);
    v.into_iter().map(|p| serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).unwrap()).find(|j| j["name"] == id).expect("visual exported")
}
fn project_file(project: &Value, dir: &Path) -> PathBuf {
    let pj = dir.join("p.json");
    std::fs::write(&pj, serde_json::to_vec(project).unwrap()).unwrap();
    pj
}
fn pbip_in(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "pbip")).expect("a .pbip in the export")
}
fn visual<'a>(p: &'a Value, id: &str) -> &'a Value {
    p["report"]["pages"].as_array().unwrap().iter().flat_map(|pg| pg["visuals"].as_array().unwrap().iter()).find(|v| v["id"] == id).unwrap_or_else(|| panic!("visual {id} not imported"))
}

/// Textos difíciles: LF, tabuladores, comillas simples y dobles, barras invertidas, unicode, comilla simple al principio y al final.
const HARD: &[&str] = &[
    "",
    "plot(1)",
    "# Pegue o escriba aquí el código de script:\nimport matplotlib.pyplot as plt\nplt.plot(dataset[\"a\"], dataset[\"b\"])\nplt.show()",
    "s = 'it' \"a\\tb\"\n\tx = '''triple'''\n",
    "'inicio' y fin'",
    "ruta = \"D:\\Binam Data\\\\y\"  # \\n literal, no salto\nprint('ñ 日本 😀 \u{e9}')",
    "''",
    "a\n\n\nb\t \n",
];

#[test]
fn quote_round_trips_the_hard_texts() {
    for t in HARD {
        let q = script_quote(t);
        assert!(q.starts_with('\'') && q.ends_with('\''), "{q}");
        assert_eq!(script_unquote(&q).as_deref(), Some(*t), "{t:?}");
    }
    // medido en Desktop: `s = 'it' "a\tb"` se guarda con las comillas simples duplicadas
    assert_eq!(script_quote("s = 'it'"), "'s = ''it'''");
    assert_eq!(script_unquote("'x'").as_deref(), Some("x"));
    assert!(script_unquote("x").is_none() && script_unquote("'").is_none() && script_unquote("").is_none());
}

#[test]
fn crlf_is_normalized_to_lf_only_on_export() {
    assert_eq!(script_quote("a\r\nb\r\n"), "'a\nb\n'");
    assert_eq!(script_unquote("'a\nb'").as_deref(), Some("a\nb"));
}

fn acme_project() -> Option<Value> {
    let acme = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/examples/acme-outfitters/AcmeOutfitters.pbip");
    let (c, j) = run(&["import-model", acme.to_str().unwrap()]);
    if c != 0 {
        eprintln!("skipped: no Acme fixture");
        return None;
    }
    Some(j["project"].clone())
}

fn add_script_visuals(p: &mut Value, scripts: [&str; 2]) {
    let vs = p["report"]["pages"][0]["visuals"].as_array_mut().unwrap();
    let f = json!({ "values": [{ "table": "Orders", "column": "Quantity" }, { "table": "Orders", "column": "Discount" }] });
    vs.push(json!({ "id": "pyv", "type": "pyvis", "x": 1.0, "y": 1.0, "w": 6.0, "h": 8.0, "fields": f, "format": {}, "filters": [], "interactions": {}, "script": scripts[0] }));
    vs.push(json!({ "id": "rv", "type": "rvis", "x": 8.0, "y": 1.0, "w": 0.0, "h": 0.0, "fields": f, "format": {}, "filters": [], "interactions": {}, "script": scripts[1] }));
}

#[test]
fn script_visuals_round_trip_through_pbip_and_pbit() {
    let Some(mut p) = acme_project() else { return };
    let py = HARD[3];
    let r = HARD[5];
    add_script_visuals(&mut p, [py, r]);
    let t = tmp("rt");
    let pj = project_file(&p, &t);

    // ---- .pbip
    let out = t.join("out");
    let (c, e) = run(&["export-pbip", pj.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    let fp = find_visual(&out, "pyv");
    assert_eq!(fp["visual"]["visualType"], "pythonVisual");
    assert!(fp["$schema"].as_str().unwrap().contains("/2.15.0/"));
    let sp = &fp["visual"]["objects"]["script"][0]["properties"];
    assert_eq!(sp["provider"]["expr"]["Literal"]["Value"], "'Python'");
    assert_eq!(sp["source"]["expr"]["Literal"]["Value"], script_quote(py));
    let projs = fp["visual"]["query"]["queryState"]["Values"]["projections"].as_array().unwrap();
    assert_eq!(projs.len(), 2);
    assert_eq!(projs[0]["queryRef"], "Orders.Quantity");
    assert_eq!(projs[0]["nativeQueryRef"], "Quantity");
    assert!(projs[0]["field"]["Column"].is_object() && projs[0]["field"].get("Aggregation").is_none());
    let filters = fp["filterConfig"]["filters"].as_array().unwrap();
    assert_eq!(filters.len(), 2);
    assert!(filters.iter().all(|f| f["type"] == "Advanced" && f["name"].as_str().unwrap().len() == 20));
    assert_eq!((fp["position"]["width"].as_f64(), fp["position"]["height"].as_f64()), (Some(384.0), Some(256.0)));
    // sin tamaño: 280 x 280 y proveedor R en un scriptVisual
    let fr = find_visual(&out, "rv");
    assert_eq!(fr["visual"]["visualType"], "scriptVisual");
    assert_eq!(fr["visual"]["objects"]["script"][0]["properties"]["provider"]["expr"]["Literal"]["Value"], "'R'");
    assert_eq!((fr["position"]["width"].as_f64(), fr["position"]["height"].as_f64()), (Some(280.0), Some(280.0)));
    assert!(fr["visual"].get("drillFilterOtherVisuals").is_none());

    let (c, back) = run(&["import-model", pbip_in(&out).to_str().unwrap()]);
    assert_eq!(c, 0, "{back}");
    let bp = &back["project"];
    for (id, ty, text) in [("pyv", "pyvis", py), ("rv", "rvis", r)] {
        let v = visual(bp, id);
        assert_eq!(v["type"], ty);
        assert_eq!(v["script"], text, "{id}");
        let cols: Vec<String> = v["fields"].as_object().unwrap().values().flat_map(|w| w.as_array().unwrap().iter()).map(|i| format!("{}.{}", i["table"], i["column"])).collect();
        assert_eq!(cols, [r#""Orders"."Quantity""#, r#""Orders"."Discount""#], "{id}");
    }

    // ---- .pbit (formato Layout heredado: el objeto script viaja en bruto)
    let pbit = t.join("x.pbit");
    let (c, e) = run(&["export-pbit", pj.to_str().unwrap(), pbit.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    let (c, back) = run(&["import-model", pbit.to_str().unwrap()]);
    assert_eq!(c, 0, "{back}");
    for (id, ty, text) in [("pyv", "pyvis", py), ("rv", "rvis", r)] {
        let v = visual(&back["project"], id);
        assert_eq!(v["type"], ty, "{id} en .pbit");
        assert_eq!(v["script"], text, "{id} en .pbit");
    }
    let _ = std::fs::remove_dir_all(&t);
}

#[test]
fn edited_script_replaces_the_imported_one_and_crlf_goes_out_as_lf() {
    let Some(mut p) = acme_project() else { return };
    add_script_visuals(&mut p, ["a", "b"]);
    let t = tmp("ed");
    let out = t.join("out");
    let (c, _) = run(&["export-pbip", project_file(&p, &t).to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c, 0);
    let (_, back) = run(&["import-model", pbip_in(&out).to_str().unwrap()]);
    let mut p2 = back["project"].clone();
    for v in p2["report"]["pages"][0]["visuals"].as_array_mut().unwrap() {
        if v["id"] == "pyv" {
            v["script"] = json!("x = 'q'\r\nprint(x)\r\n");
        }
    }
    let out2 = t.join("out2");
    let (c, e) = run(&["export-pbip", project_file(&p2, &t).to_str().unwrap(), out2.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    let f = find_visual(&out2, "pyv");
    assert_eq!(f["visual"]["objects"]["script"][0]["properties"]["source"]["expr"]["Literal"]["Value"], "'x = ''q''\nprint(x)\n'");
    // el filtro Advanced que ya había no se duplica
    assert_eq!(f["filterConfig"]["filters"].as_array().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&t);
}

#[test]
fn desktop_measured_project_round_trips() {
    let pbip = Path::new("D:/obi-build/m7/Proy/base.pbip");
    if !pbip.exists() {
        eprintln!("skipped: no Desktop-saved m7 project here");
        return;
    }
    let rd = |id: &str| -> Value { serde_json::from_slice(&std::fs::read(format!("D:/obi-build/m7/Proy/base.Report/definition/pages/p1/visuals/{id}/visual.json")).unwrap()).unwrap() };
    let (py_id, r_id) = ("6f52ab8653d9ab52f6fd", "a16d6b73f374bb55f8cb");
    let (c, j) = run(&["import-model", pbip.to_str().unwrap()]);
    assert_eq!(c, 0, "{j}");
    let p = &j["project"];
    for (id, ty) in [(py_id, "pyvis"), (r_id, "rvis")] {
        let raw = rd(id);
        let lit = raw["visual"]["objects"]["script"][0]["properties"]["source"]["expr"]["Literal"]["Value"].as_str().unwrap();
        let v = visual(p, id);
        assert_eq!(v["type"], ty);
        assert_eq!(v["script"].as_str().unwrap(), script_unquote(lit).unwrap(), "{id}");
        assert!(v["script"].as_str().unwrap().starts_with("# El código siguiente"), "preámbulo comentado incluido");
        assert!(!v["script"].as_str().unwrap().contains('\r'));
    }
    assert!(visual(p, py_id)["script"].as_str().unwrap().contains("plt.plot(dataset[\"a\"], dataset[\"b\"])"));
    assert!(visual(p, r_id)["script"].as_str().unwrap().contains("title(\"m7\")"));
    // exportar de nuevo: objects.script, proyecciones y filtros salen como Desktop los guardó
    let t = tmp("m7");
    let out = t.join("out");
    let (c, e) = run(&["export-pbip", project_file(p, &t).to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(c, 0, "{e}");
    for id in [py_id, r_id] {
        let (raw, got) = (rd(id), find_visual(&out, id));
        assert_eq!(got["visual"]["visualType"], raw["visual"]["visualType"]);
        assert_eq!(got["visual"]["objects"], raw["visual"]["objects"], "{id}");
        assert_eq!(got["visual"]["query"], raw["visual"]["query"], "{id}");
        assert_eq!(got["filterConfig"], raw["filterConfig"], "{id}");
        assert_eq!(got["position"], raw["position"], "{id}");
    }
    let _ = std::fs::remove_dir_all(&t);
}
