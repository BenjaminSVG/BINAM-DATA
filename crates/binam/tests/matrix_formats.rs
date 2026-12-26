//! MATRIZ de ida y vuelta por formato (servidor y bibliotecas; las salidas del navegador estan en `ui_matrix.mjs`).
//! Formatos: .pbip, .tmdl, .bim, .pbit, .pbix, CSV/TSV, xlsx, Parquet. Cada prueba lleva el prefijo de su celda de la matriz:
//!   <formato>_importa / <formato>_exporta / <formato>_ida_y_vuelta.
//! Necesita `binam-data-convert` (ext/dashcraft/target/release o BINAM_CONVERT): si falta, FALLA (no se salta en silencio).
//! Los casos .pbix (y .pbids/temas) van marcados `dependiente_`: otros agentes los estan cambiando.
//! Solo lectura sobre el repo: todo se escribe en carpetas temporales.

use binam::{parse_csv_typed, App};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fx(p: &str) -> String {
    root().join("oracle/formats_fixtures").join(p).to_string_lossy().replace('\\', "/")
}

fn need_convert() {
    if std::env::var_os("BINAM_CONVERT").is_none() {
        let e = root().join("ext/dashcraft/target/release").join(if cfg!(windows) { "binam-data-convert.exe" } else { "binam-data-convert" });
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

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("binam_matrix_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// copia de pbip_mini con `__DATA__` sustituido por la carpeta temporal
fn mini(tag: &str) -> (PathBuf, PathBuf) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/pbip_mini");
    let dst = tmp(tag);
    let data = dst.to_string_lossy().replace('\\', "/");
    fn copy(from: &Path, to: &Path, data: &str) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let (p, t) = (e.path(), to.join(e.file_name()));
            if p.is_dir() {
                copy(&p, &t, data);
            } else {
                let s = std::fs::read(&p).unwrap();
                match String::from_utf8(s.clone()) {
                    Ok(txt) => std::fs::write(&t, txt.replace("__DATA__", data)).unwrap(),
                    Err(_) => std::fs::write(&t, s).unwrap(),
                }
            }
        }
    }
    copy(&src, &dst, &data);
    (dst.join("Mini.pbip"), dst)
}

/// CSV con tipos mezclados, nulos, Unicode, comillas y saltos de linea dentro de un campo
const RICH_CSV: &str = "Id,Nombre,Precio,Fecha,Activo,Nota\r\n1,Ñandú €,10.5,2024-01-15,TRUE,\"a, b\"\r\n2,Zoë,,2024-02-29,FALSE,\"linea1\nlinea2\"\r\n3,,-3.25,2023-12-31,TRUE,\"dice \"\"hola\"\"\"\r\n";

fn rich_app() -> App {
    let mut a = local_app();
    a.load_sample();
    let (st, j) = {
        let r = a.handle("POST", "/api/import/csv?name=Tipos&culture=en-US", RICH_CSV.as_bytes());
        (r.status, serde_json::from_slice::<Value>(&r.body).unwrap_or(Value::Null))
    };
    assert_eq!(st, 200, "{j}");
    a
}

/// Foto comparable del modelo: tablas (columnas + filas), medidas, relaciones.
#[derive(Debug, Default, PartialEq)]
struct Snap {
    tables: BTreeMap<String, (Vec<String>, Vec<String>)>, // nombre -> (columnas, filas serializadas)
    measures: BTreeMap<String, String>,
    rels: Vec<String>,
}

