//! Fidelidad del INFORME al reescribir un .pbix de Desktop (tarea «informe escrito por Binam Data se ve distinto en Desktop», notes/57 + notes/58).
//! Abre el muestra A de Desktop con la API, lo guarda con `export_pbix`, relee las dos partes `Report/Layout` y compara visual a visual:
//! orden de capas (z), posiciones, grupos, tamano de pagina, pagina activa, campos, objetos de formato (fondo, transparencia, relleno),
//! imagenes (bytes y referencias) y niveles de jerarquia. Se salta si no hay muestra o `binam-data-convert`.
//! Muestra: `BINAM_SAMPLE_A_PBIX`. Salida opcional: `OBI_EXPREPORT_OUT=<ruta.pbix>`.

use binam::App;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut m = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        if name.ends_with('/') || name == "DataModel" {
            continue;
        }
        let mut b = Vec::new();
        f.read_to_end(&mut b).unwrap();
        m.insert(name, b);
    }
    m
}

fn utf16(b: &[u8]) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&u).trim_start_matches('\u{FEFF}').to_string()
}

fn layout(p: &BTreeMap<String, Vec<u8>>) -> Value {
    serde_json::from_str(&utf16(&p["Report/Layout"])).unwrap()
}

fn s(v: &Value) -> Value {
    match v.as_str() {
        Some(t) if t.starts_with('{') || t.starts_with('[') => serde_json::from_str(t).unwrap_or(Value::Null),
        _ => v.clone(),
    }
}

/// Cada visual del Layout: (nombre, contenedor, config).
fn visuals(l: &Value) -> Vec<Vec<(String, Value, Value)>> {
    l["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sec| sec["visualContainers"].as_array().into_iter().flatten().map(|vc| {
            let c = s(&vc["config"]);
            (c["name"].as_str().unwrap_or("").to_string(), vc.clone(), c)
        }).collect())
        .collect()
}

fn near(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-6,
        _ => a == b,
    }
}

/// Quita del `vcObjects` de un cuadro de texto los `title`/`border`/`background` apagados que el exportador anade (no cambian el aspecto).
fn vc_objects(c: &Value, is_text: bool) -> Value {
    let mut o = c["singleVisual"]["vcObjects"].clone();
    if is_text {
        if let Some(m) = o.as_object_mut() {
            for k in ["title", "border", "background"] {
                if m.get(k).is_some_and(|v| v == &json!([{ "properties": { "show": { "expr": { "Literal": { "Value": "false" } } } } }])) {
                    m.remove(k);
                }
            }
        }
        if o.as_object().is_some_and(|m| m.is_empty()) {
            o = Value::Null;
        }
    }
    o
}

fn refs(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if let Some(n) = m.get("ResourcePackageItem").and_then(|r| r["ItemName"].as_str()) {
                out.push(n.to_string());
            }
            m.values().for_each(|x| refs(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| refs(x, out)),
        _ => {}
    }
}

fn has_key(v: &Value, key: &str) -> bool {
    match v {
        Value::Object(m) => m.contains_key(key) || m.values().any(|x| has_key(x, key)),
        Value::Array(a) => a.iter().any(|x| has_key(x, key)),
        _ => false,
    }
}

