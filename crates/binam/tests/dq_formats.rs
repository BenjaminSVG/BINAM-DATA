//! DirectQuery nivel 1 (docs/DIRECTQUERY.md, tarea T1): el modo de almacenamiento hace ida y vuelta
//! en TMDL/BIM/.pbip/.pbit y en el `.pbix` propio (anotacion `OpenBI.Schema`), sin consultar la fuente.
//! Necesita el ejecutable real `binam-data-convert`: definir `BINAM_CONVERT` (si no, las pruebas imprimen SKIP).

use binam::App;
use serde_json::{json, Value};
use std::path::PathBuf;

fn exe() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("BINAM_CONVERT")?);
    p.is_file().then_some(p)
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

const DQ_M: &str = "let\n    Source = Sql.Database(\"servidor-ejemplo\", \"ventas\"),\n    dbo = Source{[Schema=\"dbo\",Item=\"Pedidos\"]}[Data]\nin\n    dbo";
const TWIN_M: &str = "let\n    Source = #table({\"A\"}, {{\"x\"}, {\"y\"}})\nin\n    Source";
const IMP_M: &str = "let\n    Source = #table({\"N\"}, {{1}, {2}, {3}})\nin\n    Source";

fn table_tmdl(name: &str, cols: &[(&str, &str)], mode: &str, m: &str) -> String {
    let mut s = format!("table {name}\n");
    for (c, dt) in cols {
        s.push_str(&format!("\n\tcolumn {c}\n\t\tdataType: {dt}\n\t\tsummarizeBy: none\n\t\tsourceColumn: {c}\n"));
    }
    s.push_str(&format!("\n\tpartition {name} = m\n\t\tmode: {mode}\n\t\tsource =\n\t\t\t\t{}\n", m.lines().map(|l| format!("\t\t\t\t{l}")).collect::<Vec<_>>().join("\n")));
    s
}