fn snap(a: &mut App) -> Snap {
    let (_, m) = call(a, "GET", "/api/model", Value::Null);
    let mut s = Snap::default();
    for t in m["tables"].as_array().into_iter().flatten() {
        let name = t["name"].as_str().unwrap().to_string();
        let (st, d) = call(a, "GET", &format!("/api/table?name={}&limit=1000000", name.replace(' ', "%20")), Value::Null);
        assert_eq!(st, 200, "{name}: {d}");
        let cols: Vec<String> = d["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect();
        let rows: Vec<String> = d["rows"].as_array().unwrap().iter().map(|r| r.to_string()).collect();
        s.tables.insert(name, (cols, rows));
    }
    for me in m["measures"].as_array().into_iter().flatten() {
        let n = me["name"].as_str().unwrap_or("").to_string();
        let e = me["expression"].as_str().or(me["expr"].as_str()).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
        s.measures.insert(n, e);
    }
    for r in m["relationships"].as_array().into_iter().flatten() {
        s.rels.push(format!("{}>{}", r["from"], r["to"]));
    }
    s.rels.sort();
    s
}

/// Diferencias entre dos fotos. `data`: comparar tambien filas; si no, solo tablas, columnas, medidas y relaciones.
fn diff(a: &Snap, b: &Snap, data: bool) -> Vec<String> {
    let mut d = vec![];
    let ta: Vec<_> = a.tables.keys().collect();
    let tb: Vec<_> = b.tables.keys().collect();
    if ta != tb {
        d.push(format!("tablas: {ta:?} vs {tb:?}"));
    }
    for (n, (ca, ra)) in &a.tables {
        if let Some((cb, rb)) = b.tables.get(n) {
            let (mut x, mut y) = (ca.clone(), cb.clone());
            x.sort();
            y.sort();
            if x != y {
                d.push(format!("{n}: columnas {ca:?} vs {cb:?}"));
            } else if data {
                if ra.len() != rb.len() {
                    d.push(format!("{n}: {} filas vs {}", ra.len(), rb.len()));
                } else if ca == cb {
                    for (i, (p, q)) in ra.iter().zip(rb).enumerate() {
                        if p != q {
                            d.push(format!("{n} fila {i}: {p} vs {q}"));
                            break;
                        }
                    }
                }
            }
        }
    }
    if a.measures != b.measures {
        let ka: Vec<_> = a.measures.keys().collect();
        let kb: Vec<_> = b.measures.keys().collect();
        if ka != kb {
            d.push(format!("medidas: {ka:?} vs {kb:?}"));
        }
        for (k, v) in &a.measures {
            if let Some(w) = b.measures.get(k) {
                if v != w {
                    d.push(format!("medida {k}: [{v}] vs [{w}]"));
                }
            }
        }
    }
    if a.rels != b.rels {
        d.push(format!("relaciones: {:?} vs {:?}", a.rels, b.rels));
    }
    d
}

fn ok_or_panic(what: &str, d: Vec<String>) {
    assert!(d.is_empty(), "{what}: {} diferencia(s):\n  {}", d.len(), d.iter().take(10).cloned().collect::<Vec<_>>().join("\n  "));
}

/// Abrir como el usuario que confirma el aviso de rutas externas (F5, `binam::trust`): la copia exportada lee los datos de la carpeta original.
fn open_trusted(a: &mut App, path: &Path) -> Result<Value, (u16, String)> {
    let p = path.to_string_lossy().into_owned();
    let r = a.import_pbip(&p)?;
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        return a.import_pbip_checked(&p, Some(&want));
    }
    Ok(r)
}

fn import(a: &mut App, path: &Path) -> Value {
    let r = open_trusted(a, path);
    match r {
        Ok(v) => v,
        Err((st, m)) => panic!("importar {} -> {st}: {m}", path.display()),
    }
}

// ------------------------------------------------------------------ .pbip

#[test]
fn pbip_importa() {
    let (p, _d) = mini("pbip_imp");
    let mut a = local_app();
    import(&mut a, &p);
    let s = snap(&mut a);
    assert!(s.tables.contains_key("Sales"), "{:?}", s.tables.keys());
    assert_eq!(s.tables["Sales"].1.len(), 3, "filas de Sales desde sales.csv");
    assert!(s.measures.len() >= 1, "medidas");
}

