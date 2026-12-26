//! Importación pasiva de paquetes. Nunca extrae archivos a disco ni evalúa el contenido.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Cursor, Read},
};

pub(crate) const ROUTE: &str = "/api/customvisual/inspect";
pub(crate) const PREPARE: &str = "/api/customvisual/prepare";
pub(crate) const SETTINGS: &str = "/api/customvisual/settings";
pub(crate) const RECOVER: &str = "/api/customvisual/recover";
pub(crate) const MAX_PACKAGE: usize = 25 << 20;
const MAX_INFLATED: u64 = 64 << 20;
const MAX_ENTRIES: usize = 256;
const MAX_MANIFEST: u64 = 32 << 20;

fn declared_entries(bytes: &[u8]) -> Option<usize> {
    let tail = &bytes[bytes.len().saturating_sub(22 + u16::MAX as usize)..];
    let end = tail.windows(22).enumerate().rev().find_map(|(i, record)| {
        let comment_len = u16::from_le_bytes([record[20], record[21]]) as usize;
        (record.starts_with(b"PK\x05\x06") && i + 22 + comment_len == tail.len()).then_some(record)
    })?;
    // El tamaño permitido cabe en un ZIP ordinario de un solo volumen.
    if end[4..8] != [0; 4] || end[8..10] != end[10..12] {
        return None;
    }
    Some(u16::from_le_bytes([end[10], end[11]]) as usize)
}

pub(crate) fn inspect(bytes: &[u8]) -> Result<Value, String> {
    Ok(read_package(bytes)?.meta)
}

struct Package {
    meta: Value,
    script: String,
    style: String,
}

fn read_package(bytes: &[u8]) -> Result<Package, String> {
    if bytes.len() > MAX_PACKAGE {
        return Err("El paquete supera los 25 MiB.".into());
    }
    let invalid = "Paquete ZIP dañado o no compatible.";
    let count = declared_entries(bytes).ok_or(invalid)?;
    if count > MAX_ENTRIES {
        return Err("Demasiadas entradas en el paquete.".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| invalid)?;
    if zip.len() != count {
        return Err("Número de entradas inválido o rutas duplicadas.".into());
    }
    let mut names = HashSet::new();
    let mut json_files = HashMap::new();
    let mut consumed = 0u64;
    let mut scripts = Vec::new();
    let mut styles = Vec::new();
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|_| invalid)?;
        let name = entry.name().map_err(|_| invalid)?.trim_end_matches('/').to_string();
        let valid_name = name.len() <= 512
            && name.split('/').all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && !part.ends_with(['.', ' '])
                    && !part
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\\' | ':'))
            });
        if !valid_name
            || !names.insert(name.to_ascii_lowercase())
            || entry.enclosed_name().is_none()
            || entry.is_symlink()
        {
            return Err("Ruta inválida o duplicada en el paquete.".into());
        }
        let remaining = MAX_INFLATED - consumed;
        if entry.size() > remaining {
            return Err("El paquete supera el límite de descompresión.".into());
        }
        let expected = entry.size();
        let mut reader = entry.take(remaining + 1);
        let resource = name.starts_with("resources/");
        let script = resource && name.ends_with(".js");
        let style = resource && name.ends_with(".css");
        let retain = script || style || name == "package.json" || name == "pbiviz.json"
            || name.ends_with(".pbiviz.json") || name == "capabilities.json";
        let actual = if retain {
            if expected > MAX_MANIFEST {
                return Err("Manifiesto demasiado grande.".into());
            }
            let mut data = Vec::new();
            let actual = reader
                .by_ref()
                .take(MAX_MANIFEST + 1)
                .read_to_end(&mut data)
                .map_err(|_| "Manifiesto dañado.")? as u64;
            if actual > MAX_MANIFEST {
                return Err("Manifiesto demasiado grande.".into());
            }
            if script || style {
                let text = String::from_utf8(data).map_err(|_| "Recurso de texto inválido.")?;
                if script { scripts.push((name, text)); } else { styles.push(text); }
            } else {
                json_files.insert(name, data);
            }
            actual
        } else {
            io::copy(&mut reader, &mut io::sink()).map_err(|_| "Entrada ZIP dañada.")?
        };
        if actual > remaining || expected != actual {
            return Err("Tamaño descomprimido inválido.".into());
        }
        consumed += actual;
    }

    let parse = |name: &str| -> Result<Value, String> {
        let bytes = json_files
            .get(name)
            .ok_or("Falta un manifiesto del visual.")?;
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| "Manifiesto JSON inválido.".into())
    };
    let package = parse("package.json")?;
    let resource_id = package["metadata"]["pbivizjson"]["resourceId"].as_str();
    let manifest_path = resource_id.and_then(|id| {
        package["resources"]
            .as_array()?
            .iter()
            .find(|resource| resource["resourceId"].as_str() == Some(id))?["file"]
            .as_str()
    });
    let manifest = match manifest_path {
        Some(path) if path.starts_with("resources/") && path.ends_with(".pbiviz.json") => {
            parse(path)?
        }
        Some(_) => return Err("Ruta del manifiesto inválida.".into()),
        None if resource_id.is_some() => return Err("Falta el recurso del manifiesto.".into()),
        None if json_files.contains_key("pbiviz.json") => parse("pbiviz.json")?,
        None => Value::Null,
    };
    let visual = package
        .get("visual")
        .or_else(|| manifest.get("visual"))
        .ok_or("Faltan los metadatos del visual.")?;
    let guid = visual["guid"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
        .ok_or("Identificador del visual inválido.")?;
    if manifest["visual"]["guid"]
        .as_str()
        .is_some_and(|v| v != guid)
    {
        return Err("Los identificadores de los manifiestos no coinciden.".into());
    }
    let source = manifest["content"]["js"].as_str().filter(|s| !s.is_empty()).map(String::from)
        .unwrap_or_else(|| scripts.into_iter().map(|(_, source)| source).collect::<Vec<_>>().join("\n;\n"));
    if source.is_empty() {
        return Err("Falta el JavaScript del visual.".into());
    }
    let name = visual["displayName"]
        .as_str()
        .or_else(|| visual["name"].as_str())
        .unwrap_or(guid);
    let version = visual["version"]
        .as_str()
        .or_else(|| package["version"].as_str())
        .unwrap_or("");
    let capabilities = manifest.get("capabilities").cloned()
        .or_else(|| parse("capabilities.json").ok()).unwrap_or_default();
    if capabilities.to_string().len() > 256 * 1024 {
        return Err("Las capacidades del visual exceden el límite de metadatos.".into());
    }
    let icon = manifest["content"]["iconBase64"].as_str()
        .map(|s| s.strip_prefix("data:image/png;base64,").unwrap_or(s))
        .filter(|s| s.len() <= 128 * 1024)
        .filter(|s| STANDARD.decode(s).is_ok_and(|png| png.starts_with(b"\x89PNG\r\n\x1a\n")
            && png.get(12..16) == Some(b"IHDR")
            && png.get(16..24).is_some_and(|s| s.chunks_exact(4).all(|d| u32::from_be_bytes(d.try_into().unwrap()) <= 512))))
        .map(|s| format!("data:image/png;base64,{s}"));
    let meta = json!({
        "hash": format!("{:x}", Sha256::digest(bytes)),
        "guid": guid,
        "name": name.chars().filter(|c| !c.is_control()).take(200).collect::<String>(),
        "version": version.chars().filter(|c| !c.is_control()).take(64).collect::<String>(),
        "capabilities": capabilities,
        "icon": icon,
    });
    Ok(Package { meta, script: source, style: manifest["content"]["css"].as_str().map(String::from).unwrap_or_else(|| styles.join("\n")) })
}

