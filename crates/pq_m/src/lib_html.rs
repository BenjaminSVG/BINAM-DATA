//! Web.Page and Html.Table over HTML text or a local file: a small forgiving HTML parser (implied html/head/body/tbody/p/li/tr/td, void
//! elements, entities, script/style raw text) and a CSS selector engine (type, class, id, attributes, combinators, nth-*, :not).
//! Written from the HTML and CSS specifications; the shapes follow what the engine returns (oracle/m_formats.txt):
//! - Web.Page: one row per qualifying `<table>` (at least two rows and two columns; header row = all `th`; duplicate header names drop the table;
//!   Caption = `<caption>` or the nearest preceding sibling heading) then a last row "Document" with the element tree (Kind/Name/Children/Text,
//!   whitespace collapsed like a browser, script/style/title contents dropped).
//! - Html.Table: rows = elements matching RowSelector (or, with one column, the column selector itself); each column = first matching element in the row
//!   (the row element included), its trimmed text content, or the result of an optional transform on [TagName, TextContent, Attributes].

use crate::ty;
use crate::value::*;
use std::rc::Rc;


pub fn call(name: &str, a: &[Value]) -> R<Value> {
    let a: Vec<Value> = a.iter().map(|v| v.strip().clone()).collect();
    match name {
        "Web.Page" => web_page(&a),
        _ => html_table(&a),
    }
}

// ---------------------------------------------------------------- DOM

#[derive(Default, Clone)]
struct N {
    tag: String, // lower case; empty for a text node
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: usize,
}

struct Dom {
    n: Vec<N>,
}

const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
const HEAD_TAGS: &[&str] = &["title", "meta", "link", "base", "style", "script", "noscript"];
const BLOCK: &[&str] = &[
    "address", "article", "aside", "blockquote", "body", "caption", "center", "dd", "details", "dir", "div", "dl", "dt", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6",
    "head", "header", "hgroup", "hr", "html", "li", "main", "menu", "nav", "ol", "p", "pre", "section", "summary", "table", "tbody", "td", "tfoot", "th", "thead", "tr", "ul", "title", "option", "select", "textarea",
];
const P_CLOSERS: &[&str] = &[
    "address", "article", "aside", "blockquote", "center", "details", "dir", "div", "dl", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "main", "menu",
    "nav", "ol", "p", "pre", "section", "table", "ul", "li", "dd", "dt",
];

