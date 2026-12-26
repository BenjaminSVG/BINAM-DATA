//! Banco de pruebas de ida y vuelta SEMANTICO (tarea REA, notes/61-roundtrip.md).
//! Para cada archivo del corpus (.pbix guardados por Desktop; COPIAS, solo lectura): abre con la API real de Binam Data y exporta
//! (`export_pbix`, `export_pbit`, `export_pbip`, `export_model` bim/tmdl); compara contra el ORIGINAL parte por parte:
//!  (1) Report/Layout: JSON canonico (claves ordenadas, cadenas JSON anidadas expandidas), diferencias por ruta;
//!  (2) modelo: tablas, columnas, medidas, relaciones, jerarquias, roles, particiones/M (lector ABF propio vs. el modelo reescrito);
//!  (3) partes del zip: nombres, orden, compresion, Content_Types, rels, contenido (identica/equivalente/regenerada);
//!  (4) .pbit: partes y DataModelSchema frente a lo medido de Desktop 2.160 (notes/36) y el Layout/modelo del original.
//! No arregla nada: mide. Escribe `informe.json` + `informe.md` en `OBI_RT_OUT` (por omision `D:\obi-build\rea2`) y aplica el RATCHET
//! `oracle/roundtrip/ratchet.json` (nº de diferencias por archivo y categoria; solo puede bajar). `OBI_RT_UPDATE=1` reescribe el ratchet
//! (solo baja valores existentes y anade archivos/categorias nuevas; nunca sube uno existente).
//! Gate: `BINAM_RT_DIR` = lista (separada por `;`) de archivos o carpetas con .pbix. Sin definir: SALTADO. Necesita `binam-data-convert` (BINAM_CONVERT).
//! `OBI_RT_MAX_MB` (80 por omision) salta archivos mayores; `OBI_RT_ONLY` = subcadena del nombre para filtrar.

use binam::App;
use pbi_formats::datamodel::{abf::Abf, model_read, read_tables, xpress9, TableData};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

#[path = "../../../oracle/roundtrip/desktop.rs"]
mod desktop;

// ───────────────────────────── utilidades ─────────────────────────────

fn local_app() -> App {
    pq_m::allow_files(true);
    let mut a = App::new();
    a.local = true;
    a
}

fn import(app: &mut App, path: &str) -> Result<(), String> {
    let r = app.import_pbix(path).map_err(|e| format!("{e:?}"))?;
    if r["status"] == "pending_confirmation" {
        let want: Vec<String> = r["external_paths"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        app.import_pbix_checked(path, Some(&want)).map_err(|e| format!("{e:?}"))?;
    }
    Ok(())
}

#[derive(Clone)]
struct Part {
    bytes: Vec<u8>,
    method: String,
}

/// (orden de entradas, partes por nombre)
fn zip_parts(bytes: &[u8]) -> Result<(Vec<String>, BTreeMap<String, Part>), String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (mut order, mut m) = (vec![], BTreeMap::new());
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.into_owned();
        if name.ends_with('/') {
            continue;
        }
        let method = format!("{:?}", f.compression());
        let mut b = Vec::new();
        f.read_to_end(&mut b).map_err(|e| e.to_string())?;
        order.push(name.clone());
        m.insert(name, Part { bytes: b, method });
    }
    Ok((order, m))
}

fn decode(b: &[u8]) -> String {
    if b.starts_with(&[0xFF, 0xFE]) || (b.len() > 3 && b[1] == 0 && b[3] == 0) {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u).trim_start_matches('\u{FEFF}').to_string()
    } else {
        String::from_utf8_lossy(b).trim_start_matches('\u{FEFF}').to_string()
    }
}

fn norm_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// JSON canonico: claves ordenadas (BTreeMap de serde_json) y cadenas que contienen JSON expandidas recursivamente.
fn expand(v: &Value) -> Value {
    match v {
        Value::String(s) => {
            let t = s.trim();
            if (t.starts_with('{') && t.ends_with('}')) || (t.starts_with('[') && t.ends_with(']')) {
                if let Ok(p) = serde_json::from_str::<Value>(t) {
                    return expand(&p);
                }
            }
            v.clone()
        }
        Value::Array(a) => Value::Array(a.iter().map(expand).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), expand(x))).collect()),
        _ => v.clone(),
    }
}

/// Clave de identidad de un elemento de lista de objetos (para no comparar por indice).
fn ident(v: &Value) -> Option<String> {
    let o = v.as_object()?;
    for k in ["name", "id"] {
        if let Some(s) = o.get(k).and_then(|x| x.as_str()) {
            return Some(s.to_string());
        }
    }
    // visualContainers del Layout legacy: la identidad vive en config.name
    if let Some(s) = o.get("config").and_then(|c| c.get("name")).and_then(|x| x.as_str()) {
        return Some(s.to_string());
    }
    None
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 90 {
        format!("{}…", s.chars().take(90).collect::<String>())
    } else {
        s
    }
}

/// Diferencias por ruta: (ruta, tipo, detalle). tipo: `lost` (solo en a), `added` (solo en b), `changed`.
fn jdiff(a: &Value, b: &Value, path: &str, out: &mut Vec<(String, &'static str, String)>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                let p = if path.is_empty() { k.to_string() } else { format!("{path}.{k}") };
                match (x.get(k), y.get(k)) {
                    (Some(l), Some(r)) => jdiff(l, r, &p, out),
                    (Some(l), None) => out.push((p, "lost", short(l))),
                    (None, Some(r)) => out.push((p, "added", short(r))),
                    _ => {}
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            let keyed = !x.is_empty() && x.iter().chain(y.iter()).all(|e| ident(e).is_some());
            let uniq = keyed && {
                let kx: BTreeSet<String> = x.iter().filter_map(ident).collect();
                let ky: BTreeSet<String> = y.iter().filter_map(ident).collect();
                kx.len() == x.len() && ky.len() == y.len()
            };
            if uniq {
                let mx: BTreeMap<String, &Value> = x.iter().map(|e| (ident(e).unwrap(), e)).collect();
                let my: BTreeMap<String, &Value> = y.iter().map(|e| (ident(e).unwrap(), e)).collect();
                let keys: BTreeSet<&String> = mx.keys().chain(my.keys()).collect();
                for k in keys {
                    let p = format!("{path}[{k}]");
                    match (mx.get(k), my.get(k)) {
                        (Some(l), Some(r)) => jdiff(l, r, &p, out),
                        (Some(l), None) => out.push((p, "lost", short(l))),
                        (None, Some(r)) => out.push((p, "added", short(r))),
                        _ => {}
                    }
                }
                // el orden de identidades cuenta como una diferencia (z-order de visuales, orden de paginas)
                let ox: Vec<String> = x.iter().filter_map(ident).filter(|k| my.contains_key(k)).collect();
                let oy: Vec<String> = y.iter().filter_map(ident).filter(|k| mx.contains_key(k)).collect();
                if ox != oy {
                    out.push((format!("{path}#orden"), "changed", format!("{} elementos comunes en otro orden", ox.len())));
                }
            } else {
                for i in 0..x.len().max(y.len()) {
                    let p = format!("{path}[{i}]");
                    match (x.get(i), y.get(i)) {
                        (Some(l), Some(r)) => jdiff(l, r, &p, out),
                        (Some(l), None) => out.push((p, "lost", short(l))),
                        (None, Some(r)) => out.push((p, "added", short(r))),
                        _ => {}
                    }
                }
            }
        }
        _ => {
            if a != b {
                out.push((path.to_string(), "changed", format!("{} → {}", short(a), short(b))));
            }
        }
    }
}