fn hash_ok(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Default)]
pub(crate) struct Runtime {
    // Single-use frame tickets authorize one local navigation and contain no session token.
    frames: HashMap<String, (String, Package, std::time::Instant)>,
}

fn nonce() -> Result<String, &'static str> {
    let mut bytes = [0; 24];
    getrandom::getrandom(&mut bytes).map_err(|_| "No se pudo generar el identificador del marco.")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Runtime {
    pub(crate) fn settings(&mut self, network: &crate::network::NetworkSettings, method: &str, body: &[u8]) -> crate::Resp {
        if method == "GET" { return crate::ok(network.custom_visual_settings()); }
        if method != "PUT" { return crate::fail(405, "Método inválido."); }
        let Ok(change) = serde_json::from_slice::<Value>(body) else { return crate::fail(400, "Configuración inválida."); };
        if change["confirmed"] != true { return crate::fail(400, "Confirma el cambio."); }
        let result = if let Some(allow) = change["allow"].as_bool() {
            if !allow { self.frames.clear(); }
            network.write(|s| s["customVisuals"]["allow"] = json!(allow))
        } else if let Some(hash) = change["approve"].as_str().filter(|s| hash_ok(s)) {
            network.write(|s| {
                let approvals = &mut s["customVisuals"]["approved"];
                if !approvals.is_object() { *approvals = json!({}); }
                if approvals.as_object().is_some_and(|a| a.len() < 1024) {
                    approvals[hash] = json!(true);
                }
            })
        } else { return crate::fail(400, "Configuración inválida."); };
        match result {
            Ok(()) => crate::ok(network.custom_visual_settings()),
            Err(e) => crate::fail(500, e),
        }
    }

    pub(crate) fn prepare(&mut self, network: &crate::network::NetworkSettings, body: &[u8]) -> crate::Resp {
        let settings = network.custom_visual_settings();
        let hash = format!("{:x}", Sha256::digest(body));
        if settings["allow"] != true || settings["approved"][&hash] != true {
            return crate::fail(403, "La ejecución de este paquete no está autorizada.");
        }
        self.frames.retain(|_, (_, _, issued)| issued.elapsed().as_secs() < 15);
        if self.frames.len() >= 12 { return crate::fail(429, "Demasiadas cargas de visuales pendientes."); }
        let package = match read_package(body) {
            Ok(package) => package,
            Err(e) => return crate::fail(400, e),
        };
        let pending_bytes = self.frames.values().map(|(_, package, _)| package.script.len() + package.style.len()).sum::<usize>();
        if pending_bytes + package.script.len() + package.style.len() > MAX_INFLATED as usize {
            return crate::fail(429, "Los visuales pendientes alcanzaron el límite de memoria.");
        }
        let ticket = match nonce() { Ok(n) => n, Err(e) => return crate::fail(500, e) };
        self.frames.insert(ticket.clone(), (hash.clone(), package, std::time::Instant::now()));
        crate::ok(json!({ "src": format!("/cv/{hash}/frame.html?ticket={ticket}"), "ticket": ticket }))
    }

    pub(crate) fn frame(&mut self, network: &crate::network::NetworkSettings, path: &str, query: &str) -> Option<(String, String)> {
        let hash = path.strip_prefix("/cv/")?.strip_suffix("/frame.html")?;
        let ticket = query.strip_prefix("ticket=")?;
        if !hash_ok(hash) || ticket.len() != 48 { return None; }
        let settings = network.custom_visual_settings();
        if settings["allow"] != true || settings["approved"][hash] != true { return None; }
        let (registered, package, issued) = self.frames.remove(ticket)?;
        if registered != hash || issued.elapsed().as_secs() >= 15 { return None; }
        let nonce = nonce().ok()?;
        let package = json!({ "guid": package.meta["guid"], "script": package.script, "style": package.style, "ticket": ticket });
        // Never interpolate package text as HTML or as executable source in the bootstrap itself.
        let data = package.to_string().replace('<', "\\u003c").replace('>', "\\u003e");
        let bootstrap = include_str!("../web/customvisual_frame.js");
        // Both policies apply. Chromium propagates the nonce to dynamic import(), so the
        // second policy deliberately has no external script sources and no nonce.
        let csp = format!("default-src 'none'; script-src 'nonce-{nonce}' 'unsafe-eval'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; frame-src 'none'; child-src 'none'; worker-src 'none'; object-src 'none'; media-src 'none'; manifest-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'; sandbox allow-scripts, script-src 'unsafe-inline' 'unsafe-eval'");
        let html = format!("<!doctype html><meta charset=utf-8><style>html,body,#visual{{margin:0;width:100%;height:100%;overflow:hidden}}</style><main id=visual></main><script nonce=\"{nonce}\">{bootstrap}\nstartVisualFrame({data});</script>");
        Some((html, csp))
    }
}

