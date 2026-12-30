//! Page format, tab order, slicer mode and bookmark options in PBIR: ONLY what was measured in Power BI Desktop 2.159
//! (notes/35-pbir-estructura.md, project saved from Desktop as .pbip on 2026-11-28). Everything else stays in the raw `pbi` data
//! of the page/visual/bookmark (re-exported unchanged) and is reported with an `OBC` diagnostic, never guessed.
//!
//! Verified shapes:
//! * page size = `width`/`height` only (4:3, Carta, 16:9 and Personalizado are NOT stored: the type is derived from the pair);
//!   a tooltip page adds `"type": "Tooltip"` and `displayOption: "ActualSize"`;
//! * vertical alignment = `objects.displayArea[0].properties.verticalAlignment` Literal `'Top'` (the default `'Middle'` is not written);
//! * page background = `objects.background`, wallpaper = `objects.outspace`, each with `image {name, url, scaling}`,
//!   `transparency` (`40D`) and `color`; the image is `ResourcePackageItem {PackageName: RegisteredResources, PackageType: 1, ItemName}`
//!   backed by `StaticResources/RegisteredResources/<ItemName>` and a `resourcePackages` item `type: Image`;
//!   `scaling` `'Fit'` = Ampliar, `'Fill'` = Rellenar (Ajustar was not observed in a saved file: no `scaling` key is written for it);
//! * slicer «Fecha relativa» = `objects.data[0].properties.mode` Literal `'Relative'`;
//! * `position.tabOrder` integer per visual; bookmark `options`: `suppressData`, `suppressDisplay`, `suppressActiveSection`,
//!   `applyOnlyToTargetVisuals` + `targetVisualNames`; groups in `bookmarks.json`
//!   `items[] {name, displayName, children: [bookmark names]}`.

use pbi_pbir::MemoryFileSource;
use serde_json::{Map, Value, json};

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for ch in s.bytes().filter(|c| *c != b'=') {
        let v = B64.iter().position(|x| *x == ch)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

pub(crate) fn mime_of(name: &str) -> Option<&'static str> {
    let l = name.to_ascii_lowercase();
    [("png", "png"), ("jpg", "jpeg"), ("jpeg", "jpeg"), ("gif", "gif"), ("webp", "webp"), ("bmp", "bmp"), ("svg", "svg+xml")].iter().find(|(e, _)| l.ends_with(&format!(".{e}"))).map(|(_, m)| *m)
}

pub(crate) fn ext_of_mime(m: &str) -> &'static str {
    match m {
        "jpeg" => "jpg",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        _ => "png",
    }
}

fn lit(v: &Value) -> Option<&str> {
    v.get("expr")?.get("Literal")?.get("Value")?.as_str()
}
fn lit_str(v: &Value) -> Option<String> {
    lit(v).filter(|s| s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'')).map(|s| s[1..s.len() - 1].replace("''", "'"))
}
fn lit_num(v: &Value) -> Option<f64> {
    lit(v)?.trim_end_matches(['D', 'L']).parse().ok()
}
fn props<'a>(objects: &'a Value, key: &str) -> Option<&'a Value> {
    objects.get(key)?.get(0)?.get("properties")
}

/// Page type of Binam Data (`web/pagefmt.js` TYPES) from the size.
pub fn type_of(w: f64, h: f64) -> &'static str {
    const T: &[(&str, &[(i64, i64)])] = &[
        ("16:9", &[(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)]),
        ("4:3", &[(800, 600), (960, 720), (1024, 768), (1440, 1080), (1600, 1200), (2048, 1536)]),
        ("letter", &[(816, 1056)]),
        ("tooltip", &[(320, 240), (400, 300), (600, 450)]),
    ];
    let (w, h) = (w as i64, h as i64);
    T.iter().find(|(_, s)| s.contains(&(w, h))).map_or("custom", |(k, _)| k)
}

