//! Connectors: Excel.Workbook (xlsx read through a small zip + xml reader), Folder.Files / Folder.Contents,
//! Web.Contents (plain http on loopback only, no credentials) and Sqlite.Database (rusqlite; not an engine function, an Binam Data extension).
//! Shapes and types follow what the engine returns (oracle/m_conn.txt): navigation table Name/Data/Item/Kind/Hidden, per-column types by content.

use crate::lib_date::days_from_civil;
use crate::ty;
use crate::value::*;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::rc::Rc;

pub const NAMES: &[&str] = &["Excel.Workbook", "Folder.Files", "Folder.Contents", "Web.Contents", "Web.Headers", "Sqlite.Database", "Sqlite.Tables", "Parquet.Document", "Web.Page", "Html.Table", "Pdf.Tables", "Binam.SuggestedTables"];

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    let a: Vec<Value> = a.iter().map(|v| v.strip().clone()).collect();
    Some(match name {
        "Excel.Workbook" => excel(&a),
        "Binam.SuggestedTables" => suggested_tables(&a),
        "Folder.Files" => folder(&a, true),
        "Folder.Contents" => folder(&a, false),
        "Web.Contents" => web(&a, false),
        "Web.Headers" => web(&a, true),
        "Parquet.Document" => crate::lib_parquet::call(&a),
        "Web.Page" | "Html.Table" => crate::lib_html::call(name, &a),
        "Pdf.Tables" => pdf_tables(&a),
        _ => sqlite(&a), // Sqlite.Database and Sqlite.Tables
    })
}


/// Pdf.Tables: the engine finds tables with its own layout analysis (Page/Table items whose cell grouping is heuristic: oracle/formats_fixtures/book.pdf),
/// which cannot be reproduced faithfully. Files that are not PDFs fail like the engine; real PDFs get an explicit "not supported" error (notes/26-formats.md).
fn pdf_tables(a: &[Value]) -> R<Value> {
    let Some(Value::Binary(b)) = a.first() else { return err("Expression.Error", "We cannot convert the value to type Binary.") };
    let head = &b[..b.len().min(1024)];
    let tail = &b[b.len().saturating_sub(2048)..];
    let is_pdf = head.windows(5).any(|w| w == b"%PDF-") && tail.windows(5).any(|w| w == b"%%EOF");
    if !is_pdf {
        return err("DataSource.Error", "Pdf failed to load with result: Corrupted");
    }
    err("DataSource.Error", "Binam Data no admite Pdf.Tables. Exporta la tabla a CSV o Excel y carga ese archivo.")
}

pub(crate) fn field<'a>(v: Option<&'a Value>, k: &str) -> Option<&'a Value> {
    match v {
        Some(Value::Record(r)) => r.iter().find(|(n, _)| n == k).map(|x| &x.1),
        _ => None,
    }
}

fn need_files() -> R<()> {
    if crate::lib_data::files_allowed() {
        Ok(())
    } else {
        err("Expression.Error", "Local file access is disabled in this session.")
    }
}

fn nav(rows: Vec<Vec<Value>>, cols: &[&str], tys: &[&str]) -> Value {
    let mut t = Table::new(cols.iter().map(|c| c.to_string()).collect(), rows);
    t.types = tys.iter().map(|n| ty::prim(n).unwrap()).collect();
    Value::Table(Rc::new(t))
}

// ---------------------------------------------------------------- zip

struct Zip<'a> {
    d: &'a [u8],
    ents: Vec<(String, u16, usize, usize, usize)>, // name, method, local header offset, compressed size, expanded size
}

fn u16le(d: &[u8], i: usize) -> usize {
    d.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize)
}
fn u32le(d: &[u8], i: usize) -> usize {
    d.get(i..i + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

impl<'a> Zip<'a> {
    fn open(d: &'a [u8]) -> R<Zip<'a>> {
        let bad = || MError::new("DataFormat.Error", "External table is not in the expected format.");
        if d.len() < 22 {
            return Err(bad());
        }
        let lo = d.len().saturating_sub(22 + 65535);
        let eocd = (lo..=d.len() - 22).rev().find(|&i| u32le(d, i) == 0x06054b50).ok_or_else(bad)?;
        let (n, mut p) = (u16le(d, eocd + 10), u32le(d, eocd + 16));
        let mut ents = vec![];
        let mut expanded = 0u64;
        for _ in 0..n {
            if u32le(d, p) != 0x02014b50 {
                return Err(bad());
            }
            let (nl, el, cl) = (u16le(d, p + 28), u16le(d, p + 30), u16le(d, p + 32));
            let name = String::from_utf8_lossy(d.get(p + 46..p + 46 + nl).ok_or_else(bad)?).to_string();
            let size = u32le(d, p + 24);
            expanded += size as u64;
            if expanded > MAX_EXPANDED {
                return Err(too_big());
            }
            ents.push((name, u16le(d, p + 10) as u16, u32le(d, p + 42), u32le(d, p + 20), size));
            p += 46 + nl + el + cl;
        }
        Ok(Zip { d, ents })
    }
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let (_, method, off, csize, size) = self.ents.iter().find(|e| e.0.eq_ignore_ascii_case(name))?;
        let start = off + 30 + u16le(self.d, off + 26) + u16le(self.d, off + 28);
        let raw = self.d.get(start..start + csize)?;
        match method {
            0 => Some(raw.to_vec()),
            8 => {
                let mut out = vec![];
                // nunca más de lo declarado: la suma de lo declarado ya está limitada
                let max = (*size as u64).min(crate::lib_data::MAX_FILE);
                (&mut flate2::read::DeflateDecoder::new(raw)).take(max + 1).read_to_end(&mut out).ok()?;
                if out.len() as u64 > max {
                    return None;
                }
                Some(out)
            }
            _ => None,
        }
    }
}

/// Topes de un libro .xlsx, como en el conector MCP: 1 GiB descomprimido y 20 millones de celdas.
const MAX_EXPANDED: u64 = 1 << 30;
const MAX_CELLS: u64 = 20_000_000;
/// Cada celda con valor son dos nodos (`c` y `v`); el resto son filas, textos y estilos.
const MAX_NODES: u64 = 50_000_000;
/// Texto que pueden sumar las celdas: un libro pequeño repite una cadena compartida larga miles de veces.
const MAX_TEXT: u64 = 256 << 20;

fn too_big() -> MError {
    MError::new("DataFormat.Error", "The workbook is too large to load.")
}

/// Nodos y celdas que aún puede ocupar el libro, sumando todas sus partes.
struct Budget {
    nodes: u64,
    cells: u64,
}

impl Budget {
    fn take(&mut self, name: &str) -> R<()> {
        self.nodes = self.nodes.checked_sub(1).ok_or_else(too_big)?;
        if name == "c" {
            self.cells = self.cells.checked_sub(1).ok_or_else(too_big)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- xml

#[derive(Default)]
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    kids: Vec<Node>,
    text: String,
}

impl Node {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
    }
    fn child(&self, n: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == n)
    }
    fn all<'a>(&'a self, n: &'a str) -> impl Iterator<Item = &'a Node> {
        self.kids.iter().filter(move |k| k.name == n)
    }
}

fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut r = s;
    while let Some(i) = r.find(['&', '_']) {
        o.push_str(&r[..i]);
        r = &r[i..];
        let (rep, used) = if r.starts_with('&') {
            match r.find(';') {
                Some(e) => {
                    let ent = &r[1..e];
                    let c = match ent {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => ent.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok())).and_then(char::from_u32),
                    };
                    (c, e + 1)
                }
                None => (None, 1),
            }
        } else if r.len() >= 7 && r.as_bytes()[1] == b'x' && r.as_bytes()[6] == b'_' {
            // Excel escape _xHHHH_
            (u32::from_str_radix(&r[2..6], 16).ok().and_then(char::from_u32), 7)
        } else {
            (None, 1)
        };
        match rep {
            Some(c) => o.push(c),
            None => o.push_str(&r[..used]),
        }
        r = &r[used..];
    }
    o.push_str(r);
    o
}

fn local(n: &str) -> String {
    n.rsplit(':').next().unwrap_or(n).to_string()
}

fn parse_xml(s: &str) -> R<Node> {
    parse_xml_within(s, &mut Budget { nodes: MAX_NODES, cells: MAX_CELLS })
}

fn parse_xml_within(s: &str, budget: &mut Budget) -> R<Node> {
    parse_xml_rows(s, budget, None)
}

type RowSink<'a> = &'a mut dyn FnMut(&Node) -> R<()>;

