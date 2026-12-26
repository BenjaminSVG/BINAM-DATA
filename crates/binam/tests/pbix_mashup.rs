//! R74: los `.pbix` anteriores al modelo V3 guardan Power Query solo en `DataMashup`. Actualizar no puede borrar datos.
//! La parte con muestras lee copias de `BINAM_LEGACY_PBIX_DIR` (por omision `D:\obi-build\opus-r74\samples`); sin ellas se salta y lo dice.

use binam::App;
use serde_json::{json, Value};

fn model(a: &mut App, method: &str, url: &str, body: &str) -> Value {
    let r = a.handle(method, url, body.as_bytes());
    assert_eq!(r.status, 200, "{method} {url}: {}", String::from_utf8_lossy(&r.body));
    serde_json::from_slice(&r.body).unwrap()
}

fn shape(m: &Value) -> Vec<(String, u64, usize)> {
    let mut v: Vec<_> = m["tables"].as_array().unwrap().iter().map(|t| (t["name"].as_str().unwrap().to_string(), t["rows"].as_u64().unwrap(), t["columns"].as_array().unwrap().len())).collect();
    v.sort();
    v
}

fn project(m: Option<&str>) -> App {
    let mut a = App::new();
    let queries = m.map_or(json!([]), |m| json!([{ "name": "Metrics", "m": m }]));
    a.open_project(&json!({
        "name": "p", "relationships": [], "measures": {}, "queries": queries,
        "tables": { "Metrics": { "columns": [{ "name": "Qty", "values": [1, 2, 3] }] } },
        "load": { "Metrics": { "status": "ok", "rows": 3 } }
    })).unwrap();
    a
}

#[test]
fn actualizar_no_sustituye_datos_por_una_consulta_vacia_o_ausente() {
    for (case, m) in [
        ("sin columnas", Some("let\n    Source = #table({}, {})\nin\n    Source")),
        ("relleno con tipos", Some("let\n    Source = #table(type table [#\"Qty\" = number], {})\nin\n    Source")),
        ("ausente", None),
    ] {
        let mut a = project(m);
        let before = shape(&model(&mut a, "GET", "/api/model", ""));
        assert_eq!(before, [("Metrics".to_string(), 3, 1)], "{case}");
        let after = model(&mut a, "POST", "/api/refresh", "");
        assert_eq!(shape(&after), before, "{case}: Actualizar borro datos");
        let w = after["refreshWarnings"].to_string();
        assert!(w.contains("Metrics") && w.contains("se conservan"), "{case}: sin aviso ({w})");
    }
    // sin columnas aunque no sea el relleno: error de esa tabla, datos intactos
    let mut a = project(Some("let x = #table({}, {}) in x"));
    let after = model(&mut a, "POST", "/api/refresh", "");
    assert_eq!(shape(&after), [("Metrics".to_string(), 3, 1)]);
    assert_eq!(after["load"]["Metrics"]["status"], "error");
}

#[test]
fn actualizar_si_acepta_cero_filas_de_una_consulta_real() {
    let mut a = project(Some("let t = #table({\"Qty\"}, {{1}, {2}}), f = Table.SelectRows(t, each [Qty] > 9) in f"));
    let after = model(&mut a, "POST", "/api/refresh", "");
    assert_eq!(shape(&after), [("Metrics".to_string(), 0, 1)]);
    assert!(after["refreshWarnings"].is_null());
}

fn open(p: &str) -> App {
    let mut a = App::new();
    a.local = true;
    let r = a.import_pbix(p).unwrap_or_else(|e| panic!("{p}: {e:?}"));
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect();
        a.import_pbix_checked(p, Some(&want)).unwrap_or_else(|e| panic!("{p}: {e:?}"));
    }
    // Actualizar pide permiso para leer archivos externos (R64)
    let wanted: Value = model(&mut a, "GET", "/api/trust", "");
    if wanted["external_paths"].as_array().is_some_and(|x| !x.is_empty()) {
        model(&mut a, "POST", "/api/trust", &json!({ "confirm_paths": wanted["external_paths"] }).to_string());
    }
    a
}

