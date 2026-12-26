//! Consultas DAX del documento (vista de consultas DAX). En un `.pbix`: `DAXQueries/<nombre con %>.dax` en UTF-16LE sin BOM y
//! `DAXQueries/.pbi/daxQueries.json` con el orden de las pestañas y la activa (medido en muestra A y dos muestras de pbixray).

use serde_json::{json, Value as Json};

const DIR: &str = "DAXQueries/";
const INDEX: &str = "DAXQueries/.pbi/daxQueries.json";
type Parts = Vec<(String, Vec<u8>)>;

/// `{tabs: [{name, text}], cur}` o `Null` si no hay ninguna consulta con texto ni más de una pestaña.
pub(crate) fn normalize(j: &Json) -> Json {
    let tabs: Vec<Json> = j["tabs"].as_array().into_iter().flatten().filter_map(|t| Some(json!({ "name": t["name"].as_str()?, "text": t["text"].as_str().unwrap_or("") }))).collect();
    if tabs.is_empty() || tabs.len() == 1 && tabs[0]["text"].as_str().is_some_and(|t| t.trim().is_empty()) {
        return Json::Null;
    }
    let cur = (j["cur"].as_u64().unwrap_or(0) as usize).min(tabs.len() - 1);
    json!({ "tabs": tabs, "cur": cur })
}

pub(crate) fn from_parts(parts: &[(String, Vec<u8>)]) -> Json {
    let index_raw = parts.iter().find(|(n, _)| n == INDEX).map(|(_, b)| b.as_slice());
    let utf16 = index_raw.is_none_or(|b| b.get(1) == Some(&0));
    let decode = |b: &[u8]| {
        if utf16 && !b.starts_with(&[0xFF, 0xFE]) && b.len() % 2 == 0 {
            String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        } else {
            pbi_formats::decode_text(b).unwrap_or_else(|| String::from_utf8_lossy(b).into_owned())
        }
    };
    let index: Json = index_raw.and_then(|b| serde_json::from_str(&decode(b)).ok()).unwrap_or(Json::Null);
    let order: Vec<&str> = index["tabOrder"].as_array().into_iter().flatten().filter_map(Json::as_str).collect();
    let mut tabs: Vec<(String, String)> = parts
        .iter()
        .filter_map(|(n, b)| Some((super::url_decode(&n.strip_prefix(DIR)?.strip_suffix(".dax")?.replace('+', "%2B")), decode(b))))
        .collect();
    tabs.sort_by_key(|(n, _)| order.iter().position(|o| o == n).unwrap_or(usize::MAX));
    let cur = tabs.iter().position(|(n, _)| index["defaultTab"] == n.as_str()).unwrap_or(0);
    normalize(&json!({ "tabs": tabs.iter().map(|(n, t)| json!({ "name": n, "text": t })).collect::<Vec<_>>(), "cur": cur }))
}

pub(crate) fn to_parts(q: &Json) -> Parts {
    let q = normalize(q);
    let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let mut names: Vec<String> = Vec::new();
    let mut parts: Parts = Vec::new();
    for t in q["tabs"].as_array().into_iter().flatten() {
        let base = t["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Consulta");
        // dos pestañas con el mismo nombre serían el mismo archivo
        let mut name = base.to_string();
        let mut k = 2;
        while names.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
            name = format!("{base} ({k})");
            k += 1;
        }
        parts.push((format!("{DIR}{}.dax", escape(&name)), utf16(t["text"].as_str().unwrap_or(""))));
        names.push(name);
    }
    if !names.is_empty() {
        let index = json!({ "version": "1.0.0", "tabOrder": names, "defaultTab": names[q["cur"].as_u64().unwrap_or(0) as usize] });
        parts.insert(0, (INDEX.into(), utf16(&index.to_string())));
    }
    parts
}

/// Las partes `DAXQueries/` originales si las consultas no cambiaron; si cambiaron, las actuales.
pub(crate) fn replace_in(parts: &mut Parts, q: &Json) {
    if from_parts(parts) != normalize(q) {
        parts.retain(|(n, _)| !n.starts_with(DIR));
        parts.extend(to_parts(q));
    }
}

fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta_de_consultas_con_nombres_dificiles() {
        let q = json!({ "tabs": [{ "name": "Query 1", "text": "EVALUATE\nVALUES(T[a])" }, { "name": "año+100%/x", "text": "-- 📊" }, { "name": "vacía", "text": "" }], "cur": 1 });
        let p = to_parts(&q);
        assert_eq!(p[1].0, "DAXQueries/Query%201.dax");
        assert_eq!(&p[1].1[..4], b"E\0V\0");
        assert_eq!(from_parts(&p), q);
        let mut same = p.clone();
        replace_in(&mut same, &q);
        assert_eq!(same, p);
    }

    #[test]
    fn sin_consultas_no_hay_partes_y_los_nombres_repetidos_se_distinguen() {
        assert!(to_parts(&json!({ "tabs": [{ "name": "Consulta 1", "text": " " }], "cur": 0 })).is_empty());
        let p = to_parts(&json!({ "tabs": [{ "name": "A", "text": "1" }, { "name": "a", "text": "2" }], "cur": 9 }));
        assert_eq!(p[2].0, "DAXQueries/a%20%282%29.dax");
    }
}