const LATIN1: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "euro" => '\u{20AC}',
        "hellip" => '\u{2026}',
        "mdash" => '\u{2014}',
        "ndash" => '\u{2013}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "bull" => '\u{2022}',
        "trade" => '\u{2122}',
        "larr" => '\u{2190}',
        "rarr" => '\u{2192}',
        "uarr" => '\u{2191}',
        "darr" => '\u{2193}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "minus" => '\u{2212}',
        "ne" => '\u{2260}',
        "le" => '\u{2264}',
        "ge" => '\u{2265}',
        "infin" => '\u{221E}',
        "OElig" => '\u{152}',
        "oelig" => '\u{153}',
        "Scaron" => '\u{160}',
        "scaron" => '\u{161}',
        "Yuml" => '\u{178}',
        n => {
            let i = LATIN1.split(' ').position(|x| x == n)?;
            char::from_u32(160 + i as u32)?
        }
    })
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '#')).map(|e| e + 1).unwrap_or(rest.len());
        let name = &rest[1..end];
        let has_semi = rest[end..].starts_with(';');
        let ch = if let Some(h) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
            u32::from_str_radix(h, 16).ok().and_then(char::from_u32)
        } else if let Some(d) = name.strip_prefix('#') {
            d.parse::<u32>().ok().and_then(char::from_u32)
        } else if has_semi || matches!(name, "amp" | "lt" | "gt" | "quot" | "nbsp" | "copy" | "reg") {
            entity(name)
        } else {
            None
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + has_semi as usize..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

struct Builder {
    d: Dom,
    stack: Vec<usize>,
    head: usize,
    body: usize,
    in_head: bool,
}

impl Builder {
    fn new() -> Builder {
        let mut d = Dom { n: vec![N::default()] };
        let mut mk = |d: &mut Dom, tag: &str, parent: usize| -> usize {
            d.n.push(N { tag: tag.into(), parent, ..N::default() });
            let id = d.n.len() - 1;
            d.n[parent].kids.push(id);
            id
        };
        let html = mk(&mut d, "html", 0);
        let head = mk(&mut d, "head", html);
        let body = mk(&mut d, "body", html);
        Builder { d, stack: vec![html, body], head, body, in_head: true }
    }
    fn cur(&self) -> usize {
        *self.stack.last().unwrap()
    }
    fn tag(&self, i: usize) -> &str {
        &self.d.n[i].tag
    }
    fn add(&mut self, parent: usize, n: N) -> usize {
        self.d.n.push(N { parent, ..n });
        let id = self.d.n.len() - 1;
        self.d.n[parent].kids.push(id);
        id
    }
    fn open_in(&self, tags: &[&str], stop: &[&str]) -> Option<usize> {
        for (i, &s) in self.stack.iter().enumerate().rev() {
            let t = self.tag(s);
            if tags.contains(&t) {
                return Some(i);
            }
            if stop.contains(&t) {
                return None;
            }
        }
        None
    }
    fn pop_to(&mut self, i: usize) {
        self.stack.truncate(i.max(2));
    }
    fn text(&mut self, t: &str) {
        if t.is_empty() {
            return;
        }
        if self.in_head && t.trim().is_empty() {
            return;
        }
        let cur = self.cur();
        if self.in_head && self.tag(cur) == "body" {
            self.in_head = false;
        }
        let t = decode_entities(t);
        let parent = if self.in_head && self.stack.len() <= 2 { self.body } else { cur };
        if self.in_head {
            self.in_head = false;
        }
        // adjacent text merges
        if let Some(&last) = self.d.n[parent].kids.last() {
            if self.d.n[last].tag.is_empty() {
                self.d.n[last].text.push_str(&t);
                return;
            }
        }
        self.add(parent, N { text: t, ..N::default() });
    }
    fn start(&mut self, tag: &str, attrs: Vec<(String, String)>, self_close: bool) {
        match tag {
            "html" => return,
            "head" => {
                self.in_head = true;
                return;
            }
            "body" => {
                self.in_head = false;
                return;
            }
            _ => {}
        }
        let to_head = self.in_head && HEAD_TAGS.contains(&tag) && self.stack.len() <= 2;
        if !to_head && self.in_head && !HEAD_TAGS.contains(&tag) {
            self.in_head = false;
        }
        // implied end tags
        if P_CLOSERS.contains(&tag) {
            if let Some(i) = self.open_in(&["p"], &["table", "td", "th", "body", "html", "caption"]) {
                self.pop_to(i);
            }
        }
        match tag {
            "li" => {
                if let Some(i) = self.open_in(&["li"], &["ul", "ol", "table", "body"]) {
                    self.pop_to(i);
                }
            }
            "dd" | "dt" => {
                if let Some(i) = self.open_in(&["dd", "dt"], &["dl", "table", "body"]) {
                    self.pop_to(i);
                }
            }
            "option" => {
                if let Some(i) = self.open_in(&["option"], &["select", "body"]) {
                    self.pop_to(i);
                }
            }
            "thead" | "tbody" | "tfoot" => {
                if let Some(i) = self.open_in(&["thead", "tbody", "tfoot"], &["table", "body"]) {
                    self.pop_to(i);
                }
            }
            "tr" => {
                if let Some(i) = self.open_in(&["tr"], &["table", "thead", "tbody", "tfoot", "body"]) {
                    self.pop_to(i);
                }
                if self.tag(self.cur()) == "table" {
                    let tb = self.add(self.cur(), N { tag: "tbody".into(), ..N::default() });
                    self.stack.push(tb);
                }
            }
            "td" | "th" => {
                if let Some(i) = self.open_in(&["td", "th"], &["tr", "table", "body"]) {
                    self.pop_to(i);
                }
                if matches!(self.tag(self.cur()), "table" | "thead" | "tbody" | "tfoot") {
                    if self.tag(self.cur()) == "table" {
                        let tb = self.add(self.cur(), N { tag: "tbody".into(), ..N::default() });
                        self.stack.push(tb);
                    }
                    let tr = self.add(self.cur(), N { tag: "tr".into(), ..N::default() });
                    self.stack.push(tr);
                } else if self.tag(self.cur()) == "tr" {
                } else if self.open_in(&["tr"], &["table", "body"]).is_none() {
                    // a cell outside any row: keep it where it is
                }
            }
            "caption" | "colgroup" => {}
            _ => {}
        }
        let parent = if to_head { self.head } else { self.cur() };
        let id = self.add(parent, N { tag: tag.into(), attrs, ..N::default() });
        if !VOID.contains(&tag) && !self_close {
            if to_head {
                self.stack.push(id);
            } else {
                self.stack.push(id);
            }
        }
    }
    fn end(&mut self, tag: &str) {
        match tag {
            "head" => {
                self.in_head = false;
                return;
            }
            "html" | "body" => return,
            _ => {}
        }
        let stop: &[&str] = match tag {
            "table" => &[],
            "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" | "caption" => &["table"],
            _ => &["table", "td", "th", "caption"],
        };
        if let Some(i) = self.open_in(&[tag], stop) {
            self.pop_to(i);
        }
    }
}

fn parse_html(src: &str) -> Dom {
    let mut b = Builder::new();
    let s = src;
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    macro_rules! flush {
        ($end:expr) => {
            if $end > text_start {
                b.text(&s[text_start..$end]);
            }
        };
    }
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &s[i..];
        if rest.starts_with("<!--") {
            flush!(i);
            i = rest.find("-->").map_or(s.len(), |e| i + e + 3);
            text_start = i;
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            flush!(i);
            i = rest.find('>').map_or(s.len(), |e| i + e + 1);
            text_start = i;
            continue;
        }
        let closing = rest.starts_with("</");
        let name_start = i + if closing { 2 } else { 1 };
        let name_end = s[name_start..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == ':')).map_or(s.len(), |e| name_start + e);
        if name_end == name_start || !s.as_bytes()[name_start].is_ascii_alphabetic() {
            if closing {
                // "</" without a tag name is a bogus comment up to the next '>'
                flush!(i);
                i = rest.find('>').map_or(s.len(), |e| i + e + 1);
                text_start = i;
            } else {
                i += 1;
            }
            continue;
        }
        flush!(i);
        let tag = s[name_start..name_end].to_ascii_lowercase();
        // attributes up to the closing '>' (quotes may hide a '>')
        let mut j = name_end;
        let mut attrs: Vec<(String, String)> = vec![];
        let mut self_close = false;
        loop {
            while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            match bytes[j] {
                b'>' => {
                    j += 1;
                    break;
                }
                b'/' => {
                    self_close = bytes.get(j + 1) == Some(&b'>');
                    j += 1;
                }
                _ => {
                    let ks = j;
                    while j < bytes.len() && !(bytes[j] as char).is_ascii_whitespace() && !matches!(bytes[j], b'=' | b'>' | b'/') {
                        j += 1;
                    }
                    let key = s[ks..j].to_ascii_lowercase();
                    while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
                        j += 1;
                    }
                    let mut val = String::new();
                    if bytes.get(j) == Some(&b'=') {
                        j += 1;
                        while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
                            j += 1;
                        }
                        if matches!(bytes.get(j), Some(b'"') | Some(b'\'')) {
                            let q = bytes[j];
                            let vs = j + 1;
                            j = s[vs..].find(q as char).map_or(s.len(), |e| vs + e);
                            val = decode_entities(&s[vs..j]);
                            j = (j + 1).min(s.len());
                        } else {
                            let vs = j;
                            while j < bytes.len() && !(bytes[j] as char).is_ascii_whitespace() && bytes[j] != b'>' {
                                j += 1;
                            }
                            val = decode_entities(&s[vs..j]);
                        }
                    }
                    if !key.is_empty() && !attrs.iter().any(|a| a.0 == key) {
                        attrs.push((key, val));
                    }
                }
            }
        }
        i = j;
        text_start = i;
        if closing {
            b.end(&tag);
            continue;
        }
        b.start(&tag, attrs, self_close);
        if matches!(tag.as_str(), "script" | "style" | "title" | "textarea") && !self_close {
            let lower = s[i..].to_ascii_lowercase();
            let close = format!("</{tag}");
            let e = lower.find(&close).map_or(s.len(), |e| i + e);
            if tag == "textarea" || tag == "title" {
                let raw = decode_entities(&s[i..e]);
                let cur = b.cur();
                if !raw.is_empty() {
                    b.add(cur, N { text: raw, ..N::default() });
                }
            }
            i = e;
            text_start = i;
            // the end tag is consumed by the main loop
        }
    }
    flush!(bytes.len());
    // a HEAD always carries a TITLE
    let head = b.head;
    if !b.d.n[head].kids.iter().any(|&k| b.d.n[k].tag == "title") {
        b.d.n.push(N { tag: "title".into(), parent: head, ..N::default() });
        let id = b.d.n.len() - 1;
        b.d.n[head].kids.insert(0, id);
    }
    let _ = b.body;
    b.d
}

