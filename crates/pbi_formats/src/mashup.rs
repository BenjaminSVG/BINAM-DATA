//! Lector de `DataMashup`: el contenedor de Power Query de los `.pbix`/`.pbit` (disposicion publicada en [MS-QDEFF]).
//! Los `.pbix` anteriores al modelo V3 guardan el M solo aqui (`Formulas/Section1.m`); la particion del modelo lleva
//! `SELECT [Consulta].* FROM [Consulta]` y ningun M (medido en 8 muestras, docs/notes/68 R74).

use std::io::{Cursor, Read};

const MAX_ENTRIES: usize = 1_000;
const MAX_TOTAL: u64 = 256 << 20;

/// What [`read`] returns.
#[derive(Debug, Clone, Default)]
pub struct Mashup {
    pub section: String,
    pub queries: Vec<(String, String)>,
    pub package_xml: String,
    pub permissions: String,
    pub metadata_xml: String,
}

/// Consulta con lo que el editor necesita de los metadatos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MashupQuery {
    pub name: String,
    pub expr: String,
    /// Carpeta de consultas (`QueryGroups`), solo si esta en el primer nivel.
    pub group: Option<String>,
}

fn take<'a>(b: &'a [u8], o: &mut usize, what: &str) -> Result<&'a [u8], String> {
    let head = b.get(*o..).and_then(|r| r.get(..4)).ok_or_else(|| format!("DataMashup: truncated before {what}"))?;
    let n = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
    *o += 4;
    let s = b[*o..].get(..n).ok_or_else(|| format!("DataMashup: {what} runs past the end"))?;
    *o += n;
    Ok(s)
}

/// Splits `Section1.m` into `(name, expression)`; strings, `#"..."` names and comments are respected.
pub fn parse_section(text: &str) -> Vec<(String, String)> {
    let t: Vec<char> = text.trim_start_matches('\u{FEFF}').chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let n = t.len();
    // skips strings / comments; returns the index after them
    let skip = |i: usize| -> usize {
        let mut j = i;
        if t[j] == '"' {
            j += 1;
            while j < n {
                if t[j] == '"' {
                    if j + 1 < n && t[j + 1] == '"' {
                        j += 2;
                        continue;
                    }
                    return j + 1;
                }
                j += 1;
            }
            return n;
        }
        if t[j] == '/' && j + 1 < n && t[j + 1] == '/' {
            while j < n && t[j] != '\n' {
                j += 1;
            }
            return j;
        }
        if t[j] == '/' && j + 1 < n && t[j + 1] == '*' {
            j += 2;
            while j + 1 < n && !(t[j] == '*' && t[j + 1] == '/') {
                j += 1;
            }
            return (j + 2).min(n);
        }
        j + 1
    };
    let word_at = |i: usize, w: &str| -> bool { t[i..].iter().take(w.len()).collect::<String>() == w && t.get(i + w.len()).is_none_or(|c| !(c.is_alphanumeric() || *c == '_')) && (i == 0 || !(t[i - 1].is_alphanumeric() || t[i - 1] == '_' || t[i - 1] == '.')) };
    while i < n {
        if t[i] == '"' || (t[i] == '/' && i + 1 < n && (t[i + 1] == '/' || t[i + 1] == '*')) {
            i = skip(i);
            continue;
        }
        if word_at(i, "shared") {
            i += 6;
            while i < n && t[i].is_whitespace() {
                i += 1;
            }
            let name: String;
            if i + 1 < n && t[i] == '#' && t[i + 1] == '"' {
                let st = i + 2;
                let e = skip(i + 1);
                name = t[st..e.saturating_sub(1)].iter().collect::<String>().replace("\"\"", "\"");
                i = e;
            } else {
                let st = i;
                while i < n && (t[i].is_alphanumeric() || t[i] == '_' || t[i] == '.') {
                    i += 1;
                }
                name = t[st..i].iter().collect();
            }
            while i < n && t[i] != '=' {
                i += 1;
            }
            i += 1;
            let st = i;
            while i < n && t[i] != ';' {
                if t[i] == '"' || (t[i] == '/' && i + 1 < n && (t[i + 1] == '/' || t[i + 1] == '*')) {
                    i = skip(i);
                } else {
                    i += 1;
                }
            }
            out.push((name, t[st..i.min(n)].iter().collect::<String>().trim().to_string()));
            i += 1;
            continue;
        }
        i += 1;
    }
    out
}

