//! Xml.Document and Xml.Tables (strict XML 1.0 reader, namespaces, internal DOCTYPE entities).
//! Shapes follow the engine (oracle/m/14_xml_web.txt):
//! - Xml.Document: one row per element, columns Name / Namespace / Value (text, or a nested table of the child elements) / Attributes.
//!   Text values are the XML-escaped text (`&`, `<`, `>`); mixed content is returned as markup.
//! - Xml.Tables: an inferred schema merged over all siblings with the same name (a child that repeats anywhere becomes a nested table,
//!   a plain leaf is text, anything else a one-row table); children in another namespace hang under a column named after the URI;
//!   a single row whose cells are all tables is turned into a navigation table (Name / Table), recursively.

use crate::ty;
use crate::value::*;
use std::collections::HashMap;
use std::rc::Rc;

pub const NAMES: &[&str] = &["Xml.Document", "Xml.Tables"];

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    let a: Vec<Value> = a.iter().map(|v| v.strip().clone()).collect();
    Some(run(name, &a))
}

fn arity(n: usize, lo: usize, hi: usize) -> R<()> {
    if n < lo || n > hi {
        return err("Expression.Error", format!("{n} arguments were passed to a function which expects between {lo} and {hi}."));
    }
    Ok(())
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    let tables = name == "Xml.Tables";
    arity(a.len(), 1, if tables { 3 } else { 2 })?;
    let enc_ix = if tables { 2 } else { 1 };
    if tables {
        match a.get(1) {
            None | Some(Value::Null) | Some(Value::Record(_)) => {}
            Some(v) => return err("Expression.Error", format!("We cannot convert the value {} to type Record.", v.show())),
        }
    }
    let enc = crate::encoding::code_of(a.get(enc_ix))?;
    let text = match &a[0] {
        Value::Text(s) => s.clone(),
        Value::Binary(b) => decode(b, enc)?,
        _ => return err("Expression.Error", "Expected the parameter to be of type Text.Type or Binary.Type."),
    };
    let root = parse(&text)?;
    Ok(if tables { tables_of(&root) } else { doc_table(&[&root]) })
}

// ---------------------------------------------------------------- decoding

fn decode(b: &[u8], enc: Option<u32>) -> R<String> {
    crate::encoding::decode(b, enc)
}

// ---------------------------------------------------------------- DOM + parser

#[derive(Debug)]
struct At {
    local: String,
    ns: String,
    val: String,
}

#[derive(Debug)]
enum Kid {
    El(El),
    Text(String),
    CData(String),
}

#[derive(Debug)]
struct El {
    prefix: String,
    local: String,
    ns: String,
    attrs: Vec<At>,
    /// every attribute as written (xmlns declarations included), for markup output
    raw: Vec<(String, String)>,
    kids: Vec<Kid>,
    /// written as `<x/>`
    empty: bool,
}

struct P {
    c: Vec<char>,
    i: usize,
    ents: HashMap<String, String>,
}

fn xml_err<T>(p: &P, m: &str) -> R<T> {
    let (mut line, mut col) = (1, 1);
    for &ch in p.c.iter().take(p.i) {
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    err("DataFormat.Error", format!("XML processing error: the input is not valid or is not supported. (Internal error: {m}. Line {line}, position {col}.)"))
}

fn valid_char(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\r') || (ch >= ' ' && ch != '\u{fffe}' && ch != '\u{ffff}')
}

fn is_ws(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r')
}

fn name_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_' || ch == ':'
}

fn name_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | ':' | '-' | '.' | '\u{b7}')
}