#[test]
fn el_informe_reescrito_conserva_visuales_imagenes_capas_y_pagina() {
    let Ok(src) = std::env::var("BINAM_SAMPLE_A_PBIX") else { return };
    if !Path::new(&src).is_file() {
        eprintln!("SALTADO: sin muestra {src}");
        return;
    }
    if std::env::var_os("BINAM_CONVERT").is_none() {
        let e = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ext/dashcraft/target/release").join(if cfg!(windows) { "binam-data-convert.exe" } else { "binam-data-convert" });
        if !e.is_file() {
            eprintln!("SALTADO: define BINAM_CONVERT");
            return;
        }
        std::env::set_var("BINAM_CONVERT", e);
    }
    pq_m::allow_files(true);
    let mut app = App::new();
    app.local = true;
    let r = app.import_pbix(&src).unwrap_or_else(|e| panic!("abrir: {e:?}"));
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        app.import_pbix_checked(&src, Some(&want)).unwrap_or_else(|e| panic!("abrir confirmado: {e:?}"));
    }
    let out = std::env::var("OBI_EXPREPORT_OUT").unwrap_or_else(|_| std::env::temp_dir().join("obi_expreport.pbix").to_string_lossy().into_owned());
    let _ = std::fs::remove_file(&out);
    let w = app.export_pbix(&out, true, "").unwrap_or_else(|e| panic!("guardar: {e:?}"));
    eprintln!("guardado: {}", w["summary"]);

    let a = parts(&std::fs::read(&src).unwrap());
    let b = parts(&std::fs::read(&out).unwrap());
    assert!(a["Report/Layout"] == b["Report/Layout"], "Layout original distinto byte a byte");
    let (la, lb) = (layout(&a), layout(&b));

    // paginas: numero, orden, nombre, tamano, pagina activa
    let (sa, sb) = (la["sections"].as_array().unwrap(), lb["sections"].as_array().unwrap());
    assert_eq!(sa.len(), sb.len(), "numero de paginas");
    for (x, y) in sa.iter().zip(sb) {
        assert_eq!(x["displayName"], y["displayName"], "orden/nombre de pagina");
        assert!(near(&x["width"], &y["width"]) && near(&x["height"], &y["height"]), "tamano de pagina {}", x["displayName"]);
    }
    assert_eq!(s(&la["config"])["activeSectionIndex"].as_i64().unwrap_or(0), s(&lb["config"])["activeSectionIndex"].as_i64().unwrap_or(0), "pagina activa");

    // visuales: orden de capas, posicion, grupos, tipo, campos y formato
    let (va, vb) = (visuals(&la), visuals(&lb));
    let mut total = 0;
    let mut problems: Vec<String> = Vec::new();
    for (pi, (pa, pb)) in va.iter().zip(&vb).enumerate() {
        let order = |p: &Vec<(String, Value, Value)>| {
            let mut v: Vec<(f64, String)> = p.iter().map(|(n, vc, _)| (vc["z"].as_f64().unwrap_or(0.0), n.clone())).collect();
            v.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
            v.into_iter().map(|x| x.1).collect::<Vec<_>>()
        };
        if order(pa) != order(pb) {
            problems.push(format!("pagina {pi}: orden de capas distinto"));
        }
        for (name, vca, ca) in pa {
            total += 1;
            let Some((_, vcb, cb)) = pb.iter().find(|x| &x.0 == name) else {
                problems.push(format!("pagina {pi} {name}: visual perdido"));
                continue;
            };
            for k in ["x", "y", "z", "width", "height"] {
                if !near(&vca[k], &vcb[k]) {
                    problems.push(format!("pagina {pi} {name}: {k} {} -> {}", vca[k], vcb[k]));
                }
            }
            if ca["singleVisualGroup"].is_object() != cb["singleVisualGroup"].is_object() || ca["parentGroupName"] != cb["parentGroupName"] {
                problems.push(format!("pagina {pi} {name}: grupo distinto"));
            }
            let (sva, svb) = (&ca["singleVisual"], &cb["singleVisual"]);
            if sva["visualType"] != svb["visualType"] {
                problems.push(format!("pagina {pi} {name}: tipo {} -> {}", sva["visualType"], svb["visualType"]));
            }
            let is_text = sva["visualType"] == "textbox";
            if sva["objects"] != svb["objects"] {
                problems.push(format!("pagina {pi} {name} ({}): objects distintos", sva["visualType"]));
            }
            if vc_objects(ca, is_text) != vc_objects(cb, is_text) {
                problems.push(format!("pagina {pi} {name} ({}): vcObjects distintos", sva["visualType"]));
            }
            // Los campos del informe intacto mantienen las referencias originales.
            if let (Some(pra), Some(prb)) = (sva["projections"].as_object(), svb["projections"].as_object()) {
                for (role, la_) in pra {
                    let n_a = la_.as_array().map_or(0, Vec::len);
                    let n_b = prb.get(role).and_then(Value::as_array).map_or(0, Vec::len);
                    if n_a != n_b {
                        problems.push(format!("pagina {pi} {name}: rol {role} {n_a} -> {n_b} campos"));
                    }
                }
            }
            if has_key(&sva["prototypeQuery"], "HierarchyLevel") != has_key(&svb["prototypeQuery"], "HierarchyLevel") {
                problems.push(format!("pagina {pi} {name}: nivel de jerarquia distinto"));
            }
        }
    }
    eprintln!("visuales comparados: {total}; problemas: {}", problems.len());
    for p in &problems {
        eprintln!("  {p}");
    }
    assert!(problems.is_empty(), "{} diferencias de visuales", problems.len());

    // imagenes: cada imagen del original esta en el escrito con los mismos bytes, y toda referencia tiene archivo
    let pre = "Report/StaticResources/RegisteredResources/";
    let mut perdidas = Vec::new();
    for (n, bytes) in a.iter().filter(|(n, _)| n.starts_with(pre) && !n.ends_with(".json")) {
        match b.get(n) {
            Some(x) if x == bytes => {}
            Some(_) => perdidas.push(format!("{n}: bytes distintos")),
            None => perdidas.push(format!("{n}: falta")),
        }
    }
    assert!(perdidas.is_empty(), "imagenes: {perdidas:?}");
    let mut referenciadas = Vec::new();
    refs(&lb, &mut referenciadas);
    for sec in sb {
        for vc in sec["visualContainers"].as_array().into_iter().flatten() {
            refs(&s(&vc["config"]), &mut referenciadas);
        }
    }
    assert!(!referenciadas.is_empty(), "el informe escrito no referencia ninguna imagen");
    for n in &referenciadas {
        assert!(b.contains_key(&format!("{pre}{n}")), "referencia sin archivo: {n}");
    }
    let items: Vec<String> = lb["resourcePackages"].as_array().into_iter().flatten().flat_map(|p| p["resourcePackage"]["items"].as_array().cloned().unwrap_or_default()).filter_map(|i| i["path"].as_str().map(String::from)).collect();
    for (n, _) in a.iter().filter(|(n, _)| n.starts_with(pre) && !n.ends_with(".json")) {
        assert!(items.iter().any(|i| format!("{pre}{i}") == *n), "resourcePackages sin {n}");
    }
}
