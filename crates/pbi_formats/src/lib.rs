//! PBIX/PBIT container reader. Clean-room: derived from observed archive layout (notes/ + oracle/survey_parts.py).

pub mod pbir;
pub mod tom;
#[cfg(feature = "datamodel")]
pub mod datamodel;
pub mod mashup;
pub mod pbix_write;
pub mod validate;

use std::io::{Cursor, Read};
use zip::ZipArchive;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportLayout {
    /// `Report/definition/**` (PBIR folder layout).
    Pbir,
    /// Single `Report/Layout` JSON blob.
    Legacy,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub size: u64,
    pub stored: bool,
}

#[derive(Debug)]
pub struct Pbix {
    pub parts: Vec<Part>,
    bytes: Vec<u8>,
}

impl Pbix {
    pub fn open<R: Read>(mut r: R) -> zip::result::ZipResult<Self> {
        let mut bytes = Vec::new();
        r.read_to_end(&mut bytes)?;
        let mut z = ZipArchive::new(Cursor::new(&bytes[..]))?;
        let mut parts = Vec::with_capacity(z.len());
        for i in 0..z.len() {
            let f = z.by_index(i)?;
            parts.push(Part { name: f.name()?.into_owned(), size: f.size(), stored: f.compression() == zip::CompressionMethod::Stored });
        }
        drop(z);
        Ok(Pbix { parts, bytes })
    }

    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.name == name)
    }

    pub fn layout(&self) -> ReportLayout {
        if self.parts.iter().any(|p| p.name.starts_with("Report/definition/")) {
            ReportLayout::Pbir
        } else if self.part("Report/Layout").is_some() {
            ReportLayout::Legacy
        } else {
            ReportLayout::Unknown
        }
    }

    /// PBIT templates carry no compressed `DataModel`.
    pub fn has_data_model(&self) -> bool {
        self.part("DataModel").is_some()
    }
}

impl Pbix {
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let mut z = ZipArchive::new(Cursor::new(&self.bytes[..])).ok()?;
        let mut f = z.by_name(name).ok()?;
        let mut out = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut out).ok()?;
        Some(out)
    }

    /// Text part. Observed: Version/Metadata/Settings/Report/Layout/DiagramLayout/SecurityBindings are UTF-16LE without BOM;
    /// [Content_Types].xml and Connections are UTF-8.
    pub fn read_text(&self, name: &str) -> Option<String> {
        decode_text(&self.read(name)?)
    }
}

pub fn decode_text(b: &[u8]) -> Option<String> {
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(b[3..].to_vec()).ok();
    }
    let be = b.starts_with(&[0xFE, 0xFF]);
    let (b16, off) = if be || b.starts_with(&[0xFF, 0xFE]) { (true, 2) } else { (b.len() >= 2 && b[1] == 0 && b[0] != 0, 0) };
    if b16 {
        let body = &b[off..];
        if body.len() % 2 != 0 {
            return None;
        }
        let unit = if be { u16::from_be_bytes } else { u16::from_le_bytes };
        let u: Vec<u16> = body.chunks_exact(2).map(|c| unit([c[0], c[1]])).collect();
        String::from_utf16(&u).ok()
    } else {
        String::from_utf8(b.to_vec()).ok()
    }
}

impl Pbix {
    /// UTF-8 text part (PBIR JSON files).
    pub fn read_text_utf8(&self, name: &str) -> Option<String> {
        String::from_utf8(self.read(name)?).ok()
    }
}

impl Pbix {
    /// Rewrite the archive: same part order, same stored/deflated choice, contents untouched
    /// except those in `replace` (name -> new bytes).
    pub fn write<W: std::io::Write + std::io::Seek>(&self, w: W, replace: &[(&str, Vec<u8>)]) -> zip::result::ZipResult<W> {
        use zip::write::SimpleFileOptions;
        let mut out = zip::ZipWriter::new(w);
        for part in &self.parts {
            let method = if part.stored { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
            let opt = SimpleFileOptions::default().compression_method(method).large_file(part.size > u32::MAX as u64);
            if part.name.ends_with('/') {
                out.add_directory(part.name.trim_end_matches('/'), opt)?;
                continue;
            }
            out.start_file(&part.name, opt)?;
            let data = match replace.iter().find(|(n, _)| *n == part.name) {
                Some((_, b)) => b.clone(),
                None => self.read(&part.name).unwrap_or_default(),
            };
            std::io::Write::write_all(&mut out, &data)?;
        }
        out.finish()
    }
}

mod parquet_write;
pub use parquet_write::{write_parquet, ParquetColumn, ParquetValues};