impl Dom {
    fn desc(&self, i: usize, out: &mut Vec<usize>) {
        for &k in &self.n[i].kids {
            if !self.n[k].tag.is_empty() {
                out.push(k);
                self.desc(k, out);
            }
        }
    }
    fn all_elements(&self) -> Vec<usize> {
        let mut v = vec![];
        self.desc(0, &mut v);
        v
    }
    fn attr(&self, i: usize, k: &str) -> Option<&str> {
        self.n[i].attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
    }
    fn text_content(&self, i: usize, out: &mut String) {
        for &k in &self.n[i].kids {
            if self.n[k].tag.is_empty() {
                out.push_str(&self.n[k].text);
            } else if !matches!(self.n[k].tag.as_str(), "script" | "style") {
                self.text_content(k, out);
            }
        }
    }
    fn elem_kids(&self, i: usize) -> Vec<usize> {
        self.n[i].kids.iter().copied().filter(|&k| !self.n[k].tag.is_empty()).collect()
    }
}

// ---------------------------------------------------------------- whitespace-collapsed text

/// Text of a subtree the way a browser lays it out: runs of white space collapse, none at the start of a line, `br` is a line break.
struct Flow {
    out: String,
    boundary: bool,
}

fn collapse_ws(s: &str) -> String {
    let mut o = String::new();
    let mut sp = false;
    for c in s.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
            if !sp {
                o.push(' ');
            }
            sp = true;
        } else {
            o.push(c);
            sp = false;
        }
    }
    o
}

fn flow_text(d: &Dom, i: usize, f: &mut Flow, br: bool) {
    for &k in &d.n[i].kids {
        let n = &d.n[k];
        if n.tag.is_empty() {
            let mut t = collapse_ws(&n.text);
            if f.boundary && t.starts_with(' ') {
                t.remove(0);
            }
            if t.is_empty() {
                continue;
            }
            f.boundary = t.ends_with(' ');
            f.out.push_str(&t);
        } else if n.tag == "br" {
            if br {
                f.out.push_str("\r\n");
            }
            f.boundary = true;
        } else if n.tag == "img" {
            if let Some(alt) = d.attr(k, "alt") {
                f.out.push_str(alt);
                f.boundary = alt.ends_with(' ');
            }
        } else if !matches!(n.tag.as_str(), "script" | "style" | "table") {
            let block = BLOCK.contains(&n.tag.as_str());
            if block {
                f.boundary = true;
            }
            flow_text(d, k, f, br);
            if block {
                f.boundary = true;
            }
        }
    }
}