#[test]
fn pbip_exporta_y_ida_y_vuelta_con_datos_por_consulta_m() {
    let (p, _d) = mini("pbip_rt");
    let mut a = local_app();
    import(&mut a, &p);
    let before = snap(&mut a);
    let out = tmp("pbip_rt_out");
    let r = a.export_pbip(&out.to_string_lossy(), Some("RT")).unwrap_or_else(|e| panic!("exportar pbip: {e:?}"));
    let pbip = std::fs::read_dir(&out).unwrap().flatten().flat_map(|e| if e.path().is_dir() { std::fs::read_dir(e.path()).unwrap().flatten().collect::<Vec<_>>() } else { vec![e] }).map(|e| e.path()).find(|p| p.extension().map_or(false, |x| x == "pbip")).unwrap_or_else(|| panic!("no hay .pbip en {} ({r})", out.display()));
    let mut b = local_app();
    import(&mut b, &pbip);
    ok_or_panic("pbip ida y vuelta (mini)", diff(&before, &snap(&mut b), true));
}

#[test]
fn pbip_ida_y_vuelta_modelo_rico_sin_datos() {
    // los datos no se exportan en .pbip (documentado en la interfaz): se exige modelo, medidas y relaciones, y se informa de los datos
    let mut a = rich_app();
    let before = snap(&mut a);
    let out = tmp("pbip_rich");
    a.export_pbip(&out.to_string_lossy(), Some("Rico")).unwrap_or_else(|e| panic!("exportar pbip: {e:?}"));
    let pbip = walk(&out).into_iter().find(|p| p.extension().map_or(false, |x| x == "pbip")).expect("pbip");
    let mut b = local_app();
    import(&mut b, &pbip);
    let after = snap(&mut b);
    ok_or_panic("pbip modelo rico (esquema)", diff(&before, &after, false));
    let lost: Vec<_> = before.tables.iter().filter(|(n, (_, r))| after.tables.get(*n).map_or(true, |(_, r2)| r != r2)).map(|(n, _)| n.clone()).collect();
    eprintln!("INFO pbip: tablas cuyos datos no vuelven (esperado, sin M): {lost:?}");
}

fn walk(d: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(d).unwrap().flatten() {
        if e.path().is_dir() {
            v.extend(walk(&e.path()));
        } else {
            v.push(e.path());
        }
    }
    v
}

#[test]
fn pbip_acme_importa_y_ida_y_vuelta_de_esquema() {
    let acme = root().join("ext/dashcraft/reference/examples/acme-outfitters/AcmeOutfitters.pbip");
    if !acme.is_file() {
        eprintln!("SKIP: no existe {}", acme.display());
        return;
    }
    let mut a = local_app();
    import(&mut a, &acme);
    let before = snap(&mut a);
    assert!(before.tables.len() > 3);
    let out = tmp("pbip_acme");
    a.export_pbip(&out.to_string_lossy(), Some("AcmeRT")).unwrap_or_else(|e| panic!("exportar pbip: {e:?}"));
    let pbip = walk(&out).into_iter().find(|p| p.extension().map_or(false, |x| x == "pbip")).expect("pbip");
    let mut b = local_app();
    import(&mut b, &pbip);
    ok_or_panic("pbip Acme (esquema)", diff(&before, &snap(&mut b), false));
}

// ------------------------------------------------------------------ .tmdl y .bim

#[test]
fn tmdl_exporta_e_importa_ida_y_vuelta() {
    let (p, _d) = mini("tmdl_rt");
    let mut a = local_app();
    import(&mut a, &p);
    let before = snap(&mut a);
    let out = tmp("tmdl_out");
    let r = a.export_model("tmdl", &out.to_string_lossy()).unwrap_or_else(|e| panic!("exportar tmdl: {e:?}"));
    let dir = PathBuf::from(r["dir"].as_str().expect("dir"));
    assert!(dir.join("model.tmdl").is_file() || walk(&dir).iter().any(|p| p.ends_with("model.tmdl")), "model.tmdl");
    let mut b = local_app();
    import(&mut b, &dir);
    ok_or_panic("tmdl ida y vuelta (mini)", diff(&before, &snap(&mut b), true));
}