/// Con `sink`, cada `row` de la primera `sheetData` del primer elemento se le entrega al cerrarse y no queda en el árbol:
/// una hoja grande no ocupa dos nodos y varios textos por celda a la vez.
fn parse_xml_rows(s: &str, budget: &mut Budget, mut sink: Option<RowSink>) -> R<Node> {
    // `stack` es [documento, raíz, sheetData] cuando lo que se cierra es una fila de la hoja
    fn close(stack: &mut [Node], node: Node, sink: &mut Option<RowSink>) -> R<()> {
        if let (Some(sink), [document, root, data]) = (sink.as_mut(), &*stack) {
            if node.name == "row" && data.name == "sheetData" && document.kids.is_empty() && root.child("sheetData").is_none() {
                return sink(&node);
            }
        }
        if let Some(parent) = stack.last_mut() {
            parent.kids.push(node);
        }
        Ok(())
    }
    let bad = || MError::new("DataFormat.Error", "The document cannot be opened because it is not valid XML.");
    const MAX_XML_DEPTH: usize = 256;
    // XML 1.0 §2.11: a literal CRLF or CR reaches the application as LF (`&#13;` and Excel's `_x000D_` are escapes and stay)
    let s = if s.contains('\r') { std::borrow::Cow::Owned(s.replace("\r\n", "\n").replace('\r', "\n")) } else { std::borrow::Cow::Borrowed(s) };
    let mut stack = vec![Node::default()];
    let mut i = 0;
    while i < s.len() {
        crate::eval::check_deadline()?;
        let r = &s[i..];
        if let Some(rest) = r.strip_prefix("<![CDATA[") {
            let e = rest.find("]]>").ok_or_else(bad)?;
            stack.last_mut().unwrap().text.push_str(&rest[..e]);
            i += 9 + e + 3;
        } else if r.starts_with("<!--") {
            i += r.find("-->").ok_or_else(bad)? + 3;
        } else if r.starts_with("<?") || r.starts_with("<!") {
            i += r.find('>').ok_or_else(bad)? + 1;
        } else if let Some(rest) = r.strip_prefix("</") {
            let e = rest.find('>').ok_or_else(bad)?;
            let n = stack.pop().ok_or_else(bad)?;
            if stack.is_empty() {
                return Err(bad());
            }
            close(&mut stack, n, &mut sink)?;
            i += 2 + e + 1;
        } else if r.starts_with('<') {
            if stack.len() > MAX_XML_DEPTH {
                return err("DataFormat.Error", "The XML document is nested too deeply.");
            }
            let e = r.find('>').ok_or_else(bad)?;
            let mut body = &r[1..e];
            let selfclose = body.ends_with('/');
            if selfclose {
                body = &body[..body.len() - 1];
            }
            let nl = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
            let mut node = Node { name: local(&body[..nl]), ..Default::default() };
            budget.take(&node.name)?;
            let mut at = body[nl..].trim_start();
            while let Some(eq) = at.find('=') {
                let k = local(at[..eq].trim());
                let v = at[eq + 1..].trim_start();
                let q = v.chars().next().filter(|c| *c == '"' || *c == '\'').ok_or_else(bad)?;
                let end = v[1..].find(q).ok_or_else(bad)?;
                node.attrs.push((k, unescape(&v[1..1 + end])));
                at = v[end + 2..].trim_start();
            }
            if selfclose {
                close(&mut stack, node, &mut sink)?;
            } else {
                stack.push(node);
            }
            i += e + 1;
        } else {
            let e = r.find('<').unwrap_or(r.len());
            stack.last_mut().unwrap().text.push_str(&unescape(&r[..e]));
            i += e;
        }
    }
    if stack.len() != 1 {
        return Err(bad());
    }
    Ok(stack.pop().unwrap())
}

#[test]
fn xlsx_xml_rejects_excessive_depth() {
    let xml = "<a>".repeat(256) + "<b/>" + &"</a>".repeat(256);
    let Err(error) = parse_xml(&xml) else { panic!("se aceptó XML demasiado anidado") };
    assert!(error.message.contains("nested too deeply"));
}

#[test]
fn xlsx_budget_is_shared_between_parts() {
    let mut budget = Budget { nodes: 10, cells: 3 };
    assert!(parse_xml_within("<row><c/><c/></row>", &mut budget).is_ok());
    assert!(parse_xml_within("<row><c/><c/></row>", &mut budget).is_err());
    let mut budget = Budget { nodes: 2, cells: 3 };
    assert!(parse_xml_within("<a><b/><b/></a>", &mut budget).is_err());
}

#[test]
fn xlsx_rejects_a_zip_that_declares_too_much() {
    // una entrada vacía que declara 2 GiB descomprimidos
    let mut zip = vec![0u8; 46 + 22];
    zip[..4].copy_from_slice(&0x02014b50u32.to_le_bytes());
    zip[24..28].copy_from_slice(&(2u32 << 30).wrapping_sub(1).to_le_bytes());
    zip[46..50].copy_from_slice(&0x06054b50u32.to_le_bytes());
    zip[56..58].copy_from_slice(&1u16.to_le_bytes());
    let Err(error) = Zip::open(&zip) else { panic!("se aceptó un libro enorme") };
    assert!(error.message.contains("too large"));
}

#[test]
fn xlsx_zip_reads_a_stored_entry_with_its_declared_size() {
    // cabecera local (30) + nombre + datos, directorio central (46) + nombre, fin (22)
    let mut zip = vec![0u8; 30];
    zip[26] = 1;
    zip.extend_from_slice(b"ahola");
    let central = zip.len();
    let mut entry = [0u8; 46];
    entry[..4].copy_from_slice(&0x02014b50u32.to_le_bytes());
    entry[20] = 4;
    entry[24] = 4;
    entry[28] = 1;
    zip.extend_from_slice(&entry);
    zip.push(b'a');
    let mut end = [0u8; 22];
    end[..4].copy_from_slice(&0x06054b50u32.to_le_bytes());
    end[10] = 1;
    end[16] = central as u8;
    zip.extend_from_slice(&end);
    let Ok(zip) = Zip::open(&zip) else { panic!("zip válido rechazado") };
    assert_eq!(zip.read("A").as_deref(), Some(&b"hola"[..]));
}

// ---------------------------------------------------------------- xlsx

type Grid = BTreeMap<(usize, usize), Value>;

fn si_text(n: &Node, out: &mut String) {
    match n.name.as_str() {
        "t" => out.push_str(&n.text),
        "rPh" => {}
        _ => n.kids.iter().for_each(|k| si_text(k, out)),
    }
}

fn cell_ref(r: &str) -> Option<(usize, usize)> {
    let l = r.find(|c: char| c.is_ascii_digit())?;
    let col = r[..l].bytes().try_fold(0usize, |a, c| c.is_ascii_alphabetic().then(|| a * 26 + (c.to_ascii_uppercase() - b'A' + 1) as usize))?;
    Some((r[l..].parse::<usize>().ok()?.checked_sub(1)?, col.checked_sub(1)?))
}

/// "A1:E4" or "A1" -> (row0, col0, row1, col1)
fn range_ref(r: &str) -> Option<(usize, usize, usize, usize)> {
    let r = r.replace('$', "");
    let (a, b) = r.split_once(':').unwrap_or((&r, &r));
    let (r0, c0) = cell_ref(a)?;
    let (r1, c1) = cell_ref(b)?;
    Some((r0.min(r1), c0.min(c1), r0.max(r1), c0.max(c1)))
}

pub(crate) fn is_date_fmt(id: usize, code: Option<&str>) -> bool {
    if matches!(id, 14..=22 | 27..=36 | 45..=47 | 50..=58) {
        return true;
    }
    let Some(code) = code else { return false };
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c.to_ascii_lowercase() {
            '"' => { for _ in chars.by_ref().take_while(|c| *c != '"') {} }
            '\\' | '_' | '*' => { chars.next(); }
            '[' => {
                let token = chars.by_ref().take_while(|c| *c != ']').collect::<String>().to_ascii_lowercase();
                if matches!(token.as_str(), "h" | "hh" | "m" | "mm" | "s" | "ss") {
                    return true;
                }
            }
            'd' | 'm' | 'y' | 'h' | 's' => return true,
            _ => {}
        }
    }
    false
}

/// Excel serial to date (whole days) or datetime. The 1900 system counts serial 60 as the non-existent 1900-02-29, so serials below 60 sit one day later.
/// The 1904 system (`workbookPr date1904`) counts from 1904-01-01 and has no such gap.
fn serial(x: f64, date1904: bool) -> Value {
    let base = if date1904 { days_from_civil(1904, 1, 1) } else if x < 60.0 { days_from_civil(1899, 12, 31) } else { days_from_civil(1899, 12, 30) };
    let days = x.floor();
    let frac = x - days;
    if frac == 0.0 {
        Value::Date(base + days as i64)
    } else {
        Value::DateTime(crate::lib_date::mk(base + days as i64, (frac * 86400.0 * 1000.0).round() / 1000.0))
    }
}

