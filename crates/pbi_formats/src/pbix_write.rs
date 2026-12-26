//! Compone un `.pbix` a partir de un `.pbit` (informe, ajustes, recursos) y una parte `DataModel`.
//! Un `.pbit` lleva `DataModelSchema` (TMSL, sin datos); un `.pbix` lleva `DataModel` (ABF con datos) en su lugar (notes/37).
use std::io::{Cursor, Read, Seek, Write};
use crate::validate::{self, CONTENT_TYPES};

const MAX_PART: u64 = 512 << 20;
/// Tope agregado de bytes expandidos de todas las partes que se leen de un mismo archivo (el `DataModel` no cuenta: se trata aparte).
const MAX_TOTAL: u64 = 1 << 30;

/// Copia todas las partes del `.pbit` salvo `DataModelSchema` y `UnappliedChanges`, ajusta `[Content_Types].xml` y anade `DataModel` (sin deflate, como Desktop).
pub fn from_pbit(pbit: &[u8], datamodel: &[u8]) -> Result<Vec<u8>, String> {
    from_pbit_with(pbit, datamodel, &[], None)
}

/// Conserva los bytes del Layout original y sus recursos, y la parte Connections si existía.
pub fn from_pbit_with(pbit: &[u8], datamodel: &[u8], report: &[(String, Vec<u8>)], connections: Option<&[u8]>) -> Result<Vec<u8>, String> {
    rewrite(pbit, "DataModel", datamodel, report, connections, MAX_TOTAL)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct OriginalZip {
    order: Vec<String>,
    content_types: Option<Vec<u8>>,
    version: Option<String>,
}

pub fn write_pbix<W: Read + Write + Seek>(pbit: &[u8], datamodel: &[u8], report: &[(String, Vec<u8>)], connections: Option<&[u8]>, original: Option<&OriginalZip>, writer: W) -> Result<(), String> {
    rewrite_into(pbit, "DataModel", datamodel, report, connections, MAX_TOTAL, original, writer)?;
    Ok(())
}

fn rewrite(input: &[u8], model_name: &str, model: &[u8], report: &[(String, Vec<u8>)], connections: Option<&[u8]>, max_total: u64) -> Result<Vec<u8>, String> {
    Ok(rewrite_into(input, model_name, model, report, connections, max_total, None, Cursor::new(Vec::new()))?.into_inner())
}

fn rewrite_into<W: Read + Write + Seek>(input: &[u8], model_name: &str, model: &[u8], report: &[(String, Vec<u8>)], connections: Option<&[u8]>, max_total: u64, original: Option<&OriginalZip>, writer: W) -> Result<W, String> {
    let mut zin = zip::ZipArchive::new(Cursor::new(input)).map_err(|e| format!("[OBC440] Paquete ZIP dañado ({e})"))?;
    validate::archive(&mut zin)?;
    let to_pbix = model_name == "DataModel";
    let original_layout = report.iter().any(|(n, _)| n == "Report/Layout" || n.starts_with("Report/definition/"));
    let keep = |n: &str| {
        !n.ends_with('/')
            && !matches!(n, "Version" | "DataModel" | "DataModelSchema" | "SecurityBindings")
            && !(to_pbix && n == "UnappliedChanges")
            && !(original_layout && is_legacy_report_part(n))
            && !report.iter().any(|(r, _)| r == n)
            && !(connections.is_some() && n == "Connections")
    };
    let input_version = read_entry(&mut zin, "Version", &mut { 64 })?
        .and_then(|b| crate::decode_text(&b));
    let mut names = zin.file_names().collect::<zip::result::ZipResult<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    names.retain(|n| keep(n));
    let external = connections.is_some() || names.iter().any(|n| n == "Connections");
    let mut version = validate::package_version(names.iter().map(|n| n.as_ref()).chain(report.iter().map(|p| p.0.as_str())), external);
    let legacy_report = report.iter().any(|(name, b)| {
        validate::is_settings_part(name) && !validate::is_json_object(b)
    });
    let legacy_input = names.iter().any(|n| matches!(n.as_ref(), "Settings" | "Metadata"))
        && input_version.as_deref().is_some_and(validate::is_legacy_version);
    let legacy_version = if legacy_report {
        original.and_then(|o| o.version.as_deref())
    } else if legacy_input {
        input_version.as_deref()
    } else {
        None
    };
    if let Some(legacy) = legacy_version.filter(|v| validate::is_legacy_version(v)) {
        if version != "1.28" {
            return Err("[OBC457] Los ajustes binarios no son compatibles con las partes modernas del paquete".into());
        }
        version = legacy.to_owned();
    }
    let mut out = zip::ZipWriter::new(writer);
    let mut left = max_total;
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..zin.len() {
        let mut f = zin.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.into_owned();
        if name == "Version" {
            // Cuenta la parte de entrada en el presupuesto aunque se regenere.
            read_bounded(&mut f, &name, &mut left)?;
            entries.push((name, utf16le(&version)));
            continue;
        }
        if !keep(&name) {
            continue;
        }
        let mut b = read_bounded(&mut f, &name, &mut left)?;
        if name == "Connections" {
            b = rewrite_connections(&b)?;
        }
        entries.push((name, b));
    }
    for (name, bytes) in report {
        if !is_preserved_part(name) {
            return Err(format!("[OBC440] Parte inesperada del informe: {name}"));
        }
        entries.push((name.clone(), bytes.clone()));
    }
    if let Some(bytes) = connections {
        entries.push(("Connections".into(), rewrite_connections(bytes)?));
    }
    entries.push((model_name.into(), Vec::new()));
    // Conserva el orden del original; para paquetes nuevos usa el orden de Desktop reciente.
    if to_pbix {
        let order: std::collections::HashMap<_, _> = original.into_iter().flat_map(|zip| &zip.order).enumerate().map(|(i, n)| (n.as_str(), i)).collect();
        entries.sort_by_key(|(n, _)| (order.get(n.as_str()).copied().unwrap_or(usize::MAX), part_rank(n)));
    }
    let names: Vec<String> = entries.iter().map(|e| e.0.clone()).collect();
    for (name, mut b) in entries {
        if name == model_name {
            out.start_file(name, if to_pbix { stored } else { deflated }).map_err(|e| e.to_string())?;
            out.write_all(model).map_err(|e| e.to_string())?;
            continue;
        }
        if name == CONTENT_TYPES {
            let template = original.filter(|_| to_pbix).and_then(|zip| zip.content_types.as_deref()).unwrap_or(&b);
            b = content_types(template, model_name, report, connections.is_some(), &names, &version)?;
        }
        out.start_file(name, deflated).map_err(|e| e.to_string())?;
        out.write_all(&b).map_err(|e| e.to_string())?;
    }
    let writer = out.finish().map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(writer).map_err(|e| e.to_string())?;
    validate::archive(&mut archive)?;
    Ok(archive.into_inner())
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn rewrite_connections(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut value = validate::connections(bytes)?;
    value["Version"] = validate::connections_version(&value).into();
    serde_json::to_vec(&value).map_err(|e| format!("[OBC449] No se pudo escribir Connections ({e})"))
}

/// Posicion de una parte en el .pbix de Desktop.
fn part_rank(n: &str) -> u8 {
    match n {
        "Version" => 0,
        CONTENT_TYPES => 1,
        "DataMashup" => 2,
        "DiagramLayout" => 3,
        "Report/Layout" => 4,
        "Settings" => 5,
        "Metadata" => 6,
        "DiagramState" => 7,
        "Connections" => 8,
        "Report/LinguisticSchema" => 9,
        _ if n.starts_with("Report/CustomVisuals/") => 10,
        _ if n.starts_with("Report/StaticResources/") => 11,
        _ if n.starts_with("DAXQueries/") => 12,
        "DataModel" => u8::MAX,
        _ => 14,
    }
}

fn content_types(bytes: &[u8], model: &str, report: &[(String, Vec<u8>)], extra_connections: bool, names: &[String], version: &str) -> Result<Vec<u8>, String> {
    // extensiones que usan las partes finales: un Default de una extension ausente sobra
    let used: std::collections::HashSet<String> = names.iter().filter(|n| n.as_str() != CONTENT_TYPES).filter_map(|n| n.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())).collect();
    let text = crate::decode_text(bytes).ok_or("[OBC446] No se puede leer [Content_Types].xml")?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| format!("[OBC446] XML OPC no válido ({e})"))?;
    let root = doc.root_element();
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let mut xml = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">");
    let mut extensions = std::collections::HashSet::new();
    let mut overrides = std::collections::HashSet::new();
    for node in root.children().filter(roxmltree::Node::is_element) {
        let mime = escape(node.attribute("ContentType").unwrap_or_default());
        if let Some(ext) = node.attribute("Extension") {
            if !used.contains(&ext.to_ascii_lowercase()) || model == "DataModel" && mime.is_empty() {
                continue;
            }
            extensions.insert(ext.to_ascii_lowercase());
            xml.push_str(&format!("<Default Extension=\"{}\" ContentType=\"{mime}\"/>", escape(ext)));
        } else if let Some(part) = node.attribute("PartName") {
            let part = part.trim_start_matches('/');
            if matches!(part, "DataModel" | "DataModelSchema") || validate::is_settings_part(part) || model == "DataModel" && part == "UnappliedChanges" {
                continue;
            }
            if !names.iter().any(|n| n.eq_ignore_ascii_case(part)) {
                continue;
            }
            overrides.insert(part.to_ascii_lowercase());
            xml.push_str(&format!("<Override PartName=\"/{}\" ContentType=\"{mime}\"/>", escape(part)));
        }
    }
    if model != "DataModel" && names.iter().any(|n| n.ends_with(".dax")) && !extensions.contains("dax") {
        extensions.insert("dax".to_string());
        xml.push_str("<Default Extension=\"dax\" ContentType=\"\"/>");
    }
    let mut added = std::iter::once(model)
        .chain(extra_connections.then_some("Connections"))
        .chain(report.iter().map(|(n, _)| n.as_str()))
        .chain(names.iter().map(String::as_str).filter(|n| validate::is_settings_part(n)))
        .collect::<Vec<_>>();
    if model == "DataModel" {
        added = names.iter().map(String::as_str).filter(|n| *n != CONTENT_TYPES).collect();
    }
    for name in added {
        let covered = name.rsplit_once('.').is_some_and(|(_, ext)| extensions.contains(&ext.to_ascii_lowercase()));
        if !covered && overrides.insert(name.to_ascii_lowercase()) {
            let mime = if validate::is_settings_part(name) && !validate::is_legacy_version(version) { "application/json" } else { "" };
            xml.push_str(&format!("<Override PartName=\"/{}\" ContentType=\"{mime}\"/>", escape(name)));
        }
    }
    xml.push_str("</Types>");
    Ok(xml.into_bytes())
}