// ───────────────────────────── resultado por archivo ─────────────────────────────

#[derive(Default)]
struct Diffs {
    cats: BTreeMap<String, Vec<String>>,
}
impl Diffs {
    fn add(&mut self, cat: &str, line: String) {
        self.cats.entry(cat.to_string()).or_default().push(line);
    }
    fn counts(&self) -> BTreeMap<String, usize> {
        self.cats.iter().map(|(k, v)| (k.clone(), v.len())).collect()
    }
    fn json(&self) -> Value {
        let mut m = serde_json::Map::new();
        for (k, v) in &self.cats {
            // desglose por (prefijo de la ruta, tipo): p. ej. `colprop lost`, `config changed`
            let mut by: BTreeMap<String, usize> = BTreeMap::new();
            for l in v {
                let (path, rest) = l.split_once(" [").unwrap_or((l.as_str(), ""));
                let pre = path.split(|c| c == '/' || c == '.' || c == '[').next().unwrap_or("");
                let kind = rest.split(']').next().unwrap_or("");
                *by.entry(format!("{pre} {kind}")).or_default() += 1;
            }
            m.insert(k.clone(), json!({ "count": v.len(), "by_kind": by, "first20": v.iter().take(20).collect::<Vec<_>>() }));
            if k.starts_with("desktop.") {
                m.get_mut(k).unwrap()["details"] = json!(v);
            }
        }
        Value::Object(m)
    }
}

/// Categoria de una diferencia del Layout segun la ruta JSON.
fn layout_cat(path: &str, kind: &str) -> &'static str {
    let p = path.to_ascii_lowercase();
    let in_visual = p.contains("visualcontainers[");
    // un visual entero perdido/anadido: la ruta termina en `visualContainers[<id>]`
    if in_visual && path.rsplit_once("visualContainers[").map_or(false, |(_, t)| !t.contains("].") && t.ends_with(']')) && kind != "changed" {
        return if kind == "lost" { "visuals_lost" } else { "visuals_added" };
    }
    if p.contains("bookmarks") {
        "bookmarks"
    } else if p.contains("theme") {
        "themes"
    } else if p.contains("resourcepackages") || p.contains("registeredresources") {
        "resources"
    } else if p.contains("filters") {
        "filters"
    } else if p.contains(".objects") || p.contains("vcobjects") {
        "objects"
    } else if p.ends_with(".x") || p.ends_with(".y") || p.ends_with(".z") || p.ends_with(".width") || p.ends_with(".height") || p.ends_with(".tabordersh") || p.contains("#orden") {
        "position_z"
    } else if p.contains("query") || p.contains("datatransforms") || p.contains("prototypequery") {
        "query"
    } else if in_visual {
        "visual_other"
    } else {
        "layout_other"
    }
}

fn layout_of(parts: &BTreeMap<String, Part>) -> Option<Value> {
    let p = parts.get("Report/Layout")?;
    serde_json::from_str::<Value>(&decode(&p.bytes)).ok().map(|v| expand(&v))
}

/// Diferencias de Layout a -> b, agrupadas en `<prefix>.<categoria>`.
fn diff_layout(prefix: &str, a: &Value, b: &Value, d: &mut Diffs) {
    let mut out = vec![];
    jdiff(a, b, "", &mut out);
    for (p, k, det) in out {
        d.add(&format!("{prefix}.{}", layout_cat(&p, k)), format!("{p} [{k}] {det}"));
    }
}

fn layout_inventory(l: &Value) -> Value {
    let secs = l["sections"].as_array().cloned().unwrap_or_default();
    let vis: usize = secs.iter().map(|s| s["visualContainers"].as_array().map_or(0, Vec::len)).sum();
    json!({ "pages": secs.len(), "visuals": vis })
}

// ───────────────────────────── resumen del modelo ─────────────────────────────

type Summary = BTreeMap<String, String>;

fn nm(s: &str) -> String {
    norm_ws(s)
}

fn agg_name(a: i64) -> &'static str {
    ["default", "default", "none", "sum", "min", "max", "count", "average", "distinctCount"].get(a as usize).copied().unwrap_or("?")
}

fn dtype_code(s: &str) -> String {
    match s {
        "string" => "2",
        "int64" => "6",
        "double" => "8",
        "dateTime" => "9",
        "decimal" => "10",
        "boolean" => "11",
        "binary" => "17",
        o => o,
    }
    .to_string()
}

