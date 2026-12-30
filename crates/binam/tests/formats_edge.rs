//! Pruebas de casos de borde de formatos (fase F1 de docs/PLAN-PARIDAD.md) contra la API local.
//! Cubre: .pbix, .pbit/.pbip/.tmdl/.bim, .pbids y CSV/xlsx/Parquet.
//! Solo lectura sobre el repositorio: todo se escribe en carpetas temporales.

use binam::App;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fx(p: &str) -> String {
    root().join("oracle/formats_fixtures").join(p).to_string_lossy().replace('\\', "/")
}

fn need_convert() {
    if std::env::var_os("BINAM_CONVERT").is_none() {
        let e = root().join("ext/dashcraft/target/release").join(if cfg!(windows) {
            "binam-data-convert.exe"
        } else {
            "binam-data-convert"
        });
        assert!(e.is_file(), "binam-data-convert no encontrado ({}): compilalo o define BINAM_CONVERT", e.display());
        std::env::set_var("BINAM_CONVERT", e);
    }
}

fn local_app() -> App {
    need_convert();
    pq_m::allow_files(true);
    let mut a = App::new();
    a.local = true;
    a
}

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn call_raw(app: &mut App, method: &str, url: &str, body: &[u8]) -> (u16, Value) {
    let r = app.handle(method, url, body);
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("binam_edge_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn walk(d: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            if e.path().is_dir() {
                v.extend(walk(&e.path()));
            } else {
                v.push(e.path());
            }
        }
    }
    v
}

// Pequeño escritor ZIP sin compresión (método 0 / Stored) para construir .xlsx sintéticos en memoria.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let nm = name.as_bytes();
        let crc = crc32(data);
        let off = out.len() as u32;
        let len = data.len() as u32;
        // Local file header
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method 0 (stored)
        out.extend_from_slice(&0u16.to_le_bytes()); // mtime
        out.extend_from_slice(&0u16.to_le_bytes()); // mdate
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(nm.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(nm);
        out.extend_from_slice(data);
        // Central directory header
        cd.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes()); // version made by
        cd.extend_from_slice(&20u16.to_le_bytes()); // version needed
        cd.extend_from_slice(&0u16.to_le_bytes()); // flags
        cd.extend_from_slice(&0u16.to_le_bytes()); // method 0
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&(nm.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(nm);
    }
    let cd_off = out.len() as u32;
    let cd_len = cd.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&cd);
    // EOCD
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn make_minimal_xlsx(sheet_xml: &[u8], bom_parts: bool) -> Vec<u8> {
    let bom = b"\xEF\xBB\xBF";
    let ct_raw = br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
    let rels_raw = br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    let wb_raw = br#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Hoja1" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let wbrels_raw = br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;

    let wrap = |b: &[u8]| -> Vec<u8> {
        if bom_parts {
            [bom, b].concat()
        } else {
            b.to_vec()
        }
    };
    let ct = wrap(ct_raw);
    let rels = wrap(rels_raw);
    let wb = wrap(wb_raw);
    let wbrels = wrap(wbrels_raw);
    let sh = wrap(sheet_xml);
    build_stored_zip(&[
        ("[Content_Types].xml", &ct),
        ("_rels/.rels", &rels),
        ("xl/workbook.xml", &wb),
        ("xl/_rels/workbook.xml.rels", &wbrels),
        ("xl/worksheets/sheet1.xml", &sh),
    ])
}

// ============================================================================
// 1. Casos de borde .pbix
// ============================================================================

