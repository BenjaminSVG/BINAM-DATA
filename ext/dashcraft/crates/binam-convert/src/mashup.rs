//! `DataMashup`: the Power Query container inside `.pbit` / `.pbix` (layout in [MS-QDEFF], checked against Desktop
//! files in `notes/36-pbit-medido.md`).
//!
//! `u32 version(0) | u32 n + package zip (Config/Package.xml, [Content_Types].xml, Formulas/Section1.m) |
//!  u32 n + permissions XML (UTF-8 BOM) | u32 n + metadata (u32 0, u32 xmlLen, XML, u32 contentLen, content zip) |
//!  u32 n + permission bindings (DPAPI blob; empty here: Desktop then applies default permissions)`.

use crate::container::{read_zip, zip_bytes};
use crate::error::{ConvError, Res};
use std::path::Path;

/// One Power Query query of the section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub name: String,
    /// M expression (`let ... in ...`, a value or `(args) => ...`), without the trailing `;`.
    pub expr: String,
    /// Loaded into the model (a table). Parameters, functions and staging queries are not.
    pub loaded: bool,
    /// Query group (folder) name.
    pub group: Option<String>,
}

pub use pbi_formats::mashup::{parse_section, Mashup};

fn is_ident(n: &str) -> bool {
    let mut c = n.chars();
    match c.next() {
        Some(f) if f.is_alphabetic() || f == '_' => {}
        _ => return false,
    }
    n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') && !n.contains("..") && !n.ends_with('.') && !is_keyword(n)
}

fn is_keyword(n: &str) -> bool {
    matches!(n, "and" | "as" | "each" | "else" | "error" | "false" | "if" | "in" | "is" | "let" | "meta" | "not" | "null" | "or" | "otherwise" | "section" | "shared" | "then" | "true" | "try" | "type")
}

/// `Name` or `#"Na me"`.
pub fn m_name(n: &str) -> String {
    if is_ident(n) { n.to_string() } else { format!("#\"{}\"", n.replace('"', "\"\"")) }
}

fn esc_xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Percent-encoding used in `ItemPath` (everything but unreserved characters).
fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// Deterministic GUID text from a name (FNV-based; only has to be stable and unique per group).
pub fn guid_of(seed: &str) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for b in seed.bytes() {
        h1 = (h1 ^ u64::from(b)).wrapping_mul(0x100000001b3);
        h2 = (h2 ^ u64::from(b).rotate_left(3)).wrapping_mul(0x9E3779B97F4A7C15);
    }
    let a = h1.to_be_bytes();
    let b = h2.to_be_bytes();
    // version 4, variant 1
    format!("{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-4{:01x}{:02x}-{:01x}{:01x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}", a[0], a[1], a[2], a[3], a[4], a[5], a[6] & 0xf, a[7], 8 + (b[0] & 3), b[0] >> 4, b[1], b[2], b[3], b[4], b[5], b[6], b[7])
}