fn parse(src: &str) -> R<El> {
    let norm = src.replace("\r\n", "\n").replace('\r', "\n");
    let mut p = P { c: norm.chars().collect(), i: 0, ents: HashMap::new() };
    if let Some(k) = p.c.iter().position(|&ch| !valid_char(ch)) {
        p.i = k;
        let m = format!("'{}', hexadecimal value 0x{:02X}, is an invalid character", if (p.c[k] as u32) < 32 { '.' } else { p.c[k] }, p.c[k] as u32);
        return xml_err(&p, &m);
    }
    // leading blanks are fine, but the XML declaration must be the very first node
    let lead = p.c.iter().take_while(|&&ch| is_ws(ch)).count();
    p.i = lead;
    if p.starts("<?xml") && p.c.get(p.i + 5).is_some_and(|&ch| is_ws(ch) || ch == '?') {
        if lead > 0 {
            p.i = lead + 2;
            return xml_err(&p, "Unexpected XML declaration. The XML declaration must be the first node in the document, and no white space characters are allowed to appear before it");
        }
        let end = p.find("?>").map_or_else(|| xml_err(&p, "Unexpected end of file while parsing XML declaration"), Ok)?;
        let decl: String = p.c[p.i..end].iter().collect();
        if let Some(v) = decl_attr(&decl, "version") {
            if v != "1.0" {
                p.i = end;
                return xml_err(&p, &format!("Version number '{v}' is invalid"));
            }
        }
        p.i = end + 2;
    }
    let mut root: Option<El> = None;
    loop {
        p.skip_ws();
        if p.i >= p.c.len() {
            break;
        }
        if p.starts("<!--") {
            p.comment()?;
        } else if p.starts("<?") {
            p.pi()?;
        } else if p.starts("<!DOCTYPE") {
            if root.is_some() {
                return xml_err(&p, "Unexpected DTD declaration");
            }
            p.doctype()?;
        } else if p.starts("<") {
            if root.is_some() {
                return xml_err(&p, "There are multiple root elements");
            }
            root = Some(p.element(&[("xml".to_string(), XML_NS.to_string())], 0)?);
        } else {
            return xml_err(&p, "Data at the root level is invalid");
        }
    }
    match root {
        Some(r) => Ok(r),
        None => xml_err(&p, "Root element is missing"),
    }
}

fn decl_attr(decl: &str, key: &str) -> Option<String> {
    let k = decl.find(&format!("{key}="))? + key.len() + 1;
    let rest = &decl[k..];
    let q = rest.chars().next()?;
    let body = &rest[q.len_utf8()..];
    Some(body[..body.find(q)?].to_string())
}