#[test]
fn pbix_archivo_vacio() {
    let d = tmp("pbix_empty");
    let f = d.join("vacio.pbix");
    std::fs::write(&f, b"").unwrap();
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 422, "archivo .pbix vacío debe devolver 422: {j}");
    assert!(!j["error"].as_str().unwrap_or("").is_empty());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbix_truncado_a_la_mitad() {
    let d = tmp("pbix_trunc");
    let full = d.join("completo.pbix");
    let mut a = local_app();
    a.load_sample();
    let (st, j) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": full.to_string_lossy() }));
    assert_eq!(st, 200, "{j}");
    let bytes = std::fs::read(&full).unwrap();
    assert!(bytes.len() > 200);
    let trunc = d.join("truncado.pbix");
    std::fs::write(&trunc, &bytes[..bytes.len() / 2]).unwrap();
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": trunc.to_string_lossy() }));
    assert_eq!(st2, 422, "pbix truncado a la mitad debe devolver 422: {j2}");
    assert!(!j2["error"].as_str().unwrap_or("").is_empty());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbix_nombre_con_acentos_y_espacios() {
    let d = tmp("pbix_accents");
    let f = d.join("Informe áéíóú ñ prueba.pbix");
    let mut a = local_app();
    a.load_sample();
    let (st, j) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "exportar con acentos y espacios: {j}");
    assert!(f.is_file(), "el archivo debe existir en disco");
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st2, 200, "reimportar con acentos y espacios: {j2}");
    assert_eq!(j2["name"], "Informe áéíóú ñ prueba");
    let (_, ma) = call(&mut a, "GET", "/api/model", Value::Null);
    let (_, mb) = call(&mut b, "GET", "/api/model", Value::Null);
    assert_eq!(ma["tables"].as_array().unwrap().len(), mb["tables"].as_array().unwrap().len());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbix_ruta_larga_windows() {
    let d = tmp("pbix_long");
    let seg = "subcarpeta_larga_0123456789abcdef";
    let mut deep = d.clone();
    while deep.to_string_lossy().len() < 265 {
        deep = deep.join(seg);
    }
    let long_file = deep.join("Informe_largo.pbix");
    assert!(long_file.to_string_lossy().len() > 260, "la ruta debe superar 260 chars");
    // Intentar crear el directorio padre con prefijo extendido si hace falta, pero pasar la ruta larga normal a la API
    let create_res = std::fs::create_dir_all(&deep);
    if create_res.is_err() {
        let ext = PathBuf::from(format!(r"\\?\{}", deep.to_string_lossy()));
        std::fs::create_dir_all(&ext).unwrap();
    }
    let mut a = local_app();
    a.load_sample();
    let (st, j) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": long_file.to_string_lossy() }));
    assert_eq!(st, 200, "export_pbix en ruta larga (>260 chars): {j}");
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": long_file.to_string_lossy() }));
    assert_eq!(st2, 200, "import_pbip en ruta larga (>260 chars): {j2}");
    let _ = std::fs::remove_dir_all(PathBuf::from(format!(r"\\?\{}", d.to_string_lossy())));
}