/// Reads a `DataMashup` part.
pub fn read(b: &[u8]) -> Result<Mashup, String> {
    let mut o = 4usize;
    if b.len() < 8 || b[..4] != [0, 0, 0, 0] {
        return Err("DataMashup: unknown version".into());
    }
    let package = take(b, &mut o, "package")?;
    let permissions = take(b, &mut o, "permissions")?;
    let metadata = take(b, &mut o, "metadata")?;
    let mut z = zip::ZipArchive::new(Cursor::new(package)).map_err(|e| format!("DataMashup package: not a zip package ({e})"))?;
    if z.len() > MAX_ENTRIES {
        return Err("DataMashup package: too many entries".into());
    }
    let mut left = MAX_TOTAL;
    let mut get = |n: &str| -> Result<String, String> {
        let f = match z.by_name(n) {
            Ok(f) => f,
            Err(zip::result::ZipError::FileNotFound) => return Ok(String::new()),
            Err(e) => return Err(format!("DataMashup {n}: {e}")),
        };
        let mut v = Vec::new();
        f.take(left + 1).read_to_end(&mut v).map_err(|e| format!("DataMashup {n}: {e}"))?;
        if v.len() as u64 > left {
            return Err("DataMashup package: too large once decompressed".into());
        }
        left -= v.len() as u64;
        Ok(text(&v))
    };
    let section = get("Formulas/Section1.m")?;
    let package_xml = get("Config/Package.xml")?;
    let metadata_xml = metadata.get(4..8).map(|l| u32::from_le_bytes([l[0], l[1], l[2], l[3]]) as usize).and_then(|n| metadata[8..].get(..n)).map(text).unwrap_or_default();
    Ok(Mashup { queries: parse_section(&section), section, package_xml, permissions: text(permissions), metadata_xml })
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_start_matches('\u{FEFF}').to_string()
}

impl Mashup {
    /// Consultas en el orden de la seccion, con su carpeta. Metadatos ilegibles: se devuelven sin carpeta, nunca se pierde el M.
    pub fn query_list(&self) -> Vec<MashupQuery> {
        let groups = self.group_of_queries().unwrap_or_default();
        self.queries.iter().map(|(n, e)| MashupQuery { name: n.clone(), expr: e.clone(), group: groups.get(n).cloned() }).collect()
    }

    fn group_of_queries(&self) -> Option<std::collections::HashMap<String, String>> {
        let doc = roxmltree::Document::parse(&self.metadata_xml).ok()?;
        let entry = |item: roxmltree::Node, ty: &str| -> Option<String> {
            item.descendants().find(|e| e.has_tag_name("Entry") && e.attribute("Type") == Some(ty)).and_then(|e| e.attribute("Value")).and_then(|v| v.strip_prefix('s')).map(String::from)
        };
        let items: Vec<_> = doc.descendants().filter(|n| n.has_tag_name("Item")).collect();
        let names = parse_groups(&unbase64(&items.iter().find_map(|i| entry(*i, "QueryGroups"))?)?)?;
        let mut out = std::collections::HashMap::new();
        for i in items {
            let path = i.descendants().find(|n| n.has_tag_name("ItemPath")).and_then(|n| n.text()).unwrap_or("");
            if let (Some(q), Some(id)) = (path.strip_prefix("Section1/").filter(|q| !q.contains('/')), entry(i, "QueryGroupID")) {
                if let Some((_, g)) = names.iter().find(|(guid, _)| guid.eq_ignore_ascii_case(&id)) {
                    out.insert(unpct(q), g.clone());
                }
            }
        }
        Some(out)
    }
}