struct Sheet {
    name: String,
    hidden: bool,
    grid: Grid,
    tables: Vec<(String, String)>, // name, ref
}

fn parse_sheet(x: &Node, sst: &[Value], xf_date: &[bool], date1904: bool, read_numeric_dates: bool) -> R<Grid> {
    let mut g = Grid::new();
    let Some(sd) = x.child("sheetData") else { return Ok(g) };
    for row in sd.all("row") {
        parse_row(row, &mut g, sst, xf_date, date1904, read_numeric_dates, &mut { MAX_TEXT })?;
    }
    Ok(g)
}

fn parse_row(row: &Node, g: &mut Grid, sst: &[Value], xf_date: &[bool], date1904: bool, read_numeric_dates: bool, text_left: &mut u64) -> R<()> {
        crate::eval::check_deadline()?;
        for c in row.all("c") {
            // antes de copiar la cadena compartida, no después
            if c.attr("t") == Some("s") {
                let shared = c.child("v").and_then(|v| v.text.trim().parse::<usize>().ok()).and_then(|i| sst.get(i));
                if let Some(Value::Text(t)) = shared {
                    *text_left = text_left.checked_sub(t.len() as u64).ok_or_else(too_big)?;
                }
            }
            let Some(pos) = c.attr("r").and_then(cell_ref) else { continue };
            let v = c.child("v").map(|v| v.text.as_str());
            let val = match (c.attr("t").unwrap_or("n"), v) {
                ("s", Some(i)) => i.trim().parse::<usize>().ok().and_then(|i| sst.get(i)).cloned(),
                ("str", Some(s)) => Some(Value::text(s)),
                ("inlineStr", _) => c.child("is").map(|n| {
                    let mut s = String::new();
                    si_text(n, &mut s);
                    Value::text(s)
                }),
                ("b", Some(b)) => Some(Value::Bool(b.trim() == "1")),
                ("e", Some(e)) => Some(Value::Err(Rc::new(MError::new("DataFormat.Error", format!("Invalid cell value '{e}'."))))),
                ("d", Some(s)) => Some(Value::text(s)),
                (_, Some(n)) => n.trim().parse::<f64>().ok().map(|f| {
                    let st = c.attr("s").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
                    let cell_type = c.attr("t");
                    if (cell_type.is_none() || read_numeric_dates && cell_type == Some("n"))
                        && xf_date.get(st).copied().unwrap_or(false)
                    {
                        serial(f, date1904)
                    } else {
                        Value::Num(f)
                    }
                }),
                _ => None,
            };
            if let Some(Value::Text(t)) = &val {
                if t.is_empty() {
                    continue;
                }
            }
            if let Some(val) = val {
                g.insert(pos, val);
            }
        }
    Ok(())
}

fn col_type(vals: &[&Value]) -> ty::Ty {
    let mut k: Option<&str> = None;
    for v in vals {
        let this = match v {
            Value::Null | Value::Err(_) => continue,
            Value::Text(_) => "text",
            Value::Num(_) => "number",
            Value::Bool(_) => "logical",
            Value::Date(_) => "date",
            Value::DateTime(_) => "datetime",
            _ => "any",
        };
        match k {
            None => k = Some(this),
            Some(p) if p == this => {}
            _ => return ty::any(),
        }
    }
    ty::prim(k.unwrap_or("any")).unwrap()
}

pub(crate) fn make_table(mut rows: Vec<Vec<Value>>, headers: bool) -> Value {
    let n = rows.first().map_or(0, |r| r.len());
    let (cols, body): (Vec<String>, Vec<Vec<Value>>) = if headers && !rows.is_empty() {
        let mut cols: Vec<String> = vec![];
        for (i, v) in rows[0].iter().enumerate() {
            let base = match v {
                Value::Text(s) => s.clone(),
                Value::Num(x) => fmt_num(*x),
                _ => format!("Column{}", i + 1),
            };
            let (mut name, mut k) = (base.clone(), 1);
            while cols.contains(&name) {
                name = format!("{base}_{k}");
                k += 1;
            }
            cols.push(name);
        }
        rows.remove(0);
        (cols, rows)
    } else {
        ((1..=n).map(|i| format!("Column{i}")).collect(), rows)
    };
    let types = (0..n).map(|j| col_type(&body.iter().map(|r| &r[j]).collect::<Vec<_>>())).collect();
    let mut t = Table::new(cols, body);
    t.types = types;
    Value::Table(Rc::new(t))
}

fn rect(g: &Grid, (r0, c0, r1, c1): (usize, usize, usize, usize)) -> R<Vec<Vec<Value>>> {
    let area = ((r1 - r0) as u128 + 1).saturating_mul((c1 - c0) as u128 + 1);
    crate::lib_data::cap_padded(area, g.len() as u128)?;
    Ok((r0..=r1).map(|r| (c0..=c1).map(|c| g.get(&(r, c)).cloned().unwrap_or(Value::Null)).collect()).collect())
}

/// `rect` de una rejilla que ya no se vuelve a leer: sus celdas se mudan a la tabla en lugar de copiarse.
fn take_rect(g: Grid, (r0, c0, r1, c1): (usize, usize, usize, usize)) -> R<Vec<Vec<Value>>> {
    let area = ((r1 - r0) as u128 + 1).saturating_mul((c1 - c0) as u128 + 1);
    crate::lib_data::cap_padded(area, g.len() as u128)?;
    let mut rows: Vec<Vec<Value>> = (r0..=r1).map(|_| vec![Value::Null; c1 - c0 + 1]).collect();
    for ((r, c), value) in g {
        if (r0..=r1).contains(&r) && (c0..=c1).contains(&c) {
            rows[r - r0][c - c0] = value;
        }
    }
    Ok(rows)
}

/// Bounding box of the non-empty cells (leading empty rows and columns are dropped, like the engine).
fn used(g: &Grid) -> Option<(usize, usize, usize, usize)> {
    let mut it = g.keys();
    let f = it.next()?;
    let (mut r0, mut r1, mut c0, mut c1) = (f.0, f.0, f.1, f.1);
    for &(r, c) in g.keys() {
        r0 = r0.min(r);
        r1 = r1.max(r);
        c0 = c0.min(c);
        c1 = c1.max(c);
    }
    Some((r0, c0, r1, c1))
}

fn excel(a: &[Value]) -> R<Value> {
    excel_navigation(a, false)
}