/// `size`, `bg` and `wp` of an Binam Data page from the raw PBIR page (`page.json`) and the project files.
pub fn import_page(raw: Option<&Value>, w: f64, h: f64, files: &MemoryFileSource) -> Map<String, Value> {
    let mut out = Map::new();
    let objects = raw.and_then(|r| r.get("objects")).unwrap_or(&Value::Null);
    let tooltip = raw.and_then(|r| r["type"].as_str()) == Some("Tooltip");
    let va = if props(objects, "displayArea").and_then(|p| p.get("verticalAlignment")).and_then(lit_str).as_deref() == Some("Top") { "top" } else { "mid" };
    let ty = if tooltip { "tooltip" } else { type_of(w, h) };
    out.insert("size".into(), json!({ "type": ty, "w": w, "h": h, "va": va }));
    for (key, ob) in [("bg", "background"), ("wp", "outspace")] {
        let Some(p) = props(objects, ob) else { continue };
        let mut o = Map::new();
        if let Some(c) = p.get("color").and_then(|c| c["solid"]["color"].get("expr")).and_then(|e| e["Literal"]["Value"].as_str()).filter(|s| s.len() == 9 && s.starts_with("'#")) {
            o.insert("color".into(), json!(&c[1..8]));
        }
        if let Some(t) = p.get("transparency").and_then(lit_num) {
            o.insert("transp".into(), json!(t));
        }
        if let Some(img) = p.get("image").and_then(|i| i.get("image")) {
            let item = img["url"]["expr"]["ResourcePackageItem"]["ItemName"].as_str().unwrap_or("");
            let bytes = (!item.is_empty() && !item.contains(['/', '\\'])).then(|| files.files.get(&format!("StaticResources/RegisteredResources/{item}"))).flatten();
            if let (Some(b), Some(m)) = (bytes, mime_of(item)) {
                o.insert("img".into(), json!(format!("data:image/{m};base64,{}", b64_encode(b))));
                o.insert("name".into(), json!(img.get("name").and_then(lit_str).unwrap_or_else(|| item.to_string())));
                let fit = match img.get("scaling").and_then(lit_str).as_deref() {
                    Some("Fit") => "stretch",
                    Some("Fill") => "fill",
                    _ => "fit",
                };
                o.insert("fit".into(), json!(fit));
            }
        }
        if !o.is_empty() {
            out.insert(key.into(), Value::Object(o));
        }
    }
    out
}

pub(crate) fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| (h ^ u64::from(*x)).wrapping_mul(0x100_0000_01b3))
}

fn set_lit(p: &mut Map<String, Value>, k: &str, v: &str) {
    p.insert(k.into(), json!({ "expr": { "Literal": { "Value": v } } }));
}

/// Writes size, vertical alignment, background and wallpaper of an Binam Data page into the PBIR `page` document.
/// `res` collects `(ItemName, bytes)` of the images (files under `StaticResources/RegisteredResources`).
pub fn export_page(pg: &Value, page: &mut Value, original: &Value, res: &mut Vec<(String, Vec<u8>)>, diags: &mut Vec<crate::diag::Diag>) {
    let at = pg["id"].as_str().unwrap_or("");
    let s = &pg["size"];
    if s.is_object() {
        if let (Some(w), Some(h)) = (s["w"].as_f64(), s["h"].as_f64()) {
            page["width"] = crate::report::jn(w);
            page["height"] = crate::report::jn(h);
        }
        if s["type"] == "tooltip" {
            page["type"] = json!("Tooltip");
            if pg["pbi"]["displayOption"].is_null() {
                page["displayOption"] = json!("ActualSize");
            }
        } else if let Some(m) = page.as_object_mut().filter(|m| m.get("type").is_some_and(|t| t == "Tooltip")) {
            m.remove("type");
        }
        let raw_top = props(&page["objects"], "displayArea").and_then(|p| p.get("verticalAlignment")).and_then(lit_str).as_deref() == Some("Top");
        if (s["va"] == "top") != raw_top {
            let top = s["va"] == "top";
            let mut o = page["objects"].as_object().cloned().unwrap_or_default();
            let mut p = props(&page["objects"], "displayArea").and_then(|p| p.as_object().cloned()).unwrap_or_default();
            set_lit(&mut p, "verticalAlignment", if top { "'Top'" } else { "'Middle'" });
            o.insert("displayArea".into(), json!([{ "properties": p }]));
            page["objects"] = Value::Object(o);
        }
    }
    for (key, ob) in [("bg", "background"), ("wp", "outspace")] {
        let f = &pg[key];
        if !f.is_object() {
            continue;
        }
        let mut o = page["objects"].as_object().cloned().unwrap_or_default();
        let mut p = props(&page["objects"], ob).and_then(|p| p.as_object().cloned()).unwrap_or_default();
        if let Some(c) = f["color"].as_str().filter(|c| c.len() == 7 && c.starts_with('#')) {
            p.insert("color".into(), json!({ "solid": { "color": { "expr": { "Literal": { "Value": format!("'{c}'") } } } } }));
        }
        if let Some(t) = f["transp"].as_f64().filter(|t| p.get("transparency").and_then(lit_num) != Some(*t)) {
            set_lit(&mut p, "transparency", &format!("{}D", crate::report::jn(t)));
        }
        let decoded = f["img"].as_str().and_then(|u| u.strip_prefix("data:image/")).and_then(|u| u.split_once(";base64,")).and_then(|(m, d)| b64_decode(d).map(|b| (m.to_string(), b)));
        match decoded {
            Some((m, bytes)) => {
                let stem: String = f["name"].as_str().unwrap_or("imagen").rsplit_once('.').map_or(f["name"].as_str().unwrap_or("imagen"), |x| x.0).chars().filter(char::is_ascii_alphanumeric).take(40).collect();
                let mut img = p.get("image").and_then(|i| i["image"].as_object()).cloned().unwrap_or_default();
                let old = img.get("url").and_then(|url| url["expr"]["ResourcePackageItem"]["ItemName"].as_str());
                let reused = old.filter(|name| original[*name].as_str().and_then(b64_decode).as_deref() == Some(bytes.as_slice())).map(str::to_owned);
                let item = reused.clone().unwrap_or_else(|| {
                    format!("{}{}.{}", if stem.is_empty() { "imagen" } else { &stem }, fnv(&bytes) % 10_000_000_000_000_000, ext_of_mime(&m))
                });
                set_lit(&mut img, "name", &format!("'{}'", f["name"].as_str().unwrap_or(&item).replace('\'', "''")));
                if reused.is_none() {
                    img.insert("url".into(), json!({ "expr": { "ResourcePackageItem": { "PackageName": "RegisteredResources", "PackageType": 1, "ItemName": item } } }));
                }
                match f["fit"].as_str() {
                    Some("stretch") => set_lit(&mut img, "scaling", "'Fit'"),
                    Some("fill") => set_lit(&mut img, "scaling", "'Fill'"),
                    Some("fit") | None => {
                        if img.get("scaling").and_then(lit_str).is_some_and(|s| matches!(s.as_str(), "Fit" | "Fill")) {
                            img.remove("scaling");
                        }
                    }
                    Some(x) => diags.push(crate::diag::Diag::info("OBC219", format!("page {at}: image fit {x} has no verified PBIR value; written without scaling")).at(at)),
                }
                p.insert("image".into(), json!({ "image": img }));
                res.push((item, bytes));
            }
            None => {
                if p.get("image").is_some_and(|i| i["image"]["url"]["expr"].get("ResourcePackageItem").is_some()) {
                    p.remove("image");
                }
            }
        }
        if p.is_empty() {
            o.remove(ob);
        } else {
            o.insert(ob.into(), json!([{ "properties": p }]));
        }
        page["objects"] = Value::Object(o);
    }
}

