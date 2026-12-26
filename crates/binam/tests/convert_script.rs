//! El script de los visuales de Python y R viaja en .pbip y .pbit (medido en Desktop 2.160, notes/47): se guarda un informe con un
//! visual de cada lenguaje, se exporta, se vuelve a abrir y el script y los campos salen idénticos. Abrir NO ejecuta el visual.
//! Necesita `BINAM_CONVERT` (ruta de binam-data-convert.exe); sin él cada prueba imprime SKIP y pasa (como convert_load).

use binam::App;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn exe() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("BINAM_CONVERT")?);
    p.is_file().then_some(p)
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

/// Campos de un visual como lista ordenada de textos (las columnas y las medidas pueden cambiar de pozo, no de identidad).
fn field_ids(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = v["fields"].as_object().unwrap().values().flat_map(|w| w.as_array().unwrap().iter()).map(|i| i.to_string()).collect();
    out.sort();
    out
}

fn visual<'a>(rep: &'a Value, id: &str) -> &'a Value {
    rep["pages"].as_array().unwrap().iter().flat_map(|p| p["visuals"].as_array().unwrap().iter()).find(|v| v["id"] == id).unwrap_or_else(|| panic!("falta el visual {id}"))
}

#[test]
fn python_and_r_scripts_survive_pbip_and_pbit() {
    let Some(e) = exe() else {
        eprintln!("SKIP: define BINAM_CONVERT con la ruta de binam-data-convert(.exe) para ejecutar esta prueba");
        return;
    };
    std::env::set_var("BINAM_CONVERT", &e);
    let tmp = std::env::temp_dir().join(format!("binam_cscript_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // Si el visual se ejecutara al abrir, estos scripts dejarían rastro en estos ficheros.
    let (mark_py, mark_r) = (tmp.join("ejecutado_py.txt"), tmp.join("ejecutado_r.txt"));
    let py = format!(
        "# Pegue o escriba aquí el código de script:\nimport matplotlib.pyplot as plt\nopen(r'{}', 'w').write('x')\ns = 'it' \"a\\tb\"\n\tplt.plot(dataset[\"Categoria\"])\nprint('ñ 日本')\n",
        mark_py.display()
    );
    let r = format!("writeLines(\"x\", '{}')\nplot(dataset$Categoria)\ntitle(\"it's \\\\ ñ\")\n", mark_r.to_string_lossy().replace('\\', "/"));

    let mut app = local_app();
    app.load_sample();
    let fields = json!({ "groups": [{ "table": "Productos", "column": "Categoria" }], "series": [], "values": [{ "type": "measure", "name": "Ventas" }] });
    let report = json!({ "title": "Scripts", "pages": [{ "id": "p1", "name": "Pagina 1", "visuals": [
        { "id": "vpy", "type": "pyvis", "x": 0, "y": 0, "w": 6, "h": 8, "fields": fields, "format": {}, "filters": [], "interactions": {}, "script": py },
        { "id": "vr", "type": "rvis", "x": 7, "y": 0, "w": 6, "h": 8, "fields": fields, "format": {}, "filters": [], "interactions": {}, "script": r },
    ] }] });
    assert_eq!(call(&mut app, "PUT", "/api/report", report).0, 200);
    let (_, saved) = call(&mut app, "GET", "/api/report", Value::Null);
    let (want_py, want_r) = (field_ids(visual(&saved, "vpy")), field_ids(visual(&saved, "vr")));

    let check = |tag: &str, reopened: &Value| {
        for (id, ty, text, want) in [("vpy", "pyvis", &py, &want_py), ("vr", "rvis", &r, &want_r)] {
            let v = visual(reopened, id);
            assert_eq!(v["type"], ty, "{tag} {id}");
            assert_eq!(v["script"].as_str(), Some(text.as_str()), "{tag} {id}: el script debe ser idéntico");
            assert_eq!(&field_ids(v), want, "{tag} {id}: campos");
        }
        assert!(!mark_py.exists() && !mark_r.exists(), "{tag}: abrir el informe no debe ejecutar el visual");
    };

    // ---- .pbip
    let out = tmp.join("pbip");
    let (st, j) = call(&mut app, "POST", "/api/export_pbip", json!({ "dir": out.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let pbip = PathBuf::from(j["pbip"].as_str().unwrap());
    let mut a2 = local_app();
    let (st, j) = call(&mut a2, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let (_, rep) = call(&mut a2, "GET", "/api/report", Value::Null);
    check(".pbip", &rep);

    // ---- .pbit
    let pbit = tmp.join("plantilla.pbit");
    let (st, j) = call(&mut app, "POST", "/api/export_pbit", json!({ "path": pbit.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let mut a3 = local_app();
    let (st, j) = call(&mut a3, "POST", "/api/import_pbip", json!({ "path": pbit.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let (_, rep) = call(&mut a3, "GET", "/api/report", Value::Null);
    check(".pbit", &rep);

    // lo escrito en el .pbip es lo medido en Desktop: pythonVisual / scriptVisual, rol Values, provider literal
    let mut files = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.file_name().is_some_and(|n| n == "visual.json") {
                out.push(p);
            }
        }
    }
    walk(&out, &mut files);
    let docs: Vec<Value> = files.iter().map(|p| serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()).collect();
    let find = |t: &str| docs.iter().find(|d| d["visual"]["visualType"] == t).unwrap_or_else(|| panic!("falta {t}"));
    assert_eq!(find("pythonVisual")["visual"]["objects"]["script"][0]["properties"]["provider"]["expr"]["Literal"]["Value"], "'Python'");
    assert_eq!(find("scriptVisual")["visual"]["objects"]["script"][0]["properties"]["provider"]["expr"]["Literal"]["Value"], "'R'");
    assert!(find("pythonVisual")["visual"]["query"]["queryState"]["Values"]["projections"].is_array());
    let _ = std::fs::remove_dir_all(&tmp);
}