fn is_legacy_report_part(name: &str) -> bool {
    name == "Report/Layout" || name == "Report/LinguisticSchema" || name.starts_with("Report/StaticResources/") || name.starts_with("Report/CustomVisuals/")
}

/// Partes del original que se conservan tal cual (informe, consultas DAX, diagrama, ajustes y metadatos).
pub fn is_preserved_part(name: &str) -> bool {
    is_legacy_report_part(name) || name.starts_with("Report/definition/") || name.starts_with("DAXQueries/") || matches!(name, "DiagramLayout" | "DiagramState" | "Settings" | "Metadata")
}

/// Sustituye el informe de una plantilla por las partes originales (Layout, recursos, temas, visuales personalizados): el informe no cambio,
/// asi que Desktop lo recibe byte a byte. El resto de la plantilla (modelo, ajustes) no se toca.
pub fn pbit_with_report(pbit: &[u8], report: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    pbit_with_original_report(pbit, report, None)
}

pub fn pbit_with_original_report(pbit: &[u8], report: &[(String, Vec<u8>)], original: Option<&OriginalZip>) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(pbit)).map_err(|e| format!("plantilla no valida: {e}"))?;
    let schema = read_entry(&mut z, "DataModelSchema", &mut { MAX_TOTAL })?.ok_or("la plantilla no tiene DataModelSchema")?;
    Ok(rewrite_into(pbit, "DataModelSchema", &schema, report, None, MAX_TOTAL, original, Cursor::new(Vec::new()))?.into_inner())
}

