//! Splitter.* and Combiner.* for text (semantics checked against the engine, including startAtEnd and QuoteStyle).

use crate::eval::apply;
use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "Splitter.SplitTextByLengths", "Splitter.SplitTextByRanges", "Splitter.SplitTextByPositions", "Splitter.SplitTextByRepeatedLengths", "Splitter.SplitTextByDelimiter", "Splitter.SplitTextByAnyDelimiter",
    "Splitter.SplitTextByEachDelimiter", "Splitter.SplitTextByWhitespace", "Splitter.SplitTextByCharacterTransition", "Combiner.CombineTextByDelimiter", "Combiner.CombineTextByEachDelimiter", "Combiner.CombineTextByPositions",
    "Combiner.CombineTextByRanges", "Combiner.CombineTextByLengths",
];

fn arg<'a>(a: &'a [Value], i: usize) -> R<&'a Value> {
    a.get(i).map(|v| v.strip()).ok_or_else(|| MError::new("Expression.Error", "Not enough arguments."))
}

fn func(name: &str, f: impl Fn(&[Value]) -> R<Value> + 'static) -> Value {
    Value::Func(Func::Builtin(name.to_string(), Rc::new(f)))
}

fn rev(s: &str) -> String {
    s.chars().rev().collect()
}

fn text_arg(x: &[Value]) -> R<Option<String>> {
    match x.first().map(|v| v.strip()) {
        Some(Value::Null) => Ok(None),
        Some(v) => Ok(Some(v.as_text()?.to_string())),
        None => err("Expression.Error", "Invalid number of arguments."),
    }
}

fn texts(v: Vec<String>) -> Value {
    Value::list(v.into_iter().map(Value::text).collect())
}

fn sub(c: &[char], from: usize, len: Option<usize>) -> String {
    let st = from.min(c.len());
    let en = len.map_or(c.len(), |l| (from + l).min(c.len()));
    c[st..en.max(st)].iter().collect()
}

/// Apply `f` to the text (or to its mirror when `from_end`), then mirror the pieces back.
fn mirrored(s: &str, from_end: bool, f: impl Fn(&str) -> R<Vec<String>>) -> R<Vec<String>> {
    if !from_end {
        return f(s);
    }
    let mut out: Vec<String> = f(&rev(s))?.iter().map(|p| rev(p)).collect();
    out.reverse();
    Ok(out)
}

fn nums(v: &Value) -> R<Vec<usize>> {
    v.as_list()?.iter().map(|x| x.as_num().map(|n| n.max(0.0) as usize)).collect()
}

fn csv_split(s: &str, delims: &[String], csv: bool, each: bool) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = vec![];
    let mut cur = String::new();
    let (mut i, mut inq, mut next_each) = (0, false, 0);
    let ds: Vec<Vec<char>> = delims.iter().map(|d| d.chars().collect()).collect();
    'outer: while i < chars.len() {
        let c = chars[i];
        if csv && c == '"' {
            if inq && chars.get(i + 1) == Some(&'"') {
                cur.push('"');
                i += 2;
                continue;
            }
            inq = !inq;
            i += 1;
            continue;
        }
        if !inq && (!each || next_each < ds.len()) {
            let cands: Vec<&Vec<char>> = if each { vec![&ds[next_each]] } else { let mut v: Vec<&Vec<char>> = ds.iter().collect(); v.sort_by_key(|d| std::cmp::Reverse(d.len())); v };
            for d in cands {
                if !d.is_empty() && chars[i..].starts_with(d) {
                    out.push(std::mem::take(&mut cur));
                    i += d.len();
                    next_each += 1;
                    continue 'outer;
                }
            }
        }
        cur.push(c);
        i += 1;
    }
    out.push(cur);
    out
}