fn excel_navigation(a: &[Value], suggestions_only: bool) -> R<Value> {
    let Some(Value::Binary(bin)) = a.first() else { return err("Expression.Error", "We cannot convert the value to type Binary.") };
    let use_headers = match a.get(1) {
        Some(Value::Bool(b)) => *b,
        o => matches!(field(o, "UseHeaders"), Some(Value::Bool(true))),
    };
    // El importador de Binam respeta el estilo de las celdas t="n". Las consultas M
    // existentes conservan el comportamiento observado de Excel.Workbook en Desktop.
    let read_numeric_dates = matches!(field(a.get(1), "ReadNumericDates"), Some(Value::Bool(true)));
    if crate::lib_xls::is_xls(bin) {
        return crate::lib_xls::workbook(bin, use_headers);
    }
    let z = Zip::open(bin)?;
    let bad = || MError::new("DataFormat.Error", "External table is not in the expected format.");
    let budget = std::cell::RefCell::new(Budget { nodes: MAX_NODES, cells: MAX_CELLS });
    let xml = |p: &str| -> R<Option<Node>> { z.read(p).map(|b| parse_xml_within(&String::from_utf8_lossy(&b), &mut budget.borrow_mut())).transpose() };
    let wb = xml("xl/workbook.xml")?.ok_or_else(bad)?;
    let wb = wb.kids.into_iter().next().ok_or_else(bad)?;
    let date1904 = wb.child("workbookPr").and_then(|p| p.attr("date1904")).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let rels: HashMap<String, String> = xml("xl/_rels/workbook.xml.rels")?
        .map(|r| r.kids.iter().flat_map(|x| x.all("Relationship")).filter_map(|x| Some((x.attr("Id")?.to_string(), x.attr("Target")?.to_string()))).collect())
        .unwrap_or_default();
    let mut sst = vec![];
    if let Some(s) = xml("xl/sharedStrings.xml")? {
        for si in s.kids.iter().flat_map(|x| x.all("si")) {
            let mut t = String::new();
            si_text(si, &mut t);
            sst.push(Value::text(t));
        }
    }
    let mut xf_date = vec![];
    if let Some(s) = xml("xl/styles.xml")? {
        let st = s.kids.first().ok_or_else(bad)?;
        let custom: HashMap<usize, String> = st.child("numFmts").map(|n| n.all("numFmt").filter_map(|f| Some((f.attr("numFmtId")?.parse().ok()?, f.attr("formatCode")?.to_string()))).collect()).unwrap_or_default();
        if let Some(xfs) = st.child("cellXfs") {
            xf_date = xfs.all("xf").map(|x| x.attr("numFmtId").and_then(|i| i.parse().ok()).map_or(false, |id| is_date_fmt(id, custom.get(&id).map(|s| s.as_str())))).collect();
        }
    }
    let resolve = |t: &str, from: &str| -> String {
        match t.strip_prefix('/') {
            Some(abs) => abs.to_string(),
            None => {
                let mut parts: Vec<&str> = from.split('/').collect();
                parts.pop();
                for seg in t.split('/') {
                    match seg {
                        ".." => {
                            parts.pop();
                        }
                        "." => {}
                        s => parts.push(s),
                    }
                }
                parts.join("/")
            }
        }
    };
    let mut sheets = vec![];
    let mut text_left = MAX_TEXT;
    for s in wb.child("sheets").into_iter().flat_map(|x| x.all("sheet")) {
        let (name, rid) = (s.attr("name").unwrap_or(""), s.attr("id").unwrap_or(""));
        let path = rels.get(rid).map(|t| resolve(t, "xl/workbook.xml")).ok_or_else(bad)?;
        let mut grid = Grid::new();
        if let Some(bytes) = z.read(&path) {
            let mut row = |r: &Node| parse_row(r, &mut grid, &sst, &xf_date, date1904, read_numeric_dates, &mut text_left);
            let x = parse_xml_rows(&String::from_utf8_lossy(&bytes), &mut budget.borrow_mut(), Some(&mut row))?;
            x.kids.first().ok_or_else(bad)?;
        }
        let mut tables = vec![];
        let relpath = format!("{}/_rels/{}.rels", path.rsplit_once('/').map_or("", |p| p.0), path.rsplit('/').next().unwrap_or(""));
        if let Some(r) = xml(&relpath)? {
            for rel in r.kids.iter().flat_map(|x| x.all("Relationship")).filter(|x| x.attr("Type").map_or(false, |t| t.ends_with("/table"))) {
                if let Some(t) = xml(&resolve(rel.attr("Target").unwrap_or(""), &path))? {
                    if let Some(t) = t.kids.first() {
                        tables.push((t.attr("name").or(t.attr("displayName")).unwrap_or("").to_string(), t.attr("ref").unwrap_or("").to_string()));
                    }
                }
            }
        }
        sheets.push(Sheet { name: name.to_string(), hidden: matches!(s.attr("state"), Some("hidden" | "veryHidden")), grid, tables });
    }
    let row = |name: &str, data: Value, kind: &str, hidden: bool| vec![Value::text(name), data, Value::text(name), Value::text(kind), Value::Bool(hidden)];
    // hojas que un nombre definido vuelve a leer después
    let named: Vec<String> = wb.child("definedNames").into_iter().flat_map(|x| x.all("definedName")).filter_map(|d| Some(d.text.rsplit_once('!')?.0.trim_matches('\'').replace("''", "'"))).collect();
    let mut rows = vec![];
    for s in &mut sheets {
        if suggestions_only && (s.hidden || !s.tables.is_empty()) {
            continue;
        }
        let data = match used(&s.grid) {
            Some(r) if s.tables.is_empty() && (suggestions_only || !named.contains(&s.name)) => make_table(take_rect(std::mem::take(&mut s.grid), r)?, use_headers),
            Some(r) => make_table(rect(&s.grid, r)?, use_headers),
            None => make_table(vec![], false),
        };
        rows.push(row(&s.name, data, "Sheet", s.hidden));
    }
    if suggestions_only {
        return Ok(nav(rows, &["Name", "Data", "Item", "Kind", "Hidden"], &["text", "table", "text", "text", "logical"]));
    }
    for s in &sheets {
        for (n, r) in &s.tables {
            let data = match range_ref(r) {
                Some(rg) => make_table(rect(&s.grid, rg)?, true),
                None => make_table(vec![], false),
            };
            rows.push(row(n, data, "Table", false));
        }
    }
    for d in wb.child("definedNames").into_iter().flat_map(|x| x.all("definedName")) {
        let n = d.attr("name").unwrap_or("");
        if n.starts_with("_xlnm") {
            continue;
        }
        let Some((sh, rg)) = d.text.rsplit_once('!') else { continue };
        let sh = sh.trim_matches('\'').replace("''", "'");
        let (Some(s), Some(rg)) = (sheets.iter().find(|s| s.name == sh), range_ref(rg)) else { continue };
        rows.push(row(n, make_table(rect(&s.grid, rg)?, use_headers), "DefinedName", false));
    }
    Ok(nav(rows, &["Name", "Data", "Item", "Kind", "Hidden"], &["text", "table", "text", "text", "logical"]))
}

// ---------------------------------------------------------------- tablas sugeridas

/// Bloques rectangulares (r0, c0, r1, c1) de celdas con dato, separados por filas o columnas vacías. Las filas de título (una sola celda
/// sobre un bloque más ancho) se quitan; quedan bloques con al menos dos columnas y tres filas.
fn data_blocks(filled: &[Vec<bool>]) -> Vec<(usize, usize, usize, usize)> {
    let (h, w) = (filled.len(), filled.first().map_or(0, Vec::len));
    if h == 0 || w == 0 {
        return vec![];
    }
    // tramos consecutivos ocupados de 0..n
    fn runs(n: usize, used: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = vec![];
        for i in (0..n).filter(|&i| used(i)) {
            match out.last_mut() {
                Some(l) if l.1 + 1 == i => l.1 = i,
                _ => out.push((i, i)),
            }
        }
        out
    }
    let mut out = vec![];
    let mut todo = vec![(0, 0, h - 1, w - 1)];
    while let Some((r0, c0, r1, c1)) = todo.pop() {
        let row_used = |r: usize| filled[r][c0..=c1].iter().any(|&x| x);
        let rows = runs(r1 - r0 + 1, |i| row_used(r0 + i));
        if rows != [(0, r1 - r0)] {
            todo.extend(rows.into_iter().map(|(a, b)| (r0 + a, c0, r0 + b, c1)));
            continue;
        }
        let cols = runs(c1 - c0 + 1, |j| (r0..=r1).any(|r| filled[r][c0 + j]));
        if cols != [(0, c1 - c0)] {
            todo.extend(cols.into_iter().map(|(a, b)| (r0, c0 + a, r1, c0 + b)));
            continue;
        }
        let count = |r: usize| filled[r][c0..=c1].iter().filter(|&&x| x).count();
        if r1 > r0 && c1 > c0 && count(r0) == 1 {
            todo.push((r0 + 1, c0, r1, c1));
        } else if r1 - r0 >= 2 && c1 > c0 {
            out.push((r0, c0, r1, c1));
        }
    }
    out.sort();
    out
}

/// Binam.SuggestedTables(libro) (extensión de Binam Data): una fila por bloque detectado en las hojas visibles. `Skip` y `First` son la fila
/// y la columna (desde 0) dentro de la tabla de la hoja que da Excel.Workbook. No se sugiere el bloque que ocupa la hoja entera.
fn suggested_tables(a: &[Value]) -> R<Value> {
    let Some(book @ Value::Binary(_)) = a.first() else { return err("Expression.Error", "We cannot convert the value to type Binary.") };
    let Value::Table(nav_table) = excel_navigation(std::slice::from_ref(book), true)? else { return err("Expression.Error", "Not a workbook.") };
    let mut out = vec![];
    let mut next_number = 1;
    for row in &nav_table.rows {
        let [Value::Text(name), Value::Table(data), _, _, _] = row.as_slice() else { continue };
        let filled: Vec<Vec<bool>> = data.rows.iter().map(|r| r.iter().map(|v| match v {
            Value::Null => false,
            Value::Text(s) => !s.trim().is_empty(),
            _ => true,
        }).collect()).collect();
        let (h, w) = (filled.len(), filled.first().map_or(0, Vec::len));
        for (r0, c0, r1, c1) in data_blocks(&filled) {
            if (r0, c0, r1 + 1, c1 + 1) == (0, 0, h, w) || out.len() >= 200 {
                continue;
            }
            let title = r0.checked_sub(2).filter(|&r| {
                !filled[r + 1].iter().any(|&cell| cell) && filled[r].iter().filter(|&&cell| cell).count() == 1
            }).and_then(|r| {
                let c = filled[r].iter().position(|&cell| cell)?;
                (c0..=c1).contains(&c).then(|| match &data.rows[r][c] {
                    Value::Text(s) => s.trim().to_string(),
                    v => v.show(),
                })
            });
            let label = title.unwrap_or_else(|| {
                let label = format!("Tabla {next_number}");
                next_number += 1;
                label
            });
            let whole_below_title = r0 > 0 && (c0, r1 + 1, c1 + 1) == (0, h, w)
                && filled[..r0].iter().all(|row| row.iter().filter(|&&cell| cell).count() <= 1);
            let n = |x: usize| Value::Num(x as f64);
            out.push(vec![Value::text(name.to_string()), n(r0), n(r1 - r0 + 1), n(c0), n(c1 - c0 + 1),
                Value::text(format!("{label} ({name})")), Value::Bool(whole_below_title)]);
        }
    }
    Ok(nav(out, &["Sheet", "Skip", "Height", "First", "Width", "Label", "WholeBelowTitle"],
        &["text", "number", "number", "number", "number", "text", "logical"]))
}