impl P {
    fn starts(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, ch)| self.c.get(self.i + k) == Some(&ch))
    }
    fn find(&self, s: &str) -> Option<usize> {
        let pat: Vec<char> = s.chars().collect();
        (self.i..self.c.len()).find(|&k| self.c[k..].starts_with(&pat))
    }
    fn skip_ws(&mut self) {
        while self.c.get(self.i).is_some_and(|&ch| is_ws(ch)) {
            self.i += 1;
        }
    }
    fn comment(&mut self) -> R<String> {
        self.i += 4;
        let Some(end) = self.find("--") else { return xml_err(self, "Unexpected end of file while parsing Comment") };
        let body: String = self.c[self.i..end].iter().collect();
        if self.c.get(end + 2) != Some(&'>') {
            self.i = end;
            return xml_err(self, "An XML comment cannot contain '--'");
        }
        self.i = end + 3;
        Ok(body)
    }
    fn pi(&mut self) -> R<()> {
        self.i += 2;
        let start = self.i;
        let Some(end) = self.find("?>") else { return xml_err(self, "Unexpected end of file while parsing ProcessingInstruction") };
        let target: String = self.c[start..end].iter().take_while(|&&ch| !is_ws(ch)).collect();
        if target.eq_ignore_ascii_case("xml") {
            return xml_err(self, "Unexpected XML declaration. The XML declaration must be the first node in the document");
        }
        self.i = end + 2;
        Ok(())
    }
    fn doctype(&mut self) -> R<()> {
        let start = self.i;
        let (mut depth, mut q) = (0i32, None);
        let mut k = self.i;
        while k < self.c.len() {
            let ch = self.c[k];
            match q {
                Some(qc) => {
                    if ch == qc {
                        q = None;
                    }
                }
                None => match ch {
                    '"' | '\'' => q = Some(ch),
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    '>' if depth <= 0 => break,
                    _ => {}
                },
            }
            k += 1;
        }
        if k >= self.c.len() {
            return xml_err(self, "Unexpected end of file while parsing DOCTYPE");
        }
        let body: String = self.c[start..k].iter().collect();
        let mut rest = body.as_str();
        while let Some(at) = rest.find("<!ENTITY") {
            rest = &rest[at + 8..];
            let t = rest.trim_start();
            let nm: String = t.chars().take_while(|&ch| !is_ws(ch)).collect();
            let after = t[nm.len()..].trim_start();
            if let Some(q) = after.chars().next().filter(|&q| q == '"' || q == '\'') {
                if let Some(e) = after[1..].find(q) {
                    self.ents.entry(nm).or_insert_with(|| after[1..1 + e].to_string());
                }
            }
        }
        self.i = k + 1;
        Ok(())
    }
    fn name(&mut self) -> R<String> {
        let s = self.i;
        match self.c.get(self.i) {
            Some(&ch) if name_start(ch) => {}
            Some(&ch) => return xml_err(self, &format!("Name cannot begin with the '{ch}' character, hexadecimal value 0x{:02X}", ch as u32)),
            None => return xml_err(self, "Unexpected end of file while parsing Name"),
        }
        while self.c.get(self.i).is_some_and(|&ch| name_char(ch)) {
            self.i += 1;
        }
        Ok(self.c[s..self.i].iter().collect())
    }
    /// A reference after `&`: predefined, numeric or declared in the DOCTYPE.
    fn reference(&mut self, depth: u8) -> R<String> {
        self.i += 1;
        let Some(end) = (self.i..self.c.len().min(self.i + 64)).find(|&k| self.c[k] == ';') else { return xml_err(self, "Unexpected end of file while parsing Entity reference") };
        let nm: String = self.c[self.i..end].iter().collect();
        let out = match nm.as_str() {
            "lt" => "<".to_string(),
            "gt" => ">".to_string(),
            "amp" => "&".to_string(),
            "quot" => "\"".to_string(),
            "apos" => "'".to_string(),
            n if n.starts_with('#') => {
                let code = if let Some(h) = n.strip_prefix("#x") { u32::from_str_radix(h, 16).ok() } else { n[1..].parse::<u32>().ok() };
                match code.and_then(char::from_u32) {
                    Some(ch) if valid_char(ch) => ch.to_string(),
                    _ => return xml_err(self, &format!("'{}', hexadecimal value 0x00, is an invalid character", '.')),
                }
            }
            n => match self.ents.get(n).cloned() {
                Some(v) if depth < 5 => {
                    let mut sub = P { c: v.chars().collect(), i: 0, ents: self.ents.clone() };
                    let mut s = String::new();
                    while sub.i < sub.c.len() {
                        if sub.c[sub.i] == '&' {
                            s.push_str(&sub.reference(depth + 1)?);
                        } else {
                            s.push(sub.c[sub.i]);
                            sub.i += 1;
                        }
                    }
                    s
                }
                _ => return xml_err(self, &format!("Reference to undeclared entity '{n}'")),
            },
        };
        self.i = end + 1;
        Ok(out)
    }
    fn attr_value(&mut self) -> R<String> {
        let q = match self.c.get(self.i) {
            Some(&q) if q == '"' || q == '\'' => q,
            Some(&ch) => return xml_err(self, &format!("'{ch}' is an unexpected token. The expected token is '\"' or '''")),
            None => return xml_err(self, "Unexpected end of file"),
        };
        self.i += 1;
        let mut s = String::new();
        loop {
            match self.c.get(self.i) {
                None => return xml_err(self, "Unexpected end of file while parsing AttributeValue"),
                Some(&ch) if ch == q => {
                    self.i += 1;
                    return Ok(s);
                }
                Some('<') => return xml_err(self, "'<', hexadecimal value 0x3C, is an invalid attribute character"),
                Some('&') => s.push_str(&self.reference(0)?),
                Some(&ch) => {
                    s.push(if ch == '\n' || ch == '\t' { ' ' } else { ch });
                    self.i += 1;
                }
            }
        }
    }
    fn element(&mut self, scope: &[(String, String)], depth: usize) -> R<El> {
        if depth > 2000 {
            return xml_err(self, "Nesting too deep");
        }
        self.i += 1;
        let qname = self.name()?;
        let mut raw: Vec<(String, String)> = vec![];
        loop {
            let had_ws = self.c.get(self.i).is_some_and(|&ch| is_ws(ch));
            self.skip_ws();
            match self.c.get(self.i) {
                None => return xml_err(self, "Unexpected end of file while parsing Element"),
                Some('>') | Some('/') => break,
                Some(_) => {
                    if !had_ws {
                        return xml_err(self, "Expected white space between attributes");
                    }
                    let an = self.name()?;
                    self.skip_ws();
                    if self.c.get(self.i) != Some(&'=') {
                        let ch = self.c.get(self.i).copied().unwrap_or(' ');
                        return xml_err(self, &format!("'{ch}' is an unexpected token. The expected token is '='"));
                    }
                    self.i += 1;
                    self.skip_ws();
                    let av = self.attr_value()?;
                    if raw.iter().any(|(k, _)| *k == an) {
                        return xml_err(self, &format!("'{an}' is a duplicate attribute name"));
                    }
                    raw.push((an, av));
                }
            }
        }
        // namespace scope for this element
        let mut sc: Vec<(String, String)> = scope.to_vec();
        for (k, v) in &raw {
            if k == "xmlns" {
                sc.push((String::new(), v.clone()));
            } else if let Some(pfx) = k.strip_prefix("xmlns:") {
                sc.push((pfx.to_string(), v.clone()));
            }
        }
        let lookup = |pfx: &str, sc: &[(String, String)]| sc.iter().rev().find(|(k, _)| k == pfx).map(|x| x.1.clone());
        let (prefix, local) = match qname.split_once(':') {
            Some((a, b)) => (a.to_string(), b.to_string()),
            None => (String::new(), qname.clone()),
        };
        let ns = if prefix.is_empty() {
            lookup("", &sc).unwrap_or_default()
        } else {
            match lookup(&prefix, &sc) {
                Some(u) => u,
                None => return xml_err(self, &format!("'{prefix}' is an undeclared prefix")),
            }
        };
        let mut attrs = vec![];
        for (k, v) in &raw {
            if k == "xmlns" || k.starts_with("xmlns:") {
                continue;
            }
            match k.split_once(':') {
                Some((pf, lc)) => match lookup(pf, &sc) {
                    Some(u) => attrs.push(At { local: lc.to_string(), ns: u, val: v.clone() }),
                    None => return xml_err(self, &format!("'{pf}' is an undeclared prefix")),
                },
                None => attrs.push(At { local: k.clone(), ns: String::new(), val: v.clone() }),
            }
        }
        let mut el = El { prefix, local, ns, attrs, raw, kids: vec![], empty: false };
        if self.c.get(self.i) == Some(&'/') {
            self.i += 1;
            if self.c.get(self.i) != Some(&'>') {
                return xml_err(self, "Expected '>' after '/'");
            }
            self.i += 1;
            el.empty = true;
            return Ok(el);
        }
        self.i += 1; // '>'
        let mut text = String::new();
        let flush = |text: &mut String, el: &mut El| {
            if !text.is_empty() {
                el.kids.push(Kid::Text(std::mem::take(text)));
            }
        };
        loop {
            match self.c.get(self.i) {
                None => return xml_err(self, "Unexpected end of file while parsing Element"),
                Some('<') => {
                    if self.starts("</") {
                        flush(&mut text, &mut el);
                        self.i += 2;
                        let en = self.name()?;
                        self.skip_ws();
                        if en != qname {
                            return xml_err(self, &format!("The start tag '{qname}' does not match the end tag of '{en}'"));
                        }
                        if self.c.get(self.i) != Some(&'>') {
                            return xml_err(self, "Expected '>'");
                        }
                        self.i += 1;
                        return Ok(el);
                    } else if self.starts("<!--") {
                        self.comment()?;
                    } else if self.starts("<![CDATA[") {
                        flush(&mut text, &mut el);
                        self.i += 9;
                        let Some(end) = self.find("]]>") else { return xml_err(self, "Unexpected end of file while parsing CDATA") };
                        el.kids.push(Kid::CData(self.c[self.i..end].iter().collect()));
                        self.i = end + 3;
                    } else if self.starts("<?") {
                        self.pi()?;
                    } else {
                        flush(&mut text, &mut el);
                        let child = self.element(&sc, depth + 1)?;
                        el.kids.push(Kid::El(child));
                    }
                }
                Some('&') => text.push_str(&self.reference(0)?),
                Some(']') if self.starts("]]>") => return xml_err(self, "']]>' is not allowed in character data"),
                Some(&ch) => {
                    text.push(ch);
                    self.i += 1;
                }
            }
        }
    }
}