fn summary_of_abf(tables: &[TableData], info: &model_read::ModelInfo) -> Summary {
    let mut m = Summary::new();
    let internal = |n: &str| n.starts_with("H$") || n.starts_with("R$") || n.starts_with("U$");
    for t in tables.iter().filter(|t| !internal(&t.name)) {
        m.insert(format!("table/{}", t.name), String::new());
        m.insert(format!("rows/{}", t.name), t.rows().to_string());
        for c in &t.columns {
            m.insert(format!("col/{}/{}", t.name, c.name), c.data_type.to_string());
        }
    }
    for t in info.hidden_tables.iter().filter(|t| !internal(t)) {
        m.insert(format!("tablehidden/{t}"), "1".into());
    }
    for (t, c) in &info.hidden_columns {
        m.insert(format!("colhidden/{t}/{c}"), "1".into());
    }
    for (t, c, by) in &info.sort_columns {
        m.insert(format!("colsort/{t}/{c}"), by.clone());
    }
    for p in &info.column_props {
        let summ = p.summarize_by.map(agg_name).filter(|s| *s != "default").unwrap_or("");
        let v = format!(
            "fmt={};summ={};desc={};folder={};cat={};key={}",
            p.format.clone().unwrap_or_default(),
            summ,
            p.description.clone().unwrap_or_default(),
            p.folder.clone().unwrap_or_default(),
            p.data_category.clone().unwrap_or_default(),
            p.is_key
        );
        if v != "fmt=;summ=;desc=;folder=;cat=;key=false" {
            m.insert(format!("colprop/{}/{}", p.table, p.name), v);
        }
    }
    for (t, d, c) in &info.table_props {
        let v = format!("desc={};cat={}", d.clone().unwrap_or_default(), c.clone().unwrap_or_default());
        if v != "desc=;cat=" {
            m.insert(format!("tableprop/{t}"), v);
        }
    }
    for x in &info.measures {
        m.insert(format!("measure/{}/{}", x.table, x.name), nm(&x.expression));
        let v = format!("fmt={};hidden={};desc={};folder={}", x.format.clone().unwrap_or_default(), x.hidden, x.description.clone().unwrap_or_default(), x.folder.clone().unwrap_or_default());
        m.insert(format!("measureprop/{}/{}", x.table, x.name), v);
    }
    for r in &info.relationships {
        m.insert(format!("rel/{}[{}]>{}[{}]", r.from_table, r.from_column, r.to_table, r.to_column), format!("active={};both={};card={}", r.active, r.both, r.cardinality));
    }
    for h in &info.hierarchies {
        let lv: Vec<String> = h.levels.iter().map(|(o, n, c)| format!("{o}:{n}={c}")).collect();
        m.insert(format!("hier/{}/{}", h.table, h.name), format!("hidden={};{}", h.hidden, lv.join(",")));
    }
    for v in &info.variations {
        m.insert(format!("variation/{}/{}", v.table, v.column), format!("{}/{}", v.hierarchy_table, v.hierarchy));
    }
    for (t, c, e) in &info.calc_columns {
        m.insert(format!("calccol/{t}/{c}"), nm(e));
    }
    for (t, e) in &info.calc_tables {
        m.insert(format!("calctable/{t}"), nm(e));
    }
    let mut per_table: BTreeMap<&str, usize> = BTreeMap::new();
    // La M sintética de la instantánea es un detalle del contenedor. La
    // pérdida de DirectQuery se sigue midiendo en partmode y datasource.
    let fallbacks: Value = info.annotation(pbi_formats::datamodel::model_write::PARTITION_FALLBACKS_ANNOTATION)
        .and_then(|raw| serde_json::from_str(raw).ok()).unwrap_or_default();
    for (t, e) in &info.m_partitions {
        if fallbacks.as_array().into_iter().flatten().any(|entry|
            entry["code"] == "OBC450" && entry["table"].as_str() == Some(t)
                && entry["syntheticExpression"] == true
        ) {
            continue;
        }
        let i = per_table.entry(t.as_str()).or_default();
        m.insert(format!("part/{t}#{i}"), nm(e));
        *i += 1;
    }
    for (t, mo) in &info.partition_modes {
        m.insert(format!("partmode/{t}"), mo.to_string());
    }
    for p in &info.parameters {
        m.insert(format!("expr/{}", p.name), nm(&p.expression));
    }
    for r in &info.roles {
        if r.table.is_empty() {
            m.insert(format!("role_definition/{}", r.role), String::new());
        } else {
            m.insert(format!("role/{}/{}", r.role, r.table), nm(&r.filter.clone().unwrap_or_default()));
        }
    }
    for d in &info.data_sources {
        m.insert(format!("datasource/{}", d.name), d.connection_string.clone().unwrap_or_default());
    }
    if let Some(c) = &info.culture {
        m.insert("model/culture".into(), c.clone());
    }
    m
}

fn lines(v: &Value) -> String {
    match v {
        Value::String(s) => nm(s),
        Value::Array(a) => nm(&a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("\n")),
        _ => String::new(),
    }
}

fn card_of(r: &Value) -> String {
    let f = r["fromCardinality"].as_str().unwrap_or("many");
    let t = r["toCardinality"].as_str().unwrap_or("one");
    let c = |s: &str| if s == "one" { "1" } else { "M" };
    format!("{}:{}", c(f), c(t))
}