/// Binam Data `tabOrder` (visual ids in reading order) from the `position.tabOrder` of the visuals `(id, tabOrder)`; negative values are not listed.
pub fn tab_order(vis: &[(String, Option<i64>)]) -> Vec<String> {
    let mut v: Vec<(i64, usize, &String)> = vis.iter().enumerate().filter_map(|(i, (id, t))| t.filter(|t| *t >= 0).map(|t| (t, i, id))).collect();
    v.sort();
    v.into_iter().map(|x| x.2.clone()).collect()
}

/// Slicer style «Fecha relativa» from `objects.data[0].properties.mode`.
pub fn slicer_style(objects: &Value) -> Option<&'static str> {
    (props(objects, "data").and_then(|p| p.get("mode")).and_then(lit_str).as_deref() == Some("Relative")).then_some("relDate")
}

/// Writes the style into the visual `objects`; styles whose PBIR value was not measured give a diagnostic and stay as they were.
pub fn export_slicer_style(style: Option<&str>, objects: &mut Value, at: &str, diags: &mut Vec<crate::diag::Diag>) {
    match style {
        Some("relDate") => {
            let mut o = objects.as_object().cloned().unwrap_or_default();
            let mut p = props(objects, "data").and_then(|p| p.as_object().cloned()).unwrap_or_default();
            set_lit(&mut p, "mode", "'Relative'");
            o.insert("data".into(), json!([{ "properties": p }]));
            *objects = Value::Object(o);
        }
        Some(x @ ("list" | "dropdown" | "between")) => {
            let mode = match x {
                "list" => "'Basic'",
                "dropdown" => "'Dropdown'",
                _ => "'Between'",
            };
            let mut o = objects.as_object().cloned().unwrap_or_default();
            let mut p = props(objects, "data").and_then(|p| p.as_object().cloned()).unwrap_or_default();
            set_lit(&mut p, "mode", mode);
            o.insert("data".into(), json!([{ "properties": p }]));
            *objects = Value::Object(o);
        }
        Some(x) if x != "datepicker" => diags.push(crate::diag::Diag::warning("OBC220", format!("Segmentación «{at}»: el estilo «{x}» no se puede guardar en este formato y se perderá al reabrir")).at(at)),
        _ => {}
    }
}

/// Binam Data bookmark `opts {data, display, page, scope, targets}` from PBIR `options`.
pub fn bookmark_opts(o: &Value) -> Value {
    let flag = |k: &str| o[k].as_bool() == Some(true);
    json!({
        "data": !flag("suppressData"), "display": !flag("suppressDisplay"), "page": !flag("suppressActiveSection"),
        "scope": if flag("applyOnlyToTargetVisuals") { "selected" } else { "all" },
        "targets": o["targetVisualNames"].clone(),
    })
}

/// PBIR bookmark `options` from Binam Data `opts`.
pub fn bookmark_options(opts: &Value) -> Value {
    let mut o = Map::new();
    if opts["scope"] == "selected" {
        o.insert("applyOnlyToTargetVisuals".into(), json!(true));
    }
    o.insert("targetVisualNames".into(), if opts["targets"].is_array() { opts["targets"].clone() } else { json!([]) });
    if opts["display"] == false {
        o.insert("suppressDisplay".into(), json!(true));
    }
    if opts["page"] == false {
        o.insert("suppressActiveSection".into(), json!(true));
    }
    if opts["data"] == false {
        o.insert("suppressData".into(), json!(true));
    }
    Value::Object(o)
}