#[test]
fn tmdl_modelo_rico_esquema() {
    let mut a = rich_app();
    let before = snap(&mut a);
    let out = tmp("tmdl_rich");
    let r = a.export_model("tmdl", &out.to_string_lossy()).unwrap_or_else(|e| panic!("exportar tmdl: {e:?}"));
    let mut b = local_app();
    import(&mut b, Path::new(r["dir"].as_str().unwrap()));
    ok_or_panic("tmdl modelo rico (esquema)", diff(&before, &snap(&mut b), false));
}

#[test]
fn bim_exporta_e_importa_ida_y_vuelta() {
    let (p, _d) = mini("bim_rt");
    let mut a = local_app();
    import(&mut a, &p);
    let before = snap(&mut a);
    let r = a.export_model("bim", "").unwrap_or_else(|e| panic!("exportar bim: {e:?}"));
    let files = r["files"].as_array().expect("files");
    assert_eq!(files.len(), 1, "un solo archivo .bim");
    let text = files[0]["text"].as_str().unwrap();
    let bim: Value = serde_json::from_str(text).expect("el BIM es JSON");
    assert!(bim["model"]["tables"].as_array().map_or(0, |t| t.len()) == before.tables.len(), "tablas del BIM");
    let f = tmp("bim_out").join("model.bim");
    std::fs::write(&f, text).unwrap();
    let mut b = local_app();
    import(&mut b, &f);
    ok_or_panic("bim ida y vuelta (mini)", diff(&before, &snap(&mut b), true));
}

#[test]
fn bim_modelo_rico_esquema() {
    let mut a = rich_app();
    let before = snap(&mut a);
    let r = a.export_model("bim", "").unwrap_or_else(|e| panic!("exportar bim: {e:?}"));
    let f = tmp("bim_rich").join("model.bim");
    std::fs::write(&f, r["files"][0]["text"].as_str().unwrap()).unwrap();
    let mut b = local_app();
    import(&mut b, &f);
    ok_or_panic("bim modelo rico (esquema)", diff(&before, &snap(&mut b), false));
}

// ------------------------------------------------------------------ .pbit

#[test]
fn pbit_exporta_importa_ida_y_vuelta() {
    let (p, _d) = mini("pbit_rt");
    let mut a = local_app();
    import(&mut a, &p);
    let before = snap(&mut a);
    let f = tmp("pbit_out").join("RT.pbit");
    a.export_pbit(&f.to_string_lossy(), false, "descripcion de prueba").unwrap_or_else(|e| panic!("exportar pbit: {e:?}"));
    let px = pbi_formats::Pbix::open(std::fs::File::open(&f).unwrap()).expect("zip");
    assert!(px.part("DataModelSchema").is_some(), "DataModelSchema");
    assert!(!px.has_data_model(), "una plantilla no lleva DataModel");
    // no sobrescribe
    assert!(a.export_pbit(&f.to_string_lossy(), false, "").is_err(), "no debe sobrescribir sin replace");
    let mut b = local_app();
    import(&mut b, &f);
    ok_or_panic("pbit ida y vuelta (mini)", diff(&before, &snap(&mut b), true));
}

#[test]
fn pbit_modelo_rico_esquema() {
    let mut a = rich_app();
    let before = snap(&mut a);
    let f = tmp("pbit_rich").join("Rico.pbit");
    a.export_pbit(&f.to_string_lossy(), false, "").unwrap_or_else(|e| panic!("exportar pbit: {e:?}"));
    let mut b = local_app();
    import(&mut b, &f);
    ok_or_panic("pbit modelo rico (esquema)", diff(&before, &snap(&mut b), false));
}

// ------------------------------------------------------------------ .pbix (dependiente)