#[test]
fn pbix_tabla_cero_filas() {
    let d = tmp("pbix_0rows");
    let f = d.join("CeroFilas.pbix");
    let mut a = local_app();
    let (st, j) = call_raw(&mut a, "POST", "/api/import/csv?name=Vacia", b"ColA,ColB\n");
    assert_eq!(st, 200, "importar CSV de 0 filas: {j}");
    let (st, j) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "export_pbix tabla 0 filas: {j}");
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st2, 200, "import_pbix tabla 0 filas: {j2}");
    let (_, tab) = call(&mut b, "GET", "/api/table?name=Vacia&limit=100", Value::Null);
    assert_eq!(tab["columns"], json!(["ColA", "ColB"]));
    assert_eq!(tab["total"], 0);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbix_columnas_fecha_decimal_booleano_texto_vacio() {
    let d = tmp("pbix_types");
    let f = d.join("Tipos.pbix");
    let mut a = local_app();
    let proj = json!({
        "name": "TiposEdge",
        "tables": {
            "Datos": {
                "columns": [
                    { "name": "Fecha", "dtype": "datetime", "values": [{ "date": "2024-01-15T00:00:00" }, { "date": "2024-02-29T00:00:00" }, null] },
                    { "name": "Decimal", "dtype": "number", "values": [10.25, -3.5, null] },
                    { "name": "Activo", "dtype": "bool", "values": [true, false, null] },
                    { "name": "Nota", "dtype": "string", "values": ["hola", "", ""] },
                    { "name": "TodoVacio", "dtype": "string", "values": ["", "", ""] }
                ]
            }
        },
        "relationships": [],
        "measures": {}
    });
    let (st, j) = call(&mut a, "POST", "/api/project", proj);
    assert_eq!(st, 200, "{j}");
    let (_, before_t) = call(&mut a, "GET", "/api/table?name=Datos&limit=100", Value::Null);
    let (st, j) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "export_pbix: {j}");
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st2, 200, "import_pbix: {j2}");
    let (_, after_t) = call(&mut b, "GET", "/api/table?name=Datos&limit=100", Value::Null);
    assert_eq!(before_t["rows"], after_t["rows"], "celdas de fecha/decimal/booleano/texto vacío tras ida y vuelta .pbix");
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    let cols = m["tables"][0]["columns"].as_array().unwrap();
    let dtype_of = |name: &str| cols.iter().find(|c| c["name"] == name).unwrap()["dtype"].as_str().unwrap().to_string();
    assert_eq!(dtype_of("Fecha"), "date");
    assert_eq!(dtype_of("Decimal"), "decimal");
    assert_eq!(dtype_of("Activo"), "bool");
    assert_eq!(dtype_of("Nota"), "text");
    assert_eq!(dtype_of("TodoVacio"), "text");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbix_medida_con_comillas_en_el_nombre() {
    let d = tmp("pbix_mquotes");
    let f = d.join("MedidasComillas.pbix");
    let mut a = local_app();
    a.load_sample();
    let (st, j) = call(&mut a, "POST", "/api/measures", json!({ "name": "Medida \"especial\"", "home": "Ventas", "expression": "1 + 1" }));
    assert_eq!(st, 200, "crear medida con comillas dobles: {j}");
    let (st, j) = call(&mut a, "POST", "/api/measures", json!({ "name": "Medida 'simple'", "home": "Ventas", "expression": "2 + 2" }));
    assert_eq!(st, 200, "crear medida con comillas simples: {j}");
    let (st, j) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "export_pbix con medidas con comillas: {j}");
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st2, 200, "import_pbix con medidas con comillas: {j2}");
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    let ms = m["measures"].as_array().unwrap();
    assert!(ms.iter().any(|x| x["name"] == "Medida \"especial\""), "falta medida con comillas dobles: {ms:?}");
    assert!(ms.iter().any(|x| x["name"] == "Medida 'simple'"), "falta medida con comillas simples: {ms:?}");
    let (st3, d1) = call(&mut b, "POST", "/api/dax", json!({ "query": "EVALUATE ROW(\"a\", [Medida \"especial\"], \"b\", [Medida 'simple'])" }));
    assert_eq!(st3, 200, "evaluar medidas con comillas: {d1}");
    assert_eq!(d1["results"][0]["rows"][0], json!([2.0, 4.0]));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbix_relacion_activa_e_inactiva() {
    let d = tmp("pbix_rels");
    let f = d.join("Rels.pbix");
    let mut a = local_app();
    let proj = json!({
        "name": "RelsEdge",
        "tables": {
            "Hechos": { "columns": [
                { "name": "F1", "dtype": "number", "values": [1, 2] },
                { "name": "F2", "dtype": "number", "values": [2, 1] },
                { "name": "Monto", "dtype": "number", "values": [10.0, 20.0] }
            ] },
            "Dim": { "columns": [
                { "name": "Id", "dtype": "number", "values": [1, 2] },
                { "name": "Nombre", "dtype": "string", "values": ["Uno", "Dos"] }
            ] }
        },
        "relationships": [
            { "from": ["Hechos", "F1"], "to": ["Dim", "Id"], "active": true, "both": false },
            { "from": ["Hechos", "F2"], "to": ["Dim", "Id"], "active": false, "both": false }
        ],
        "measures": {}
    });
    assert_eq!(call(&mut a, "POST", "/api/project", proj).0, 200);
    let (st, j) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "export_pbix: {j}");
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st2, 200, "import_pbix: {j2}");
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    let rels = m["relationships"].as_array().unwrap();
    assert_eq!(rels.len(), 2, "deben volver 2 relaciones: {rels:?}");
    let act = rels.iter().find(|r| r["from"] == json!(["Hechos", "F1"])).expect("relacion activa");
    let inact = rels.iter().find(|r| r["from"] == json!(["Hechos", "F2"])).expect("relacion inactiva");
    assert_eq!(act["active"], true);
    assert_eq!(inact["active"], false);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbix_sobrescribir_sin_replace_409() {
    let d = tmp("pbix_409");
    let f = d.join("Existente.pbix");
    std::fs::write(&f, b"contenido previo").unwrap();
    let mut a = local_app();
    a.load_sample();
    let (st, j) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": f.to_string_lossy(), "replace": false }));
    assert_eq!(st, 409, "debe devolver 409 sin replace: {j}");
    assert_eq!(std::fs::read(&f).unwrap(), b"contenido previo");
    let (st2, _) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st2, 409, "omitir replace tambien debe devolver 409");
    assert_eq!(std::fs::read(&f).unwrap(), b"contenido previo");
    let _ = std::fs::remove_dir_all(d);
}

// ============================================================================
// 2. Casos de borde .pbit / .pbip / .tmdl / .bim
// ============================================================================