#[test]
fn suggested_blocks_split_on_blank_rows_and_columns_and_drop_titles() {
    let grid = |rows: &[&str]| rows.iter().map(|r| r.chars().map(|c| c == 'x').collect()).collect::<Vec<Vec<bool>>>();
    // título pegado, dos bloques separados por fila vacía y uno al lado
    let g = grid(&["x.....", "xx....", "xx....", "xx....", "......", "xx..xx", "xx..xx", "....xx", "......", "x....."]);
    assert_eq!(data_blocks(&g), vec![(1, 0, 3, 1), (5, 4, 7, 5)]);
    // una hoja limpia es un solo bloque; una columna suelta o una fila suelta no son tablas
    assert_eq!(data_blocks(&grid(&["xx", "x.", "xx"])), vec![(0, 0, 2, 1)]);
    assert!(data_blocks(&grid(&["x", "x", "x"])).is_empty());
    assert!(data_blocks(&grid(&["xxx"])).is_empty());
    assert!(data_blocks(&[]).is_empty());
}

// ---------------------------------------------------------------- folder

fn mime(ext: &str) -> &'static str {
    match ext {
        "csv" => "text/csv",
        "txt" => "text/plain",
        "json" => "application/json",
        "xml" => "text/xml",
        "html" | "htm" => "text/html",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pdf" => "application/pdf",
        "zip" => "application/x-zip-compressed",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

fn secs(t: std::io::Result<std::time::SystemTime>) -> Value {
    match t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
        // hora local, como Desktop: con las reglas de horario de verano de la fecha del archivo
        Some(d) => Value::DateTime(local_wall(crate::lib_date::ticks((d.as_secs_f64() * 1000.0).round() / 1000.0))),
        None => Value::Null,
    }
}

/// Ticks UTC (desde 1970) -> ticks de reloj en la zona de Windows.
#[cfg(windows)]
pub(crate) fn local_wall(utc: i64) -> i64 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};
    const EPOCH_1601: i64 = 116_444_736_000_000_000;
    let ft = utc + EPOCH_1601;
    let ft = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    // SAFETY: cada llamada lee una estructura inicializada y escribe la otra; la zona nula es la del equipo.
    unsafe {
        let (mut u, mut l): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        let mut out = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        if FileTimeToSystemTime(&ft, &mut u) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut l) == 0 || SystemTimeToFileTime(&l, &mut out) == 0 {
            return utc;
        }
        // SYSTEMTIME solo llega a milisegundos: se conservan los ticks restantes
        ((i64::from(out.dwHighDateTime) << 32) | i64::from(out.dwLowDateTime)) - EPOCH_1601 + utc.rem_euclid(10_000)
    }
}

#[cfg(not(windows))]
pub(crate) fn local_wall(utc: i64) -> i64 {
    utc
}

fn folder_rows(dir: &std::path::Path, recurse: bool, out: &mut Vec<Vec<Value>>) -> R<()> {
    crate::lib_data::local_path(&dir.to_string_lossy())?;
    let rd = std::fs::read_dir(dir).map_err(|e| MError::new("DataSource.Error", format!("Folder: could not open '{}': {e}", dir.display())))?;
    let mut ents: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    ents.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    let mut sub = vec![];
    let sep = std::path::MAIN_SEPARATOR;
    let mut fp = dir.display().to_string();
    if !fp.ends_with(sep) && !fp.ends_with('/') {
        fp.push(sep);
    }
    for e in ents {
        let Ok(md) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().to_string();
        if md.is_dir() {
            if recurse {
                sub.push(e.path());
                continue;
            }
        }
        let ext = if md.is_dir() { String::new() } else { std::path::Path::new(&name).extension().map(|x| format!(".{}", x.to_string_lossy())).unwrap_or_default() };
        let content = if md.is_dir() { Value::Null } else { Value::Binary(Rc::new(crate::lib_data::read_file(&e.path().to_string_lossy())?)) };
        let b = |x: bool| Value::Bool(x);
        let attrs = Value::record(vec![
            ("Content Type".into(), Value::text(if md.is_dir() { "" } else { mime(&ext.trim_start_matches('.').to_lowercase()) })),
            ("Kind".into(), Value::text(if md.is_dir() { "Folder".to_string() } else if ext.is_empty() { "File".into() } else { format!("{} File", ext.trim_start_matches('.').to_uppercase()) })),
            ("Size".into(), if md.is_dir() { Value::Null } else { Value::Num(md.len() as f64) }),
            ("ReadOnly".into(), b(md.permissions().readonly())),
            ("Hidden".into(), b(name.starts_with('.'))),
            ("System".into(), b(false)),
            ("Directory".into(), b(md.is_dir())),
            ("Archive".into(), b(!md.is_dir())),
            ("Device".into(), b(false)),
            ("Normal".into(), b(false)),
            ("Temporary".into(), b(false)),
            ("SparseFile".into(), b(false)),
            ("ReparsePoint".into(), b(false)),
            ("Compressed".into(), b(false)),
            ("Offline".into(), b(false)),
            ("NotContentIndexed".into(), b(false)),
            ("Encrypted".into(), b(false)),
            ("ChangeTime".into(), secs(md.modified())),
            ("SymbolicLink".into(), b(false)),
            ("MountPoint".into(), b(false)),
        ]);
        out.push(vec![content, Value::text(name), Value::text(ext), secs(md.accessed()), secs(md.modified()), secs(md.created()), attrs, Value::text(fp.clone())]);
    }
    for d in sub {
        folder_rows(&d, true, out)?;
    }
    Ok(())
}

static WEB_PORTS: std::sync::Mutex<Option<Vec<u16>>> = std::sync::Mutex::new(None);
static DENIED_PORTS: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());

/// Explicit list of loopback ports `Web.Contents` may reach (`None`, the library default: any loopback port).
pub fn set_web_ports(ports: Option<Vec<u16>>) {
    *WEB_PORTS.lock().unwrap_or_else(|e| e.into_inner()) = ports;
}

/// Ports that are never reachable (the application's own server, its single-instance channel), whatever the list says.
pub fn deny_web_port(port: u16) {
    let mut d = DENIED_PORTS.lock().unwrap_or_else(|e| e.into_inner());
    if !d.contains(&port) {
        d.push(port);
    }
}

pub(crate) fn web_port_ok(port: u16) -> bool {
    if DENIED_PORTS.lock().unwrap_or_else(|e| e.into_inner()).contains(&port) {
        return false;
    }
    WEB_PORTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(true, |l| l.contains(&port))
}

fn folder(a: &[Value], recurse: bool) -> R<Value> {
    need_files()?;
    let p = a.first().ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))?.as_text()?;
    let mut rows = vec![];
    folder_rows(std::path::Path::new(p), recurse, &mut rows)?;
    Ok(nav(rows, &["Content", "Name", "Extension", "Date accessed", "Date modified", "Date created", "Attributes", "Folder Path"], &["binary", "text", "text", "datetime", "datetime", "datetime", "record", "text"]))
}

// ---------------------------------------------------------------- web

const WEB_OPTS: &[&str] = &["ApiKeyName", "Content", "ExcludedFromCacheKey", "Headers", "IsRetry", "ManualStatusHandling", "Query", "RelativePath", "Timeout"];