fn cell_text(d: &Dom, i: usize) -> String {
    let mut f = Flow { out: String::new(), boundary: true };
    flow_text(d, i, &mut f, true);
    f.out.trim().to_string()
}

// ---------------------------------------------------------------- Web.Page

fn input_text(v: &Value) -> R<String> {
    match v {
        Value::Text(s) => Ok(s.clone()),
        Value::Binary(b) => Ok(decode_bytes(b)),
        _ => err("Expression.Error", "The parameter is expected to be of type Text.Type or Binary.Type."),
    }
}

fn decode_bytes(b: &[u8]) -> String {
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&b[3..]).to_string();
    }
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        let be = b[0] == 0xFE;
        return char::decode_utf16(b[2..].chunks(2).filter(|c| c.len() == 2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })).map(|c| c.unwrap_or('\u{FFFD}')).collect();
    }
    String::from_utf8_lossy(b).to_string()
}

fn text_ty() -> ty::Ty {
    ty::prim("text").unwrap()
}

/// Final text of every text node under `i` (white space collapsed, none at a line start, none left at a line end); empty strings are dropped later.
fn layout_texts(d: &Dom, i: usize, flow: &mut Flow, last: &mut Option<usize>, out: &mut std::collections::HashMap<usize, String>) {
    let boundary = |flow: &mut Flow, last: &mut Option<usize>, out: &mut std::collections::HashMap<usize, String>| {
        flow.boundary = true;
        if let Some(l) = last.take() {
            if let Some(t) = out.get_mut(&l) {
                if t.ends_with(' ') {
                    t.pop();
                }
            }
        }
    };
    for &k in &d.n[i].kids {
        let n = &d.n[k];
        if n.tag.is_empty() {
            let mut t = collapse_ws(&n.text);
            if flow.boundary && t.starts_with(' ') {
                t.remove(0);
            }
            if t.is_empty() {
                out.insert(k, t);
                continue;
            }
            flow.boundary = t.ends_with(' ');
            out.insert(k, t);
            *last = Some(k);
        } else {
            let block = BLOCK.contains(&n.tag.as_str()) || n.tag == "br";
            if block {
                boundary(flow, last, out);
            }
            if !matches!(n.tag.as_str(), "script" | "style" | "title") && !VOID.contains(&n.tag.as_str()) {
                layout_texts(d, k, flow, last, out);
            }
            if block {
                boundary(flow, last, out);
            }
        }
    }
}

fn tree_table(d: &Dom, parent: usize, texts: &std::collections::HashMap<usize, String>) -> Value {
    let mut rows: Vec<Vec<Value>> = vec![];
    for &k in &d.n[parent].kids {
        let n = &d.n[k];
        if n.tag.is_empty() {
            let t = texts.get(&k).cloned().unwrap_or_default();
            if t.is_empty() {
                continue;
            }
            rows.push(vec![Value::text("Text"), Value::Null, Value::Null, Value::text(t)]);
        } else {
            let children = if matches!(n.tag.as_str(), "script" | "style" | "title") || VOID.contains(&n.tag.as_str()) { Value::Null } else { tree_table(d, k, texts) };
            rows.push(vec![Value::text("Element"), Value::text(n.tag.to_ascii_uppercase()), children, Value::Null]);
        }
    }
    if rows.is_empty() {
        return Value::Null;
    }
    let mut t = Table::new(vec!["Kind".into(), "Name".into(), "Children".into(), "Text".into()], rows);
    t.types = vec![text_ty(), text_ty(), ty::prim("table").unwrap(), text_ty()];
    Value::Table(Rc::new(t))
}

struct Cell {
    th: bool,
    text: Value,
}

fn rows_of(d: &Dom, table: usize) -> Vec<usize> {
    fn walk(d: &Dom, i: usize, out: &mut Vec<usize>) {
        for &k in &d.n[i].kids {
            match d.n[k].tag.as_str() {
                "tr" => out.push(k),
                "table" => {}
                t if !t.is_empty() => walk(d, k, out),
                _ => {}
            }
        }
    }
    let mut v = vec![];
    walk(d, table, &mut v);
    v
}