/// Partes originales que se pueden conservar sin regenerar sus referencias.
pub fn preservation_parts(bytes: &[u8]) -> Result<(Vec<(String, Vec<u8>)>, Option<Vec<u8>>, OriginalZip), String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("[OBC440] Paquete ZIP dañado ({e})"))?;
    let mut report = Vec::new();
    let mut connections = None;
    let mut original = OriginalZip::default();
    let mut left = MAX_TOTAL;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.into_owned();
        if f.is_dir() {
            continue;
        }
        original.order.push(name.clone());
        if name == CONTENT_TYPES {
            original.content_types = Some(read_bounded(&mut f, &name, &mut left)?);
        } else if name == "Version" {
            original.version = crate::decode_text(&read_bounded(&mut f, &name, &mut left)?);
        } else if is_preserved_part(&name) {
            report.push((name.clone(), read_bounded(&mut f, &name, &mut left)?));
        } else if name == "Connections" {
            connections = Some(read_bounded(&mut f, &name, &mut left)?);
        }
    }
    Ok((report, connections, original))
}

/// Lee una parte con tope por parte (`MAX_PART`) y tope agregado (`left`, que se descuenta). Nunca confia en el tamano declarado.
fn read_bounded(f: &mut impl Read, name: &str, left: &mut u64) -> Result<Vec<u8>, String> {
    let lim = MAX_PART.min(*left);
    let mut b = Vec::new();
    f.take(lim + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
    if b.len() as u64 > lim {
        return Err(if lim == MAX_PART { format!("parte demasiado grande: {name}") } else { "el archivo expande demasiados bytes en total".to_string() });
    }
    *left -= b.len() as u64;
    Ok(b)
}

fn read_entry(z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str, left: &mut u64) -> Result<Option<Vec<u8>>, String> {
    let mut f = match z.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    Ok(Some(read_bounded(&mut f, name, left)?))
}

/// Texto UTF-8 de la parte `DataModelSchema` de un `.pbit` (UTF-16LE en el archivo).
pub fn schema_of_pbit(pbit: &[u8]) -> Result<String, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(pbit)).map_err(|e| format!("plantilla no valida: {e}"))?;
    validate::archive(&mut z)?;
    let b = read_entry(&mut z, "DataModelSchema", &mut { MAX_TOTAL })?.ok_or("la plantilla no tiene DataModelSchema")?;
    crate::decode_text(&b).ok_or_else(|| "DataModelSchema ilegible".to_string())
}