use pbi_formats::datamodel::{abf::Abf, read_tables, xpress9, TableData, Value as DV};

fn leer_datamodel(f: &Path) -> Vec<TableData> {
    let px = pbi_formats::Pbix::open(std::fs::File::open(f).unwrap()).expect("zip del pbix");
    let dm = px.read("DataModel").expect("el .pbix tiene DataModel");
    let abf = xpress9::unpack(&dm).expect("XPress9");
    read_tables(&Abf::parse(&abf).expect("ABF")).expect("tablas")
}

fn celda_igual(app: &Value, dm: &DV) -> bool {
    match (app, dm) {
        (Value::Null, DV::Null) => true,
        (Value::Number(n), DV::Int(i)) => n.as_f64().map_or(false, |x| (x - *i as f64).abs() < 1e-9),
        (Value::Number(n), DV::Float(f)) => n.as_f64().map_or(false, |x| (x - f).abs() <= 1e-9 * x.abs().max(1.0)),
        (Value::Number(n), DV::Currency(c)) => n.as_f64().map_or(false, |x| (x - *c as f64 / 1e4).abs() < 1e-6),
        (Value::String(s), DV::Str(t)) => s == t,
        (Value::Bool(b), DV::Bool(c)) => b == c,
        (Value::String(_), DV::Date(_)) => true, // fechas: se comprueba presencia, no el formato
        (Value::String(s), DV::Float(_) | DV::Int(_)) => s.parse::<f64>().is_ok(),
        _ => false,
    }
}

fn comparar_pbix(a: &mut App, f: &Path) -> Vec<String> {
    let dm = leer_datamodel(f);
    let mut d = vec![];
    let (_, m) = call(a, "GET", "/api/model", Value::Null);
    for t in m["tables"].as_array().into_iter().flatten() {
        let n = t["name"].as_str().unwrap();
        let (_, data) = call(a, "GET", &format!("/api/table?name={}&limit=1000000", n.replace(' ', "%20")), Value::Null);
        let Some(u) = dm.iter().find(|u| u.name == n) else {
            d.push(format!("falta la tabla {n} en el DataModel"));
            continue;
        };
        let cols = data["columns"].as_array().unwrap();
        if u.rows() != data["rows"].as_array().unwrap().len() {
            d.push(format!("{n}: {} filas vs {}", data["rows"].as_array().unwrap().len(), u.rows()));
            continue;
        }
        for (ci, c) in cols.iter().enumerate() {
            let Some(uc) = u.columns.iter().find(|x| x.name == c.as_str().unwrap()) else {
                d.push(format!("{n}: falta la columna {c}"));
                continue;
            };
            for (ri, row) in data["rows"].as_array().unwrap().iter().enumerate() {
                if !celda_igual(&row[ci], &uc.values[ri]) {
                    d.push(format!("{n}[{c}] fila {ri}: {} vs {:?}", row[ci], uc.values[ri]));
                    break;
                }
            }
        }
    }
    d
}

#[test]
fn dependiente_pbix_exporta_datos_en_datamodel() {
    let mut a = rich_app();
    let f = tmp("pbix_out").join("Rico.pbix");
    let r = a.export_pbix(&f.to_string_lossy(), false, "").unwrap_or_else(|e| panic!("exportar pbix: {e:?}"));
    eprintln!("INFO pbix: {}", r["summary"]);
    let px = pbi_formats::Pbix::open(std::fs::File::open(&f).unwrap()).expect("zip");
    for p in ["DataModel", "[Content_Types].xml", "Version", "Metadata"] {
        assert!(px.part(p).is_some(), "falta la parte {p}: {:?}", px.parts.iter().map(|p| &p.name).collect::<Vec<_>>());
    }
    ok_or_panic("pbix datos del DataModel == modelo", comparar_pbix(&mut a, &f));
    assert!(a.export_pbix(&f.to_string_lossy(), false, "").is_err(), "no debe sobrescribir sin replace");
}