pub(crate) fn recover(report: &Value, body: &[u8]) -> crate::Resp {
    use std::io::Write;
    let Ok(request) = serde_json::from_slice::<Value>(body) else { return crate::fail(400, "Solicitud inválida."); };
    let Some(guid) = request["guid"].as_str().filter(|s| !s.is_empty() && s.len() <= 128 &&
        s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))) else {
        return crate::fail(400, "GUID inválido.");
    };
    let prefix = format!("CustomVisuals/{guid}/");
    let mut entries = report["pbi"]["customResources"].as_object().into_iter().flatten()
        .filter_map(|(path, data)| Some((path.strip_prefix(&prefix)?, data.as_str()?))).peekable();
    if entries.peek().is_none() { return crate::fail(404, "El informe no contiene el paquete de este visual."); }
    let result = (|| -> Result<_, String> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut remaining = MAX_INFLATED as usize;
        for (count, (name, encoded)) in entries.enumerate() {
            if count >= MAX_ENTRIES || encoded.len() > 2 * remaining { return Err("Paquete demasiado grande.".into()); }
            let bytes = STANDARD.decode(encoded).map_err(|_| "Recurso inválido.")?;
            remaining = remaining.checked_sub(bytes.len()).ok_or("Paquete demasiado grande.")?;
            zip.start_file(name, options).map_err(|e| e.to_string())?;
            zip.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        let bytes = zip.finish().map_err(|e| e.to_string())?.into_inner();
        let mut meta = inspect(&bytes)?;
        if meta["guid"] != guid { return Err("El recurso corresponde a otro GUID.".into()); }
        meta["package"] = json!(STANDARD.encode(bytes));
        Ok(meta)
    })();
    match result { Ok(meta) => crate::ok(meta), Err(e) => crate::fail(400, e) }
}