/// Mismo resumen a partir de un DataModelSchema/BIM (TMSL). Sin filas ni tipos de particion de Desktop.
fn summary_of_tmsl(j: &Value) -> Summary {
    let mut m = Summary::new();
    let model = &j["model"];
    for t in model["tables"].as_array().into_iter().flatten() {
        let tn = t["name"].as_str().unwrap_or("");
        m.insert(format!("table/{tn}"), String::new());
        if t["isHidden"] == true {
            m.insert(format!("tablehidden/{tn}"), "1".into());
        }
        let td = t["description"].as_str().unwrap_or("");
        let tc = t["dataCategory"].as_str().unwrap_or("");
        if !td.is_empty() || !tc.is_empty() {
            m.insert(format!("tableprop/{tn}"), format!("desc={td};cat={tc}"));
        }
        for c in t["columns"].as_array().into_iter().flatten() {
            let cn = c["name"].as_str().unwrap_or("");
            if c["type"] == "rowNumber" {
                continue;
            }
            m.insert(format!("col/{tn}/{cn}"), dtype_code(c["dataType"].as_str().unwrap_or("")));
            if c["isHidden"] == true {
                m.insert(format!("colhidden/{tn}/{cn}"), "1".into());
            }
            if let Some(by) = c["sortByColumn"].as_str() {
                m.insert(format!("colsort/{tn}/{cn}"), by.to_string());
            }
            if c["type"] == "calculated" {
                m.insert(format!("calccol/{tn}/{cn}"), lines(&c["expression"]));
            }
            let summ = c["summarizeBy"].as_str().filter(|s| *s != "default").unwrap_or("");
            let v = format!(
                "fmt={};summ={};desc={};folder={};cat={};key={}",
                c["formatString"].as_str().unwrap_or(""),
                summ,
                c["description"].as_str().unwrap_or(""),
                c["displayFolder"].as_str().unwrap_or(""),
                c["dataCategory"].as_str().unwrap_or(""),
                c["isKey"] == true
            );
            if v != "fmt=;summ=;desc=;folder=;cat=;key=false" {
                m.insert(format!("colprop/{tn}/{cn}"), v);
            }
        }
        for x in t["measures"].as_array().into_iter().flatten() {
            let n = x["name"].as_str().unwrap_or("");
            m.insert(format!("measure/{tn}/{n}"), lines(&x["expression"]));
            m.insert(
                format!("measureprop/{tn}/{n}"),
                format!("fmt={};hidden={};desc={};folder={}", x["formatString"].as_str().unwrap_or(""), x["isHidden"] == true, x["description"].as_str().unwrap_or(""), x["displayFolder"].as_str().unwrap_or("")),
            );
        }
        for h in t["hierarchies"].as_array().into_iter().flatten() {
            let n = h["name"].as_str().unwrap_or("");
            let lv: Vec<String> = h["levels"].as_array().into_iter().flatten().map(|l| format!("{}:{}={}", l["ordinal"].as_i64().unwrap_or(0), l["name"].as_str().unwrap_or(""), l["column"].as_str().unwrap_or(""))).collect();
            m.insert(format!("hier/{tn}/{n}"), format!("hidden={};{}", h["isHidden"] == true, lv.join(",")));
        }
        for (i, p) in t["partitions"].as_array().into_iter().flatten().enumerate() {
            match p["source"]["type"].as_str() {
                Some("m") => {
                    m.insert(format!("part/{tn}#{i}"), lines(&p["source"]["expression"]));
                    m.insert(format!("partmode/{tn}"), match p["mode"].as_str() { Some("directQuery") => "1", Some("dual") => "4", _ => "0" }.to_string());
                }
                Some("calculated") => {
                    m.insert(format!("calctable/{tn}"), lines(&p["source"]["expression"]));
                }
                _ => {}
            }
        }
    }
    for r in model["relationships"].as_array().into_iter().flatten() {
        let k = format!("rel/{}[{}]>{}[{}]", r["fromTable"].as_str().unwrap_or(""), r["fromColumn"].as_str().unwrap_or(""), r["toTable"].as_str().unwrap_or(""), r["toColumn"].as_str().unwrap_or(""));
        m.insert(k, format!("active={};both={};card={}", r["isActive"] != false, r["crossFilteringBehavior"] == "bothDirections", card_of(r)));
    }
    for e in model["expressions"].as_array().into_iter().flatten() {
        m.insert(format!("expr/{}", e["name"].as_str().unwrap_or("")), lines(&e["expression"]));
    }
    for r in model["roles"].as_array().into_iter().flatten() {
        if r["tablePermissions"].as_array().is_none_or(Vec::is_empty) {
            m.insert(format!("role_definition/{}", r["name"].as_str().unwrap_or("")), String::new());
        }
        for tp in r["tablePermissions"].as_array().into_iter().flatten() {
            m.insert(format!("role/{}/{}", r["name"].as_str().unwrap_or(""), tp["name"].as_str().unwrap_or("")), lines(&tp["filterExpression"]));
        }
    }
    if let Some(c) = model["culture"].as_str() {
        m.insert("model/culture".into(), c.to_string());
    }
    m
}

fn model_cat(key: &str) -> &'static str {
    let k = key.split('/').next().unwrap_or("");
    match k {
        "table" | "tablehidden" | "tableprop" | "rows" => "tables",
        "col" | "colprop" | "colhidden" | "colsort" | "calccol" => "columns",
        "measure" | "measureprop" => "measures",
        "rel" => "relationships",
        "hier" | "variation" => "hierarchies",
        "role" => "roles",
        "role_definition" => "roles_without_table_permissions",
        "part" | "partmode" | "calctable" | "expr" | "datasource" => "partitions_m",
        _ => "model_other",
    }
}

/// Diferencias del modelo a -> b. `skip_rows`: las filas no viajan en TMSL. `ignore`: prefijos de clave a ignorar (no comparables).
fn diff_model(prefix: &str, a: &Summary, b: &Summary, skip: &[&str], d: &mut Diffs) {
    let skipped = |k: &str| skip.iter().any(|s| k.starts_with(s));
    let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    for k in keys {
        if skipped(k) {
            continue;
        }
        let cat = format!("{prefix}.{}", model_cat(k));
        match (a.get(k), b.get(k)) {
            (Some(x), Some(y)) if x != y => d.add(&cat, format!("{k} [changed] {} → {}", short(&json!(x)), short(&json!(y)))),
            (Some(x), None) => d.add(&cat, format!("{k} [lost] {}", short(&json!(x)))),
            (None, Some(y)) => d.add(&cat, format!("{k} [added] {}", short(&json!(y)))),
            _ => {}
        }
    }
}

fn model_of_pbix(bytes: &[u8]) -> Result<Summary, String> {
    let dm = pbi_formats::pbix_write::datamodel_of_pbix(bytes)?;
    let abf_bytes = xpress9::unpack(&dm).map_err(|e| e.to_string())?;
    drop(dm);
    let abf = Abf::parse(&abf_bytes).map_err(|e| e.to_string())?;
    let tables = read_tables(&abf).map_err(|e| e.to_string())?;
    let info = model_read::read_info(&abf).map_err(|e| e.to_string())?;
    Ok(summary_of_abf(&tables, &info))
}

// ───────────────────────────── partes del zip ─────────────────────────────

fn content_types(p: &BTreeMap<String, Part>, common: &BTreeMap<String, Part>) -> BTreeSet<String> {
    let mut defaults = BTreeMap::new();
    let mut overrides = BTreeMap::new();
    if let Some(ct) = p.get("[Content_Types].xml") {
        let t = decode(&ct.bytes);
        fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
            tag.split_once(&format!("{name}=\""))?.1.split_once('"').map(|(value, _)| value)
        }
        for tag in t.split('<').skip(1) {
            let Some(mime) = attr(tag, "ContentType") else { continue };
            if let Some(ext) = attr(tag, "Extension") {
                defaults.insert(ext.to_ascii_lowercase(), mime.to_string());
            } else if let Some(part) = attr(tag, "PartName") {
                overrides.insert(part.trim_start_matches('/').to_ascii_lowercase(), mime.to_string());
            }
        }
    }
    // Compara el tipo efectivo por parte. Un Override y un Default equivalentes no son una diferencia.
    // Las partes ausentes ya se cuentan en names_missing/names_added.
    p.keys().filter(|n| common.contains_key(*n) && n.as_str() != "[Content_Types].xml").filter_map(|n| {
        let mime = overrides.get(&n.to_ascii_lowercase())
            .or_else(|| n.rsplit_once('.').and_then(|(_, ext)| defaults.get(&ext.to_ascii_lowercase())))?;
        Some(format!("{n}: {mime}"))
    }).collect()
}

fn equivalent(a: &[u8], b: &[u8]) -> bool {
    let (x, y) = (decode(a), decode(b));
    if x == y {
        return true;
    }
    match (serde_json::from_str::<Value>(&x), serde_json::from_str::<Value>(&y)) {
        (Ok(p), Ok(q)) => expand(&p) == expand(&q),
        _ => norm_ws(&x) == norm_ws(&y),
    }
}