fn guid_bytes(g: &str) -> [u8; 16] {
    let hex: Vec<u8> = g.replace('-', "").as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap_or("00"), 16).unwrap_or(0)).collect();
    let mut b = [0u8; 16];
    b[..16.min(hex.len())].copy_from_slice(&hex[..16.min(hex.len())]);
    // .NET Guid: first three fields little-endian
    b[0..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    b
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        o.push(T[(n >> 18) as usize & 63] as char);
        o.push(T[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    o
}

/// The `QueryGroups` entry: `u32 count`, then per group `u32 0, guid, 7-bit length + UTF-8 name, u16 0, u32 order`.
fn query_groups_blob(groups: &[String]) -> String {
    let mut b = Vec::new();
    b.extend((groups.len() as u32).to_le_bytes());
    for (i, g) in groups.iter().enumerate() {
        b.extend(0u32.to_le_bytes());
        b.extend(guid_bytes(&guid_of(&format!("group:{g}"))));
        let n = g.len();
        if n < 128 {
            b.push(n as u8);
        } else {
            b.push((n & 0x7f) as u8 | 0x80);
            b.push((n >> 7) as u8);
        }
        b.extend(g.as_bytes());
        b.extend(0u16.to_le_bytes());
        b.extend((i as u32).to_le_bytes());
    }
    format!("s{}", b64(&b))
}

fn u32le(n: usize) -> [u8; 4] {
    (n as u32).to_le_bytes()
}

/// `Section1.m` text of `queries`.
pub fn section_text(queries: &[Query]) -> String {
    let mut s = String::from("section Section1;\r\n");
    for q in queries {
        s.push_str(&format!("\r\nshared {} = {};\r\n", m_name(&q.name), q.expr.trim_end().trim_end_matches(';')));
    }
    s
}

/// Builds a `DataMashup` for `queries`.
pub fn write(queries: &[Query], culture: &str) -> Res<Vec<u8>> {
    let bom = "\u{FEFF}";
    let package_xml = format!("{bom}<?xml version=\"1.0\" encoding=\"utf-8\"?><Package xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><Version>{}</Version><MinVersion>1.5.3296.0</MinVersion><Culture>{}</Culture></Package>", crate::pbit::PQ_VERSION, esc_xml(culture));
    let content_types = format!("{bom}<?xml version=\"1.0\" encoding=\"utf-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"text/xml\" /><Default Extension=\"m\" ContentType=\"application/x-ms-m\" /></Types>");
    let package = zip_bytes(&[
        ("Config/Package.xml".to_string(), package_xml.into_bytes()),
        ("[Content_Types].xml".to_string(), content_types.into_bytes()),
        ("Formulas/Section1.m".to_string(), format!("{bom}{}", section_text(queries)).into_bytes()),
    ])?;
    let permissions = format!("{bom}<?xml version=\"1.0\" encoding=\"utf-8\"?><PermissionList xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><CanEvaluateFuturePackages>false</CanEvaluateFuturePackages><FirewallEnabled>true</FirewallEnabled></PermissionList>");
    let mut groups: Vec<String> = Vec::new();
    for q in queries {
        if let Some(g) = &q.group {
            if !groups.contains(g) {
                groups.push(g.clone());
            }
        }
    }
    let mut meta = format!("{bom}<?xml version=\"1.0\" encoding=\"utf-8\"?><LocalPackageMetadataFile xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><Items><Item><ItemLocation><ItemType>AllFormulas</ItemType><ItemPath /></ItemLocation><StableEntries><Entry Type=\"IsTypeDetectionEnabled\" Value=\"sTrue\" /><Entry Type=\"RunBackgroundAnalysis\" Value=\"sFalse\" />");
    if !groups.is_empty() {
        meta.push_str(&format!("<Entry Type=\"QueryGroups\" Value=\"{}\" />", query_groups_blob(&groups)));
    }
    meta.push_str("</StableEntries></Item>");
    for q in queries {
        let is_fn = q.expr.trim_start().starts_with('(');
        meta.push_str(&format!("<Item><ItemLocation><ItemType>Formula</ItemType><ItemPath>Section1/{}</ItemPath></ItemLocation><StableEntries><Entry Type=\"IsHidden\" Value=\"l0\" />", pct(&q.name)));
        meta.push_str(&format!("<Entry Type=\"LoadToReportDisabled\" Value=\"{}\" />", if q.loaded { "l0" } else { "l1" }));
        if let Some(g) = &q.group {
            meta.push_str(&format!("<Entry Type=\"QueryGroupID\" Value=\"s{}\" />", guid_of(&format!("group:{g}"))));
        }
        meta.push_str("<Entry Type=\"FillErrorCode\" Value=\"sUnknown\" />");
        if is_fn {
            meta.push_str("<Entry Type=\"ResultType\" Value=\"sFunction\" />");
        } else if q.loaded {
            meta.push_str("<Entry Type=\"ResultType\" Value=\"sTable\" />");
        }
        meta.push_str("</StableEntries></Item>");
    }
    meta.push_str("</Items></LocalPackageMetadataFile>");
    let empty_zip: [u8; 22] = [0x50, 0x4b, 5, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut meta_block = Vec::new();
    meta_block.extend(0u32.to_le_bytes());
    meta_block.extend(u32le(meta.len()));
    meta_block.extend(meta.as_bytes());
    meta_block.extend(u32le(empty_zip.len()));
    meta_block.extend(empty_zip);
    let mut out = Vec::new();
    out.extend(0u32.to_le_bytes());
    out.extend(u32le(package.len()));
    out.extend(package);
    out.extend(u32le(permissions.len()));
    out.extend(permissions.as_bytes());
    out.extend(u32le(meta_block.len()));
    out.extend(meta_block);
    out.extend(0u32.to_le_bytes());
    Ok(out)
}

/// Reads a `DataMashup` part (the reader is shared with the `.pbix` importer).
pub fn read(b: &[u8]) -> Res<Mashup> {
    pbi_formats::mashup::read(b).map_err(ConvError::syntax)
}

/// Convenience for tests and tools: read the DataMashup of a `.pbit` file.
pub fn read_from_pbit(p: &Path) -> Res<Mashup> {
    let parts = read_zip(p)?;
    let (_, b) = parts.iter().find(|(n, _)| n == "DataMashup").ok_or_else(|| ConvError::format("no DataMashup part"))?;
    read(b)
}