/// Parte `DataModel` de un `.pbix`.
pub fn datamodel_of_pbix(pbix: &[u8]) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(pbix)).map_err(|e| format!("[OBC440] El .pbix tiene un ZIP dañado ({e})"))?;
    // libro de Excel con modelo de Power Pivot (`xl/model/item.data`): metadatos en XML (MS-XLDM), no en SQLite; pbixray los lee, Binam Data aun no (notes/54)
    if z.index_for_name("DataModel").is_none() && z.index_for_name("xl/model/item.data").is_some() {
        return Err("es un libro de Excel con modelo de Power Pivot (metadatos XML): Binam Data aún no lo abre; guarda el modelo como .pbix desde la aplicación de escritorio de referencia (Archivo > Importar > Libro de Excel)".to_string());
    }
    validate::archive(&mut z)?;
    if let Some(b) = read_entry(&mut z, "DataModel", &mut { MAX_PART })? {
        return Ok(b);
    }
    // informe de conexion en vivo (modelo en un servidor externo): sin DataModel; se explica en vez de un error opaco (porte de pbixray LiveConnectionError)
    if let Some(c) = read_entry(&mut z, "Connections", &mut { 1 << 20 })? {
        let kind = crate::decode_text(&c)
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|j| j["Connections"].as_array().and_then(|a| a.iter().find_map(|c| c["ConnectionType"].as_str().map(String::from))));
        if let Some(k) = kind.filter(|k| k.to_ascii_lowercase().contains("live")) {
            return Err(format!("el .pbix es un informe de conexión en vivo ({k}): no lleva modelo; el modelo está en un servicio externo, como Analysis Services"));
        }
    }
    Err("el .pbix no tiene DataModel".to_string())
}