/// Compara las partes de dos zips. Devuelve (identicas+equivalentes, total del original).
fn diff_zip(prefix: &str, order_a: &[String], a: &BTreeMap<String, Part>, order_b: &[String], b: &BTreeMap<String, Part>, d: &mut Diffs, ignore_names: &[&str]) -> (usize, usize) {
    let ign = |n: &str| ignore_names.iter().any(|i| n == *i);
    let (mut same, mut total) = (0, 0);
    for (n, pa) in a {
        if ign(n) {
            continue;
        }
        total += 1;
        match b.get(n) {
            None => d.add(&format!("{prefix}.names_missing"), n.clone()),
            Some(pb) => {
                if pa.bytes == pb.bytes || equivalent(&pa.bytes, &pb.bytes) {
                    same += 1;
                } else if n != "DataModel" && n != "Report/Layout" {
                    // las partes JSON se comparan por ruta en su propia categoria
                    let (x, y) = (decode(&pa.bytes), decode(&pb.bytes));
                    match (serde_json::from_str::<Value>(&x), serde_json::from_str::<Value>(&y)) {
                        (Ok(p), Ok(q)) => {
                            let mut o = vec![];
                            jdiff(&expand(&p), &expand(&q), "", &mut o);
                            for (path, k, det) in o {
                                d.add(&format!("{prefix}.json.{n}"), format!("{path} [{k}] {det}"));
                            }
                        }
                        _ => d.add(&format!("{prefix}.content.{n}"), format!("{} → {} bytes (no JSON)", pa.bytes.len(), pb.bytes.len())),
                    }
                }
                if pa.method != pb.method {
                    d.add(&format!("{prefix}.compression"), format!("{n}: {} → {}", pa.method, pb.method));
                }
            }
        }
    }
    for n in b.keys() {
        if !a.contains_key(n) && !ign(n) {
            d.add(&format!("{prefix}.names_added"), n.clone());
        }
    }
    let oa: Vec<&String> = order_a.iter().filter(|n| b.contains_key(*n) && !ign(n)).collect();
    let ob: Vec<&String> = order_b.iter().filter(|n| a.contains_key(*n) && !ign(n)).collect();
    if oa != ob {
        let moved = oa.iter().zip(ob.iter()).filter(|(x, y)| x != y).count();
        d.add(&format!("{prefix}.order"), format!("{moved} de {} partes comunes en otra posicion; original: {:?}…", oa.len(), oa.iter().take(6).collect::<Vec<_>>()));
    }
    let (ca, cb) = (content_types(a, b), content_types(b, a));
    for x in ca.difference(&cb) {
        d.add(&format!("{prefix}.content_types"), format!("{x} [lost]"));
    }
    for x in cb.difference(&ca) {
        d.add(&format!("{prefix}.content_types"), format!("{x} [added]"));
    }
    for (n, pa) in a.iter().filter(|(n, _)| n.ends_with(".rels")) {
        if let Some(pb) = b.get(n) {
            if norm_ws(&decode(&pa.bytes)) != norm_ws(&decode(&pb.bytes)) {
                d.add(&format!("{prefix}.rels"), format!("{n} cambia"));
            }
        }
    }
    (same, total)
}

// ───────────────────────────── PBIP / TMDL ─────────────────────────────

fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, base, out);
            } else if let Ok(b) = std::fs::read(&p) {
                out.insert(p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"), b);
            }
        }
    }
}

/// Inventario del informe: ids de pagina y de visual del Layout legacy.
fn legacy_inventory(l: &Value) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut pages, mut vis) = (BTreeSet::new(), BTreeSet::new());
    for s in l["sections"].as_array().into_iter().flatten() {
        let pn = s["name"].as_str().unwrap_or("").to_string();
        pages.insert(pn.clone());
        for v in s["visualContainers"].as_array().into_iter().flatten() {
            vis.insert(format!("{pn}/{}", v["config"]["name"].as_str().unwrap_or("?")));
        }
    }
    (pages, vis)
}

/// Inventario del informe PBIR en disco: carpetas `pages/<id>/visuals/<id>`.
fn pbir_inventory(files: &BTreeMap<String, Vec<u8>>) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut pages, mut vis) = (BTreeSet::new(), BTreeSet::new());
    for n in files.keys() {
        let segs: Vec<&str> = n.split('/').collect();
        if let Some(i) = segs.iter().position(|s| *s == "pages") {
            if segs.len() > i + 2 && segs[i + 2] == "page.json" {
                pages.insert(segs[i + 1].to_string());
            }
            if segs.len() > i + 4 && segs[i + 2] == "visuals" && segs[i + 4] == "visual.json" {
                vis.insert(format!("{}/{}", segs[i + 1], segs[i + 3]));
            }
        }
    }
    (pages, vis)
}

/// Nombres de tabla/columna/medida de un arbol TMDL (analisis ligero por sangria).
fn tmdl_summary(files: &BTreeMap<String, Vec<u8>>) -> Summary {
    let mut m = Summary::new();
    for (n, b) in files {
        if !n.ends_with(".tmdl") {
            continue;
        }
        let txt = decode(b);
        let mut cur = String::new();
        for line in txt.lines() {
            let t = line.trim_start();
            let indent = line.len() - t.len();
            let tabs = line.chars().take_while(|c| *c == '\t').count().max(indent / 4);
            let (kw, rest) = t.split_once(' ').unwrap_or((t, ""));
            let name = rest.trim().trim_matches('\'').split(" =").next().unwrap_or("").trim().trim_matches('\'').to_string();
            match (kw, tabs) {
                ("table", 0) => {
                    cur = name.clone();
                    m.insert(format!("table/{name}"), String::new());
                }
                ("column", 1) if !cur.is_empty() => {
                    m.insert(format!("col/{cur}/{name}"), String::new());
                }
                ("measure", 1) if !cur.is_empty() => {
                    m.insert(format!("measure/{cur}/{name}"), String::new());
                }
                ("hierarchy", 1) if !cur.is_empty() => {
                    m.insert(format!("hier/{cur}/{name}"), String::new());
                }
                ("relationship", 0) => {
                    m.insert(format!("rel/{name}"), String::new());
                }
                ("role", 0) => {
                    m.insert(format!("role/{name}/-"), String::new());
                }
                _ => {}
            }
        }
    }
    m
}

// ───────────────────────────── una muestra ─────────────────────────────

fn guard<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(e) => Err(format!("panic: {}", e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())),
    }
}