/// Web.Contents(url, options) returns the body; Web.Headers(url, options) sends HEAD and returns the response headers as a record.
fn web(a: &[Value], headers_only: bool) -> R<Value> {
    let fname = if headers_only { "Web.Headers" } else { "Web.Contents" };
    if a.is_empty() || a.len() > 2 {
        return err("Expression.Error", format!("{} arguments were passed to a function which expects between 1 and 2.", a.len()));
    }
    let url = match &a[0] {
        Value::Text(s) => s.as_str(),
        v => return err("Expression.Error", format!("We cannot convert the value {} to type Text.", v.show())),
    };
    let o = a.get(1).filter(|v| !matches!(v, Value::Null));
    if let Some(v) = o {
        if !matches!(v, Value::Record(_)) {
            return err("Expression.Error", format!("We cannot convert the value {} to type Record.", v.show()));
        }
    }
    let (scheme, rest) = url.split_once("://").ok_or_else(|| MError::new("DataFormat.Error", "Invalid URI: The hostname could not be parsed."))?;
    if !matches!(scheme.to_lowercase().as_str(), "http" | "https") {
        return err("Expression.Error", format!("The '{scheme}' scheme of the input URL isn't supported. The supported schemes are \"http\" and \"https\"."));
    }
    if let Some(Value::Record(r)) = o {
        for (k, v) in r.iter() {
            if !WEB_OPTS.contains(&k.as_str()) {
                return err("Expression.Error", format!("\"{k}\" is not a valid option for {fname}. Valid options:

{}", WEB_OPTS.join(", ")));
            }
            if headers_only && k == "Content" {
                return err("Expression.Error", "'Content' is not a valid option for this function.");
            }
            if k == "Timeout" && !matches!(v, Value::Duration(_)) {
                return err("Expression.Error", format!("We cannot convert the value {} to type Duration.", v.show()));
            }
        }
    }
    if crate::net_policy::enabled() {
        return web_network(url, o, headers_only);
    }
    if scheme.to_lowercase() != "http" {
        crate::net_policy::note_blocked();
        return err("DataSource.Error", "Web.Contents: only plain http on this machine is supported (no TLS, no credentials).");
    }
    let (hostport, path) = rest.split_once('/').map_or((rest, String::new()), |(h, p)| (h, p.to_string()));
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || hostport.starts_with('[') => (h.trim_matches(['[', ']']), p.parse::<u16>().map_err(|_| MError::new("DataFormat.Error", "Invalid URI: invalid port."))?),
        _ => (hostport.trim_matches(['[', ']']), 80),
    };
    if !matches!(host, "localhost" | "127.0.0.1" | "::1") || !crate::lib_data::files_allowed() {
        crate::net_policy::note_blocked();
        return err("DataSource.Error", "Web.Contents is limited to loopback hosts (localhost, 127.0.0.1) in Binam Data.");
    }
    if !web_port_ok(port) {
        return err("DataSource.Error", format!("Web.Contents: port {port} is not allowed (it is this application's own port or is not in the list of allowed loopback ports)."));
    }
    let mut path = format!("/{path}");
    if let Some(Value::Text(rp)) = field(o, "RelativePath") {
        if !path.ends_with('/') {
            path.push('/');
        }
        path.push_str(rp.trim_start_matches('/'));
    }
    if let Some(Value::Record(q)) = field(o, "Query") {
        let qs: Vec<String> = q.iter().map(|(k, v)| format!("{}={}", crate::lib_misc::pct_encode(k), crate::lib_misc::pct_encode(v.as_text().unwrap_or("")))).collect();
        path.push(if path.contains('?') { '&' } else { '?' });
        path.push_str(&qs.join("&"));
    }
    let body = match field(o, "Content") {
        Some(Value::Binary(b)) => Some(b.as_ref().clone()),
        _ => None,
    };
    // no CR/LF/space/control characters in the request line or headers (request smuggling to the local service)
    let bad = |s: &str| s.chars().any(|c| c.is_control() || c == ' ');
    if bad(&path) || bad(hostport) {
        return err("DataFormat.Error", "Invalid URI: control characters or spaces are not allowed.");
    }
    if let Some(Value::Record(h)) = field(o, "Headers") {
        if h.iter().any(|(k, v)| k.chars().any(|c| c.is_control() || c == ':' || c == ' ') || v.as_text().is_ok_and(|t| t.chars().any(char::is_control))) {
            return err("Expression.Error", "Invalid header: control characters are not allowed.");
        }
    }
    let mut req = format!("{} {path} HTTP/1.1\r\nHost: {hostport}\r\nConnection: close\r\nAccept: */*\r\n", if headers_only { "HEAD" } else if body.is_some() { "POST" } else { "GET" });
    if let Some(Value::Record(h)) = field(o, "Headers") {
        for (k, v) in h.iter() {
            req.push_str(&format!("{k}: {}\r\n", v.as_text().unwrap_or("")));
        }
    }
    if let Some(b) = &body {
        req.push_str(&format!("Content-Length: {}\r\n", b.len()));
    }
    req.push_str("\r\n");
    let timeout = loopback_timeout(field(o, "Timeout"))?;
    let fail = |m: String| MError::new("DataSource.Error", format!("{fname} failed to get contents from '{url}': {m}"));
    let addr = std::net::ToSocketAddrs::to_socket_addrs(&(host, port)).map_err(|e| fail(e.to_string()))?.next().ok_or_else(|| fail("no address".into()))?;
    let mut s = std::net::TcpStream::connect_timeout(&addr, timeout).map_err(|e| fail(e.to_string()))?;
    s.set_read_timeout(Some(timeout)).ok();
    s.write_all(req.as_bytes()).and_then(|_| body.as_ref().map_or(Ok(()), |b| s.write_all(b))).map_err(|e| fail(e.to_string()))?;
    let mut resp = vec![];
    (&mut s).take(crate::lib_data::MAX_FILE + 1).read_to_end(&mut resp).map_err(|e| fail(e.to_string()))?;
    if resp.len() as u64 > crate::lib_data::MAX_FILE {
        return err("DataSource.Error", format!("{fname}: the response is larger than 512 MiB."));
    }
    let split = resp.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| fail("malformed response".into()))?;
    let head = String::from_utf8_lossy(&resp[..split]).to_string();
    let mut payload = resp[split + 4..].to_vec();
    let mut lines = head.lines();
    let status = lines.next().unwrap_or("");
    let mut parts = status.splitn(3, ' ');
    let code: u16 = parts.nth(1).and_then(|c| c.parse().ok()).ok_or_else(|| fail("malformed status line".into()))?;
    if head.to_lowercase().contains("transfer-encoding: chunked") {
        let (mut out, mut p) = (vec![], &payload[..]);
        while let Some(i) = p.windows(2).position(|w| w == b"\r\n") {
            let n = usize::from_str_radix(String::from_utf8_lossy(&p[..i]).split(';').next().unwrap_or("0").trim(), 16).unwrap_or(0);
            if n == 0 || p.len() < i + 2 + n {
                break;
            }
            out.extend_from_slice(&p[i + 2..i + 2 + n]);
            p = p.get(i + 2 + n + 2..).unwrap_or(&[]);
        }
        payload = out;
    }
    if code >= 400 && !matches!(field(o, "ManualStatusHandling"), Some(Value::List(_))) {
        return err("DataSource.Error", format!("{fname} failed to get contents from '{url}' ({code}): {}", parts.next().unwrap_or("")));
    }
    if headers_only {
        let fields: Vec<(String, Value)> = head.lines().skip(1).filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), Value::text(v.trim()))).collect();
        return Ok(Value::record(fields));
    }
    Ok(Value::Binary(Rc::new(payload)))
}

fn web_network(url: &str, options: Option<&Value>, head: bool) -> R<Value> {
    use crate::net_policy::{Fetch, Request, MAX_BODY};
    let req = Request::from_options(options, head)?;
    let response = Fetch::new(url, &req)?.first(&req, MAX_BODY)?;
    if (response.status == 401 || response.status == 403 && req.api_key.is_some()) && !matches!(field(options, "ManualStatusHandling"), Some(Value::List(_))) {
        return Err(crate::lib_remote::web_credentials_required(&response.url));
    }
    if response.status >= 400 && !matches!(field(options, "ManualStatusHandling"), Some(Value::List(_))) {
        return err("DataSource.Error", format!("Web request failed with HTTP status {}.", response.status));
    }
    if head {
        return Ok(Value::record(response.headers.into_iter()
            .filter(|(name, _)| !["set-cookie", "cookie", "authorization", "proxy-authorization"].iter().any(|h| name.eq_ignore_ascii_case(h)))
            .map(|(name, value)| (name, Value::text(value)))
            .collect()));
    }
    Ok(Value::Binary(Rc::new(response.body)))
}

// ---------------------------------------------------------------- sqlite

