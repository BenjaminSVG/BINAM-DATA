//! Contenedor ABF (archivo de respaldo de Analysis Services) sin comprimir.
//! Procedencia: medido sobre el `DataModel` ya descomprimido de 6 muestras de Microsoft (notes/37, seccion 4).
//! Forma: firma UTF-16LE (72 bytes) + cabecera XML UTF-16LE en la pagina 0 + archivos virtuales + directorio virtual
//! (XML UTF-8, o UTF-16LE en los .pbix antiguos) + `LOG` (XML UTF-16 con BOM) que da nombre logico a cada archivo.

use super::DmError;

pub const SIGNATURE: &str = "STREAM_STORAGE_SIGNATURE_)!@#$%^&*(";
pub const HEADER_LEN: usize = 72;
pub const PAGE: usize = 0x1000;
/// Limites de seguridad: nada de lo que el archivo declare puede superar esto.
pub const MAX_FILES: usize = 200_000;
pub const MAX_XML: usize = 64 << 20;

#[derive(Debug, Clone)]
pub struct AbfFile {
    /// Ruta logica (con la carpeta de persistencia de Desktop, p. ej. `...\Data\<guid>.19.db\X (10).tbl\...`).
    pub path: String,
    pub storage: String,
    pub offset: usize,
    pub size: usize,
    /// Tamano descomprimido segun el LOG (con `ApplyCompression` el contenido guardado esta comprimido con XPress8).
    pub log_size: usize,
}

impl AbfFile {
    /// Ultimo componente de la ruta (lo que `StorageFile.FileName` contiene en el esquema).
    pub fn file_name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }
}

#[derive(Debug)]
pub struct Abf<'a> {
    pub data: &'a [u8],
    pub files: Vec<AbfFile>,
    pub error_code: bool,
    pub apply_compression: bool,
    /// Contenido descomprimido (XPress8) de cada archivo cuando `apply_compression`; vacio si no hay compresion por archivo.
    unpacked: Vec<Vec<u8>>,
}

pub fn is_abf(b: &[u8]) -> bool {
    if b.len() < HEADER_LEN {
        return false;
    }
    let mut want = vec![0xFF, 0xFE];
    for u in SIGNATURE.encode_utf16() {
        want.extend_from_slice(&u.to_le_bytes());
    }
    b[..HEADER_LEN] == want[..]
}

fn utf16(b: &[u8]) -> Result<String, DmError> {
    let b = if b.starts_with(&[0xFF, 0xFE]) { &b[2..] } else { b };
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16(&u).map_err(|_| DmError::Format("XML UTF-16 invalido".into()))
}

/// Texto del primer `<tag>..</tag>` (sin anidar). Desescapa las 5 entidades XML.
pub(crate) fn tag_text(s: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let i = s.find(&open)? + open.len();
    let j = s[i..].find(&format!("</{tag}>"))? + i;
    Some(unescape(&s[i..j]))
}

/// Bloques `<tag>..</tag>` consecutivos del mismo nivel (sirve para listas planas como BackupFile/FileGroup).
pub(crate) fn tag_blocks<'a>(s: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(i) = s[pos..].find(&open) {
        let a = pos + i + open.len();
        match s[a..].find(&close) {
            Some(j) => {
                out.push(&s[a..a + j]);
                pos = a + j + close.len();
            }
            None => break,
        }
    }
    out
}

pub(crate) fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn num(s: &str, tag: &str) -> Result<usize, DmError> {
    tag_text(s, tag)
        .and_then(|t| t.trim().parse::<u64>().ok())
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| DmError::Format(format!("falta o es invalido <{tag}>")))
}