/// PBIP minimo con tres tablas: DirectQuery (SQL Server), Dual (se trata como importada) e Importar.
fn dq_pbip(tag: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("binam_dq_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    let sm = dst.join("DQRT.SemanticModel/definition");
    std::fs::create_dir_all(sm.join("tables")).unwrap();
    std::fs::create_dir_all(&sm).unwrap();
    std::fs::write(dst.join("DQRT.pbip"), "{\n  \"version\": \"1.0\",\n  \"artifacts\": [],\n  \"settings\": {}\n}\n").unwrap();
    std::fs::write(sm.join("database.tmdl"), "database\n\tcompatibilityLevel: 1601\n").unwrap();
    std::fs::write(sm.join("model.tmdl"), "model Model\n\tculture: en-US\n\tdefaultPowerBIDataSourceVersion: powerBI_V3\n\nref table Ventas\nref table Gemela\nref table Base\n").unwrap();
    std::fs::write(sm.join("tables/Ventas.tmdl"), table_tmdl("Ventas", &[("Id", "int64"), ("Importe", "double")], "directQuery", DQ_M)).unwrap();
    std::fs::write(sm.join("tables/Gemela.tmdl"), table_tmdl("Gemela", &[("A", "string")], "dual", TWIN_M)).unwrap();
    std::fs::write(sm.join("tables/Base.tmdl"), table_tmdl("Base", &[("N", "int64")], "import", IMP_M)).unwrap();
    std::fs::write(dst.join("DQRT.SemanticModel/definition.pbism"), "{\n  \"version\": \"4.2\",\n  \"settings\": {}\n}\n").unwrap();
    dst.join("DQRT.pbip")
}

fn assert_dq_state(app: &mut App, r: &Value, ctx: &str) {
    let load = &r["load"];
    assert_eq!(load["Ventas"]["status"], "directquery", "{ctx}: {load}");
    assert!(load["Ventas"]["message"].as_str().unwrap_or("").contains("DirectQuery"), "{ctx}: {load}");
    assert_eq!(load["Gemela"]["status"], "ok", "{ctx}: dual se trata como importada: {load}");
    assert_eq!(load["Gemela"]["rows"], 2, "{ctx}: {load}");
    assert_eq!(load["Base"]["status"], "ok", "{ctx}: {load}");
    let w: Vec<&str> = r["warnings"].as_array().map_or(vec![], |a| a.iter().filter_map(|x| x.as_str()).collect());
    assert!(w.iter().any(|x| x.contains("Ventas") && x.contains("DirectQuery")), "{ctx}: aviso visible: {w:?}");
    // meta.storage: contrato T1
    let (_, proj) = call(app, "GET", "/api/project", json!(null));
    let st = &proj["meta"]["storage"];
    assert_eq!(st["Ventas"]["mode"], "directQuery", "{ctx}: {st}");
    assert!(st["Ventas"]["source"].as_str().unwrap_or("").contains("Sql.Database"), "{ctx}: {st}");
    assert_eq!(st["Gemela"]["mode"], "dual", "{ctx}: {st}");
    assert!(st.get("Base").is_none(), "{ctx}: las importadas no llevan storage: {st}");
}

#[test]
fn pbip_directquery_state_and_contract() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let pbip = dq_pbip("a");
    let mut app = local_app();
    let (st, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert_dq_state(&mut app, &r, "pbip");
    // la tabla DirectQuery no se consulta al abrir (sin red): sigue vacia y su M no se ejecuta
    let tab = app.model.tables.iter().find(|t| t.name == "Ventas").expect("tabla Ventas");
    assert_eq!(tab.rows(), 0);
    // OBC103 no aplica a SQL Server DirectQuery; un directQuery sin SQL reconocible se marca OBC108
    let codes: Vec<&str> = r["diagnostics"].as_array().map_or(vec![], |a| a.iter().filter_map(|d| d["code"].as_str()).collect());
    assert!(!codes.contains(&"OBC103"), "{codes:?}");
}

#[test]
fn directquery_mode_survives_bim_and_pbip_roundtrip() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let pbip = dq_pbip("b");
    let mut app = local_app();
    let (st, _) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200);

    // BIM: el mode viaja en la particion del modelo
    let (st, r) = call(&mut app, "POST", "/api/export_model", json!({ "kind": "bim" }));
    assert_eq!(st, 200, "{r}");
    let text = r["files"][0]["text"].as_str().unwrap();
    let bim: Value = serde_json::from_str(text).unwrap();
    let ventas = bim["model"]["tables"].as_array().unwrap().iter().find(|t| t["name"] == "Ventas").unwrap();
    assert_eq!(ventas["partitions"][0]["mode"], "directQuery", "{ventas}");
    let gemela = bim["model"]["tables"].as_array().unwrap().iter().find(|t| t["name"] == "Gemela").unwrap();
    assert_eq!(gemela["partitions"][0]["mode"], "dual", "{gemela}");
    let base = bim["model"]["tables"].as_array().unwrap().iter().find(|t| t["name"] == "Base").unwrap();
    assert!(base["partitions"][0]["mode"].is_null() || base["partitions"][0]["mode"] == "import" || base["partitions"][0]["mode"] == "default", "{base}");

    // reimportar el .bim: mismo estado y contrato
    let tmp = std::env::temp_dir().join(format!("binam_dq_bim_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let bim_path = tmp.join("model.bim");
    std::fs::write(&bim_path, text).unwrap();
    let mut app2 = local_app();
    let (st, r2) = call(&mut app2, "POST", "/api/import_pbip", json!({ "path": bim_path.to_string_lossy() }));
    assert_eq!(st, 200, "{r2}");
    assert_dq_state(&mut app2, &r2, "bim");

    // TMDL exportado: `mode: 'directQuery'` en el fichero de la tabla
    let (st, r) = call(&mut app, "POST", "/api/export_model", json!({ "kind": "tmdl", "dir": tmp.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    let tmdl_dir = PathBuf::from(r["dir"].as_str().unwrap());
    let vt = std::fs::read_to_string(tmdl_dir.join("tables/Ventas.tmdl")).unwrap();
    assert!(vt.contains("directQuery"), "{vt}");
    let gt = std::fs::read_to_string(tmdl_dir.join("tables/Gemela.tmdl")).unwrap();
    assert!(gt.contains("dual"), "{gt}");
    // y la carpeta TMDL reabre igual
    let mut app3 = local_app();
    let (st, r3) = call(&mut app3, "POST", "/api/import_pbip", json!({ "path": tmdl_dir.to_string_lossy() }));
    assert_eq!(st, 200, "{r3}");
    assert_eq!(r3["load"]["Ventas"]["status"], "directquery", "{r3}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn directquery_mode_survives_pbip_export_roundtrip() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let pbip = dq_pbip("c");
    let mut app = local_app();
    let (st, _) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200);
    let out = std::env::temp_dir().join(format!("binam_dq_exp_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let (st, r) = call(&mut app, "POST", "/api/export_pbip", json!({ "dir": out.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    let exported = PathBuf::from(r["pbip"].as_str().unwrap());
    let tmdl = std::fs::read_to_string(exported.parent().unwrap().join("DQRT.SemanticModel/definition/tables/Ventas.tmdl")).unwrap();
    assert!(tmdl.contains("directQuery"), "{tmdl}");
    let mut app2 = local_app();
    let (st, r2) = call(&mut app2, "POST", "/api/import_pbip", json!({ "path": exported.to_string_lossy() }));
    assert_eq!(st, 200, "{r2}");
    assert_dq_state(&mut app2, &r2, "pbip-export");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn directquery_mode_survives_pbit_roundtrip() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let pbip = dq_pbip("d");
    let mut app = local_app();
    let (st, _) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200);
    let pbit = std::env::temp_dir().join(format!("binam_dq_{}.pbit", std::process::id()));
    let _ = std::fs::remove_file(&pbit);
    let (st, r) = call(&mut app, "POST", "/api/export_pbit", json!({ "path": pbit.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    let mut app2 = local_app();
    let (st, r2) = call(&mut app2, "POST", "/api/import_pbip", json!({ "path": pbit.to_string_lossy() }));
    assert_eq!(st, 200, "{r2}");
    assert_dq_state(&mut app2, &r2, "pbit");
    let _ = std::fs::remove_file(&pbit);
}

#[test]
fn directquery_mode_survives_pbix_roundtrip() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let pbip = dq_pbip("e");
    let mut app = local_app();
    let (st, _) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200);
    let pbix = std::env::temp_dir().join(format!("binam_dq_{}.pbix", std::process::id()));
    let _ = std::fs::remove_file(&pbix);
    let (st, r) = call(&mut app, "POST", "/api/export_pbix", json!({ "path": pbix.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    let mut app2 = local_app();
    let (st, r2) = call(&mut app2, "POST", "/api/import_pbip", json!({ "path": pbix.to_string_lossy() }));
    assert_eq!(st, 200, "{r2}");
    assert_dq_state(&mut app2, &r2, "pbix");
    // la tabla DirectQuery se guardo sin filas en el DataModel
    let tab = app2.model.tables.iter().find(|t| t.name == "Ventas").expect("tabla Ventas");
    assert_eq!(tab.rows(), 0);
    let _ = std::fs::remove_file(&pbix);
}

#[test]
fn directquery_without_sql_source_is_marked() {
    let e = need_exe!();
    std::env::set_var("BINAM_CONVERT", &e);
    let dst = std::env::temp_dir().join(format!("binam_dq_raro_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    let sm = dst.join("Raro.SemanticModel/definition");
    std::fs::create_dir_all(sm.join("tables")).unwrap();
    std::fs::write(dst.join("Raro.pbip"), "{\n  \"version\": \"1.0\",\n  \"artifacts\": [],\n  \"settings\": {}\n}\n").unwrap();
    std::fs::write(sm.join("database.tmdl"), "database\n\tcompatibilityLevel: 1601\n").unwrap();
    std::fs::write(sm.join("model.tmdl"), "model Model\n\tculture: en-US\n\nref table Rara\n").unwrap();
    std::fs::write(sm.join("tables/Rara.tmdl"), table_tmdl("Rara", &[("A", "string")], "directQuery", TWIN_M)).unwrap();
    std::fs::write(dst.join("Raro.SemanticModel/definition.pbism"), "{\n  \"version\": \"4.2\",\n  \"settings\": {}\n}\n").unwrap();
    let mut app = local_app();
    let (st, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": dst.join("Raro.pbip").to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["load"]["Rara"]["status"], "directquery", "{r}");
    let codes: Vec<&str> = r["diagnostics"].as_array().map_or(vec![], |a| a.iter().filter_map(|d| d["code"].as_str()).collect());
    assert!(codes.contains(&"OBC108"), "{codes:?}");
    assert!(!codes.contains(&"OBC103"), "{codes:?}");
    let _ = std::fs::remove_dir_all(&dst);
}