#[test]
fn enteros_grandes_se_guardan_exactos_en_binam_y_pbix() {
    let mut app = local_app();
    let ids = [
        -9_007_199_254_740_993_i64,
        -9_007_199_254_740_992,
        -9_007_199_254_740_991,
        9_007_199_254_740_991,
        9_007_199_254_740_992,
        9_007_199_254_740_993,
        1_i64 << 60,
        i64::MIN,
        i64::MAX,
    ];
    app.open_project(&json!({
        "tables": {"T": {"columns": [{"name": "Id", "values": ids}]}},
        "relationships": [], "measures": {}
    })).unwrap();

    let (status, saved) = call(&mut app, "GET", "/api/project", Value::Null);
    assert_eq!(status, 200);
    let mut reopened = App::new();
    reopened.open_project(&saved).unwrap();
    let (_, table) = call(&mut reopened, "GET", "/api/table?name=T", Value::Null);
    for (row, &id) in table["rows"].as_array().unwrap().iter().zip(&ids) {
        if id.unsigned_abs() > 1_u64 << 53 {
            assert_eq!(row[0].as_i64(), Some(id));
        } else {
            assert_eq!(row[0].as_f64(), Some(id as f64));
        }
    }
    assert_eq!(table["rows"].as_array().unwrap().len(), ids.len());

    let path = tmp("pbix_enteros").join("Enteros.pbix");
    app.export_pbix(&path.to_string_lossy(), false, "").unwrap();
    let tables = leer_datamodel(&path);
    let col = &tables[0].columns[0];
    assert_eq!(col.data_type, 6);
    assert_eq!(col.values, ids.map(DV::Int));
}

#[test]
fn dependiente_pbix_importa_abrir_un_pbix() {
    // Estado actual: Abrir .pbix en la app esta «proximamente». Si esto empieza a pasar, esta prueba lo detectara.
    let mut a = rich_app();
    let f = tmp("pbix_imp").join("Rico.pbix");
    a.export_pbix(&f.to_string_lossy(), false, "").unwrap_or_else(|e| panic!("exportar pbix: {e:?}"));
    let mut b = local_app();
    match open_trusted(&mut b, &f) {
        Err((st, m)) => panic!("NO SOPORTADO: abrir .pbix -> {st}: {m}"),
        Ok(_) => {
            let before = snap(&mut a);
            ok_or_panic("pbix ida y vuelta (modelo+datos)", diff(&before, &snap(&mut b), true));
        }
    }
}

#[test]
fn dependiente_pbix_lector_rechaza_basura() {
    let d = tmp("pbix_bad");
    let f = d.join("fake.pbix");
    std::fs::copy(fx("fake.pbix"), &f).unwrap();
    // un zip que no es un .pbix valido: no debe provocar panico
    if let Ok(px) = pbi_formats::Pbix::open(std::fs::File::open(&f).unwrap()) {
        assert!(px.read("DataModel").is_none() || xpress9::unpack(&px.read("DataModel").unwrap()).is_err());
    }
}

// ------------------------------------------------------------------ CSV / TSV

#[test]
fn csv_importa_tipos_y_casos_limite() {
    let t = parse_csv_typed(RICH_CSV, "en-US").expect("csv");
    let names: Vec<_> = t.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names, ["Id", "Nombre", "Precio", "Fecha", "Activo", "Nota"]);
    assert!(t.iter().all(|c| c.2.len() == 3), "3 filas (el salto de linea dentro de comillas no parte la fila)");
}