fn table_data(d: &Dom, tbl: usize, all: &[(usize, Option<Value>)]) -> Option<Value> {
    let mut grid: Vec<Vec<Cell>> = vec![];
    let mut carry: Vec<Option<(usize, bool, Value)>> = vec![];
    for tr in rows_of(d, tbl) {
        let mut row: Vec<Cell> = vec![];
        let mut col = 0;
        let fill = |row: &mut Vec<Cell>, col: &mut usize, carry: &mut Vec<Option<(usize, bool, Value)>>| {
            while let Some(Some((left, th, t))) = carry.get_mut(*col).map(|c| c.take()) {
                row.push(Cell { th, text: t.clone() });
                if left > 1 {
                    carry[*col] = Some((left - 1, th, t));
                }
                *col += 1;
            }
        };
        for &c in &d.elem_kids(tr) {
            if !matches!(d.n[c].tag.as_str(), "td" | "th") {
                continue;
            }
            fill(&mut row, &mut col, &mut carry);
            let th = d.n[c].tag == "th";
            let t = cell_text(d, c);
            // a nested table keeps its rows next to the text of the cell
            let mut nested: Vec<Value> = vec![];
            let mut inner = vec![];
            collect_tables(d, c, &mut inner);
            for it in inner {
                if let Some((_, Some(v))) = all.iter().find(|x| x.0 == it) {
                    nested.push(v.clone());
                }
            }
            let val = if nested.is_empty() {
                if t.is_empty() {
                    Value::Null
                } else {
                    Value::text(t)
                }
            } else {
                let mut items = vec![];
                if !t.is_empty() {
                    items.push(Value::text(t));
                }
                items.extend(nested);
                Value::list(items)
            };
            let span = |k: &str| d.attr(c, k).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 1000);
            let (cs, rs) = (span("colspan"), span("rowspan"));
            for _ in 0..cs {
                row.push(Cell { th, text: val.clone() });
                if rs > 1 {
                    if carry.len() <= col {
                        carry.resize(col + 1, None);
                    }
                    carry[col] = Some((rs - 1, th, val.clone()));
                }
                col += 1;
            }
        }
        fill(&mut row, &mut col, &mut carry);
        if !row.is_empty() {
            grid.push(row);
        }
    }
    let width = grid.iter().map(|r| r.len()).max().unwrap_or(0);
    if grid.len() < 2 || width < 2 {
        return None;
    }
    let txt = |c: &Cell| match &c.text {
        Value::Text(s) => s.clone(),
        _ => String::new(),
    };
    let first_all_th = grid[0].iter().all(|c| c.th);
    let every_row_th = grid.iter().all(|r| r.iter().all(|c| c.th));
    let (names, body): (Vec<String>, &[Vec<Cell>]) = if every_row_th {
        ((0..width).map(|j| grid.iter().filter_map(|r| r.get(j)).map(&txt).collect::<Vec<_>>().join(" ")).collect(), &grid[..])
    } else if first_all_th {
        ((0..width).map(|j| grid[0].get(j).map(&txt).unwrap_or_else(|| format!("Column{}", j + 1))).collect(), &grid[1..])
    } else {
        ((1..=width).map(|j| format!("Column{j}")).collect(), &grid[..])
    };
    for (i, n) in names.iter().enumerate() {
        if names[..i].contains(n) {
            return None;
        }
    }
    let rows = body.iter().map(|r| (0..width).map(|j| r.get(j).map_or(Value::Null, |c| c.text.clone())).collect()).collect();
    let mut t = Table::new(names, rows);
    t.types = vec![text_ty(); width];
    Some(Value::Table(Rc::new(t)))
}

fn collect_tables(d: &Dom, i: usize, out: &mut Vec<usize>) {
    for &k in &d.n[i].kids {
        if d.n[k].tag == "table" {
            out.push(k);
        } else if !d.n[k].tag.is_empty() {
            collect_tables(d, k, out);
        }
    }
}

fn caption_of(d: &Dom, tbl: usize) -> Value {
    if let Some(&c) = d.n[tbl].kids.iter().find(|&&k| d.n[k].tag == "caption") {
        let t = cell_text(d, c);
        return if t.is_empty() { Value::Null } else { Value::text(t) };
    }
    let p = d.n[tbl].parent;
    let sibs = &d.n[p].kids;
    let pos = sibs.iter().position(|&k| k == tbl).unwrap_or(0);
    for &k in sibs[..pos].iter().rev() {
        if matches!(d.n[k].tag.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
            let t = cell_text(d, k);
            return if t.is_empty() { Value::Null } else { Value::text(t) };
        }
    }
    Value::Null
}

fn web_page(a: &[Value]) -> R<Value> {
    if a.len() != 1 {
        return err("Expression.Error", format!("{} arguments were passed to a function which expects 1.", a.len()));
    }
    let d = parse_html(&input_text(&a[0])?);
    let tables: Vec<usize> = d.all_elements().into_iter().filter(|&i| d.n[i].tag == "table").collect();
    // inner tables first so that a cell can embed them
    let mut built: Vec<(usize, Option<Value>)> = tables.iter().map(|&t| (t, None)).collect();
    for k in (0..tables.len()).rev() {
        let snapshot = built.clone();
        built[k].1 = table_data(&d, tables[k], &snapshot);
    }
    let mut rows: Vec<Vec<Value>> = vec![];
    for (t, data) in &built {
        if let Some(data) = data {
            let opt = |k: &str| d.attr(*t, k).map_or(Value::Null, Value::text);
            rows.push(vec![caption_of(&d, *t), Value::text("Table"), opt("class"), opt("id"), data.clone()]);
        }
    }
    let mut flow = Flow { out: String::new(), boundary: true };
    let mut texts = std::collections::HashMap::new();
    layout_texts(&d, 0, &mut flow, &mut None, &mut texts);
    let root = tree_table(&d, 0, &texts);
    rows.push(vec![Value::text("Document"), Value::text("Service"), Value::Null, Value::Null, root]);
    let mut t = Table::new(vec!["Caption".into(), "Source".into(), "ClassName".into(), "Id".into(), "Data".into()], rows);
    t.types = vec![text_ty(), text_ty(), text_ty(), text_ty(), ty::prim("table").unwrap()];
    Ok(Value::Table(Rc::new(t)))
}