/// Sqlite.Database / Sqlite.Tables: not engine functions (Desktop answers "The import Sqlite.Database matches no exports", measured), an Binam Data extension.
/// Read only (SQLITE_OPEN_READ_ONLY + query_only), bound by the evaluation time limit (interrupt from a watchdog thread), and the optional `Query`
/// option runs a single statement that SQLite itself reports as read only (and that passes the same check as Odbc.Query).
fn sqlite(a: &[Value]) -> R<Value> {
    need_files()?;
    let p = a.first().ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))?.as_text()?;
    crate::lib_data::local_path(p)?;
    let mut query = None;
    match a.get(1) {
        None | Some(Value::Null) => {}
        Some(Value::Record(r)) => {
            for (k, v) in r.iter() {
                match (k.as_str(), v.strip()) {
                    ("Query", Value::Text(q)) => query = Some(q.clone()),
                    ("Query", v) => return err("Expression.Error", format!("We cannot convert the value {} to type Text.", v.show())),
                    _ => return err("Expression.Error", "The options provided are not valid."),
                }
            }
        }
        Some(v) => return err("Expression.Error", format!("We cannot convert the value {} to type Record.", v.show())),
    }
    let se = |e: rusqlite::Error| MError::new("DataSource.Error", format!("Sqlite: {e}"));
    let c = rusqlite::Connection::open_with_flags(p, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(se)?;
    let _ = c.execute_batch("PRAGMA query_only = ON");
    let ih = c.get_interrupt_handle();
    crate::eval::interruptible(
        crate::eval::time_left(),
        move || ih.interrupt(),
        || sqlite_run(&c, query.as_deref()),
    )
}

fn sqlite_table(st: &mut rusqlite::Statement, budget: Option<usize>) -> R<Table> {
    let se = |e: rusqlite::Error| MError::new("DataSource.Error", format!("Sqlite: {e}"));
    let cols: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
    let decl: Vec<String> = (0..cols.len()).map(|i| st.columns()[i].decl_type().unwrap_or("").to_uppercase()).collect();
    let mut data: Vec<Vec<Value>> = vec![];
    let mut it = st.query([]).map_err(se)?;
    while let Some(r) = it.next().map_err(se)? {
        crate::eval::check_deadline()?;
        if budget.is_some_and(|b| data.len() >= b) {
            return err("DataSource.Error", "too large");
        }
        data.push(
            (0..cols.len())
                .map(|i| {
                    use rusqlite::types::ValueRef as V;
                    Ok(match r.get_ref(i).map_err(se)? {
                        V::Null => Value::Null,
                        V::Integer(n) => Value::Num(n as f64),
                        V::Real(x) => Value::Num(x),
                        V::Text(t) => Value::text(String::from_utf8_lossy(t)),
                        V::Blob(b) => Value::Binary(Rc::new(b.to_vec())),
                    })
                })
                .collect::<R<Vec<_>>>()?,
        );
    }
    let mut t = Table::new(cols, data);
    // the declared type refines numbers (SQLite columns are flexible: a text in an INTEGER column keeps the content-based type)
    t.types = (0..t.cols.len())
        .map(|j| {
            let ty = col_type(&t.rows.iter().map(|r| &r[j]).collect::<Vec<_>>());
            let int = t.rows.iter().all(|r| matches!(&r[j], Value::Null) || matches!(&r[j], Value::Num(x) if x.fract() == 0.0));
            let has = t.rows.iter().any(|r| matches!(&r[j], Value::Num(_)));
            let d = &decl[j];
            if ty == ty::prim("number").unwrap() && has && d.contains("INT") && int {
                ty::prim("Int64").unwrap()
            } else if ty == ty::prim("number").unwrap() && has && ["REAL", "FLOA", "DOUB"].iter().any(|k| d.contains(k)) {
                ty::prim("Double").unwrap()
            } else {
                ty
            }
        })
        .collect();
    Ok(t)
}

fn sqlite_run(c: &rusqlite::Connection, query: Option<&str>) -> R<Value> {
    let se = |e: rusqlite::Error| MError::new("DataSource.Error", format!("Sqlite: {e}"));
    if let Some(q) = query {
        crate::lib_odbc::check_read_only(q).map_err(|m| MError::new("Expression.Error", m))?;
        let mut st = c.prepare(q).map_err(se)?;
        if !st.readonly() {
            return err("Expression.Error", "Binam Data only runs read-only queries: a single SELECT (or WITH ... SELECT) statement. SQLite reports that this statement writes.");
        }
        return Ok(Value::Table(Rc::new(sqlite_table(&mut st, None)?)));
    }
    let mut ls = c.prepare("select name, type from sqlite_master where type in ('table','view') and name not like 'sqlite_%' order by name").map_err(se)?;
    let objs: Vec<(String, String)> = ls.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(se)?.collect::<Result<_, _>>().map_err(se)?;
    // the engine loads navigation tables lazily; here each table is read when the navigation table is built, within a row budget shared by all of them
    let (limit, mut left) = (nav_rows_budget(), nav_rows_budget());
    let mut rows = vec![];
    for (name, kind) in objs {
        crate::eval::check_cancel()?;
        let q = format!("select * from \"{}\"", name.replace('"', "\"\""));
        let mut st = c.prepare(&q).map_err(se)?;
        let data = match sqlite_table(&mut st, Some(left)) {
            Ok(t) => {
                left = left.saturating_sub(t.rows.len());
                Value::Table(Rc::new(t))
            }
            Err(e) if e.message == "too large" => Value::Err(Rc::new(MError::new("DataSource.Error", format!("Binam Data does not preload tables that big in a navigation table (limit {limit} rows in total, BINAM_NAV_ROWS). Use Sqlite.Database(path, [Query=\"SELECT ... FROM \"\"{name}\"\"\"]) to read it.")))),
            Err(e) => Value::Err(Rc::new(e)),
        };
        rows.push(vec![Value::text(name.clone()), data, Value::Null, Value::text(name), Value::text(if kind == "view" { "View" } else { "Table" })]);
    }
    Ok(nav(rows, &["Name", "Data", "Schema", "Item", "Kind"], &["text", "table", "text", "text", "text"]))
}

/// Rows a navigation table may preload in total (BINAM_NAV_ROWS, default 500000).
pub(crate) fn nav_rows_budget() -> usize {
    std::env::var("BINAM_NAV_ROWS").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(500_000)
}

#[cfg(test)]
mod cap_tests {
    use super::*;

    #[test]
    fn an_active_cancellation_stops_the_xlsx_readers() {
        let doc = parse_xml("<w><sheetData><row><c r=\"A1\"><v>1</v></c></row></sheetData></w>").unwrap();
        let cancel = crate::OutboundCancel::default();
        cancel.cancel();
        crate::with_cancel(&cancel, || {
            assert!(parse_xml("<a/>").is_err());
            assert!(parse_sheet(&doc.kids[0], &[], &[], false, false).is_err());
        });
        assert!(parse_sheet(&doc.kids[0], &[], &[], false, false).is_ok());
    }

    /// Zip sin comprimir; el lector no comprueba el CRC.
    fn stored_zip(files: &[(&str, &str)]) -> Vec<u8> {
        let (mut d, mut dir) = (vec![], vec![]);
        for (name, body) in files {
            let off = d.len() as u32;
            let (n, len) = (name.len() as u16, body.len() as u32);
            d.extend(0x04034b50u32.to_le_bytes());
            d.extend([0; 14]);
            d.extend(len.to_le_bytes());
            d.extend(len.to_le_bytes());
            d.extend(n.to_le_bytes());
            d.extend([0; 2]);
            d.extend(name.bytes());
            d.extend(body.bytes());
            dir.extend(0x02014b50u32.to_le_bytes());
            dir.extend([0; 16]);
            dir.extend(len.to_le_bytes());
            dir.extend(len.to_le_bytes());
            dir.extend(n.to_le_bytes());
            dir.extend([0; 12]);
            dir.extend(off.to_le_bytes());
            dir.extend(name.bytes());
        }
        let (off, len) = (d.len() as u32, dir.len() as u32);
        d.extend(dir);
        d.extend(0x06054b50u32.to_le_bytes());
        d.extend([0; 4]);
        d.extend((files.len() as u16).to_le_bytes());
        d.extend((files.len() as u16).to_le_bytes());
        d.extend(len.to_le_bytes());
        d.extend(off.to_le_bytes());
        d.extend([0; 2]);
        d
    }