fn tabla_a_csv(a: &mut App, name: &str, delim: char) -> String {
    let (_, d) = call(a, "GET", &format!("/api/table?name={name}&limit=1000000"), Value::Null);
    let q = |s: &str| if s.contains(delim) || s.contains('"') || s.contains('\n') { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let mut out = d["columns"].as_array().unwrap().iter().map(|c| q(c.as_str().unwrap())).collect::<Vec<_>>().join(&delim.to_string()) + "\r\n";
    for r in d["rows"].as_array().unwrap() {
        out += &r.as_array().unwrap().iter().map(|v| match v { Value::Null => String::new(), Value::String(s) => q(s), o => o.to_string() }).collect::<Vec<_>>().join(&delim.to_string());
        out += "\r\n";
    }
    out
}

fn csv_ida_y_vuelta(delim: char, bom: bool) {
    let mut a = rich_app();
    let before = snap(&mut a);
    let mut text = tabla_a_csv(&mut a, "Tipos", delim);
    if bom {
        text.insert(0, '\u{feff}');
    }
    let mut b = local_app();
    let r = b.handle("POST", "/api/import/csv?name=Tipos&culture=en-US", text.as_bytes());
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let after = snap(&mut b);
    assert_eq!(before.tables["Tipos"], after.tables["Tipos"], "tabla Tipos tras exportar con {delim:?} (bom={bom}) y reimportar");
}

#[test]
fn csv_ida_y_vuelta_coma() {
    csv_ida_y_vuelta(',', false);
}
#[test]
fn csv_ida_y_vuelta_coma_bom() {
    csv_ida_y_vuelta(',', true);
}
#[test]
fn tsv_ida_y_vuelta_tabulador() {
    csv_ida_y_vuelta('\t', false);
}
#[test]
fn csv_ida_y_vuelta_punto_y_coma() {
    csv_ida_y_vuelta(';', false);
}

#[test]
fn csv_importa_fixtures_por_m_y_por_api() {
    // lector M (Csv.Document) y lector del servidor sobre el mismo archivo deben dar el mismo numero de filas/columnas
    let mut a = local_app();
    for f in ["q.csv", "semi.csv", "bom.csv", "extra.csv"] {
        let path = fx(f);
        let text = std::fs::read_to_string(&path).unwrap();
        let t = match parse_csv_typed(&text, "en-US") {
            Ok(t) => t,
            Err(e) => {
                eprintln!("INFO {f}: el servidor no lo importa: {e}");
                continue;
            }
        };
        let (st, j) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Csv.Document(File.Contents(\"{path}\"), [Delimiter=\"{}\"])", if f == "semi.csv" { ";" } else { "," }), "limit": 1000 }));
        assert_eq!(st, 200, "{f}: {j}");
        let m_rows = j["rows"].as_array().map_or(0, |r| r.len());
        let api_rows = t.first().map_or(0, |c| c.2.len());
        // M sin promover encabezados: una fila mas
        assert_eq!(m_rows, api_rows + 1, "{f}: filas M (con cabecera) {m_rows} vs servidor {api_rows}");
    }
}

// ------------------------------------------------------------------ xlsx (importacion; la exportacion esta en ui_matrix.mjs)

fn m_run(a: &mut App, m: &str) -> Value {
    let (st, j) = call(a, "POST", "/api/m/run", json!({ "m": m, "limit": 100000 }));
    assert_eq!(st, 200, "{m}: {j}");
    assert!(j["error"].is_null(), "{m}: {j}");
    j
}

#[test]
fn xlsx_importa_igual_que_openpyxl() {
    let py_ok = std::process::Command::new("python").args(["-I", "-c", "import openpyxl"]).status().map_or(false, |s| s.success());
    if !py_ok {
        eprintln!("SKIP: sin openpyxl");
        return;
    }
    let mut a = local_app();
    for f in ["book_openpyxl.xlsx", "book_lo.xlsx"] {
        let path = fx(f);
        let o = std::process::Command::new("python")
            .args(["-I", "-c", "import sys,json,openpyxl\nwb=openpyxl.load_workbook(sys.argv[1],data_only=True)\nws=wb.worksheets[0]\nprint(json.dumps([ws.title,[[c.value for c in r] for r in ws.iter_rows()]],default=str))", &path])
            .output()
            .unwrap();
        assert!(o.status.success(), "openpyxl: {}", String::from_utf8_lossy(&o.stderr));
        let py: Value = serde_json::from_slice(&o.stdout).unwrap();
        let py_rows = py[1].as_array().unwrap();
        let j = m_run(&mut a, &format!("Excel.Workbook(File.Contents(\"{path}\"), true){{0}}[Data]"));
        let rows = j["rows"].as_array().unwrap();
        assert_eq!(rows.len() + 1, py_rows.len(), "{f}: filas (M con cabecera promovida +1 vs openpyxl)");
        assert_eq!(j["columns"].as_array().map_or(0, |c| c.len()), py_rows[0].as_array().unwrap().len(), "{f}: columnas");
    }
}

