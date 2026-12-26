use super::{bad, R};
use std::io::Read;

pub(super) fn decompress(src: &[u8], size: usize) -> R<Vec<u8>> {
    let mut output = Vec::with_capacity(size.min(1 << 20));
    brotli_decompressor::Decompressor::new(src, 4096)
        .take(size as u64 + 1)
        .read_to_end(&mut output)
        .map_err(|e| bad(format!("brotli: {e}")))?;
    if output.len() != size {
        return Err(bad("brotli: decoded size differs from the page header"));
    }
    Ok(output)
}