#[test]
fn pbix_heredados_conservan_sus_consultas_al_abrir_guardar_y_actualizar() {
    let dir = std::env::var("BINAM_LEGACY_PBIX_DIR").unwrap_or_else(|_| r"D:\obi-build\opus-r74\samples".into());
    let exe = std::env::var_os("BINAM_CONVERT").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ext/dashcraft/target/release/binam-data-convert.exe"));
    let samples: Vec<(&str, usize)> = vec![
        ("old-Supplier-Quality-Analysis-Sample-PBIX", 8), ("old-Customer-Profitability-Sample-PBIX", 9),
        ("old-Human-Resources-Sample-PBIX", 9), ("old-Procurement-Analysis-Sample-PBIX", 8), ("old-Sales-and-Marketing-Sample-PBIX", 6),
        ("old-schema17-DataTable", 2), ("directquery-parameters", 7),
    ];
    if !exe.is_file() || !std::path::Path::new(&dir).is_dir() {
        eprintln!("SALTADO: faltan muestras en {dir} u BINAM_CONVERT");
        return;
    }
    std::env::set_var("BINAM_CONVERT", &exe);
    pq_m::allow_files(true);
    let out = std::env::temp_dir().join(format!("binam_mashup_{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let sample_path = |name: &str| {
        let path = std::path::Path::new(name);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::path::Path::new(&dir).join(format!("{name}.pbix"))
        }
    };
    let sample_g = std::env::var("BINAM_SAMPLE_G_PBIX").ok();
    let sample_g = sample_g.as_deref().map(|path| (path, 5));
    let present: Vec<_> = samples.into_iter().chain(sample_g).filter(|(name, _)| {
        let there = sample_path(name).is_file();
        if !there {
            eprintln!("SALTADO: {name}");
        }
        there
    }).collect();
    let check = |name: &str, n: usize| {
        let t0 = std::time::Instant::now();
        let p = sample_path(name);
        let mut a = open(&p.to_string_lossy());
        let q = a.queries.clone();
        assert_eq!(q.len(), n, "{name}: {:?}", q.iter().map(|x| &x.0).collect::<Vec<_>>());
        assert!(q.iter().all(|(_, m)| !m.contains("#table({}, {})")), "{name}");
        let saved = out.join(p.file_name().unwrap());
        // el escritor no escribe KPI: el guardado se detiene (R103); se descartan a proposito para comprobar las consultas
        if let Err((st, e)) = a.export_pbix(&saved.to_string_lossy(), true, "") {
            assert!(st == 422 && e.contains("KPI"), "{name}: {st} {e}");
            a.meta["lost"] = json!([]);
            a.meta["kpiStatus"] = json!({});
            a.export_pbix(&saved.to_string_lossy(), true, "").unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
        let sorted = |mut v: Vec<(String, String)>| { v.iter_mut().for_each(|x| x.1 = x.1.replace("\r\n", "\n")); v.sort(); v };
        assert_eq!(sorted(open(&saved.to_string_lossy()).queries), sorted(q.clone()), "{name}: guardar cambio las consultas");
        // plantilla: el M viaja en el modelo
        let pbit = out.join(p.file_stem().unwrap()).with_extension("pbit");
        let r = a.handle("POST", "/api/export_pbit", json!({ "path": pbit.to_string_lossy(), "replace": true }).to_string().as_bytes());
        assert_eq!(r.status, 200, "{name}: {}", String::from_utf8_lossy(&r.body));
        let schema = pbi_formats::pbix_write::schema_of_pbit(&std::fs::read(&pbit).unwrap()).unwrap();
        assert!(!schema.contains("#table({}, {})"), "{name}");
        let sj: Value = serde_json::from_str(&schema).unwrap();
        let in_model = sj["model"]["tables"].as_array().unwrap().iter().filter(|t| t["partitions"][0]["source"]["type"] == "m").count() + sj["model"]["expressions"].as_array().map_or(0, Vec::len);
        assert_eq!(in_model, n, "{name}: consultas en la plantilla");
        // los origenes no existen en este equipo: cada tabla falla o se carga, pero ninguna pierde sus datos
        let before = shape(&model(&mut a, "GET", "/api/model", ""));
        let after = model(&mut a, "POST", "/api/refresh", "");
        assert_eq!(shape(&after), before, "{name}: Actualizar cambio los datos");
        eprintln!("{name}: {n} consultas, {:?}", t0.elapsed());
    };
    // dos mitades en paralelo: las muestras son independientes
    std::thread::scope(|s| {
        for k in 0..2 {
            let (present, check) = (&present, &check);
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, move || present.iter().skip(k).step_by(2).for_each(|(name, n)| check(name, *n))).unwrap();
        }
    });
    let _ = std::fs::remove_dir_all(&out);
}
