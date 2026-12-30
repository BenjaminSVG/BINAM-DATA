//! Mensajes del conector en el idioma de la interfaz. El diccionario es el de la web (`web/lang/en-server.js`):
//! la clave es el texto español y `{}` o `{nombre}` son huecos que se copian tal cual.

use serde_json::Value;
use std::sync::OnceLock;

/// `%APPDATA%\Binam Data\ui-lang` (lo escribe la ventana); sin elección, el idioma de Windows.
pub(crate) fn english() -> bool {
    let saved = std::env::var_os("APPDATA")
        .and_then(|d| std::fs::read_to_string(std::path::PathBuf::from(d).join("Binam Data").join("ui-lang")).ok())
        .unwrap_or_default();
    match saved.as_str() {
        "es" => false,
        "en" => true,
        _ => {
            let locale = crate::system_locale();
            !locale.is_empty() && !locale.split('-').next().is_some_and(|l| l.eq_ignore_ascii_case("es"))
        }
    }
}

fn dictionary() -> &'static Vec<(String, String)> {
    static DICT: OnceLock<Vec<(String, String)>> = OnceLock::new();
    DICT.get_or_init(|| {
        let js = include_str!("../../web/lang/en-server.js");
        let body = js.split_once("I18N.server = {").and_then(|(_, b)| b.rsplit_once("};")).map_or("", |b| b.0);
        let json = format!("{{{}}}", body.trim().trim_end_matches(','));
        let map: serde_json::Map<String, Value> = serde_json::from_str(&json).unwrap_or_default();
        let mut list: Vec<_> = map.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).collect();
        // primero los más concretos: un patrón con huecos no debe tapar a uno más largo
        list.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
        list
    })
}

/// (texto antes de cada hueco, nombre del hueco) y la cola.
fn holes(pattern: &str) -> (Vec<(&str, &str)>, &str) {
    let (mut parts, mut start, mut from) = (Vec::new(), 0, 0);
    while let Some(open) = pattern[from..].find('{').map(|i| i + from) {
        let name = &pattern[open + 1..];
        let end = name.find(|c: char| !(c.is_alphanumeric() || c == '_'));
        match end {
            Some(end) if name[end..].starts_with('}') => {
                parts.push((&pattern[start..open], &pattern[open..open + end + 2]));
                start = open + end + 2;
                from = start;
            }
            _ => from = open + 1,
        }
    }
    (parts, &pattern[start..])
}

fn apply(es: &str, en: &str, message: &str) -> Option<String> {
    let (parts, tail) = holes(es);
    if parts.is_empty() {
        return (es == message).then(|| en.to_string());
    }
    let mut rest = message.strip_prefix(parts[0].0)?.strip_suffix(tail)?;
    let mut values = Vec::new();
    for next in parts.iter().skip(1).map(|p| p.0) {
        let at = rest.find(next)?;
        values.push(&rest[..at]);
        rest = &rest[at + next.len()..];
    }
    values.push(rest);
    let (parts_en, tail_en) = holes(en);
    let mut out = String::new();
    for (k, (text, name)) in parts_en.iter().enumerate() {
        let i = if *name == "{}" { Some(k) } else { parts.iter().position(|p| p.1 == *name) };
        out.push_str(text);
        out.push_str(i.and_then(|i| values.get(i)).copied().unwrap_or(name));
    }
    out.push_str(tail_en);
    Some(out)
}

pub(crate) fn translate(message: &str) -> String {
    let dict = dictionary();
    if let Some((_, en)) = dict.iter().find(|(es, _)| es == message) {
        return en.clone();
    }
    dict.iter().find_map(|(es, en)| apply(es, en, message)).unwrap_or_else(|| message.to_string())
}

/// En inglés si toca; el español es el original.
pub(crate) fn t(message: &str) -> String {
    if english() { translate(message) } else { message.to_string() }
}

/// Traduce solo los campos de una respuesta que escribe el conector; lo demás son datos del usuario.
pub(crate) fn traducir(value: &mut Value) {
    const FIELDS: [&str; 9] = ["message", "error", "como_corregir", "aviso", "avisos", "deshacer", "como_abrirlo", "instructions", "description"];
    fn walk(value: &mut Value, own: bool) {
        match value {
            Value::String(s) if own => *s = translate(s),
            Value::Array(a) => a.iter_mut().for_each(|v| walk(v, own)),
            Value::Object(o) => o.iter_mut().for_each(|(k, v)| walk(v, FIELDS.contains(&k.as_str()))),
            _ => {}
        }
    }
    walk(value, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mensajes_del_conector_en_ingles() {
        assert_eq!(translate("No existe la tabla Ventas."), "Table Ventas does not exist.");
        assert_eq!(translate("La ventana no pudo aplicarlo: x"), "The window could not apply it: x");
        assert_eq!(translate("Máximo 12 visuales por página."), "Maximum 12 visuals per page.");
        assert_eq!(translate("texto del usuario"), "texto del usuario");
    }
}