// ---------------------------------------------------------------- Xml.Document

fn esc_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn esc_attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

fn markup(k: &Kid, out: &mut String) {
    match k {
        Kid::Text(t) => out.push_str(&esc_text(t)),
        Kid::CData(t) => {
            out.push_str("<![CDATA[");
            out.push_str(t);
            out.push_str("]]>");
        }
        Kid::El(e) => {
            let q = if e.prefix.is_empty() { e.local.clone() } else { format!("{}:{}", e.prefix, e.local) };
            out.push('<');
            out.push_str(&q);
            for (k, v) in &e.raw {
                out.push_str(&format!(" {k}=\"{}\"", esc_attr(v)));
            }
            if e.kids.is_empty() {
                out.push_str(" />");
            } else {
                out.push('>');
                for c in &e.kids {
                    markup(c, out);
                }
                out.push_str(&format!("</{q}>"));
            }
        }
    }
}

fn typed(cols: &[&str], tys: Vec<ty::Ty>, rows: Vec<Vec<Value>>) -> Value {
    let mut t = Table::new(cols.iter().map(|c| c.to_string()).collect(), rows);
    t.types = tys;
    Value::Table(Rc::new(t))
}

fn txt() -> ty::Ty {
    ty::prim("text").unwrap()
}

fn attr_table(e: &El) -> Value {
    let rows = e.attrs.iter().filter(|a| a.ns != XML_NS).map(|a| vec![Value::text(a.local.clone()), Value::text(a.ns.clone()), Value::text(a.val.clone())]).collect();
    typed(&["Name", "Namespace", "Value"], vec![txt(), txt(), txt()], rows)
}