/// Consultas de Power Query de la parte `DataMashup`; `None` si el paquete no la lleva (modelo V3: el M va en el DataModel).
pub fn mashup_of_pbix(pbix: &[u8]) -> Result<Option<Vec<crate::mashup::MashupQuery>>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(pbix)).map_err(|e| e.to_string())?;
    match read_entry(&mut z, "DataMashup", &mut { MAX_PART })? {
        Some(b) => Ok(Some(crate::mashup::read(&b)?.query_list())),
        None => Ok(None),
    }
}

/// Inverso de `from_pbit`: un `.pbit` con el informe y los ajustes del `.pbix` y el `DataModelSchema` dado (UTF-8; se escribe en UTF-16LE sin BOM).
/// Sirve para reutilizar el lector de plantillas (informe + modelo) con un `.pbix`.
pub fn to_pbit(pbix: &[u8], schema: &str) -> Result<Vec<u8>, String> {
    to_pbit_with(pbix, schema, MAX_TOTAL)
}

/// `to_pbit` con tope agregado explicito de bytes expandidos.
pub fn to_pbit_with(pbix: &[u8], schema: &str, max_total: u64) -> Result<Vec<u8>, String> {
    rewrite(pbix, "DataModelSchema", &utf16le(schema), &[], None, max_total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_of(parts: &[(&str, usize)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in [
            ("Version", "1.28"),
            (CONTENT_TYPES, "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"json\" ContentType=\"\"/></Types>"),
        ] {
            w.start_file(name, o).unwrap();
            w.write_all(bytes.as_bytes()).unwrap();
        }
        for (n, len) in parts {
            w.start_file(*n, o).unwrap();
            w.write_all(&vec![b'a'; *len]).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn tope_agregado_de_bytes_expandidos() {
        // muchas partes pequenas que juntas superan el tope: antes no habia tope agregado (solo por parte)
        let z = zip_of(&[("a", 600), ("b", 600), ("c", 600)]);
        assert!(to_pbit_with(&z, "{}", 1000).unwrap_err().contains("total"));
        assert!(to_pbit_with(&z, "{}", 2000).is_ok());
    }

    #[test]
    fn pbix_conserva_orden_y_declara_partes_sin_defaults_vacios() {
        let template = zip_of(&[("Report/Layout", 8), ("SecurityBindings", 8)]);
        let theme = "Report/StaticResources/SharedResources/BaseThemes/Test.json";
        let resources = [(theme.to_string(), b"{}".to_vec())];
        let order = ["Version", CONTENT_TYPES, "Report/Layout", theme, "DataModel"].map(String::from);
        let mut output = Cursor::new(Vec::new());
        let original = OriginalZip { order: order.to_vec(), ..Default::default() };
        write_pbix(&template, b"modelo", &resources, None, Some(&original), &mut output).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(output.get_ref().as_slice())).unwrap();
        let written: Vec<_> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned()).collect();
        assert_eq!(written, order);
        let xml = read_entry(&mut zip, CONTENT_TYPES, &mut { MAX_TOTAL }).unwrap().unwrap();
        let xml = std::str::from_utf8(&xml).unwrap();
        assert!(!xml.contains("<Default"));
        assert!(!xml.contains("SecurityBindings"));
        assert!(xml.contains("/Report/StaticResources/SharedResources/BaseThemes/Test.json"));
        assert_eq!(zip.by_name("DataModel").unwrap().compression(), zip::CompressionMethod::Stored);
    }
}