/// `u32 n`, y por grupo `u32 0, guid, longitud de 7 bits + nombre UTF-8, u16 0, u32 orden`. Otra forma (grupos anidados, sin muestra): `None`.
fn parse_groups(b: &[u8]) -> Option<Vec<(String, String)>> {
    let mut o = 0usize;
    let mut next = |n: usize| -> Option<&[u8]> {
        let s = b.get(o..)?.get(..n)?;
        o += n;
        Some(s)
    };
    let count = u32::from_le_bytes(next(4)?.try_into().ok()?);
    let mut out = Vec::new();
    for _ in 0..count {
        next(4)?;
        let g = next(16)?;
        let guid = format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{}",
            g[3], g[2], g[1], g[0], g[5], g[4], g[7], g[6], g[8], g[9],
            g[10..].iter().map(|x| format!("{x:02x}")).collect::<String>()
        );
        let (mut len, mut shift) = (0usize, 0);
        loop {
            let x = next(1)?[0];
            len |= ((x & 0x7f) as usize) << shift;
            shift += 7;
            if x & 0x80 == 0 {
                break;
            }
            if shift > 21 {
                return None;
            }
        }
        let name = String::from_utf8(next(len)?.to_vec()).ok()?;
        if next(2)? != [0, 0] {
            return None;
        }
        next(4)?;
        out.push((guid, name));
    }
    Some(out)
}

fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(x) => {
                out.push(x);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn unbase64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut n) = (0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
            acc &= (1 << n) - 1;
        }
    }
    Some(out)
}

/// Nombre de consulta de una particion heredada: `SELECT [Q].* FROM [Q]` o `SELECT * FROM [Q]` (`]]` escapa el corchete).
pub fn query_of_partition(sql: &str) -> Option<String> {
    let s = sql.trim();
    let rest = s.get(..7).filter(|k| k.eq_ignore_ascii_case("select ")).map(|_| s[7..].trim_start())?;
    let (first, rest) = match rest.strip_prefix('*') {
        Some(r) => (None, r),
        None => {
            let (n, r) = bracketed(rest)?;
            (Some(n), r.strip_prefix(".*")?)
        }
    };
    let rest = rest.trim_start();
    let rest = rest.get(..5).filter(|k| k.eq_ignore_ascii_case("from ")).map(|_| rest[5..].trim_start())?;
    let (name, tail) = bracketed(rest)?;
    (tail.trim().is_empty() && first.is_none_or(|f| f == name)).then_some(name)
}

fn bracketed(s: &str) -> Option<(String, &str)> {
    let r = s.strip_prefix('[')?;
    let (mut name, mut it) = (String::new(), r.char_indices().peekable());
    while let Some((i, c)) = it.next() {
        if c != ']' {
            name.push(c);
        } else if it.peek().is_some_and(|x| x.1 == ']') {
            it.next();
            name.push(']');
        } else {
            return Some((name, &r[i + 1..]));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombre_de_consulta_de_la_particion_heredada() {
        assert_eq!(query_of_partition("SELECT [Defect Type].* FROM [Defect Type]").as_deref(), Some("Defect Type"));
        assert_eq!(query_of_partition("select * from [a]]b]").as_deref(), Some("a]b"));
        assert_eq!(query_of_partition("select [Id],\n [X] from [dbo].[T]"), None);
        assert_eq!(query_of_partition("DATATABLE(\"x\", STRING, {})"), None);
        assert_eq!(query_of_partition("ñandú"), None);
    }

    #[test]
    fn carpeta_de_consultas_medida_en_directquery_parameters() {
        let xml = r#"<LocalPackageMetadataFile><Items><Item><ItemLocation><ItemType>AllFormulas</ItemType><ItemPath /></ItemLocation><StableEntries><Entry Type="QueryGroups" Value="sAQAAAAAAAAAMOexS4HoHTYv3s7OQMlPqClBhcmFtZXRlcnMAAAAAAAA=" /></StableEntries></Item><Item><ItemLocation><ItemType>Formula</ItemType><ItemPath>Section1/Mi%20Servidor</ItemPath></ItemLocation><StableEntries><Entry Type="QueryGroupID" Value="s52ec390c-7ae0-4d07-8bf7-b3b3903253ea" /></StableEntries></Item></Items></LocalPackageMetadataFile>"#;
        let m = Mashup { queries: vec![("Mi Servidor".into(), "1".into()), ("Otra".into(), "2".into())], metadata_xml: xml.into(), ..Default::default() };
        let q = m.query_list();
        assert_eq!(q[0].group.as_deref(), Some("Parameters"));
        assert_eq!(q[1].group, None);
    }

    #[test]
    fn partes_truncadas_dan_error_sin_panico() {
        for b in [&[][..], &[0; 8], &[0, 0, 0, 0, 255, 255, 255, 255], &[1, 0, 0, 0, 0, 0, 0, 0]] {
            assert!(read(b).is_err());
        }
    }
}