#[test]
fn xlsx_a_modelo_por_consulta_m() {
    let mut a = local_app();
    let path = fx("book_openpyxl.xlsx");
    let (st, j) = call(&mut a, "POST", "/api/queries", json!({ "load": true, "name": "Hoja", "m": format!("let S = Excel.Workbook(File.Contents(\"{path}\"), true) in S{{0}}[Data]") }));
    assert_eq!(st, 200, "{j}");
    let s = snap(&mut a);
    assert!(s.tables.get("Hoja").map_or(false, |t| !t.1.is_empty()), "la consulta Excel carga filas en el modelo: {:?}", s.tables.keys());
}

// ------------------------------------------------------------------ Parquet (importacion; no hay exportador)

#[test]
fn parquet_importa_todos_los_codecs_igual_que_plain() {
    let mut a = local_app();
    let base = m_run(&mut a, &format!("Parquet.Document(File.Contents(\"{}\"))", fx("plain.parquet")));
    assert!(base["rows"].as_array().map_or(0, |r| r.len()) > 0);
    // brotli no esta soportado (documentado, ratchet de pq_m formats): aqui no hay fixtures brotli
    for f in ["gzip", "zstd", "lz4", "dict_snappy", "v2", "delta", "multi_rg"] {
        let (st, j) = call(&mut a, "POST", "/api/m/run", json!({ "m": format!("Parquet.Document(File.Contents(\"{}\"))", fx(&format!("{f}.parquet"))), "limit": 100000 }));
        assert_eq!(st, 200, "{f}: {j}");
        assert!(j["error"].is_null(), "{f}: {j}");
        if matches!(f, "gzip" | "zstd" | "lz4" | "dict_snappy" | "v2") {
            assert_eq!(j["rows"], base["rows"], "{f}.parquet difiere de plain.parquet");
        }
    }
}

#[test]
fn parquet_a_modelo_y_pbit_conserva_la_consulta() {
    let mut a = local_app();
    let path = fx("plain.parquet");
    let (st, j) = call(&mut a, "POST", "/api/queries", json!({ "load": true, "name": "P", "m": format!("Parquet.Document(File.Contents(\"{path}\"))") }));
    assert_eq!(st, 200, "{j}");
    let before = snap(&mut a);
    assert!(!before.tables["P"].1.is_empty());
    let f = tmp("parquet_pbit").join("P.pbit");
    a.export_pbit(&f.to_string_lossy(), false, "").unwrap_or_else(|e| panic!("exportar pbit: {e:?}"));
    let mut b = local_app();
    import(&mut b, &f);
    ok_or_panic("parquet -> pbit -> modelo (datos recargados por M)", diff(&before, &snap(&mut b), true));
}

#[test]
fn parquet_exporta_no_soportado() {
    // No existe ningun exportador Parquet en el servidor ni en la interfaz.
    let src = std::fs::read_to_string(root().join("crates/binam/web/chrome.js")).unwrap_or_default();
    let ex = std::fs::read_to_string(root().join("crates/binam/web/pbfile.js")).unwrap_or_default();
    assert!(!src.to_lowercase().contains("exportparquet") && !ex.to_lowercase().contains("exportparquet"), "ahora hay un exportador Parquet: ampliar la matriz");
}