// ---------------------------------------------------------------- CSS selectors

#[derive(Debug, Clone)]
enum Pseudo {
    FirstChild,
    LastChild,
    OnlyChild,
    FirstOfType,
    LastOfType,
    OnlyOfType,
    Nth { a: i64, b: i64, last: bool, of_type: bool },
    Not(Vec<Complex>),
    Empty,
    Root,
}

#[derive(Debug, Clone)]
struct Compound {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    attrs: Vec<(String, Option<(char, String)>)>, // name, (operator, value) ; operator '=' '~' '|' '^' '$' '*'
    pseudos: Vec<Pseudo>,
}

#[derive(Debug, Clone)]
struct Complex {
    // right-most compound last; each (combinator before it, compound)
    parts: Vec<(char, Compound)>,
}

fn bad_selector() -> MError {
    MError::new("Expression.Error", "The string did not match the expected pattern.")
}

struct SelP<'a> {
    c: Vec<char>,
    p: usize,
    _s: &'a str,
}

impl<'a> SelP<'a> {
    fn peek(&self) -> Option<char> {
        self.c.get(self.p).copied()
    }
    fn ws(&mut self) -> bool {
        let s = self.p;
        while self.peek().map_or(false, |c| c.is_whitespace()) {
            self.p += 1;
        }
        self.p > s
    }
    fn ident(&mut self) -> Option<String> {
        let s = self.p;
        while self.peek().map_or(false, |c| c.is_alphanumeric() || c == '-' || c == '_' || !c.is_ascii()) {
            self.p += 1;
        }
        if self.p == s {
            None
        } else {
            Some(self.c[s..self.p].iter().collect())
        }
    }
    fn list(&mut self, stop_paren: bool) -> R<Vec<Complex>> {
        let mut out = vec![];
        loop {
            self.ws();
            out.push(self.complex()?);
            self.ws();
            match self.peek() {
                Some(',') => {
                    self.p += 1;
                }
                Some(')') if stop_paren => return Ok(out),
                None if !stop_paren => return Ok(out),
                _ => return Err(bad_selector()),
            }
        }
    }
    fn complex(&mut self) -> R<Complex> {
        let mut parts = vec![(' ', self.compound()?)];
        loop {
            let had_ws = self.ws();
            match self.peek() {
                Some(c @ ('>' | '+' | '~')) => {
                    self.p += 1;
                    self.ws();
                    parts.push((c, self.compound()?));
                }
                Some(',') | Some(')') | None => return Ok(Complex { parts }),
                _ if had_ws => parts.push((' ', self.compound()?)),
                _ => return Err(bad_selector()),
            }
        }
    }
    fn compound(&mut self) -> R<Compound> {
        let mut c = Compound { tag: None, id: None, classes: vec![], attrs: vec![], pseudos: vec![] };
        let mut any = false;
        if self.peek() == Some('*') {
            self.p += 1;
            any = true;
        } else if let Some(t) = self.ident() {
            c.tag = Some(t.to_ascii_lowercase());
            any = true;
        }
        loop {
            match self.peek() {
                Some('#') => {
                    self.p += 1;
                    c.id = Some(self.ident().ok_or_else(bad_selector)?);
                }
                Some('.') => {
                    self.p += 1;
                    c.classes.push(self.ident().ok_or_else(bad_selector)?);
                }
                Some('[') => {
                    self.p += 1;
                    self.ws();
                    let name = self.ident().ok_or_else(bad_selector)?.to_ascii_lowercase();
                    self.ws();
                    let mut op = None;
                    if let Some(ch) = self.peek() {
                        if ch == '=' {
                            self.p += 1;
                            op = Some('=');
                        } else if matches!(ch, '~' | '|' | '^' | '$' | '*') && self.c.get(self.p + 1) == Some(&'=') {
                            self.p += 2;
                            op = Some(ch);
                        }
                    }
                    let val = if let Some(o) = op {
                        self.ws();
                        let v = if matches!(self.peek(), Some('"') | Some('\'')) {
                            let q = self.peek().unwrap();
                            self.p += 1;
                            let s = self.p;
                            while self.peek().map_or(false, |c| c != q) {
                                self.p += 1;
                            }
                            let v: String = self.c[s..self.p].iter().collect();
                            self.p += 1;
                            v
                        } else {
                            self.ident().ok_or_else(bad_selector)?
                        };
                        Some((o, v))
                    } else {
                        None
                    };
                    self.ws();
                    if self.peek() != Some(']') {
                        return Err(bad_selector());
                    }
                    self.p += 1;
                    c.attrs.push((name, val));
                }
                Some(':') => {
                    self.p += 1;
                    if self.peek() == Some(':') {
                        return Err(bad_selector());
                    }
                    let name = self.ident().ok_or_else(bad_selector)?.to_ascii_lowercase();
                    let ps = match name.as_str() {
                        "first-child" => Pseudo::FirstChild,
                        "last-child" => Pseudo::LastChild,
                        "only-child" => Pseudo::OnlyChild,
                        "first-of-type" => Pseudo::FirstOfType,
                        "last-of-type" => Pseudo::LastOfType,
                        "only-of-type" => Pseudo::OnlyOfType,
                        "empty" => Pseudo::Empty,
                        "root" => Pseudo::Root,
                        "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                            if self.peek() != Some('(') {
                                return Err(bad_selector());
                            }
                            self.p += 1;
                            let s = self.p;
                            while self.peek().map_or(false, |c| c != ')') {
                                self.p += 1;
                            }
                            let arg: String = self.c[s..self.p].iter().collect();
                            self.p += 1;
                            let (a, b) = parse_nth(&arg).ok_or_else(bad_selector)?;
                            Pseudo::Nth { a, b, last: name.contains("last"), of_type: name.contains("type") }
                        }
                        "not" => {
                            if self.peek() != Some('(') {
                                return Err(bad_selector());
                            }
                            self.p += 1;
                            let l = self.list(true)?;
                            if self.peek() != Some(')') {
                                return Err(bad_selector());
                            }
                            self.p += 1;
                            Pseudo::Not(l)
                        }
                        _ => return Err(bad_selector()),
                    };
                    c.pseudos.push(ps);
                }
                _ => break,
            }
            any = true;
        }
        if !any {
            return Err(bad_selector());
        }
        Ok(c)
    }
}

