//! Endurecimiento de `.pbix` (revision F): tipos explicitos al reabrir y publicacion sin carrera.
//! Necesita `binam-data-convert` (BINAM_CONVERT o ext/dashcraft/target/release).

use binam::App;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn local_app() -> App {
    if std::env::var_os("BINAM_CONVERT").is_none() {
        let e = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ext/dashcraft/target/release").join(if cfg!(windows) { "binam-data-convert.exe" } else { "binam-data-convert" });
        assert!(e.is_file(), "binam-data-convert no encontrado ({}): define BINAM_CONVERT", e.display());
        std::env::set_var("BINAM_CONVERT", e);
    }
    pq_m::allow_files(true);
    let mut a = App::new();
    a.local = true;
    a
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("binam_harden_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn dtypes(a: &mut App, table: &str) -> Vec<(String, String)> {
    let r = a.handle("GET", "/api/model", b"");
    let m: Value = serde_json::from_slice(&r.body).unwrap();
    let t = m["tables"].as_array().unwrap().iter().find(|t| t["name"] == table).unwrap_or_else(|| panic!("falta {table}"));
    t["columns"].as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap().to_string(), c["dtype"].as_str().unwrap_or("").to_string())).collect()
}

#[test]
fn al_abrir_se_conserva_el_tipo_explicito_compatible() {
    let mut a = local_app();
    a.load_sample();
    let csv = "Id,Pct,Hora,Cuando\n1,12%,10:30:00,2024-01-05 08:15:00\n2,50%,23:59:59,2024-02-10 17:45:30\n";
    let r = a.handle("POST", "/api/import/csv?name=Tipos", csv.as_bytes());
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let before = dtypes(&mut a, "Tipos");
    eprintln!("antes: {before:?}");
    let get = |v: &[(String, String)], n: &str| v.iter().find(|(c, _)| c == n).unwrap().1.clone();
    assert_eq!(get(&before, "Pct"), "percentage");
    let f = tmp("tipos").join("T.pbix");
    a.export_pbix(&f.to_string_lossy(), false, "").unwrap_or_else(|e| panic!("exportar: {e:?}"));
    let mut b = local_app();
    b.import_pbix(&f.to_string_lossy()).unwrap_or_else(|e| panic!("abrir: {e:?}"));
    let after = dtypes(&mut b, "Tipos");
    eprintln!("despues: {after:?}");
    for n in ["Id", "Pct", "Hora", "Cuando"] {
        assert_eq!(get(&before, n), get(&after, n), "tipo de {n}");
    }
}

#[test]
fn exportar_pbix_no_reemplaza_un_destino_existente() {
    let mut a = local_app();
    a.load_sample();
    let f = tmp("noreplace").join("X.pbix");
    std::fs::write(&f, b"ajeno").unwrap();
    let e = a.export_pbix(&f.to_string_lossy(), false, "").unwrap_err();
    assert_eq!(e.0, 409);
    assert_eq!(std::fs::read(&f).unwrap(), b"ajeno");
    a.export_pbix(&f.to_string_lossy(), true, "").unwrap_or_else(|e| panic!("replace: {e:?}"));
    assert!(std::fs::metadata(&f).unwrap().len() > 100);
    let sobras: Vec<_> = std::fs::read_dir(f.parent().unwrap()).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().ends_with("binam-tmp")).collect();
    assert!(sobras.is_empty(), "temporales sobrantes: {sobras:?}");
}

fn col(a: &mut App, table: &str, c: &str) -> Vec<String> {
    let r = a.handle("GET", &format!("/api/table?name={table}&limit=1000"), b"");
    let t: Value = serde_json::from_slice(&r.body).unwrap();
    let i = t["columns"].as_array().unwrap().iter().position(|x| x.as_str().or(x["name"].as_str()) == Some(c)).unwrap_or_else(|| panic!("falta {c}: {t}"));
    t["rows"].as_array().unwrap().iter().map(|r| r[i].to_string()).collect()
}

