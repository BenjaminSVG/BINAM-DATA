//! El informe de ejemplo en inglés: los mismos datos y la misma estructura que `samples/ventas.binam.json`,
//! con los nombres, textos y el DAX que los usa pasados por el diccionario `samples/ventas.en.json`.
use serde_json::{Map, Value as Json};

const DICT: &str = include_str!("../samples/ventas.en.json");

pub fn translate(doc: &mut Json) {
    let dict: Map<String, Json> = serde_json::from_str(DICT).expect("embedded dictionary is valid JSON");
    walk(doc, &dict);
}

fn word<'a>(dict: &'a Map<String, Json>, text: &'a str) -> &'a str {
    dict.get(text).and_then(Json::as_str).unwrap_or(text)
}

/// Textos exactos y nombres numerados («Montaña 1», «Cliente 001»).
fn text(dict: &Map<String, Json>, s: &str) -> String {
    if let Some((head, number)) = s.rsplit_once(' ').filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
        return format!("{} {number}", word(dict, head));
    }
    word(dict, s).to_string()
}

/// Nombres dentro de una expresión DAX: `[medida o columna]` y tablas sin comillas.
fn dax(dict: &Map<String, Json>, expr: &str) -> String {
    let mut out = String::new();
    let mut rest = expr;
    while let Some(c) = rest.chars().next() {
        if c == '[' {
            let end = rest.find(']').unwrap_or(rest.len() - 1);
            out.push('[');
            out.push_str(word(dict, &rest[1..end]));
            out.push(']');
            rest = &rest[end + 1..];
        } else if c.is_alphabetic() {
            let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
            let new = word(dict, &rest[..end]);
            // CALENDAR es una función: la tabla necesita comillas, como en Desktop
            if new == "Calendar" {
                out.push_str("'Calendar'");
            } else {
                out.push_str(new);
            }
            rest = &rest[end..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

fn walk(value: &mut Json, dict: &Map<String, Json>) {
    match value {
        Json::String(s) => *s = text(dict, s),
        Json::Array(items) => items.iter_mut().for_each(|v| walk(v, dict)),
        Json::Object(object) => {
            *object = std::mem::take(object)
                .into_iter()
                .map(|(key, mut v)| {
                    match (&mut v, key.as_str()) {
                        (Json::String(s), "expression") => *s = dax(dict, s),
                        _ => walk(&mut v, dict),
                    }
                    (word(dict, &key).to_string(), v)
                })
                .collect();
        }
        _ => {}
    }
}