fn parse_nth(s: &str) -> Option<(i64, i64)> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    match s.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        "" => return None,
        _ => {}
    }
    if let Some(n) = s.find('n') {
        let a = match &s[..n] {
            "" | "+" => 1,
            "-" => -1,
            x => x.parse().ok()?,
        };
        let b = if s[n + 1..].is_empty() { 0 } else { s[n + 1..].parse().ok()? };
        Some((a, b))
    } else {
        Some((0, s.parse().ok()?))
    }
}

fn parse_selector(s: &str) -> R<Vec<Complex>> {
    let mut p = SelP { c: s.chars().collect(), p: 0, _s: s };
    p.ws();
    if p.peek().is_none() {
        return Err(bad_selector());
    }
    p.list(false)
}

fn nth_matches(a: i64, b: i64, pos: i64) -> bool {
    if a == 0 {
        pos == b
    } else {
        let k = pos - b;
        k % a == 0 && k / a >= 0
    }
}

fn matches_compound(d: &Dom, i: usize, c: &Compound) -> bool {
    let n = &d.n[i];
    if let Some(t) = &c.tag {
        if &n.tag != t {
            return false;
        }
    }
    if let Some(id) = &c.id {
        if d.attr(i, "id") != Some(id.as_str()) {
            return false;
        }
    }
    if !c.classes.iter().all(|cl| d.attr(i, "class").map_or(false, |v| v.split_whitespace().any(|x| x == cl))) {
        return false;
    }
    for (name, op) in &c.attrs {
        let Some(v) = d.attr(i, name) else { return false };
        let ok = match op {
            None => true,
            Some(('=', x)) => v == x,
            Some(('~', x)) => v.split_whitespace().any(|w| w == x),
            Some(('|', x)) => v == x || v.starts_with(&format!("{x}-")),
            Some(('^', x)) => !x.is_empty() && v.starts_with(x.as_str()),
            Some(('$', x)) => !x.is_empty() && v.ends_with(x.as_str()),
            Some((_, x)) => !x.is_empty() && v.contains(x.as_str()),
        };
        if !ok {
            return false;
        }
    }
    let sibs = d.elem_kids(n.parent);
    for p in &c.pseudos {
        let ok = match p {
            Pseudo::FirstChild => sibs.first() == Some(&i),
            Pseudo::LastChild => sibs.last() == Some(&i),
            Pseudo::OnlyChild => sibs.len() == 1,
            Pseudo::FirstOfType => sibs.iter().find(|&&s| d.n[s].tag == n.tag) == Some(&i),
            Pseudo::LastOfType => sibs.iter().rev().find(|&&s| d.n[s].tag == n.tag) == Some(&i),
            Pseudo::OnlyOfType => sibs.iter().filter(|&&s| d.n[s].tag == n.tag).count() == 1,
            Pseudo::Empty => n.kids.is_empty(),
            Pseudo::Root => n.parent == 0,
            Pseudo::Nth { a, b, last, of_type } => {
                let list: Vec<usize> = sibs.iter().copied().filter(|&s| !of_type || d.n[s].tag == n.tag).collect();
                let idx = list.iter().position(|&s| s == i).unwrap_or(0) as i64;
                let pos = if *last { list.len() as i64 - idx } else { idx + 1 };
                nth_matches(*a, *b, pos)
            }
            Pseudo::Not(l) => !l.iter().any(|cx| matches_complex(d, i, cx, cx.parts.len() - 1)),
        };
        if !ok {
            return false;
        }
    }
    true
}

fn matches_complex(d: &Dom, i: usize, cx: &Complex, k: usize) -> bool {
    if !matches_compound(d, i, &cx.parts[k].1) {
        return false;
    }
    if k == 0 {
        return true;
    }
    let comb = cx.parts[k].0;
    let parent = d.n[i].parent;
    match comb {
        '>' => parent != 0 && matches_complex(d, parent, cx, k - 1),
        ' ' => {
            let mut p = parent;
            while p != 0 {
                if matches_complex(d, p, cx, k - 1) {
                    return true;
                }
                p = d.n[p].parent;
            }
            false
        }
        '+' => {
            let sibs = d.elem_kids(parent);
            let pos = sibs.iter().position(|&s| s == i).unwrap_or(0);
            pos > 0 && matches_complex(d, sibs[pos - 1], cx, k - 1)
        }
        _ => {
            let sibs = d.elem_kids(parent);
            let pos = sibs.iter().position(|&s| s == i).unwrap_or(0);
            sibs[..pos].iter().any(|&s| matches_complex(d, s, cx, k - 1))
        }
    }
}