impl<'a> Abf<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Abf<'a>, DmError> {
        if !is_abf(data) {
            return Err(DmError::Format("no es un ABF sin comprimir (firma)".into()));
        }
        if data.len() < PAGE {
            return Err(DmError::Format("ABF truncado".into()));
        }
        let hdr = utf16(&data[HEADER_LEN..PAGE])?;
        let hdr = hdr.trim_end_matches(|c| c == ' ' || c == '\0');
        let error_code = tag_text(hdr, "ErrorCode").as_deref() == Some("true");
        let apply_compression = tag_text(hdr, "ApplyCompression").as_deref() == Some("true");
        let vd_off = num(hdr, "m_cbOffsetHeader")?;
        let vd_len = num(hdr, "DataSize")?;
        let vd = slice(data, vd_off, vd_len, "directorio virtual")?;
        if vd_len > MAX_XML {
            return Err(DmError::Limit("directorio virtual demasiado grande"));
        }
        // UTF-8 en los .pbix recientes; UTF-16LE (sin BOM) en los antiguos (ET de pbixray lo detecta por `<` seguido de NUL)
        let vd_owned;
        let vd = if vd.len() >= 2 && vd[1] == 0 {
            vd_owned = utf16(vd)?;
            vd_owned.as_str()
        } else {
            std::str::from_utf8(vd).map_err(|_| DmError::Format("directorio virtual no es UTF-8 ni UTF-16".into()))?
        };
        let mut virt = std::collections::HashMap::new();
        let mut order = Vec::new();
        for b in tag_blocks(vd, "BackupFile") {
            if order.len() >= MAX_FILES {
                return Err(DmError::Limit("demasiados archivos"));
            }
            let p = tag_text(b, "Path").unwrap_or_default();
            let ent = (num(b, "m_cbOffsetHeader")?, num(b, "Size")?);
            slice(data, ent.0, ent.1, "archivo virtual")?;
            virt.insert(p.clone(), ent);
            order.push(p);
        }
        // pbixray toma el ULTIMO archivo del directorio como LOG (se acepta tambien el nombre `LOG`)
        let log_ent = *virt.get("LOG").or_else(|| order.last().and_then(|p| virt.get(p))).ok_or_else(|| DmError::Format("sin LOG".into()))?;
        let mut log_bytes = slice(data, log_ent.0, log_ent.1, "LOG")?;
        if error_code && log_bytes.len() >= 4 {
            log_bytes = &log_bytes[..log_bytes.len() - 4];
        }
        if log_bytes.len() > MAX_XML {
            return Err(DmError::Limit("LOG demasiado grande"));
        }
        let log = utf16(log_bytes)?;
        let mut files = Vec::new();
        for fg in tag_blocks(&log, "FileGroup") {
            for bf in tag_blocks(fg, "BackupFile") {
                let storage = tag_text(bf, "StoragePath").unwrap_or_default();
                if let Some(&(offset, size)) = virt.get(&storage) {
                    if files.len() >= MAX_FILES {
                        return Err(DmError::Limit("demasiados archivos"));
                    }
                    let log_size = tag_text(bf, "Size").and_then(|t| t.trim().parse::<usize>().ok()).unwrap_or(size);
                    files.push(AbfFile { path: tag_text(bf, "Path").unwrap_or_default(), storage, offset, size, log_size });
                }
            }
        }
        let mut abf = Abf { data, files, error_code, apply_compression, unpacked: Vec::new() };
        if apply_compression {
            // compresion por archivo (XPress8, porte de pbixray/xpress8, notes/54): se descomprime todo al abrir con tope agregado
            let mut total = 0usize;
            let mut out = Vec::with_capacity(abf.files.len());
            for f in &abf.files {
                total = total.saturating_add(f.log_size);
                if total > super::xpress9::MAX_OUT {
                    return Err(DmError::Limit("ABF descomprimido demasiado grande"));
                }
                let raw = abf.bytes_raw(f);
                let b = super::xpress8::decompress_chunked(raw, f.log_size)?;
                if b.len() != f.log_size {
                    return Err(DmError::Format(format!("tamano descomprimido de {} no coincide con el LOG", f.file_name())));
                }
                out.push(b);
            }
            abf.unpacked = out;
        }
        Ok(abf)
    }

    fn bytes_raw(&self, f: &AbfFile) -> &'a [u8] {
        let s = &self.data[f.offset..f.offset + f.size];
        if self.error_code && s.len() >= 4 {
            &s[..s.len() - 4]
        } else {
            s
        }
    }

    /// Contenido de un archivo (recorta los 4 ultimos bytes si la cabecera declara ErrorCode, como se midio).
    pub fn bytes(&self, f: &AbfFile) -> &[u8] {
        if !self.unpacked.is_empty() {
            if let Some(i) = self.files.iter().position(|x| std::ptr::eq(x, f)) {
                return &self.unpacked[i];
            }
        }
        self.bytes_raw(f)
    }

    pub fn by_name(&self, file_name: &str) -> Option<&[u8]> {
        let i = self.files.iter().position(|f| f.file_name() == file_name)?;
        Some(if self.unpacked.is_empty() { self.bytes_raw(&self.files[i]) } else { &self.unpacked[i] })
    }
}

fn slice<'a>(d: &'a [u8], off: usize, len: usize, what: &'static str) -> Result<&'a [u8], DmError> {
    let end = off.checked_add(len).ok_or(DmError::Limit(what))?;
    d.get(off..end).ok_or_else(|| DmError::Format(format!("{what} fuera de rango")))
}