/// Partes que Desktop 2.160 escribe en un .pbit (notes/36 §2). Referencia hasta tener un .pbit guardado por Desktop en el corpus.
const DESKTOP_PBIT_PARTS: &[&str] = &["Version", "[Content_Types].xml", "DataModelSchema", "DiagramLayout", "Report/Layout", "Settings", "Metadata", "Connections", "SecurityBindings"];

fn run_sample(path: &Path, work: &Path, spec: &str) -> Value {
    let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
    let reference = desktop::Reference::find(spec, &stem);
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut d = Diffs::default();
    let mut notes: Vec<String> = vec![];
    let mut rec = serde_json::Map::new();
    rec.insert("file".into(), json!(path.file_name().unwrap().to_string_lossy()));
    rec.insert("format".into(), json!("pbix"));
    rec.insert("size".into(), json!(size));
    rec.insert("desktop_reference".into(), json!(reference.is_some()));
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            rec.insert("status".into(), json!(format!("lectura: {e}")));
            return Value::Object(rec);
        }
    };
    let (order0, orig) = match zip_parts(&bytes) {
        Ok(x) => x,
        Err(e) => {
            rec.insert("status".into(), json!(format!("zip: {e}")));
            return Value::Object(rec);
        }
    };
    let orig_layout = layout_of(&orig);
    if let Some(l) = &orig_layout {
        rec.insert("original_report".into(), layout_inventory(l));
    }
    let orig_model = guard(|| model_of_pbix(&bytes));
    if let Err(e) = &orig_model {
        d.add("open_error.original_model", e.clone());
    }
    rec.insert("original_parts".into(), json!(orig.len()));
    drop(bytes);

    let mut app = local_app();
    let p = path.to_string_lossy().into_owned();
    if let Err(e) = guard(|| import(&mut app, &p)) {
        d.add("open_error.import", e);
        rec.insert("status".into(), json!("no abre"));
        rec.insert("diffs".into(), d.json());
        rec.insert("counts".into(), json!(d.counts()));
        return Value::Object(rec);
    }
    rec.insert("status".into(), json!("ok"));

    // ── A. .pbix ──
    let pbix_out = work.join(format!("{stem}.pbix"));
    let _ = std::fs::remove_file(&pbix_out);
    let po = pbix_out.to_string_lossy().into_owned();
    match guard(|| app.export_pbix(&po, true, "").map(|r| r["diagnostics"].as_array().map_or(0, Vec::len)).map_err(|e| format!("{e:?}"))) {
        Err(e) => d.add("export_error.pbix", e),
        Ok(ndiag) => {
            notes.push(format!("export_pbix: {ndiag} diagnosticos"));
            match std::fs::read(&pbix_out).map_err(|e| e.to_string()).and_then(|b| zip_parts(&b).map(|z| (b, z))) {
                Err(e) => d.add("export_error.pbix", format!("salida ilegible: {e}")),
                Ok((nb, (order1, new))) => {
                    let (same, total) = diff_zip("pbix.zip", &order0, &orig, &order1, &new, &mut d, &[]);
                    rec.insert("pbix_parts_same".into(), json!(format!("{same}/{total}")));
                    if let (Some(a), Some(b)) = (&orig_layout, layout_of(&new)) {
                        rec.insert("exported_report".into(), layout_inventory(&b));
                        diff_layout("pbix.layout", a, &b, &mut d);
                    } else if orig_layout.is_none() && orig.keys().any(|n| n.starts_with("Report/definition/")) {
                        // original con PBIR dentro del .pbix (sin Report/Layout): se compara el inventario de paginas y visuales
                        let files: BTreeMap<String, Vec<u8>> = orig.iter().map(|(k, v)| (k.clone(), v.bytes.clone())).collect();
                        let (ap, av) = pbir_inventory(&files);
                        let (bp, bv) = match layout_of(&new) {
                            Some(l) => {
                                rec.insert("exported_report".into(), layout_inventory(&l));
                                legacy_inventory(&l)
                            }
                            None => {
                                let files = new.iter().map(|(k, v)| (k.clone(), v.bytes.clone())).collect();
                                pbir_inventory(&files)
                            }
                        };
                        for (kind, old, new) in [("pages", &ap, &bp), ("visuals", &av, &bv)] {
                            for x in old.difference(new) {
                                d.add(&format!("pbix.pbir.{kind}_lost"), x.clone());
                            }
                            for x in new.difference(old) {
                                d.add(&format!("pbix.pbir.{kind}_added"), x.clone());
                            }
                        }
                    } else if orig_layout.is_some() {
                        d.add("pbix.layout.visuals_lost", "Report/Layout ausente o ilegible en la salida".into());
                    }
                    match (&orig_model, guard(|| model_of_pbix(&nb))) {
                        (Ok(a), Ok(b)) => diff_model("pbix.model", a, &b, &[], &mut d),
                        (_, Err(e)) => d.add("open_error.reopen_pbix_model", e),
                        _ => {}
                    }
                    // la reescritura vuelve a abrirse con la API
                    let mut b = local_app();
                    if let Err(e) = guard(|| import(&mut b, &po)) {
                        d.add("open_error.reopen_pbix", e);
                    }
                }
            }
        }
    }

    // ── B. .pbit ──
    let pbit_out = work.join(format!("{stem}.pbit"));
    let _ = std::fs::remove_file(&pbit_out);
    let pt = pbit_out.to_string_lossy().into_owned();
    match guard(|| app.export_pbit(&pt, true, "").map(|_| ()).map_err(|e| format!("{e:?}"))) {
        Err(e) => d.add("export_error.pbit", e),
        Ok(()) => match std::fs::read(&pbit_out).map_err(|e| e.to_string()).and_then(|b| zip_parts(&b)) {
            Err(e) => d.add("export_error.pbit", format!("salida ilegible: {e}")),
            Ok((order, pbit)) => {
                if let Some(reference) = &reference {
                    match reference.compare_pbit(&order, &pbit, &mut d) {
                        Ok(result) => { rec.insert("desktop_pbit".into(), result); }
                        Err(e) => d.add("desktop.pbit.error", e),
                    }
                }
                for n in DESKTOP_PBIT_PARTS {
                    if !pbit.contains_key(*n) {
                        d.add("pbit.parts_vs_desktop_missing", format!("{n} (referencia notes/36 §2)"));
                    }
                }
                for n in orig.keys().filter(|n| n.starts_with("Report/") && !n.starts_with("Report/StaticResources/") && *n != "Report/Layout") {
                    if !pbit.contains_key(n) {
                        d.add("pbit.report_parts_missing", n.clone());
                    }
                }
                for n in orig.keys().filter(|n| n.starts_with("Report/StaticResources/")) {
                    if !pbit.contains_key(n) {
                        d.add("pbit.static_resources_missing", n.clone());
                    }
                }
                if let (Some(a), Some(b)) = (&orig_layout, layout_of(&pbit)) {
                    diff_layout("pbit.layout", a, &b, &mut d);
                }
                if let (Ok(a), Some(sch)) = (&orig_model, pbit.get("DataModelSchema")) {
                    match serde_json::from_str::<Value>(&decode(&sch.bytes)) {
                        Ok(j) => diff_model("pbit.model", a, &summary_of_tmsl(&j), &["rows/"], &mut d),
                        Err(e) => d.add("pbit.model.model_other", format!("DataModelSchema no es JSON: {e}")),
                    }
                }
                for n in ["Settings", "Metadata", "Version"] {
                    if let (Some(a), Some(b)) = (orig.get(n), pbit.get(n)) {
                        if !equivalent(&a.bytes, &b.bytes) {
                            let (x, y) = (decode(&a.bytes), decode(&b.bytes));
                            match (serde_json::from_str::<Value>(&x), serde_json::from_str::<Value>(&y)) {
                                (Ok(p), Ok(q)) => {
                                    let mut o = vec![];
                                    jdiff(&p, &q, "", &mut o);
                                    for (path, k, det) in o {
                                        d.add(&format!("pbit.json.{n}"), format!("{path} [{k}] {det}"));
                                    }
                                }
                                _ => d.add(&format!("pbit.content.{n}"), format!("{} → {}", short(&json!(x)), short(&json!(y)))),
                            }
                        }
                    }
                }
            }
        },
    }

    // ── C. BIM / TMDL ──
    match guard(|| app.export_model("bim", "").map_err(|e| format!("{e:?}"))) {
        Err(e) => d.add("export_error.bim", e),
        Ok(r) => {
            let txt = r["files"][0]["text"].as_str().map(String::from).or_else(|| r["bim"].as_str().map(String::from)).or_else(|| r["text"].as_str().map(String::from));
            match txt.and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
                Some(j) => {
                    if let Ok(a) = &orig_model {
                        diff_model("bim.model", a, &summary_of_tmsl(&j), &["rows/"], &mut d)
                    }
                }
                None => d.add("export_error.bim", format!("respuesta sin BIM legible: claves {:?}", r.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()))),
            }
        }
    }
    let tm_dir = work.join(format!("{stem}_tmdl"));
    let _ = std::fs::remove_dir_all(&tm_dir);
    std::fs::create_dir_all(&tm_dir).ok();
    let td = tm_dir.to_string_lossy().into_owned();
    match guard(|| app.export_model("tmdl", &td).map(|r| r["dir"].as_str().map(String::from)).map_err(|e| format!("{e:?}"))) {
        Err(e) => d.add("export_error.tmdl", e),
        Ok(None) => d.add("export_error.tmdl", "sin carpeta de salida".into()),
        Ok(Some(dir)) => {
            let mut files = BTreeMap::new();
            walk(Path::new(&dir), Path::new(&dir), &mut files);
            let ts = tmdl_summary(&files);
            if let Ok(a) = &orig_model {
                // solo nombres: tablas, columnas con datos, medidas, jerarquias (el valor no se compara)
                let names: Summary = a.iter().filter(|(k, _)| ["table/", "col/", "measure/", "hier/"].iter().any(|p| k.starts_with(p))).map(|(k, _)| (k.clone(), String::new())).collect();
                let ts_f: Summary = ts.iter().filter(|(k, _)| !k.starts_with("rel/") && !k.starts_with("role/")).map(|(k, v)| (k.clone(), v.clone())).collect();
                diff_model("tmdl.model", &names, &ts_f, &[], &mut d);
            }
        }
    }

    // ── D. .pbip ──
    let pbip_dir = work.join(format!("{stem}_pbip"));
    let _ = std::fs::remove_dir_all(&pbip_dir);
    std::fs::create_dir_all(&pbip_dir).ok();
    let pd = pbip_dir.to_string_lossy().into_owned();
    match guard(|| app.export_pbip(&pd, Some(&stem)).map(|_| ()).map_err(|e| format!("{e:?}"))) {
        Err(e) => d.add("export_error.pbip", e),
        Ok(()) => {
            if let Some(reference) = &reference {
                match reference.compare_pbip(&pbip_dir, &stem, &mut d) {
                    Ok(result) => { rec.insert("desktop_pbip".into(), result); }
                    Err(e) => d.add("desktop.pbip.error", e),
                }
            }
            let mut files = BTreeMap::new();
            walk(&pbip_dir, &pbip_dir, &mut files);
            if let Some(l) = &orig_layout {
                let (ap, av) = legacy_inventory(l);
                let (bp, bv) = pbir_inventory(&files);
                for x in ap.difference(&bp) {
                    d.add("pbip.report.pages_lost", x.clone());
                }
                for x in bp.difference(&ap) {
                    d.add("pbip.report.pages_added", x.clone());
                }
                for x in av.difference(&bv) {
                    d.add("pbip.report.visuals_lost", x.clone());
                }
                for x in bv.difference(&av) {
                    d.add("pbip.report.visuals_added", x.clone());
                }
                rec.insert("pbip_report".into(), json!({ "pages": bp.len(), "visuals": bv.len() }));
            }
            if !files.keys().any(|n| n.ends_with(".pbip")) {
                d.add("pbip.structure", "sin archivo .pbip".into());
            }
        }
    }

    rec.insert("notes".into(), json!(notes));
    rec.insert("counts".into(), json!(d.counts()));
    rec.insert("total_diffs".into(), json!(d.cats.values().map(Vec::len).sum::<usize>()));
    rec.insert("diffs".into(), d.json());
    Value::Object(rec)
}