#[test]
fn modelo_sin_tablas_pbit() {
    let d = tmp("notab_pbit");
    let f = d.join("Vacio.pbit");
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/export_pbit", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st, 200, "export_pbit sin tablas: {j}");
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st2, 200, "import_pbip .pbit sin tablas: {j2}");
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    assert_eq!(m["tables"].as_array().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn modelo_sin_tablas_pbip() {
    let d = tmp("notab_pbip");
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/export_pbip", json!({ "dir": d.to_string_lossy(), "name": "Vacio" }));
    assert_eq!(st, 200, "export_pbip sin tablas: {j}");
    let pbip = walk(&d).into_iter().find(|p| p.extension().is_some_and(|e| e == "pbip")).unwrap();
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st2, 200, "import_pbip .pbip sin tablas: {j2}");
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    assert_eq!(m["tables"].as_array().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn modelo_sin_tablas_tmdl() {
    let d = tmp("notab_tmdl");
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/export_model", json!({ "kind": "tmdl", "dir": d.to_string_lossy() }));
    assert_eq!(st, 200, "export_model tmdl sin tablas: {j}");
    let dir = j["dir"].as_str().unwrap();
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": dir }));
    assert_eq!(st2, 200, "import_pbip tmdl sin tablas: {j2}");
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    assert_eq!(m["tables"].as_array().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn modelo_sin_tablas_bim() {
    let d = tmp("notab_bim");
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/export_model", json!({ "kind": "bim" }));
    assert_eq!(st, 200, "export_model bim sin tablas: {j}");
    let f = d.join("vacio.bim");
    std::fs::write(&f, j["files"][0]["text"].as_str().unwrap()).unwrap();
    let mut b = local_app();
    let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert_eq!(st2, 200, "import_pbip bim sin tablas: {j2}");
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    assert_eq!(m["tables"].as_array().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn nombres_duplicados_en_bim() {
    let d = tmp("dup_bim");
    let bim_dup = json!({
        "name": "DupBim",
        "compatibilityLevel": 1601,
        "model": {
            "culture": "en-US",
            "tables": [
                { "name": "Ventas", "columns": [{ "name": "Id", "dataType": "int64" }] },
                { "name": "Ventas", "columns": [{ "name": "Otro", "dataType": "string" }] }
            ]
        }
    });
    let f_bim = d.join("dup.bim");
    std::fs::write(&f_bim, bim_dup.to_string()).unwrap();
    let mut a = local_app();
    let (st_bim, j_bim) = call(&mut a, "POST", "/api/import_pbip", json!({ "path": f_bim.to_string_lossy() }));
    assert_eq!(st_bim, 422, "BIM con nombres de tabla duplicados debe rechazarse (422): {j_bim}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn nombres_duplicados_en_tmdl() {
    let d = tmp("dup_tmdl");
    let tmdl_dir = d.join("dup_tmdl");
    std::fs::create_dir_all(tmdl_dir.join("tables")).unwrap();
    std::fs::write(tmdl_dir.join("model.tmdl"), "model Model\n\tculture: en-US\n\n\tref table Ventas\n").unwrap();
    std::fs::write(tmdl_dir.join("tables/Ventas1.tmdl"), "table Ventas\n\tcolumn Id\n\t\tdataType: int64\n").unwrap();
    std::fs::write(tmdl_dir.join("tables/Ventas2.tmdl"), "table Ventas\n\tcolumn Otro\n\t\tdataType: string\n").unwrap();
    let mut b = local_app();
    let (st_tmdl, j_tmdl) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": tmdl_dir.to_string_lossy() }));
    assert_eq!(st_tmdl, 422, "TMDL con nombres de tabla duplicados debe rechazarse (422): {j_tmdl}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn nombres_duplicados_caso_en_pbit() {
    let d = tmp("dup_case");
    let mut c = local_app();
    let proj = json!({
        "name": "DupCase",
        "tables": {
            "Ventas": { "columns": [{ "name": "Id", "dtype": "number", "values": [1] }] },
            "ventas": { "columns": [{ "name": "Id", "dtype": "number", "values": [2] }] }
        },
        "relationships": [],
        "measures": {}
    });
    assert_eq!(call(&mut c, "POST", "/api/project", proj).0, 200);
    let pbit_dup = d.join("dup_case.pbit");
    let (st_pbit, j_pbit) = call(&mut c, "POST", "/api/export_pbit", json!({ "path": pbit_dup.to_string_lossy() }));
    assert_eq!(st_pbit, 200, "export_pbit: {j_pbit}");
    let mut d_app = local_app();
    let (st_imp, j_imp) = call(&mut d_app, "POST", "/api/import_pbip", json!({ "path": pbit_dup.to_string_lossy() }));
    assert!(st_imp == 200 || st_imp == 422, "importar .pbit con tablas que difieren solo por mayúsculas no debe dar 500: {st_imp} {j_imp}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn culturas_distintas_exportar_es_py_y_en_us() {
    let d = tmp("cultures_exp");
    for cul in ["es-PY", "en-US"] {
        let mut a = local_app();
        a.load_sample();
        let (_, meta) = call(&mut a, "GET", "/api/model", Value::Null);
        let mut mobj = meta["meta"].clone();
        mobj["culture"] = json!(cul);
        assert_eq!(call(&mut a, "PUT", "/api/meta", mobj).0, 200);

        // Probar .bim
        let (st, r_bim) = call(&mut a, "POST", "/api/export_model", json!({ "kind": "bim" }));
        assert_eq!(st, 200, "{cul} export bim: {r_bim}");
        let bim_txt = r_bim["files"][0]["text"].as_str().unwrap();
        let bim_json: Value = serde_json::from_str(bim_txt).unwrap();
        assert_eq!(bim_json["model"]["culture"], json!(cul), "BIM exportado debe conservar culture={cul}");

        // Probar .tmdl
        let tmdl_out = d.join(format!("tmdl_{cul}"));
        std::fs::create_dir_all(&tmdl_out).unwrap();
        let (st, r_tmdl) = call(&mut a, "POST", "/api/export_model", json!({ "kind": "tmdl", "dir": tmdl_out.to_string_lossy() }));
        assert_eq!(st, 200, "{cul} export tmdl: {r_tmdl}");
        let model_tmdl = std::fs::read_to_string(Path::new(r_tmdl["dir"].as_str().unwrap()).join("model.tmdl")).unwrap();
        assert!(model_tmdl.contains(&format!("culture: {cul}")), "model.tmdl debe conservar culture: {cul}, got:\n{model_tmdl}");

        // Probar .pbit -> reimportar
        let pbit_f = d.join(format!("c_{cul}.pbit"));
        assert_eq!(call(&mut a, "POST", "/api/export_pbit", json!({ "path": pbit_f.to_string_lossy() })).0, 200);
        let mut b = local_app();
        let (st_i, j_i) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": pbit_f.to_string_lossy() }));
        assert_eq!(st_i, 200, "{cul} import pbit: {j_i}");
        assert_eq!(j_i["model"]["meta"]["culture"], json!(cul), "reimportar .pbit debe conservar meta.culture={cul}");

        // Probar .pbip -> reimportar
        let pbip_out = d.join(format!("pbip_{cul}"));
        std::fs::create_dir_all(&pbip_out).unwrap();
        let (st_p, r_p) = call(&mut a, "POST", "/api/export_pbip", json!({ "dir": pbip_out.to_string_lossy(), "name": format!("P_{cul}") }));
        assert_eq!(st_p, 200, "{cul} export pbip: {r_p}");
        let mut c = local_app();
        let (st_pi, j_pi) = call(&mut c, "POST", "/api/import_pbip", json!({ "path": r_p["pbip"].as_str().unwrap() }));
        assert_eq!(st_pi, 200, "{cul} import pbip: {j_pi}");
        assert_eq!(j_pi["model"]["meta"]["culture"], json!(cul), "reimportar .pbip debe conservar meta.culture={cul}");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn culturas_distintas_importar_es_py_y_en_us_en_bim_y_tmdl() {
    let d = tmp("cultures_imp");
    for cul in ["es-PY", "en-US"] {
        // .bim con culture explícita
        let bim = json!({
            "name": format!("C_{cul}"),
            "compatibilityLevel": 1601,
            "model": {
                "culture": cul,
                "tables": [{ "name": "T", "columns": [{ "name": "Id", "dataType": "int64" }] }]
            }
        });
        let f_bim = d.join(format!("c_{cul}.bim"));
        std::fs::write(&f_bim, bim.to_string()).unwrap();
        let mut a = local_app();
        let (st, j) = call(&mut a, "POST", "/api/import_pbip", json!({ "path": f_bim.to_string_lossy() }));
        assert_eq!(st, 200, "{cul} import bim: {j}");
        assert_eq!(j["model"]["meta"]["culture"], json!(cul), "importar .bim con culture={cul} debe conservarla en meta.culture");

        // .tmdl con culture explícita
        let tdir = d.join(format!("tmdl_{cul}"));
        std::fs::create_dir_all(tdir.join("tables")).unwrap();
        std::fs::write(tdir.join("model.tmdl"), format!("model Model\n\tculture: {cul}\n\n\tref table T\n")).unwrap();
        std::fs::write(tdir.join("tables/T.tmdl"), "table T\n\tcolumn Id\n\t\tdataType: int64\n").unwrap();
        let mut b = local_app();
        let (st2, j2) = call(&mut b, "POST", "/api/import_pbip", json!({ "path": tdir.to_string_lossy() }));
        assert_eq!(st2, 200, "{cul} import tmdl: {j2}");
        assert_eq!(j2["model"]["meta"]["culture"], json!(cul), "importar .tmdl con culture={cul} debe conservarla en meta.culture");
    }
    let _ = std::fs::remove_dir_all(d);
}

// ============================================================================
// 3. Casos de borde .pbids (API local + web/formats_extra.js via node)
// ============================================================================

fn run_pbids_js(js_expr: &str) -> Value {
    let xf = root().join("crates/binam/web/formats_extra.js").to_string_lossy().replace('\\', "/");
    let script = format!(
        "const fs=require('fs'); globalThis.window=globalThis; globalThis.tr=(k)=>k; eval(fs.readFileSync({:?},'utf8')); const res = (function(){{ {js_expr} }})(); console.log(JSON.stringify(res));",
        xf
    );
    let out = std::process::Command::new("node").arg("-e").arg(&script).output().expect("ejecutar node para XF.pbids");
    assert!(out.status.success(), "node fallo: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("JSON de node")
}

#[test]
fn pbids_json_roto() {
    let d = tmp("pbids_badjson");
    let f = d.join("roto.pbids");
    std::fs::write(&f, b"{no json").unwrap();
    // 1) En el parser XF.pbids (JS): error claro de JSON
    let r = run_pbids_js("return XF.pbids.parse('{no json');");
    assert_eq!(r["ok"], false);
    assert!(r["errors"][0].as_str().unwrap_or("").contains("JSON"), "{r}");
    // 2) En la API Rust /api/import_pbip: no debe haber pánico al pasarle un .pbids roto
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/import_pbip", json!({ "path": f.to_string_lossy() }));
    assert!(st == 400 || st == 422, "import_pbip con .pbids roto debe rechazar limpiamente: {st} {j}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn pbids_ruta_unc_rechazada() {
    // 1) En XF.pbids: todas las variantes UNC deben rechazarse
    let r = run_pbids_js(
        r#"
        const bad = ["\\\\servidor\\recurso\\a.csv", "//servidor/recurso/a.csv", "\\\\?\\UNC\\srv\\sh\\a.csv", "/\\host/a.csv"];
        return bad.map(p => ({ p, file: XF.pbids.toM({ protocol: "file", address: { path: p } }), folder: XF.pbids.toM({ protocol: "folder", address: { path: p } }) }));
        "#,
    );
    for item in r.as_array().unwrap() {
        assert_eq!(item["file"]["supported"], false, "file UNC debe rechazarse: {item}");
        assert_eq!(item["folder"]["supported"], false, "folder UNC debe rechazarse: {item}");
    }
    // 2) En el motor M local (/api/m/run): File.Contents con ruta UNC debe rechazarse con 400
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/m/run", json!({ "m": r#"Csv.Document(File.Contents("\\servidor\recurso\a.csv"))"# }));
    assert_eq!(st, 400, "File.Contents UNC en /api/m/run debe rechazarse: {j}");
    assert!(j["error"].as_str().unwrap_or("").to_uppercase().contains("UNC"), "{j}");
}

#[test]
fn pbids_version_desconocida() {
    let r = run_pbids_js(r#"return XF.pbids.parse(JSON.stringify({ version: "9.9", connections: [{ details: { protocol: "file", address: { path: "C:\\datos\\a.csv" } } }] }));"#);
    assert_eq!(r["ok"], true, "{r}");
    assert!(r["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap_or("").contains("Versión")), "debe avisar de versión desconocida: {r}");
}

// ============================================================================
// 4. Casos de borde CSV / xlsx / Parquet
// ============================================================================

#[test]
fn csv_bom_utf8_y_m_utf16() {
    let mut a = local_app();
    // UTF-8 BOM por /api/import/csv
    let utf8_bom = "\u{feff}Pais,Importe\nEspaña,10.5\nParaguay,20\n";
    let (st, j) = call_raw(&mut a, "POST", "/api/import/csv?name=Utf8Bom", utf8_bom.as_bytes());
    assert_eq!(st, 200, "CSV UTF-8 BOM: {j}");
    let (_, tab) = call(&mut a, "GET", "/api/table?name=Utf8Bom&limit=10", Value::Null);
    assert_eq!(tab["columns"], json!(["Pais", "Importe"]), "la primera columna no debe conservar el BOM");

    // UTF-16LE BOM por Csv.Document (/api/m/run)
    let p_u16 = fx("utf16.csv");
    let (st, j) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Csv.Document(File.Contents(\"{p_u16}\"))"), "limit": 20 }));
    assert_eq!(st, 200, "Csv.Document con utf16.csv: {j}");
    assert!(!j["rows"].as_array().unwrap().is_empty());
}

#[test]
fn csv_bom_utf16_en_api_import_csv() {
    let mut a = local_app();
    // UTF-16LE BOM por /api/import/csv
    let raw_u16 = std::fs::read(root().join("oracle/formats_fixtures/utf16.csv")).unwrap();
    let (st_u16, j_u16) = call_raw(&mut a, "POST", "/api/import/csv?name=Utf16Api", &raw_u16);
    assert_eq!(st_u16, 200, "import/csv UTF-16LE BOM: {j_u16}");
    let (_, tab16) = call(&mut a, "GET", "/api/table?name=Utf16Api&limit=10", Value::Null);
    let cols16: Vec<String> = tab16["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect();
    assert!(!cols16.iter().any(|c| c.contains('\u{fffd}') || c.contains('\0')), "columnas UTF-16 en /api/import/csv no deben corromperse: {cols16:?}");
}

#[test]
fn csv_separadores_mixtos() {
    let mut a = local_app();
    // Cabecera con comas y filas con ';' y comillas con delimitadores dentro
    let mixed = "A,B,C\n1;2;3\n\"x,y;z\",4,\"5;6\"\n";
    let (st, j) = call_raw(&mut a, "POST", "/api/import/csv?name=Mix", mixed.as_bytes());
    assert_eq!(st, 200, "CSV separadores mixtos por /api/import/csv: {j}");
    let (_, tab) = call(&mut a, "GET", "/api/table?name=Mix&limit=10", Value::Null);
    assert_eq!(tab["columns"], json!(["A", "B", "C"]));
    assert_eq!(tab["total"], 2);
    // M Csv.Document con comillas y separadores mixtos dentro de comillas (en M las comillas se duplican "")
    let m = "Csv.Document(\"A,B,C#(lf)\"\"x;y,z\"\",1,2\", [Delimiter=\",\"])";
    let (st2, j2) = call(&mut a, "POST", "/api/m/run", json!({ "m": m, "limit": 10 }));
    assert_eq!(st2, 200, "{j2}");
    assert_eq!(j2["rows"][1][0], "x;y,z");
}

#[test]
fn csv_cero_filas() {
    let mut a = local_app();
    // Solo cabecera -> 0 filas
    let (st, j) = call_raw(&mut a, "POST", "/api/import/csv?name=SoloCab", b"A,B,C\n");
    assert_eq!(st, 200, "CSV solo cabecera: {j}");
    let (_, tab) = call(&mut a, "GET", "/api/table?name=SoloCab&limit=10", Value::Null);
    assert_eq!(tab["columns"], json!(["A", "B", "C"]));
    assert_eq!(tab["total"], 0);
    // Completamente vacío -> 400 claro (no 500 ni pánico)
    let (st_empty, j_empty) = call_raw(&mut a, "POST", "/api/import/csv?name=Vacio", b"");
    assert_eq!(st_empty, 400, "CSV completamente vacío debe dar 400: {j_empty}");
    // M Csv.Document sobre archivo vacío
    let d = tmp("csv_empty");
    let f = d.join("empty.csv");
    std::fs::write(&f, b"").unwrap();
    let p = f.to_string_lossy().replace('\\', "/");
    let (st_m, j_m) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Csv.Document(File.Contents(\"{p}\"))"), "limit": 10 }));
    assert_eq!(st_m, 200, "Csv.Document archivo vacío: {j_m}");
    assert_eq!(j_m["rows"].as_array().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn csv_celdas_muy_largas() {
    let mut a = local_app();
    let big = "x".repeat(200_000);
    let csv = format!("Id,Texto\n1,{big}\n");
    let (st, j) = call_raw(&mut a, "POST", "/api/import/csv?name=Largo", csv.as_bytes());
    assert_eq!(st, 200, "CSV con celda de 200k chars: {j}");
    let (_, tab) = call(&mut a, "GET", "/api/table?name=Largo&limit=10", Value::Null);
    assert_eq!(tab["rows"][0][1].as_str().unwrap().len(), 200_000);

    let d = tmp("csv_big");
    let f = d.join("big.csv");
    std::fs::write(&f, csv.as_bytes()).unwrap();
    let p = f.to_string_lossy().replace('\\', "/");
    let (st_m, j_m) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Table.PromoteHeaders(Csv.Document(File.Contents(\"{p}\")))"), "limit": 10 }));
    assert_eq!(st_m, 200, "Csv.Document celda 200k: {j_m}");
    assert_eq!(j_m["rows"][0][1].as_str().unwrap().len(), 200_000);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn xlsx_bom_en_xml() {
    let d = tmp("xlsx_bom");
    let f = d.join("bom.xlsx");
    let sheet = br#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Col</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Valor</t></is></c></row></sheetData></worksheet>"#;
    std::fs::write(&f, make_minimal_xlsx(sheet, true)).unwrap();
    let p = f.to_string_lossy().replace('\\', "/");
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Excel.Workbook(File.Contents(\"{p}\"), true){{0}}[Data]"), "limit": 10 }));
    assert_eq!(st, 200, "xlsx con BOM en partes XML: {j}");
    assert_eq!(j["columns"], json!(["Col"]));
    assert_eq!(j["rows"], json!([["Valor"]]));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn xlsx_cero_filas() {
    let d = tmp("xlsx_0rows");
    // 1) Hoja solo con cabecera (0 filas de datos al promover cabecera)
    let f1 = d.join("header_only.xlsx");
    let sh1 = br#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>A</t></is></c><c r="B1" t="inlineStr"><is><t>B</t></is></c></row></sheetData></worksheet>"#;
    std::fs::write(&f1, make_minimal_xlsx(sh1, false)).unwrap();
    let p1 = f1.to_string_lossy().replace('\\', "/");
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/queries", json!({ "load": true, "name": "H0", "m": format!("Excel.Workbook(File.Contents(\"{p1}\"), true){{0}}[Data]") }));
    assert_eq!(st, 200, "xlsx solo cabecera: {j}");
    let (_, tab) = call(&mut a, "GET", "/api/table?name=H0&limit=10", Value::Null);
    assert_eq!(tab["columns"], json!(["A", "B"]));
    assert_eq!(tab["total"], 0);

    // 2) Hoja completamente vacía (sheetData vacío)
    let f2 = d.join("empty_sheet.xlsx");
    let sh2 = br#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    std::fs::write(&f2, make_minimal_xlsx(sh2, false)).unwrap();
    let p2 = f2.to_string_lossy().replace('\\', "/");
    let (st2, j2) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Excel.Workbook(File.Contents(\"{p2}\"), true){{0}}[Data]"), "limit": 10 }));
    assert_eq!(st2, 200, "xlsx hoja totalmente vacía: {j2}");
    assert_eq!(j2["rows"].as_array().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn xlsx_celdas_muy_largas() {
    let d = tmp("xlsx_long");
    let f = d.join("long.xlsx");
    let big = "Z".repeat(100_000);
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Col</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>{big}</t></is></c></row></sheetData></worksheet>"#
    );
    std::fs::write(&f, make_minimal_xlsx(sheet.as_bytes(), false)).unwrap();
    let p = f.to_string_lossy().replace('\\', "/");
    let mut a = local_app();
    let (st, j) = call(&mut a, "POST", "/api/queries", json!({ "load": true, "name": "XL", "m": format!("Excel.Workbook(File.Contents(\"{p}\"), true){{0}}[Data]") }));
    assert_eq!(st, 200, "xlsx celda 100k chars: {j}");
    let (_, tab) = call(&mut a, "GET", "/api/table?name=XL&limit=10", Value::Null);
    assert_eq!(tab["rows"][0][0].as_str().unwrap().len(), 100_000);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn parquet_bom_y_cero_filas_y_celdas_largas() {
    let mut a = local_app();
    // 1) Archivo Parquet prefijado con BOM (corrupto): debe fallar limpio con 400 (no pánico)
    let d = tmp("pq_bom");
    let f_bom = d.join("bom.parquet");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(&std::fs::read(root().join("oracle/formats_fixtures/plain.parquet")).unwrap());
    std::fs::write(&f_bom, bytes).unwrap();
    let pb = f_bom.to_string_lossy().replace('\\', "/");
    let (st_b, j_b) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Parquet.Document(File.Contents(\"{pb}\"))"), "limit": 10 }));
    assert_eq!(st_b, 400, "Parquet con BOM inicial debe fallar limpio: {j_b}");

    // 2) Parquet con 0 filas (empty.parquet) cargado al modelo
    let pe = fx("empty.parquet");
    let (st_e, j_e) = call(&mut a, "POST", "/api/queries", json!({ "load": true, "name": "PqVacio", "m": format!("Parquet.Document(File.Contents(\"{pe}\"))") }));
    assert_eq!(st_e, 200, "Parquet 0 filas: {j_e}");
    let (_, tab_e) = call(&mut a, "GET", "/api/table?name=PqVacio&limit=10", Value::Null);
    assert_eq!(tab_e["total"], 0);
    assert!(!tab_e["columns"].as_array().unwrap().is_empty());

    // 3) Parquet con cadenas largas (t_big_s.parquet)
    let pl = fx("t_big_s.parquet");
    let (st_l, j_l) = call(&mut a, "POST", "/api/queries", json!({ "load": true, "name": "PqLargo", "m": format!("Parquet.Document(File.Contents(\"{pl}\"))") }));
    assert_eq!(st_l, 200, "Parquet cadenas largas: {j_l}");
    let (_, tab_l) = call(&mut a, "GET", "/api/table?name=PqLargo&limit=100", Value::Null);
    assert!(tab_l["total"].as_u64().unwrap_or(0) > 0);
    let _ = std::fs::remove_dir_all(d);
}
