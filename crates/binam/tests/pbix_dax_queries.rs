//! R81: las consultas DAX son del documento: sobreviven a .binam y a .pbix (nuevas, editadas o leídas de Desktop).
//! La parte con muestra A lee una copia de `BINAM_SAMPLE_A_PBIX`; sin ella se salta y lo dice.

use binam::App;
use serde_json::{json, Value};

fn call(a: &mut App, method: &str, url: &str, body: Value) -> Value {
    let r = a.handle(method, url, body.to_string().as_bytes());
    assert_eq!(r.status, 200, "{method} {url}: {}", String::from_utf8_lossy(&r.body));
    serde_json::from_slice(&r.body).unwrap()
}

#[test]
fn el_proyecto_guarda_las_consultas_dax_y_otro_documento_no_las_hereda() {
    let q = json!({ "tabs": [{ "name": "Query 1", "text": "EVALUATE {1}" }, { "name": "Consulta 1", "text": "" }], "cur": 1 });
    let mut a = App::new();
    a.load_sample();
    call(&mut a, "PUT", "/api/dax/queries", q.clone());
    let doc = call(&mut a, "GET", "/api/project", json!({}));
    let mut b = App::new();
    b.open_project(&doc).unwrap();
    assert_eq!(call(&mut b, "GET", "/api/dax/queries", json!({})), q);
    b.load_sample();
    assert!(call(&mut b, "GET", "/api/dax/queries", json!({})).is_null());
}

fn converter() -> bool {
    let exe = std::env::var_os("BINAM_CONVERT").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ext/dashcraft/target/release/binam-data-convert.exe"));
    if exe.is_file() {
        std::env::set_var("BINAM_CONVERT", exe);
        return true;
    }
    eprintln!("SALTADO: falta binam-data-convert");
    false
}

fn open(p: &str) -> App {
    let mut a = App::new();
    a.local = true;
    let r = a.import_pbix(p).unwrap_or_else(|e| panic!("{p}: {e:?}"));
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect();
        a.import_pbix_checked(p, Some(&want)).unwrap();
    }
    a
}

#[test]
fn el_pbix_guarda_las_consultas_dax() {
    if !converter() {
        return;
    }
    pq_m::allow_files(true);
    let out = std::env::temp_dir().join(format!("binam_daxq_{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let f = out.join("a.pbix").to_string_lossy().into_owned();
    let mut a = App::new();
    a.local = true;
    a.load_sample();
    let q = json!({ "tabs": [{ "name": "Mi consulta", "text": "EVALUATE {1}" }], "cur": 0 });
    call(&mut a, "PUT", "/api/dax/queries", q.clone());
    a.export_pbix(&f, true, "").unwrap();
    assert_eq!(open(&f).dax_queries, q);

    let Some(hosp) = std::env::var_os("BINAM_SAMPLE_A_PBIX").map(std::path::PathBuf::from) else { return };
    if !hosp.is_file() {
        eprintln!("SALTADO: muestra A.pbix");
        return;
    }
    let mut h = open(&hosp.to_string_lossy());
    let names: Vec<_> = h.dax_queries["tabs"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Query 1", "Query 2", "Query 3", "Query 4", "Query 5"]);
    assert_eq!(h.dax_queries["cur"], 4);
    if let Ok(marker) = std::env::var("BINAM_SAMPLE_A_QUERY_MARKER") {
        assert!(h.dax_queries["tabs"][4]["text"].as_str().unwrap().contains(marker.as_str()));
    }
    let part = |p: &std::path::Path, n: &str| pbi_formats::pbix_write::preservation_parts(&std::fs::read(p).unwrap()).unwrap().0.into_iter().find(|(x, _)| x == n).map(|(_, b)| b);
    // sin cambios: los mismos bytes; con un cambio: se guarda el nuevo texto y el resto sigue igual
    h.export_pbix(&f, true, "").unwrap();
    for n in ["DAXQueries/Query%205.dax", "DAXQueries/.pbi/daxQueries.json", "DiagramLayout"] {
        assert!(part(&hosp, n) == part(std::path::Path::new(&f), n), "{n}");
    }
    let mut q = h.dax_queries.clone();
    q["tabs"][0]["text"] = json!("EVALUATE DimDate");
    call(&mut h, "PUT", "/api/dax/queries", q.clone());
    h.export_pbix(&f, true, "").unwrap();
    assert!(part(&hosp, "DiagramLayout") == part(std::path::Path::new(&f), "DiagramLayout"), "editar una consulta DAX no descarta el diagrama");
    assert_eq!(open(&f).dax_queries, q);
    let _ = std::fs::remove_dir_all(&out);
}
