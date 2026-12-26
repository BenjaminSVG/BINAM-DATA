//! Los formatos del desplegable (medidas y columnas) sobreviven a Guardar como .pbix/.pbit. Necesita `BINAM_CONVERT`.

use binam::App;
use serde_json::{json, Value};

fn local_app() -> App {
    pq_m::allow_files(true);
    let mut a = App::new();
    a.local = true;
    a
}

fn call(app: &mut App, method: &str, url: &str, body: Value) -> Value {
    let r = app.handle(method, url, body.to_string().as_bytes());
    let j = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    assert_eq!(r.status, 200, "{method} {url}: {j}");
    j
}

#[test]
fn los_formatos_del_desplegable_ida_y_vuelta() {
    let mut app = local_app();
    let csv = "Año,Importe,Costo\n2024,100.5,62\n2025,200.25,123\n";
    let r = app.handle("POST", "/api/import/csv?name=V&culture=en-US", csv.as_bytes());
    assert_eq!(r.status, 200);
    for (name, dax) in [("Margen %", "DIVIDE(SUM(V[Importe]) - SUM(V[Costo]), SUM(V[Importe]))"), ("Ent", "SUM(V[Costo])"), ("Dec", "SUM(V[Importe])"), ("Mon", "SUM(V[Importe])"), ("Pedidos", "COUNTROWS(V)"), ("Año máx", "MAX(V[Año])"), ("Libre", "SUM(V[Importe])")] {
        call(&mut app, "POST", "/api/measures", json!({ "name": name, "home": "V", "expression": dax }));
    }
    let fmts = [("Margen %", json!({"t":"pct","d":1})), ("Ent", json!({"t":"int","d":2})), ("Dec", json!({"t":"dec","d":3})), ("Mon", json!({"t":"cur","d":2}))];
    let mut meta = json!({ "measures": {}, "cols": { "V[Importe]": { "fmt": {"t":"cur","d":0} }, "V[Costo]": { "fmt": {"t":"pct","d":2} } } });
    for (n, f) in &fmts {
        meta["measures"][n] = json!({ "fmt": f });
    }
    // como la interfaz: se conserva el resto de `meta` (tipos de columna)
    let mut all = call(&mut app, "GET", "/api/project", Value::Null)["meta"].clone();
    for kind in ["measures", "cols"] {
        for (k, v) in meta[kind].as_object().unwrap() {
            all[kind][k]["fmt"] = v["fmt"].clone();
        }
    }
    call(&mut app, "PUT", "/api/meta", all);

    let dir = std::env::temp_dir().join(format!("binam_fmt_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for ext in ["pbix", "pbit"] {
        let path = dir.join(format!("a.{ext}")).to_string_lossy().into_owned();
        let mut back = local_app();
        if ext == "pbix" {
            app.export_pbix(&path, true, "").unwrap();
            back.import_pbix(&path).unwrap();
        } else {
            app.export_pbit(&path, true, "").unwrap();
            call(&mut back, "POST", "/api/import_pbip", json!({ "path": path }));
        }
        let got = call(&mut back, "GET", "/api/project", Value::Null)["meta"].clone();
        for (n, f) in &fmts {
            let g = &got["measures"][n]["fmt"];
            assert_eq!((&g["t"], &g["d"]), (&f["t"], &f["d"]), "{ext} {n}: {g}");
        }
        for (n, f) in meta["cols"].as_object().unwrap() {
            let g = &got["cols"][n]["fmt"];
            assert_eq!((&g["t"], &g["d"]), (&f["fmt"]["t"], &f["fmt"]["d"]), "{ext} {n}: {g}");
        }
        assert!(got["measures"]["Margen %"]["fmt"]["s"].as_str().unwrap().contains("0.0%"), "{ext}");
        if ext == "pbix" {
            // recuentos y enteros sin formato siguen siendo enteros (si no, salen como «2.024,00»)
            for n in ["Pedidos", "Año máx"] {
                assert_eq!(got["measures"][n]["nativeDataType"], 6, "{n}");
            }
            assert_eq!(got["measures"]["Libre"]["nativeDataType"], 8);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nota 88, G1: guardar, abrir, cambiar, guardar y reabrir conserva `OpenBI.Schema` y no reinserta las anotaciones propias.
#[test]
fn doble_guardado_de_un_pbix_propio_conserva_el_esquema() {
    let mut app = local_app();
    let r = app.handle("POST", "/api/import/csv?name=V&culture=en-US", b"Importe\n1\n2\n");
    assert_eq!(r.status, 200);
    call(&mut app, "POST", "/api/measures", json!({ "name": "Uno", "home": "V", "expression": "SUM(V[Importe])" }));
    let dir = std::env::temp_dir().join(format!("binam_doble_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
    app.export_pbix(&file("a.pbix"), true, "").unwrap();
    let mut second;
    for (from, to, measure) in [("a.pbix", "b.pbix", "Dos"), ("b.pbix", "c.pbix", "Tres")] {
        second = local_app();
        let opened = second.import_pbix(&file(from)).unwrap().to_string();
        assert!(!opened.contains("con otra aplicación"), "{from}: {opened}");
        let meta = call(&mut second, "GET", "/api/project", Value::Null)["meta"].clone();
        assert!(!meta["nativeAnnotations"].to_string().contains("OpenBI."), "{from}: {}", meta["nativeAnnotations"]);
        // un proyecto guardado con el filtro roto lleva una huella antigua dentro
        second.meta["nativeAnnotations"] = json!([[1, "", "", "OpenBI.Fingerprint", "antigua"]]);
        call(&mut second, "POST", "/api/measures", json!({ "name": measure, "home": "V", "expression": "1" }));
        second.export_pbix(&file(to), true, "").unwrap();
    }
    second = local_app();
    let opened = second.import_pbix(&file("c.pbix")).unwrap().to_string();
    assert!(!opened.contains("con otra aplicación"), "{opened}");
    let model = call(&mut second, "GET", "/api/model", Value::Null).to_string();
    for name in ["Uno", "Dos", "Tres"] {
        assert!(model.contains(name), "falta {name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