fn doc_value(e: &El) -> Value {
    let els: Vec<&El> = e.kids.iter().filter_map(|k| if let Kid::El(c) = k { Some(c) } else { None }).collect();
    let blank = |k: &Kid| match k {
        Kid::Text(t) => t.chars().all(is_ws),
        Kid::CData(_) => false,
        Kid::El(_) => true,
    };
    let only_blank = e.kids.iter().all(blank);
    if only_blank {
        return doc_table(&els);
    }
    // measured: the first CDATA section wins when only elements or whitespace precede it; text before it keeps the raw markup
    if let Some(p) = e.kids.iter().position(|k| matches!(k, Kid::CData(_))) {
        if e.kids[..p].iter().all(blank) {
            if let Kid::CData(t) = &e.kids[p] {
                return Value::text(t.clone());
            }
        }
    }
    let mut s = String::new();
    for k in &e.kids {
        markup(k, &mut s);
    }
    Value::text(s)
}

fn doc_table(els: &[&El]) -> Value {
    let rows = els.iter().map(|e| vec![Value::text(e.local.clone()), Value::text(e.ns.clone()), doc_value(e), attr_table(e)]).collect();
    typed(&["Name", "Namespace", "Value", "Attributes"], vec![txt(), txt(), ty::any(), ty::prim("table").unwrap()], rows)
}