// ───────────────────────────── corpus, informe, ratchet ─────────────────────────────

fn collect(spec: &str, max_mb: u64, only: &str) -> (Vec<PathBuf>, Vec<String>) {
    let (mut v, mut skipped) = (vec![], vec![]);
    for s in spec.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(s);
        let mut cand = vec![];
        if p.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                cand.extend(rd.flatten().map(|e| e.path()));
            }
        } else if p.is_file() {
            cand.push(p);
        }
        for c in cand {
            if c.extension().map_or(false, |x| x.eq_ignore_ascii_case("pbix")) {
                let mb = std::fs::metadata(&c).map(|m| m.len() >> 20).unwrap_or(0);
                if !only.is_empty() && !c.to_string_lossy().contains(only) {
                    continue;
                }
                if mb > max_mb {
                    skipped.push(format!("{} ({mb} MB > {max_mb})", c.display()));
                } else if !v.iter().any(|x: &PathBuf| x.file_name() == c.file_name()) {
                    v.push(c);
                }
            }
        }
    }
    v.sort();
    (v, skipped)
}

fn markdown(recs: &[Value], skipped: &[String]) -> String {
    let mut md = String::from("# Banco de ida y vuelta semantico (roundtrip_semantic)\n\n| formato | archivo | partes identicas (pbix) | diferencias | estado |\n|---|---|---|---|---|\n");
    for r in recs {
        md.push_str(&format!("| {} | {} | {} | {} | {} |\n", r["format"].as_str().unwrap_or(""), r["file"].as_str().unwrap_or(""), r["pbix_parts_same"].as_str().unwrap_or("-"), r["total_diffs"].as_u64().unwrap_or(0), r["status"].as_str().unwrap_or("")));
    }
    // frecuencia global por categoria
    let mut freq: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for r in recs {
        if let Some(c) = r["counts"].as_object() {
            for (k, v) in c {
                let e = freq.entry(k.clone()).or_default();
                e.0 += v.as_u64().unwrap_or(0) as usize;
                e.1 += 1;
            }
        }
    }
    let mut fv: Vec<_> = freq.into_iter().collect();
    fv.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    md.push_str("\n## Categorias por frecuencia\n\n| categoria | diferencias | archivos |\n|---|---|---|\n");
    for (k, (n, f)) in &fv {
        md.push_str(&format!("| `{k}` | {n} | {f} |\n"));
    }
    for r in recs {
        md.push_str(&format!("\n## {}\n\n", r["file"].as_str().unwrap_or("")));
        if let Some(o) = r["diffs"].as_object() {
            for (k, v) in o {
                md.push_str(&format!("- **{k}**: {} (primeras 20)\n", v["count"]));
                for l in v["first20"].as_array().into_iter().flatten().take(20) {
                    md.push_str(&format!("  - `{}`\n", l.as_str().unwrap_or("").replace('`', "'")));
                }
            }
        }
    }
    if !skipped.is_empty() {
        md.push_str("\n## Saltados\n\n");
        for s in skipped {
            md.push_str(&format!("- {s}\n"));
        }
    }
    md
}