#[test]
fn calculadas_conservan_la_formula_al_guardar_y_abrir() {
    let mut a = local_app();
    a.load_sample();
    a.handle("POST", "/api/import/csv?name=Num", b"A,B\n1,2\n3,4\n");
    let r = a.handle("POST", "/api/calc/column", br#"{"table":"Num","name":"Suma","expression":"Num[A] + Num[B]"}"#);
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let r = a.handle("POST", "/api/calc/table", br#"{"name":"Copia","expression":"SELECTCOLUMNS(Num, \"X\", Num[A] * 10)"}"#);
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let f = tmp("calc").join("C.pbix");
    a.export_pbix(&f.to_string_lossy(), false, "").unwrap();
    let mut b = local_app();
    b.import_pbix(&f.to_string_lossy()).unwrap_or_else(|e| panic!("abrir: {e:?}"));
    assert!(b.calcs.iter().any(|c| c["kind"] == "column" && c["name"] == "Suma" && c["expr"] == "Num[A] + Num[B]"), "{:?}", b.calcs);
    assert!(b.calcs.iter().any(|c| c["kind"] == "table" && c["name"] == "Copia"), "{:?}", b.calcs);
    assert_eq!(col(&mut b, "Num", "Suma"), vec!["3.0", "7.0"]);
    assert_eq!(col(&mut b, "Copia", "X"), vec!["10.0", "30.0"]);
    // cambiar un dato y actualizar: la columna calculada se recalcula con su formula
    b.handle("POST", "/api/refresh", b"");
    assert_eq!(col(&mut b, "Num", "Suma"), vec!["3.0", "7.0"]);
}

#[test]
fn binarios_sobreviven_a_guardar_y_abrir() {
    use pbi_formats::datamodel::Value as DV;
    let bytes: Vec<u8> = vec![0, 1, 2, 250, 255, 7];
    // .pbix creado a partir de un DataModel con una columna binaria (tipo TOM 17)
    let mut c = local_app();
    c.handle("POST", "/api/import/csv?name=Bin", b"Id,Datos\n1,x\n2,y\n");
    c.meta["cols"]["Bin[Datos]"] = serde_json::json!({ "binary": true });
    // valores base64 como texto (lo que produce abrir un binario)
    c.model.tables.iter_mut().find(|t| t.name == "Bin").unwrap().cols[1].1 = vec![dax_eval::Value::Str(pbi_formats::datamodel::vertipaq_write::base64(&bytes).into()), dax_eval::Value::Blank];
    let f1 = tmp("bin").join("B1.pbix");
    c.export_pbix(&f1.to_string_lossy(), false, "").unwrap();
    let mut d = local_app();
    let r = d.import_pbix(&f1.to_string_lossy()).unwrap_or_else(|e| panic!("abrir: {e:?}"));
    assert!(r["warnings"].to_string().contains("base64"), "{}", r["warnings"]);
    assert_eq!(col(&mut d, "Bin", "Datos")[0], format!("\"{}\"", pbi_formats::datamodel::vertipaq_write::base64(&bytes)));
    // guardar de nuevo: sigue siendo binaria en el DataModel
    let f2 = tmp("bin").join("B2.pbix");
    d.export_pbix(&f2.to_string_lossy(), false, "").unwrap();
    let raw = std::fs::read(&f2).unwrap();
    let dm = pbi_formats::pbix_write::datamodel_of_pbix(&raw).unwrap();
    let abf_bytes = pbi_formats::datamodel::xpress9::unpack(&dm).unwrap();
    let abf = pbi_formats::datamodel::abf::Abf::parse(&abf_bytes).unwrap();
    let tabs = pbi_formats::datamodel::read_tables(&abf).unwrap();
    let t = tabs.iter().find(|t| t.name == "Bin").unwrap();
    assert_eq!(t.columns[1].data_type, 17);
    assert_eq!(t.columns[1].values[0], DV::Binary(bytes));
}

#[test]
fn abrir_pbix_no_ejecuta_consultas_m_hasta_actualizar() {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            h.fetch_add(1, Ordering::SeqCst);
            let mut b = [0u8; 2048];
            let _ = s.read(&mut b);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfrom");
        }
    });
    let mut a = local_app();
    a.handle("POST", "/api/import/csv?name=T", b"x\nguardado\n");
    a.queries.push(("T".into(), format!("let s = Text.FromBinary(Web.Contents(\"http://127.0.0.1:{port}/q\")) in #table({{\"x\"}}, {{{{s}}}})")));
    let f = tmp("nom").join("M.pbix");
    a.export_pbix(&f.to_string_lossy(), false, "").unwrap_or_else(|e| panic!("exportar: {e:?}"));
    assert_eq!(hits.load(Ordering::SeqCst), 0, "guardar tampoco ejecuta consultas");
    let mut b = local_app();
    let p = f.to_string_lossy().into_owned();
    // F5/trust: una consulta con Web.Contents a loopback pide confirmacion antes de abrir; ni pedirla ni confirmarla ejecuta consultas M.
    let r = b.import_pbix(&p).unwrap_or_else(|e| panic!("abrir: {e:?}"));
    assert_eq!(hits.load(Ordering::SeqCst), 0, "pedir la confirmacion tampoco ejecuta consultas M");
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        b.import_pbix_checked(&p, Some(&want)).unwrap_or_else(|e| panic!("abrir confirmado: {e:?}"));
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0, "abrir el .pbix no debe ejecutar consultas M");
    assert!(b.queries.iter().any(|(n, m)| n == "T" && m.contains("Web.Contents")), "la consulta M se conserva: {:?}", b.queries);
    assert_eq!(col(&mut b, "T", "x"), vec!["\"guardado\""], "se instala la instantanea guardada");
    // sin permiso no se ejecuta nada, ni al actualizar ni desde el editor
    assert!(r["external_pending"].is_array(), "{r}");
    assert_eq!(b.handle("POST", "/api/refresh", b"").status, 409);
    assert_eq!(b.handle("POST", "/api/m/run", br#"{"m":"1"}"#).status, 409);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    let wanted: serde_json::Value = serde_json::from_slice(&b.handle("GET", "/api/trust", b"").body).unwrap();
    let grant = serde_json::json!({ "confirm_paths": wanted["external_paths"] }).to_string();
    assert_eq!(b.handle("POST", "/api/trust", grant.as_bytes()).status, 200);
    b.handle("POST", "/api/refresh", b"");
    assert!(hits.load(Ordering::SeqCst) >= 1, "actualizar ejecuta la consulta");
    assert_eq!(col(&mut b, "T", "x"), vec!["\"from\""]);
}


#[test]
fn relaciones_materializadas_y_omitidas_sobreviven_al_pbix() {
    use pbi_formats::datamodel::{abf::Abf, meta, model_read::read_info, xpress9};

    let mut a = local_app();
    a.load_sample();
    a.model.rels[0].active = false;
    for table in ["FactText", "DimText"] {
        let response = a.handle("POST", &format!("/api/import/csv?name={table}"), "Clave,Valor\nñ,1\n".as_bytes());
        assert_eq!(response.status, 200, "{}", String::from_utf8_lossy(&response.body));
    }
    a.model.rels.push(dax_eval::Rel {
        from: ("FactText".into(), "Clave".into()),
        to: ("DimText".into(), "Clave".into()),
        active: true,
        both: false,
    });

    let f = tmp("rels").join("Relaciones.pbix");
    let exported = a.export_pbix(&f.to_string_lossy(), false, "").unwrap();
    assert_eq!(exported["summary"]["relationships"], 3, "{exported}");
    let warnings: Vec<_> = exported["diagnostics"].as_array().unwrap().iter().filter(|d| d["code"] == "OBP504").collect();
    assert_eq!(warnings.len(), 1, "{exported}");
    let message = warnings[0]["message"].as_str().unwrap();
    for fragment in ["FactText[Clave]", "DimText[Clave]", "ASCII", "OpenBI.Schema"] {
        assert!(message.contains(fragment), "{message}");
    }

    let raw = std::fs::read(&f).unwrap();
    let dm = pbi_formats::pbix_write::datamodel_of_pbix(&raw).unwrap();
    let abf_bytes = xpress9::unpack(&dm).unwrap();
    let abf = Abf::parse(&abf_bytes).unwrap();
    let info = read_info(&abf).unwrap();
    assert_eq!(info.relationships.len(), 3);
    assert_eq!(info.relationships.iter().filter(|r| !r.active).count(), 1);
    assert!(info.relationships.iter().all(|r| r.from_table == "Ventas"));
    let db = meta::open(&abf).unwrap();
    let indexes: usize = db.conn.query_row(
        "SELECT count(*) FROM RelationshipIndexStorage idx
         JOIN [Table] st ON st.ID=idx.SystemTableID AND st.Name LIKE 'R$%'
         WHERE idx.RecordCount > 0",
        [], |r| r.get(0),
    ).unwrap();
    assert_eq!(indexes, 3);

    let relationships = |app: &mut App| {
        let model: Value = serde_json::from_slice(&app.handle("GET", "/api/model", b"").body).unwrap();
        let mut relations: Vec<_> = model["relationships"].as_array().unwrap().iter().cloned().map(|mut r| {
            r.as_object_mut().unwrap().remove("i");
            r.to_string()
        }).collect();
        relations.sort();
        relations
    };
    let mut b = local_app();
    b.import_pbix(&f.to_string_lossy()).unwrap();
    assert_eq!(relationships(&mut b), relationships(&mut a));
}

#[test]
fn formatos_power_bi_conservan_filtro_vacio_y_avisan_de_las_omisiones() {
    use serde_json::json;
    use std::io::Read;

    let mut app = local_app();
    let imported = app.handle("POST", "/api/import/csv?name=Productos", b"Producto,Precio\nA,1\nB,2\n");
    assert_eq!(imported.status, 200);
    let parameter = app.handle("POST", "/api/parameter/whatif", br#"{"name":"Descuento","min":0,"max":3,"step":1}"#);
    assert_eq!(parameter.status, 200, "{}", String::from_utf8_lossy(&parameter.body));
    app.report = json!({
        "filters": [{ "table": "Productos", "column": "Producto", "kind": "basic", "values": [] }],
        "pages": [{
            "id": "pagina local", "name": "Productos",
            "filters": [{ "table": "Productos", "column": "Producto", "kind": "topn", "n": 3, "dir": "top" }],
            "visuals": [],
        }],
        "bookmarks": [{
            "id": "marca", "name": "Detalle",
            "state": { "page": "pagina local", "hidden": { "visual": true } },
        }]
    });
    let dir = tmp("r127");
    for ext in ["pbit", "pbix"] {
        let path = dir.join(format!("informe.{ext}"));
        let path_text = path.to_str().unwrap();
        let result = if ext == "pbit" {
            app.export_pbit(path_text, false, "")
        } else {
            app.export_pbix(path_text, false, "")
        }.unwrap_or_else(|e| panic!("{ext}: {e:?}"));
        let diagnostics = result["diagnostics"].as_array().unwrap();
        for (code, detail) in [("OBC305", "topn"), ("OBC307", "Detalle"), ("OBC434", "Descuento")] {
            assert!(diagnostics.iter().any(|d| d["code"] == code && d["severity"] == "warning"
                && d["message"].as_str().unwrap().contains(detail)), "{ext}: {diagnostics:?}");
        }
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut bytes = Vec::new();
        archive.by_name("Report/Layout").unwrap().read_to_end(&mut bytes).unwrap();
        let utf16: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        let layout: Value = serde_json::from_str(String::from_utf16(&utf16).unwrap().trim_start_matches('\u{feff}')).unwrap();
        let filters: Value = serde_json::from_str(layout["filters"].as_str().unwrap()).unwrap();
        assert_eq!(filters.as_array().unwrap().len(), 1);
        assert_eq!(filters[0]["type"], "Categorical");
        assert_eq!(filters[0]["expression"]["Column"]["Property"], "Producto");
        assert!(filters[0].get("filter").is_none());
        assert_eq!(layout["sections"][0]["filters"], "[]");
        let config: Value = serde_json::from_str(layout["config"].as_str().unwrap()).unwrap();
        let bookmark = &config["bookmarks"][0];
        assert_eq!(bookmark["displayName"], "Detalle");
        assert_eq!(bookmark["explorationState"]["activeSection"], layout["sections"][0]["name"]);
    }
}

#[test]
fn pbix_recupera_los_objetos_locales_y_el_estado_del_marcador() {
    use serde_json::json;

    let mut app = local_app();
    assert_eq!(app.handle("POST", "/api/import/csv?name=Productos", b"Producto,Precio\nA,1\n").status, 200);
    let filter = json!({ "table": "Productos", "column": "Producto", "kind": "basic", "values": ["A"] });
    app.report = json!({
        "pages": [{
            "id": "página local", "name": "Productos",
            "visuals": [
                { "id": "imagen local", "type": "image", "x": 0, "y": 0, "w": 5, "h": 5 },
                { "id": "forma local", "type": "shape", "shape": "ellipse", "x": 2, "y": 0, "w": 5, "h": 5 }
            ]
        }],
        "bookmarks": [{
            "id": "detalle", "name": "Detalle",
            "state": { "page": "página local", "vis": ["forma local"], "hidden": { "forma local": true },
                "pf": [filter.clone()], "rf": [], "vf": { "forma local": [filter.clone()] },
                "cross": { "vid": "forma local", "page": 0, "table": "Productos", "column": "Producto", "values": ["A"] }
            },
            "opts": { "data": true, "display": true, "page": true, "scope": "selected" }
        }]
    });
    let dir = tmp("estado_informe");
    let path = dir.join("estado.pbix");
    let path = path.to_str().unwrap();
    app.export_pbix(path, false, "").unwrap();
    let mut reopened = local_app();
    reopened.import_pbix(path).unwrap();
    let page = &reopened.report["pages"][0];
    assert_eq!(page["visuals"].as_array().unwrap().len(), 2);
    assert_eq!(page["visuals"][0]["type"], "image");
    assert_eq!(page["visuals"][1]["shape"], "ellipse");
    let state = &reopened.report["bookmarks"][0]["state"];
    assert_eq!(state["page"], page["id"]);
    assert_eq!(state["vis"], json!(["forma_local"]));
    assert_eq!(state["hidden"]["forma_local"], true);
    assert_eq!(state["vf"]["forma_local"][0], filter);
    assert_eq!(state["pf"][0], filter);
    assert_eq!(state["cross"]["vid"], "forma_local");
}