fn select_all(d: &Dom, sel: &[Complex], within: Option<usize>) -> Vec<usize> {
    let mut cands = vec![];
    match within {
        Some(w) => {
            cands.push(w);
            d.desc(w, &mut cands);
        }
        None => cands = d.all_elements(),
    }
    cands.into_iter().filter(|&i| sel.iter().any(|cx| matches_complex(d, i, cx, cx.parts.len() - 1))).collect()
}

// ---------------------------------------------------------------- Html.Table

fn html_table(a: &[Value]) -> R<Value> {
    if a.len() < 2 || a.len() > 3 {
        return err("Expression.Error", format!("{} arguments were passed to a function which expects between 2 and 3.", a.len()));
    }
    let html = match &a[0] {
        Value::Text(s) => s.clone(),
        Value::Binary(b) => decode_bytes(b),
        o => return err("Expression.Error", format!("We cannot convert the value {} to type Text.", o.show())),
    };
    let pairs = match &a[1] {
        Value::List(l) => l.clone(),
        o => return err("Expression.Error", format!("We cannot convert the value {} to type List.", o.show())),
    };
    let mut row_sel: Option<String> = None;
    match a.get(2) {
        None | Some(Value::Null) => {}
        Some(Value::Record(r)) => {
            for (k, v) in r.iter() {
                match (k.as_str(), v.strip()) {
                    ("RowSelector", Value::Text(s)) => row_sel = Some(s.clone()),
                    ("RowSelector", Value::Null) => {}
                    (k, v) => return err("Expression.Error", format!("This function does not support the query option \"{k}\" with value \"{}\".", v.show())),
                }
            }
        }
        Some(o) => return err("Expression.Error", format!("We cannot convert the value {} to type Record.", o.show())),
    }
    struct Col {
        name: String,
        sel: Vec<Complex>,
        f: Option<Value>,
    }
    let mut cols: Vec<Col> = vec![];
    for p in pairs.iter() {
        let items = p.strip().as_list().map_err(|_| MError::new("Expression.Error", format!("We cannot convert the value {} to type List.", p.show())))?;
        let get = |i: usize| -> R<&Value> { items.get(i).map(|v| v.strip()).ok_or_else(|| MError::new("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.")) };
        let name = match get(0)? {
            Value::Text(s) => s.clone(),
            o => return err("Expression.Error", format!("We cannot convert the value {} to type Text.", o.show())),
        };
        let sel = match get(1)? {
            Value::Text(s) => parse_selector(s)?,
            o => return err("Expression.Error", format!("We cannot convert the value {} to type Text.", o.show())),
        };
        let f = match items.get(2).map(|v| v.strip()) {
            None | Some(Value::Null) => None,
            Some(f @ Value::Func(_)) => Some(f.clone()),
            Some(o) => return err("Expression.Error", format!("We cannot convert the value {} to type Function.", o.show())),
        };
        if cols.iter().any(|c| c.name == name) {
            return err("Expression.Error", format!("The field '{name}' already exists in the record."));
        }
        cols.push(Col { name, sel, f });
    }
    let row_sel = match row_sel {
        Some(s) => Some(parse_selector(&s)?),
        None => None,
    };
    if row_sel.is_none() && cols.len() > 1 {
        return err("Expression.Error", "The RowSelector option is required when more than one column is specified.");
    }
    let d = parse_html(&html);
    let value_of = |el: usize, c: &Col| -> R<Value> {
        let mut raw = String::new();
        d.text_content(el, &mut raw);
        match &c.f {
            None => Ok(Value::text(raw.trim().to_string())),
            Some(f) => {
                let attrs = Value::record(d.n[el].attrs.iter().map(|(k, v)| (k.clone(), Value::text(v.clone()))).collect());
                let rec = Value::record(vec![("TagName".into(), Value::text(d.n[el].tag.to_ascii_uppercase())), ("TextContent".into(), Value::text(raw)), ("Attributes".into(), attrs)]);
                crate::eval::apply(f, &[rec])
            }
        }
    };
    let mut rows: Vec<Vec<Value>> = vec![];
    match (&row_sel, cols.first()) {
        (Some(rs), _) => {
            for r in select_all(&d, rs, None) {
                let mut row = vec![];
                for c in &cols {
                    row.push(match select_all(&d, &c.sel, Some(r)).first() {
                        Some(&el) => value_of(el, c)?,
                        None => Value::Null,
                    });
                }
                rows.push(row);
            }
        }
        (None, Some(c)) => {
            for el in select_all(&d, &c.sel, None) {
                rows.push(vec![value_of(el, c)?]);
            }
        }
        (None, None) => {}
    }
    let mut t = Table::new(cols.iter().map(|c| c.name.clone()).collect(), rows);
    t.types = cols.iter().map(|c| if c.f.is_some() { ty::any() } else { text_ty() }).collect();
    Ok(Value::Table(Rc::new(t)))
}