fn ratchet_path() -> PathBuf {
    std::env::var_os("BINAM_RT_BASELINE").map(PathBuf::from).unwrap_or_else(|| {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../oracle/roundtrip/ratchet.json")
    })
}

#[test]
fn ida_y_vuelta_semantica_contra_desktop() {
    let Some(spec) = std::env::var("BINAM_RT_DIR").ok().filter(|s| !s.trim().is_empty()) else {
        eprintln!("SALTADO: define BINAM_RT_DIR (archivos o carpetas con .pbix de Desktop, separados por ';')");
        return;
    };
    if std::env::var_os("BINAM_CONVERT").is_none() {
        eprintln!("SALTADO: define BINAM_CONVERT (ruta absoluta a binam-data-convert)");
        return;
    }
    let max_mb: u64 = std::env::var("OBI_RT_MAX_MB").ok().and_then(|s| s.parse().ok()).unwrap_or(80);
    let only = std::env::var("OBI_RT_ONLY").unwrap_or_default();
    let (files, skipped) = collect(&spec, max_mb, &only);
    if files.is_empty() {
        eprintln!("SALTADO: BINAM_RT_DIR no contiene .pbix utilizables");
        return;
    }
    let out = PathBuf::from(std::env::var("OBI_RT_OUT").unwrap_or_else(|_| r"D:\obi-build\rea2".into()));
    let work = out.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let mut recs = vec![];
    for f in &files {
        eprintln!("== {}", f.display());
        recs.push(run_sample(f, &work, &spec));
    }
    let md = markdown(&recs, &skipped);
    let report = json!({ "files": recs, "skipped": skipped });
    std::fs::write(out.join("informe.json"), serde_json::to_string_pretty(&report).unwrap()).unwrap();
    std::fs::write(out.join("informe.md"), &md).unwrap();
    println!("{md}");

    // ── ratchet: {archivo: {categoria: n}}; solo puede bajar ──
    let rp = ratchet_path();
    let mut ratchet: Value = std::fs::read_to_string(&rp).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({ "files": {} }));
    let update = std::env::var_os("OBI_RT_UPDATE").is_some();
    let mut fails = vec![];
    for r in &recs {
        let name = r["file"].as_str().unwrap().to_string();
        let cur = r["counts"].as_object().cloned().unwrap_or_default();
        let entry = ratchet["files"][&name].clone();
        if r["desktop_reference"] == true {
            for format in ["pbit", "pbip"] {
                if r[format!("desktop_{format}")].is_null() {
                    fails.push(format!("{name}: comparación Desktop {format} incompleta"));
                }
            }
        }
        if let Some(old) = entry.as_object() {
            for (k, v) in &cur {
                let (n, o) = (v.as_u64().unwrap_or(0), old.get(k).and_then(|x| x.as_u64()));
                match o {
                    Some(o) if n > o => fails.push(format!("{name}: {k} subio de {o} a {n}")),
                    None if n > 0 && !update => fails.push(format!("{name}: categoria nueva {k} = {n} (ratchet no la conoce)")),
                    _ => {}
                }
            }
        }
        if update {
            let mut merged = entry.as_object().cloned().unwrap_or_default();
            for (k, v) in &cur {
                let n = v.as_u64().unwrap_or(0);
                let keep = merged.get(k).and_then(|x| x.as_u64()).map_or(n, |o| o.min(n));
                merged.insert(k.clone(), json!(keep));
            }
            // categorias que ya no aparecen bajan a 0
            for (k, v) in merged.iter_mut() {
                let measured = if let Some(key) = k.strip_prefix("desktop.") {
                    let format = key.split('.').next().unwrap();
                    !r[format!("desktop_{format}")].is_null()
                } else {
                    true
                };
                if measured && !cur.contains_key(k) {
                    *v = json!(0);
                }
            }
            ratchet["files"][&name] = Value::Object(merged);
        }
    }
    if update {
        ratchet["note"] = json!("nº de diferencias por archivo y categoria de roundtrip_semantic; solo puede bajar (OBI_RT_UPDATE=1 baja/anade, nunca sube)");
        std::fs::create_dir_all(rp.parent().unwrap()).ok();
        std::fs::write(&rp, serde_json::to_string_pretty(&ratchet).unwrap()).unwrap();
        eprintln!("ratchet actualizado: {}", rp.display());
    }
    assert!(fails.is_empty(), "RATCHET roto:\n{}", fails.join("\n"));
}
