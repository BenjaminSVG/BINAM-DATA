//! OPC/zip containers (`.pbit` today; `.pbix` shares the same reader): bounded reads, no path escapes,
//! UTF-16LE text helpers and an atomic writer that never overwrites.

use crate::error::{ConvError, Res};
use std::io::{Read, Write};
use std::path::Path;

/// Largest entry after decompression (256 MiB: custom visuals and images can be large).
pub const MAX_ENTRY_BYTES: u64 = 256 << 20;
/// Largest total after decompression.
pub const MAX_TOTAL_BYTES: u64 = 768 << 20;
/// Most entries.
pub const MAX_ENTRIES: usize = 20_000;

/// `true` for a relative path made only of normal components (no `..`, no drive, no leading slash).
pub fn safe_name(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('/') && !n.contains('\\') && !n.contains(':') && n.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Reads every file entry of a zip. Entries with an unsafe name are refused (exit 5).
pub fn read_zip(path: &Path) -> Res<Vec<(String, Vec<u8>)>> {
    let meta = std::fs::metadata(path).map_err(|e| ConvError::io(format!("{}: {e}", path.display())))?;
    if meta.len() > MAX_TOTAL_BYTES {
        return Err(ConvError::limit("package larger than 768 MiB"));
    }
    let f = std::fs::File::open(path).map_err(|e| ConvError::io(format!("{}: {e}", path.display())))?;
    read_zip_from(std::io::BufReader::new(f), &path.display().to_string())
}

/// [`read_zip`] over any seekable source (`label` is used in messages).
pub fn read_zip_from<R: Read + std::io::Seek>(r: R, label: &str) -> Res<Vec<(String, Vec<u8>)>> {
    let mut z = zip::ZipArchive::new(r).map_err(|e| ConvError::format(format!("{label}: not a zip package ({e})")))?;
    if z.len() > MAX_ENTRIES {
        return Err(ConvError::limit(format!("package has more than {MAX_ENTRIES} entries")));
    }
    let mut out = Vec::new();
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| ConvError::format(format!("zip entry {i}: {e}")))?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().map_err(|e| ConvError::format(format!("zip entry {i}: {e}")))?.into_owned();
        if !safe_name(&name) {
            return Err(ConvError::limit(format!("unsafe entry name in package: {name}")));
        }
        if e.size() > MAX_ENTRY_BYTES {
            return Err(ConvError::limit(format!("{name}: larger than 256 MiB")));
        }
        let mut buf = Vec::with_capacity(e.size().min(1 << 24) as usize);
        (&mut e).take(MAX_ENTRY_BYTES + 1).read_to_end(&mut buf).map_err(|e| ConvError::io(format!("{name}: {e}")))?;
        if buf.len() as u64 > MAX_ENTRY_BYTES {
            return Err(ConvError::limit(format!("{name}: larger than 256 MiB once decompressed")));
        }
        total += buf.len() as u64;
        if total > MAX_TOTAL_BYTES {
            return Err(ConvError::limit("package larger than 768 MiB once decompressed"));
        }
        out.push((name, buf));
    }
    Ok(out)
}

/// Zip bytes of `parts` (deflate), in the given order.
pub fn zip_bytes(parts: &[(String, Vec<u8>)]) -> Res<Vec<u8>> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).unix_permissions(0o644);
    for (n, b) in parts {
        if !safe_name(n) {
            return Err(ConvError::limit(format!("unsafe entry name: {n}")));
        }
        w.start_file(n.as_str(), opts).map_err(|e| ConvError::io(format!("{n}: {e}")))?;
        w.write_all(b).map_err(|e| ConvError::io(format!("{n}: {e}")))?;
    }
    Ok(w.finish().map_err(|e| ConvError::io(format!("zip: {e}")))?.into_inner())
}

/// Writes `parts` as a zip at `out`. Refuses to overwrite unless `replace` (the caller already confirmed it); writes a temp file next to it, then renames.
pub fn write_zip(out: &Path, parts: &[(String, Vec<u8>)], replace: bool) -> Res<()> {
    if out.exists() && !replace {
        return Err(ConvError::io(format!("{} already exists; refusing to overwrite", out.display())));
    }
    let bytes = zip_bytes(parts)?;
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| ConvError::io(format!("{}: {e}", dir.display())))?;
    }
    let tmp = out.with_extension(format!("{}.tmp", out.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default()));
    std::fs::write(&tmp, &bytes).map_err(|e| ConvError::io(format!("{}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        ConvError::io(format!("{}: {e}", out.display()))
    })
}

/// UTF-16LE without BOM (how Desktop writes `Version`, `DataModelSchema`, `Report/Layout`, `Metadata`...).
pub fn utf16le(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Decodes UTF-16 (BOM or LE without BOM, detected from a zero second byte) or UTF-8 (optional BOM).
pub fn decode_text(b: &[u8]) -> Res<String> {
    let units = |body: &[u8], be: bool| -> Res<String> {
        if body.len() % 2 != 0 {
            return Err(ConvError::syntax("odd UTF-16 byte count"));
        }
        let v: Vec<u16> = body.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        String::from_utf16(&v).map_err(|_| ConvError::syntax("malformed UTF-16"))
    };
    if let Some(r) = b.strip_prefix(b"\xFF\xFE") {
        return units(r, false);
    }
    if let Some(r) = b.strip_prefix(b"\xFE\xFF") {
        return units(r, true);
    }
    if let Some(r) = b.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8(r.to_vec()).map_err(|_| ConvError::syntax("not valid UTF-8"));
    }
    if b.len() >= 2 && b[1] == 0 && b[0] != 0 {
        return units(b, false);
    }
    String::from_utf8(b.to_vec()).map_err(|_| ConvError::syntax("not valid UTF-8"))
}
