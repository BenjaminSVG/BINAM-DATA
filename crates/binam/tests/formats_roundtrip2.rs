//! A5 (docs/PLAN-FIDELIDAD.md §3): ida y vuelta de .pbit, .pbids y temas JSON con casos de borde nuevos
//! (tildes/emoji, tablas vacías, columnas sin tipo, medidas con comentarios). Complementa `formats_edge.rs`.
//! .pbids y temas viven en `web/formats_extra.js` (se ejecutan con `node`; sin node se omiten). Necesita `binam-data-convert`.

use binam::App;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn local_app() -> App {
    if std::env::var_os("BINAM_CONVERT").is_none() {
        let e = root().join("ext/dashcraft/target/release").join(if cfg!(windows) { "binam-data-convert.exe" } else { "binam-data-convert" });
        assert!(e.is_file(), "binam-data-convert no encontrado ({}): define BINAM_CONVERT", e.display());
        std::env::set_var("BINAM_CONVERT", e);
    }
    pq_m::allow_files(true);
    let mut a = App::new();
    a.local = true;
    a
}

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn csv(app: &mut App, name: &str, body: &str) {
    let q: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
    let r = app.handle("POST", &format!("/api/import/csv?name={q}"), body.as_bytes());
    assert_eq!(r.status, 200, "csv {name}: {}", String::from_utf8_lossy(&r.body));
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("binam_rt2_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn node_ok() -> bool {
    std::process::Command::new("node").arg("-v").output().map_or(false, |o| o.status.success())
}

/// Ejecuta `js` (cuerpo de función con `XF` e `INPUT` disponibles) y devuelve su resultado JSON.
fn xf(input: &Value, js: &str) -> Value {
    use std::io::Write;
    let path = root().join("crates/binam/web/formats_extra.js").to_string_lossy().replace('\\', "/");
    let script = format!(
        "const fs=require('fs'); globalThis.window=globalThis; globalThis.tr=(k)=>k; eval(fs.readFileSync({path:?},'utf8')); const INPUT = JSON.parse(fs.readFileSync(0,'utf8')); const res=(function(){{ {js} }})(); console.log(JSON.stringify(res));"
    );
    let mut ch = std::process::Command::new("node")
        .arg("-e")
        .arg(&script)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    ch.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
    let out = ch.wait_with_output().unwrap();
    assert!(out.status.success(), "node: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("JSON de node")
}

fn model(a: &mut App) -> Value {
    call(a, "GET", "/api/model", Value::Null).1
}

// ---------------------------------------------------------------- .pbit

#[test]
fn pbit_nombres_con_tildes_y_emoji_ida_y_vuelta() {
    let d = tmp("pbit_emoji");
    let f = d.join("Año_ñandú 🚀.pbit");
    let mut a = local_app();
    csv(&mut a, "Ventas 🚀", "Categoría,Año,Importe €\nÁrbol,2024,10.5\nÑandú,2025,20\n");
    let (st, j) = call(&mut a, "POST", "/api/export_pbit", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "export_pbit: {j}");
    let mut b = local_app();
    let (st, j) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "import .pbit: {j}");
    let m = model(&mut b);
    let t = m["tables"].as_array().unwrap().iter().find(|t| t["name"] == "Ventas 🚀").unwrap_or_else(|| panic!("tabla con emoji perdida: {m}"));
    let cols: Vec<&str> = t["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(cols, ["Categoría", "Año", "Importe €"], "{t}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbit_tabla_vacia_y_columna_sin_tipo() {
    let d = tmp("pbit_vacia");
    let f = d.join("Vacias.pbit");
    let mut a = local_app();
    csv(&mut a, "SinFilas", "A,B\n");
    csv(&mut a, "SinTipo", "Id,Nada\n1,\n2,\n3,\n"); // «Nada» no tiene ningún valor: sin tipo inferible
    let (st, j) = call(&mut a, "POST", "/api/export_pbit", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let mut b = local_app();
    let (st, j) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let (_, t) = call(&mut b, "GET", "/api/table?name=SinFilas&limit=10", Value::Null);
    assert_eq!(t["columns"], json!(["A", "B"]));
    assert_eq!(t["total"], 0);
    let (_, t) = call(&mut b, "GET", "/api/table?name=SinTipo&limit=10", Value::Null);
    assert_eq!(t["columns"], json!(["Id", "Nada"]), "la columna sin tipo debe sobrevivir: {t}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbit_medida_con_comentarios_conserva_la_formula() {
    let d = tmp("pbit_comment");
    let f = d.join("Comentarios.pbit");
    let mut a = local_app();
    csv(&mut a, "T", "X\n1\n2\n3\n");
    let expr = "// total con comentario de línea\nSUM(T[X]) /* bloque ñ 🚀 */ + 0 -- otro estilo\n";
    let (st, j) = call(&mut a, "POST", "/api/measures", json!({ "name": "Total ñ", "home": "T", "expression": expr }));
    assert_eq!(st, 200, "añadir medida: {j}");
    let (st, j) = call(&mut a, "POST", "/api/export_pbit", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let mut b = local_app();
    let (st, j) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let m = model(&mut b);
    let me = m["measures"].as_array().unwrap().iter().find(|x| x["name"] == "Total ñ").unwrap_or_else(|| panic!("medida perdida: {m}"));
    let got = me["expression"].as_str().or_else(|| me["expr"].as_str()).unwrap_or("");
    assert!(got.contains("SUM(T[X])"), "fórmula alterada: {me}");
    for c in ["// total con comentario de línea", "/* bloque ñ 🚀 */", "-- otro estilo"] {
        assert!(got.contains(c), "comentario perdido «{c}»: {me}");
    }
    let (st, q) = call(&mut b, "POST", "/api/query", json!({ "measures": [{ "name": "Total ñ" }] }));
    assert_eq!(st, 200, "{q}");
    // una plantilla .pbit no lleva datos: la medida evalúa sobre tablas vacías (0), pero evalúa (comentarios no rompen el parser)
    assert_eq!(q["rows"][0][0].as_f64(), Some(0.0), "{q}");
    let _ = std::fs::remove_dir_all(d);
}

// ---------------------------------------------------------------- .pbids

#[test]
fn pbids_ida_y_vuelta_con_tildes_y_emoji() {
    if !node_ok() {
        eprintln!("SALTADO: sin node");
        return;
    }
    let rutas = ["C:\\Datos\\Año ñandú\\ventas 🚀.csv", "C:\\Datos\\Informe café.tsv", "D:\\carpeta ✓\\datos"];
    let r = xf(
        &json!(rutas),
        r##"return INPUT.map(p => {
            const isFolder = !/\.[a-z]+$/i.test(p);
            const c = { protocol: isFolder ? "folder" : "file", address: { path: p }, mode: "Import" };
            const text = XF.pbids.build(c);
            const back = XF.pbids.parse(text);
            const m = XF.pbids.toM(back.connections[0]);
            const again = m.m ? XF.pbids.fromM(m.m) : null;
            return { text, ok: back.ok, errors: back.errors, path: back.connections[0] && back.connections[0].address.path, supported: m.supported, again };
        });"##,
    );
    for (i, it) in r.as_array().unwrap().iter().enumerate() {
        assert_eq!(it["ok"], true, "{it}");
        assert_eq!(it["path"], rutas[i], "la ruta cambia en .pbids: {it}");
        assert_eq!(it["supported"], true, "{it}");
        assert_eq!(it["again"]["address"]["path"], rutas[i], "ida y vuelta pbids -> M -> pbids: {it}");
        assert!(!it["text"].as_str().unwrap().contains("password"), "nunca credenciales");
    }
}

#[test]
fn pbids_comillas_en_la_ruta_y_sql_server() {
    if !node_ok() {
        return;
    }
    let r = xf(
        &json!({}),
        r##"const p = 'C:\\Datos\\"citas" y apostrofes.csv';
        const m = XF.pbids.toM({ protocol: "file", address: { path: p } });
        const f = XF.pbids.fromM(m.m);
        const sql = XF.pbids.parse(XF.pbids.build({ protocol: "tds", address: { server: "srv-ñ\\inst", database: "BD ✓" }, mode: "DirectQuery" }));
        return { m: m.m, path: f && f.address.path, p, sqlOk: sql.ok, mode: sql.connections[0].mode, addr: sql.connections[0].address, sqlM: XF.pbids.toM(sql.connections[0]) };"##,
    );
    assert_eq!(r["path"], r["p"], "comillas dobles en la ruta: {r}");
    assert_eq!(r["sqlOk"], true, "{r}");
    assert_eq!(r["mode"], "DirectQuery");
    assert_eq!(r["addr"], json!({ "server": "srv-ñ\\inst", "database": "BD ✓" }));
    assert_eq!(r["sqlM"]["supported"], false, "SQL Server requiere red: no debe abrirse: {r}");
}

// ---------------------------------------------------------------- temas JSON

#[test]
fn tema_ida_y_vuelta_conserva_claves_nombre_y_colores() {
    if !node_ok() {
        return;
    }
    let tema = json!({
        "name": "Corporativo ñandú 🚀",
        "dataColors": ["#112233", "#AABBCC", "#FF0000", "#00FF00", "#0000FF", "#123456", "#654321"],
        "background": "#F0F3F8", "foreground": "#252423", "tableAccent": "#118DFF",
        "textClasses": { "title": { "fontSize": 20, "fontFace": "Segoe UI Semibold", "color": "#252423" } },
        "visualStyles": { "*": { "*": { "border": [{ "color": { "solid": { "color": "#CCCCCC" } } }] } } },
        "claveFutura": { "x": [1, 2, 3], "ñ": "🚀" }
    });
    let r = xf(
        &tema,
        r##"const a = XF.theme.parse(JSON.stringify(INPUT));
        const out = XF.theme.toJson(a.theme);
        const b = XF.theme.parse(JSON.stringify(out));
        return { aok: a.ok, bok: b.ok, out, out2: XF.theme.toJson(b.theme), warnA: a.warnings };"##,
    );
    assert_eq!(r["aok"], true);
    assert_eq!(r["bok"], true);
    assert_eq!(r["out"], tema, "el tema reexportado cambia: {r}");
    assert_eq!(r["out2"], tema, "segunda vuelta distinta (no idempotente): {r}");
}

#[test]
fn tema_casos_de_borde_sin_nombre_color_malo_y_bom() {
    if !node_ok() {
        return;
    }
    let r = xf(
        &json!({}),
        r##"const sinNombre = XF.theme.parse('{"dataColors":["#112233"]}');
        const malo = XF.theme.parse('{"name":"x","dataColors":["rojo","#GGGGGG"],"background":"azul"}');
        const bom = XF.theme.parse('\uFEFF{"name":"Con BOM ✓"}');
        const vacio = XF.theme.parse('{}');
        const roto = XF.theme.parse('{no');
        return { sinNombre: sinNombre.theme && sinNombre.theme.n, malo: { ok: malo.ok, w: malo.warnings.length, all: malo.theme.all.length }, bom: bom.theme && bom.theme.n, vacioOk: vacio.ok, rotoOk: roto.ok };"##,
    );
    assert_eq!(r["sinNombre"], "Personalizado");
    assert_eq!(r["malo"]["ok"], true, "{r}");
    assert!(r["malo"]["w"].as_u64().unwrap() >= 2, "debe avisar de los colores no válidos: {r}");
    assert_eq!(r["bom"], "Con BOM ✓");
    assert_eq!(r["vacioOk"], true);
    assert_eq!(r["rotoOk"], false);
}