// ---------------------------------------------------------------- Xml.Tables

#[derive(Clone, PartialEq, Debug)]
enum Key {
    Text,
    Attr(String),
    Child(String),
}

enum Cell {
    Text(String),
    Group(Vec<V>),
}

/// One element instance reduced to its slots, in the order the engine lays out columns:
/// child groups (or the text), then attributes.
struct V {
    cells: Vec<(Key, Cell)>,
    /// no children, no text and no attributes (`<x></x>`, `<x> </x>`)
    blank: bool,
}

/// Column name used for children / attributes that are in another namespace than their parent (the empty namespace is `Namespace:`).
fn ns_key(ns: &str) -> String {
    if ns.is_empty() {
        "Namespace:".to_string()
    } else {
        ns.to_string()
    }
}

fn build_v(e: &El, root: bool, parent_attrs: bool) -> V {
    let mut cells: Vec<(Key, Cell)> = vec![];
    let mut has_kids = false;
    let has_attrs = !e.raw.is_empty();
    for k in &e.kids {
        if let Kid::El(c) = k {
            has_kids = true;
            let key = if c.ns == e.ns { c.local.clone() } else { ns_key(&c.ns) };
            let v = build_v(c, false, has_attrs);
            let pos = cells.iter().position(|(kk, _)| *kk == Key::Child(key.clone()));
            let target = match pos {
                Some(p) => p,
                None => {
                    cells.push((Key::Child(key.clone()), Cell::Group(vec![])));
                    cells.len() - 1
                }
            };
            if let Cell::Group(g) = &mut cells[target].1 {
                if c.ns == e.ns {
                    g.push(v);
                } else {
                    // namespace pseudo-element: a single synthetic instance holding every child of that namespace
                    if g.is_empty() {
                        g.push(V { cells: vec![], blank: false });
                    }
                    push_child(&mut g[0], c.local.clone(), v);
                }
            }
        }
    }
    let mut blank = false;
    if !has_kids {
        let raw: String = e.kids.iter().map(|k| match k { Kid::Text(t) | Kid::CData(t) => t.as_str(), Kid::El(_) => "" }).collect();
        if raw.chars().any(|c| !is_ws(c)) || (e.empty && !has_attrs && !root && !parent_attrs) {
            cells.push((Key::Text, Cell::Text(raw)));
        } else {
            blank = !has_attrs;
        }
    }
    for a in &e.attrs {
        if a.ns.is_empty() {
            cells.push((Key::Attr(a.local.clone()), Cell::Text(a.val.clone())));
        } else {
            let key = ns_key(&a.ns);
            let pos = cells.iter().position(|(kk, _)| *kk == Key::Child(key.clone()));
            let target = match pos {
                Some(p) => p,
                None => {
                    cells.push((Key::Child(key), Cell::Group(vec![V { cells: vec![], blank: false }])));
                    cells.len() - 1
                }
            };
            if let Cell::Group(g) = &mut cells[target].1 {
                g[0].cells.push((Key::Attr(a.local.clone()), Cell::Text(a.val.clone())));
            }
        }
    }
    V { cells, blank }
}

fn push_child(parent: &mut V, name: String, v: V) {
    let key = Key::Child(name);
    if let Some((_, Cell::Group(g))) = parent.cells.iter_mut().find(|(k, _)| *k == key) {
        g.push(v);
    } else {
        parent.cells.push((key, Cell::Group(vec![v])));
    }
}

/// Facts the engine decides over the children (same name) of one group of sibling instances: does it repeat, is it a plain text leaf.
/// They are not inherited by the groups below: every nested table works them out again from its own rows.
struct Flag {
    key: Key,
    repeated: bool,
    simple: bool,
}

fn is_simple(v: &V) -> bool {
    v.cells.len() == 1 && v.cells[0].0 == Key::Text
}