fn csv_quote(s: &str, delim: &str) -> String {
    if s.contains('"') || s.contains('\n') || s.contains('\r') || (!delim.is_empty() && s.contains(delim)) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn text_items(v: &Value, csv: bool, delim: &str) -> R<Vec<String>> {
    v.as_list()?
        .iter()
        .map(|x| match x.strip() {
            Value::Null => Ok(String::new()),
            Value::Text(s) => Ok(if csv { csv_quote(s, delim) } else { s.clone() }),
            o => err("Expression.Error", format!("We cannot convert the value {} to type Text.", o.show())),
        })
        .collect()
}

/// Lay parts out on a canvas: part i goes to `pos[i]`; non-last parts are cut/padded to `width[i]` when given.
fn lay_out(parts: &[String], pos: &[usize], width: &[Option<usize>], template: &str) -> String {
    let mut canvas: Vec<char> = template.chars().collect();
    let n = parts.len().min(pos.len());
    for i in 0..n {
        let txt: Vec<char> = parts[i].chars().collect();
        let last = i + 1 >= pos.len();
        let w = if last { width[i].map(|w| w.min(txt.len())) } else { Some(width[i].unwrap_or(txt.len())) };
        let w = w.unwrap_or(txt.len());
        if canvas.len() < pos[i] + w {
            canvas.resize(pos[i] + w, ' ');
        }
        for k in 0..w {
            canvas[pos[i] + k] = txt.get(k).copied().unwrap_or(' ');
        }
    }
    canvas.into_iter().collect()
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    NAMES.contains(&name).then(|| run(name, a))
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    let nm = name.to_string();
    let from_end = |i: usize| matches!(a.get(i).map(|v| v.strip()), Some(Value::Bool(true)));
    let quote_csv = |i: usize| matches!(a.get(i).map(|v| v.strip()), Some(Value::Num(q)) if *q == 1.0);
    match name {
        "Splitter.SplitTextByLengths" | "Splitter.SplitTextByRepeatedLengths" | "Splitter.SplitTextByPositions" | "Splitter.SplitTextByRanges" => {
            let spec = arg(a, 0)?.clone();
            let fe = from_end(1);
            if name == "Splitter.SplitTextByPositions" {
                let p = nums(&spec)?;
                if p.windows(2).any(|w| w[1] < w[0]) {
                    return err("Expression.Error", "A position must be numeric and greater than or equal to the previous position.");
                }
            }
            Ok(func(name, move |x| {
                let Some(s) = text_arg(x)? else { return Ok(Value::list(vec![])) };
                let pieces = mirrored(&s, fe, |t| {
                    let c: Vec<char> = t.chars().collect();
                    Ok(match nm.as_str() {
                        "Splitter.SplitTextByLengths" => {
                            let mut st = 0;
                            nums(&spec)?.into_iter().map(|l| { let r = sub(&c, st, Some(l)); st += l; r }).collect()
                        }
                        "Splitter.SplitTextByRepeatedLengths" => {
                            let k = spec.as_num()?.max(0.0) as usize;
                            if k == 0 { vec![String::new()] } else { c.chunks(k).map(|ch| ch.iter().collect::<String>()).collect() }
                        }
                        "Splitter.SplitTextByPositions" => {
                            let p = nums(&spec)?;
                            (0..p.len()).map(|i| sub(&c, p[i], p.get(i + 1).map(|q| q - p[i]))).collect()
                        }
                        _ => spec
                            .as_list()?
                            .iter()
                            .map(|r| {
                                let r = r.as_list()?;
                                let off = r.first().ok_or_else(|| MError::new("Expression.Error", "Invalid range."))?.as_num()?.max(0.0) as usize;
                                let len = match r.get(1).map(|v| v.strip()) {
                                    Some(Value::Num(l)) => Some(*l as usize),
                                    _ => None,
                                };
                                Ok(sub(&c, off, len))
                            })
                            .collect::<R<Vec<_>>>()?,
                    })
                })?;
                Ok(texts(pieces))
            }))
        }
        "Splitter.SplitTextByDelimiter" | "Splitter.SplitTextByAnyDelimiter" | "Splitter.SplitTextByEachDelimiter" => {
            let ds: Vec<String> = match arg(a, 0)? {
                Value::Text(t) => vec![t.clone()],
                Value::List(l) => l.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?,
                _ => return err("Expression.Error", "Invalid delimiter."),
            };
            if ds.iter().any(|d| d.is_empty()) {
                return err("Expression.Error", "A delimiter must be text of at least one character in length.");
            }
            let (csv, fe) = (quote_csv(1), from_end(2));
            let each = name.ends_with("EachDelimiter");
            Ok(func(name, move |x| {
                let Some(s) = text_arg(x)? else { return Ok(Value::list(vec![])) };
                let ds2: Vec<String> = if fe { ds.iter().map(|d| rev(d)).collect() } else { ds.clone() };
                let pieces = mirrored(&s, fe, |t| Ok(csv_split(t, &ds2, csv, each)))?;
                Ok(texts(pieces))
            }))
        }
        "Splitter.SplitTextByWhitespace" => {
            let csv = quote_csv(0);
            Ok(func(name, move |x| {
                let Some(s) = text_arg(x)? else { return Ok(Value::list(vec![])) };
                let mut out = vec![];
                let mut cur = String::new();
                let (mut inq, mut ws) = (false, false);
                let mut it = s.chars().peekable();
                let mut started = false;
                while let Some(c) = it.next() {
                    if csv && c == '"' {
                        if inq && it.peek() == Some(&'"') {
                            cur.push('"');
                            it.next();
                        } else {
                            inq = !inq;
                        }
                        ws = false;
                        started = true;
                        continue;
                    }
                    if !inq && c.is_whitespace() {
                        if !ws {
                            out.push(std::mem::take(&mut cur));
                        }
                        ws = true;
                    } else {
                        ws = false;
                        cur.push(c);
                    }
                    started = true;
                }
                let _ = started;
                out.push(cur);
                Ok(texts(out))
            }))
        }
        "Splitter.SplitTextByCharacterTransition" => {
            let (b, af) = (arg(a, 0)?.clone(), arg(a, 1)?.clone());
            let pred = |v: &Value, c: char| -> R<bool> {
                match v.strip() {
                    Value::List(l) => Ok(l.iter().any(|x| matches!(x.strip(), Value::Text(t) if t.chars().next() == Some(c) && t.chars().count() == 1))),
                    f @ Value::Func(_) => apply(f, &[Value::text(c.to_string())])?.as_bool(),
                    o => err("Expression.Error", format!("We cannot convert the value {} to type Function.", o.show())),
                }
            };
            pred(&b, ' ')?;
            Ok(func(name, move |x| {
                let Some(s) = text_arg(x)? else { return Ok(Value::list(vec![])) };
                let c: Vec<char> = s.chars().collect();
                let mut out = vec![];
                let mut cur = String::new();
                for (i, ch) in c.iter().enumerate() {
                    if i > 0 && pred(&b, c[i - 1])? && pred(&af, *ch)? {
                        out.push(std::mem::take(&mut cur));
                    }
                    cur.push(*ch);
                }
                out.push(cur);
                Ok(texts(out))
            }))
        }
        "Combiner.CombineTextByDelimiter" => {
            let d = arg(a, 0)?.as_text()?.to_string();
            let csv = quote_csv(1);
            Ok(func(name, move |x| Ok(Value::text(text_items(x.first().ok_or_else(|| MError::new("Expression.Error", "Invalid number of arguments."))?, csv, &d)?.join(&d)))))
        }
        "Combiner.CombineTextByEachDelimiter" => {
            let ds: Vec<String> = arg(a, 0)?.as_list()?.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?;
            let csv = quote_csv(1);
            Ok(func(name, move |x| {
                let items = text_items(x.first().ok_or_else(|| MError::new("Expression.Error", "Invalid number of arguments."))?, csv, ds.first().map_or(",", |d| d.as_str()))?;
                let mut out = String::new();
                for (i, p) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(ds.get(i - 1).map_or("", |d| d.as_str()));
                    }
                    out.push_str(p);
                }
                Ok(Value::text(out))
            }))
        }
        "Combiner.CombineTextByLengths" | "Combiner.CombineTextByPositions" | "Combiner.CombineTextByRanges" => {
            let spec = arg(a, 0)?.clone();
            let template = match a.get(1).map(|v| v.strip()) {
                Some(Value::Text(t)) => t.clone(),
                _ => String::new(),
            };
            let (pos, width): (Vec<usize>, Vec<Option<usize>>) = match name {
                "Combiner.CombineTextByLengths" => {
                    let l = nums(&spec)?;
                    let mut at = 0;
                    let mut pos = vec![];
                    for x in &l {
                        pos.push(at);
                        at += x;
                    }
                    (pos, l.into_iter().map(Some).collect())
                }
                "Combiner.CombineTextByPositions" => {
                    let p = nums(&spec)?;
                    if p.windows(2).any(|w| w[1] < w[0]) {
                        return err("Expression.Error", "A position must be numeric and greater than or equal to the previous position.");
                    }
                    let w = (0..p.len()).map(|i| p.get(i + 1).map(|q| q - p[i])).collect();
                    (p, w)
                }
                _ => {
                    let mut pos = vec![];
                    let mut w = vec![];
                    for r in spec.as_list()?.iter() {
                        let r = r.as_list()?;
                        pos.push(r.first().ok_or_else(|| MError::new("Expression.Error", "Invalid range."))?.as_num()?.max(0.0) as usize);
                        w.push(match r.get(1).map(|v| v.strip()) {
                            Some(Value::Num(l)) => Some(*l as usize),
                            _ => None,
                        });
                    }
                    (pos, w)
                }
            };
            Ok(func(name, move |x| {
                let parts: Vec<String> = text_items(x.first().ok_or_else(|| MError::new("Expression.Error", "Invalid number of arguments."))?, false, "")?;
                Ok(Value::text(lay_out(&parts, &pos, &width, &template)))
            }))
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}