    #[test]
    fn date1904_workbooks_use_their_own_epoch() {
        let first_column = |pr: &str, serials: [&str; 2]| -> Vec<Value> {
            let sheet = format!("<worksheet><sheetData><row><c r=\"A1\" s=\"0\"><v>{}</v></c></row><row><c r=\"A2\" s=\"0\"><v>{}</v></c></row></sheetData></worksheet>", serials[0], serials[1]);
            let book = stored_zip(&[
                ("xl/workbook.xml", &format!("<workbook>{pr}<sheets><sheet name=\"S\" r:id=\"r1\"/></sheets></workbook>")),
                ("xl/_rels/workbook.xml.rels", "<Relationships><Relationship Id=\"r1\" Target=\"worksheets/s.xml\"/></Relationships>"),
                ("xl/styles.xml", "<styleSheet><cellXfs><xf numFmtId=\"14\"/></cellXfs></styleSheet>"),
                ("xl/worksheets/s.xml", &sheet),
            ]);
            let Ok(Value::Table(nav)) = excel(&[Value::Binary(book.into())]) else { panic!("navigation table") };
            let Value::Table(data) = &nav.rows[0][1] else { panic!("sheet data") };
            data.rows.iter().map(|r| r[0].clone()).collect()
        };
        let day = |y, m, d| Value::Date(days_from_civil(y, m, d));
        // the same day, 1462 serials apart
        assert_eq!(first_column("", ["45748", "59"]), [day(2025, 4, 1), day(1900, 2, 28)]);
        assert_eq!(first_column("<workbookPr date1904=\"1\"/>", ["44286", "0"]), [day(2025, 4, 1), day(1904, 1, 1)]);
        assert_eq!(first_column("<workbookPr date1904=\"true\"/>", ["44286", "59"]), [day(2025, 4, 1), day(1904, 2, 29)]);
    }

    #[test]
    fn xlsx_numeric_cells_respect_their_number_format() {
        let styles = r##"<styleSheet>
            <numFmts><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/>
            <numFmt numFmtId="165" formatCode="#,##0 &quot;días&quot;"/>
            <numFmt numFmtId="166" formatCode="[Red]0"/>
            <numFmt numFmtId="167" formatCode="0\d"/>
            <numFmt numFmtId="168" formatCode="[h]"/></numFmts>
            <cellXfs><xf numFmtId="164"/><xf numFmtId="165"/><xf numFmtId="166"/>
            <xf numFmtId="167"/><xf numFmtId="14"/><xf numFmtId="20"/><xf numFmtId="168"/></cellXfs>
            </styleSheet>"##;
        for (date1904, day) in [("0", 46224), ("1", 44762)] {
            let sheet = format!(r#"<worksheet><sheetData><row>
                <c r="A1" s="0" t="n"><v>{day}</v></c><c r="B1" s="1" t="n"><v>7</v></c>
                <c r="C1" s="2" t="n"><v>8</v></c><c r="D1" s="3" t="n"><v>9</v></c>
                <c r="E1" s="4" t="n"><v>{day}</v></c><c r="F1" s="5" t="n"><v>0.5</v></c>
                <c r="G1" s="6" t="n"><v>1.5</v></c></row></sheetData></worksheet>"#);
            let book = stored_zip(&[
                ("xl/workbook.xml", &format!(r#"<workbook><workbookPr date1904="{date1904}"/><sheets><sheet name="S" r:id="r1"/></sheets></workbook>"#)),
                ("xl/_rels/workbook.xml.rels", r#"<Relationships><Relationship Id="r1" Target="worksheets/s.xml"/></Relationships>"#),
                ("xl/styles.xml", styles),
                ("xl/worksheets/s.xml", &sheet),
            ]);
            let opts = Value::Record(vec![("ReadNumericDates".into(), Value::Bool(true))].into());
            let Ok(Value::Table(nav)) = excel(&[Value::Binary(book.into()), opts]) else { panic!("navigation table") };
            let Value::Table(data) = &nav.rows[0][1] else { panic!("sheet data") };
            let date = Value::Date(days_from_civil(2026, 7, 21));
            assert_eq!(&data.rows[0][..5], &[date.clone(), Value::Num(7.0), Value::Num(8.0), Value::Num(9.0), date]);
            assert_eq!(&data.rows[0][5..], &[serial(0.5, date1904 == "1"), serial(1.5, date1904 == "1")]);
        }
    }

    #[test]
    fn two_cells_in_opposite_corners_do_not_allocate_the_rectangle() {
        let mut g = Grid::new();
        g.insert((0, 0), Value::Num(1.0));
        g.insert((1_048_575, 16_383), Value::Num(2.0));
        assert!(rect(&g, used(&g).unwrap()).is_err());
        assert_eq!(rect(&g, (0, 0, 1, 1)).unwrap().len(), 2);
    }
}

/// `Timeout` de `Web.Contents` sin red: `from_secs_f64` entra en pánico con negativos o valores enormes.
fn loopback_timeout(option: Option<&Value>) -> R<std::time::Duration> {
    match option {
        Some(Value::Duration(s)) if s.is_finite() && *s > 0.0 => Ok(std::time::Duration::from_secs_f64(s.min(600.0))),
        Some(Value::Duration(_)) => err("DataSource.Error", "Invalid network timeout."),
        _ => Ok(std::time::Duration::from_secs(100)),
    }
}

#[test]
fn web_timeout_rejects_values_that_would_panic() {
    for bad in [-1.0, 0.0, f64::NAN, f64::INFINITY] {
        assert!(loopback_timeout(Some(&Value::Duration(bad))).is_err(), "{bad}");
    }
    assert_eq!(loopback_timeout(Some(&Value::Duration(1e300))).unwrap().as_secs(), 600);
}

#[test]
fn xlsx_xml_line_ends_become_lf() {
    let doc = parse_xml("<t a=\"x\r\ny\">C\r\ny\rz<![CDATA[\r\n]]>&#13;_x000D_</t>").unwrap();
    assert_eq!(doc.kids[0].text, "C\ny\nz\n\r\r");
    assert_eq!(doc.kids[0].attr("a"), Some("x\ny"));
}

#[test]
fn xlsx_streamed_rows_match_the_whole_tree() {
    let row = |r: &str, v: u8| format!("<row><c r=\"{r}\"><v>{v}</v></c></row>");
    let odd = [
        format!("<worksheet><sheetData>{}<row/>{}<x>{}</x></sheetData></worksheet>", row("A1", 1), row("B2", 2), row("C3", 3)),
        format!("<worksheet><sheetData/><sheetData>{}</sheetData></worksheet>", row("A1", 1)),
        format!("<worksheet><sheetData>{}</sheetData><sheetData>{}</sheetData></worksheet>", row("A1", 1), row("A2", 2)),
        format!("<worksheet>{}<other><sheetData>{}</sheetData></other></worksheet>", row("A1", 1), row("A2", 2)),
        format!("<a/><worksheet><sheetData>{}</sheetData></worksheet>", row("A1", 1)),
        format!("<worksheet><sheetData>{}</sheetData></worksheet><worksheet><sheetData>{}</sheetData></worksheet>", row("A1", 1), row("A2", 2)),
    ];
    for xml in odd {
        let whole = parse_xml(&xml).unwrap();
        let expected = parse_sheet(&whole.kids[0], &[], &[], false, false).unwrap();
        let mut grid = Grid::new();
        let mut sink = |r: &Node| parse_row(r, &mut grid, &[], &[], false, false, &mut { MAX_TEXT });
        let pruned = parse_xml_rows(&xml, &mut Budget { nodes: MAX_NODES, cells: MAX_CELLS }, Some(&mut sink)).unwrap();
        // lo que no se entregó en directo sigue en el árbol
        grid.extend(parse_sheet(&pruned.kids[0], &[], &[], false, false).unwrap());
        assert_eq!(format!("{grid:?}"), format!("{expected:?}"), "{xml}");
    }
    for broken in ["<worksheet><sheetData><row><c></row>", "</row>", "<worksheet><sheetData><row/></sheetData>"] {
        let mut sink = |_: &Node| Ok(());
        assert!(parse_xml_rows(broken, &mut Budget { nodes: MAX_NODES, cells: MAX_CELLS }, Some(&mut sink)).is_err(), "{broken}");
    }
}

#[test]
fn shared_strings_repeated_by_cells_have_a_total_limit() {
    let xml = r#"<worksheet><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>0</v></c></row></sheetData></worksheet>"#;
    let doc = parse_xml(xml).unwrap();
    let row = &doc.kids[0].child("sheetData").unwrap().kids[0];
    let sst = [Value::text("x".repeat(100))];
    let (mut grid, mut left) = (Grid::new(), 200);
    parse_row(row, &mut grid, &sst, &[], false, false, &mut left).unwrap();
    assert_eq!(left, 0);
    assert!(parse_row(row, &mut grid, &sst, &[], false, false, &mut 199).unwrap_err().message.contains("too large"));
}