fn flags(vs: &[&V]) -> Vec<Flag> {
    let mut out: Vec<Flag> = vec![];
    for v in vs {
        for (k, cell) in &v.cells {
            if let Key::Child(_) = k {
                let rep = matches!(cell, Cell::Group(g) if g.len() > 1);
                match out.iter_mut().find(|f| f.key == *k) {
                    Some(f) => f.repeated |= rep,
                    None => out.push(Flag { key: k.clone(), repeated: rep, simple: true }),
                }
            }
        }
    }
    for f in out.iter_mut() {
        let mut inst: Vec<&V> = vec![];
        for v in vs {
            if let Some((_, Cell::Group(g))) = v.cells.iter().find(|(k, _)| *k == f.key) {
                inst.extend(g.iter());
            }
        }
        f.simple = inst.iter().all(|v| is_simple(v));
    }
    out
}

fn as_table_cell(f: &Flag) -> bool {
    f.repeated || !f.simple
}

/// Table of one group of sibling instances; the columns are the union of their slots in first-seen order.
fn group_table(group: &[&V]) -> Value {
    let fl = flags(group);
    let mut keys: Vec<Key> = vec![];
    for v in group {
        for (k, _) in &v.cells {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    let s_text = group.iter().any(|v| matches!(v.cells.iter().find(|(k, _)| *k == Key::Text), Some((_, Cell::Text(t))) if t.is_empty()));
    let rows: Vec<Vec<Value>> = group
        .iter()
        .map(|v| {
            keys.iter()
                .map(|k| match v.cells.iter().find(|(kk, _)| kk == k) {
                    None => {
                        if *k == Key::Text && v.blank && s_text {
                            Value::text("")
                        } else {
                            Value::Null
                        }
                    }
                    Some((_, Cell::Text(t))) => Value::text(t.clone()),
                    Some((_, Cell::Group(g))) => {
                        let f = fl.iter().find(|f| f.key == *k).unwrap();
                        let refs: Vec<&V> = g.iter().collect();
                        if as_table_cell(f) {
                            group_table(&refs)
                        } else {
                            match g[0].cells.iter().find(|(kk, _)| *kk == Key::Text) {
                                Some((_, Cell::Text(t))) => Value::text(t.clone()),
                                _ => Value::Null,
                            }
                        }
                    }
                })
                .collect()
        })
        .collect();
    let cols: Vec<String> = keys
        .iter()
        .map(|k| match k {
            Key::Text => "Element:Text".to_string(),
            Key::Attr(a) => format!("Attribute:{a}"),
            Key::Child(c) => c.clone(),
        })
        .collect();
    let tys: Vec<ty::Ty> = keys
        .iter()
        .enumerate()
        .map(|(j, k)| {
            let is_tab = matches!(k, Key::Child(_)) && fl.iter().find(|f| f.key == *k).is_some_and(as_table_cell);
            let base = if is_tab { ty::prim("table").unwrap() } else { txt() };
            if rows.iter().any(|r| matches!(r[j], Value::Null)) {
                ty::nullable(base)
            } else {
                base
            }
        })
        .collect();
    let mut t = Table::new(cols, rows);
    t.types = tys;
    Value::Table(Rc::new(t))
}

/// A one-row table whose cells are all tables becomes a navigation table, recursively.
fn nav(t: Value) -> Value {
    let Value::Table(tb) = &t else { return t };
    if tb.rows.len() == 1 && tb.rows[0].iter().all(|c| matches!(c, Value::Table(_))) {
        let rows = tb.cols.iter().zip(tb.rows[0].iter()).map(|(n, c)| vec![Value::text(n.clone()), nav(c.clone())]).collect();
        return typed(&["Name", "Table"], vec![txt(), ty::prim("table").unwrap()], rows);
    }
    t
}

fn tables_of(root: &El) -> Value {
    let v = build_v(root, true, false);
    nav(group_table(&[&v]))
}
