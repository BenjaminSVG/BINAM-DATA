//! Lexer and parser for the Power Query M language (written from the public language specification).

use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Num(f64),
    Str(String),
    Id(String),
    Kw(&'static str),
    Sym(&'static str),
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Id(String),
    /// `@name`
    Incl(String),
    Implicit,
    List(Vec<Expr>),
    Range(Box<Expr>, Box<Expr>),
    Record(Vec<(String, Expr)>),
    Let(Vec<(String, Expr)>, Box<Expr>),
    Fn(Rc<FnDef>),
    Call(Box<Expr>, Vec<Expr>),
    Field(Box<Expr>, String, bool),
    Index(Box<Expr>, Box<Expr>, bool),
    ImplicitField(String, bool),
    Un(&'static str, Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Try(Box<Expr>, Option<Box<Expr>>),
    Error(Box<Expr>),
    Type(TyX),
    Is(Box<Expr>, TyX),
    As(Box<Expr>, TyX),
    Meta(Box<Expr>, Box<Expr>),
}

/// A type as written in M source; turned into a `Ty` when evaluated.
#[derive(Debug, Clone, PartialEq)]
pub enum TyX {
    Name(String),
    Nullable(Box<TyX>),
    List(Box<TyX>),
    Rec(Vec<(String, TyX, bool)>, bool),
    Table(Vec<(String, TyX, bool)>),
    TableOf(Box<TyX>),
    Func(Vec<(String, TyX, bool)>, Option<Box<TyX>>),
    Expr(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDef {
    pub params: Vec<(String, bool)>, // (name, optional)
    pub ptys: Vec<Option<TyX>>,
    pub ret: Option<TyX>,
    pub body: Expr,
}

const KEYWORDS: &[&str] = &["and", "as", "each", "else", "error", "false", "if", "in", "is", "let", "meta", "not", "null", "or", "otherwise", "section", "shared", "then", "true", "try", "type"];

pub fn lex(src: &str) -> Result<Vec<Tok>, String> {
    lex_positions(src, None)
}

fn lex_positions(src: &str, mut positions: Option<&mut Vec<usize>>) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = src.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < c.len() {
        let start = i;
        let tokens = out.len();
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if ch == '"' {
            let mut s = String::new();
            i += 1;
            loop {
                match c.get(i) {
                    None => return Err("unterminated text literal".into()),
                    Some('"') if c.get(i + 1) == Some(&'"') => {
                        s.push('"');
                        i += 2;
                    }
                    Some('"') => {
                        i += 1;
                        break;
                    }
                    Some('#') if c.get(i + 1) == Some(&'(') => {
                        // escape sequence #(...)
                        let end = c[i..].iter().position(|&x| x == ')').ok_or("bad escape")? + i;
                        for part in c[i + 2..end].iter().collect::<String>().split(',') {
                            match part.trim() {
                                "lf" => s.push('\n'),
                                "cr" => s.push('\r'),
                                "tab" => s.push('\t'),
                                "#" => s.push('#'),
                                h if h.len() == 4 || h.len() == 8 => s.push(u32::from_str_radix(h, 16).ok().and_then(char::from_u32).ok_or("bad escape")?),
                                _ => return Err("bad escape".into()),
                            }
                        }
                        i = end + 1;
                    }
                    Some(&x) => {
                        s.push(x);
                        i += 1;
                    }
                }
            }
            out.push(Tok::Str(s));
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            if ch == '0' && matches!(c.get(i + 1), Some('x' | 'X')) {
                i += 2;
                while i < c.len() && c[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let h: String = c[st + 2..i].iter().collect();
                out.push(Tok::Num(u64::from_str_radix(&h, 16).map_err(|e| e.to_string())? as f64));
                continue;
            }
            while i < c.len() && c[i].is_ascii_digit() {
                i += 1;
            }
            if c.get(i) == Some(&'.') && c.get(i + 1).is_some_and(|d| d.is_ascii_digit()) {
                i += 1;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if matches!(c.get(i), Some('e' | 'E')) {
                let mut j = i + 1;
                if matches!(c.get(j), Some('+' | '-')) {
                    j += 1;
                }
                if c.get(j).is_some_and(|d| d.is_ascii_digit()) {
                    while j < c.len() && c[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            out.push(Tok::Num(c[st..i].iter().collect::<String>().parse().map_err(|_| "bad number")?));
        } else if ch == '#' && c.get(i + 1) == Some(&'"') {
            let mut s = String::new();
            i += 2;
            while i < c.len() {
                if c[i] == '"' {
                    if c.get(i + 1) == Some(&'"') {
                        s.push('"');
                        i += 2;
                        continue;
                    }
                    break;
                }
                if c[i] == '#' && c.get(i + 1) == Some(&'(') {
                    if let Some(end) = c[i..].iter().position(|&x| x == ')').map(|p| p + i) {
                        let mut ok = true;
                        let mut tmp = String::new();
                        for part in c[i + 2..end].iter().collect::<String>().split(',') {
                            match part.trim() {
                                "lf" => tmp.push('\n'),
                                "cr" => tmp.push('\r'),
                                "tab" => tmp.push('\t'),
                                "#" => tmp.push('#'),
                                h if h.len() == 4 || h.len() == 8 => match u32::from_str_radix(h, 16).ok().and_then(char::from_u32) {
                                    Some(ch) => tmp.push(ch),
                                    None => ok = false,
                                },
                                _ => ok = false,
                            }
                        }
                        if ok {
                            s.push_str(&tmp);
                            i = end + 1;
                            continue;
                        }
                    }
                }
                s.push(c[i]);
                i += 1;
            }
            i += 1;
            out.push(Tok::Id(s));
        } else if ch.is_alphabetic() || ch == '_' || ch == '#' {
            let st = i;
            i += 1;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || (c[i] == '.' && c.get(i + 1).is_some_and(|n| n.is_alphabetic() || *n == '_'))) {
                i += 1;
            }
            let w: String = c[st..i].iter().collect();
            match KEYWORDS.iter().find(|k| **k == w) {
                Some(k) => out.push(Tok::Kw(k)),
                None => out.push(Tok::Id(w)),
            }
        } else {
            const SYMS: &[&str] = &["=>", "<>", "<=", ">=", "..", "??", "...", "(", ")", "[", "]", "{", "}", ",", ";", "=", "<", ">", "+", "-", "*", "/", "&", "@", "!", "?"];
            let rest: String = c[i..(i + 3).min(c.len())].iter().collect();
            let s = SYMS.iter().filter(|s| rest.starts_with(**s)).max_by_key(|s| s.len()).ok_or_else(|| format!("unexpected character '{ch}'"))?;
            out.push(Tok::Sym(s));
            i += s.len();
        }
        if out.len() != tokens {
            if let Some(positions) = positions.as_deref_mut() { positions.push(start); }
        }
    }
    if let Some(positions) = positions { positions.push(c.len()); }
    out.push(Tok::Eof);
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
    depth: usize,
}

/// Deepest nesting of expressions the parser accepts (a hostile query must not overflow the stack of the evaluator).
const MAX_DEPTH: usize = 150;
/// Longest chain of one binary operator (`a & b & c ...`): the tree is as deep as the chain is long.
const MAX_CHAIN: usize = 5000;

type R<T> = Result<T, String>;

pub fn parse(src: &str) -> R<Expr> {
    let mut p = P { t: lex(src)?, i: 0, depth: 0 };
    let e = p.expr()?;
    if p.peek() != &Tok::Eof {
        return Err(format!("unexpected token {:?}", p.peek()));
    }
    Ok(e)
}

/// Source positions for a top-level let. Expressions keep their original spelling and comments.
pub struct LetLayout {
    pub names: Vec<String>,
    pub last_comma: Option<usize>,
    pub in_start: usize,
    pub result_start: usize,
    pub result_id: Option<String>,
}

pub fn let_layout(src: &str) -> R<Option<LetLayout>> {
    let mut offsets = Vec::new();
    let mut p = P { t: lex_positions(src, Some(&mut offsets))?, i: 0, depth: 1 };
    if !p.kw("let") {
        return Ok(None);
    }
    let (bindings, last_comma, in_token) = p.let_bindings()?;
    let result_start = p.i;
    let result = p.expr()?;
    if p.peek() != &Tok::Eof {
        return Err(format!("unexpected token {:?}", p.peek()));
    }
    let byte = |token: usize| src.char_indices().nth(offsets[token]).map_or(src.len(), |(i, _)| i);
    Ok(Some(LetLayout {
        names: bindings.into_iter().map(|(name, _)| name).collect(),
        last_comma: last_comma.map(byte),
        in_start: byte(in_token),
        result_start: byte(result_start),
        result_id: if let Expr::Id(name) = result { Some(name) } else { None },
    }))
}

impl P {
    fn peek(&self) -> &Tok {
        &self.t[self.i]
    }
    fn next(&mut self) -> Tok {
        let t = self.t[self.i].clone();
        if self.i + 1 < self.t.len() {
            self.i += 1;
        }
        t
    }
    fn sym(&mut self, s: &str) -> bool {
        if matches!(self.peek(), Tok::Sym(x) if *x == s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn kw(&mut self, s: &str) -> bool {
        if matches!(self.peek(), Tok::Kw(x) if *x == s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> R<()> {
        if self.sym(s) {
            Ok(())
        } else {
            Err(format!("expected '{s}', found {:?}", self.peek()))
        }
    }
    fn needkw(&mut self, s: &str) -> R<()> {
        if self.kw(s) {
            Ok(())
        } else {
            Err(format!("expected '{s}', found {:?}", self.peek()))
        }
    }

    fn expr(&mut self) -> R<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("the expression is nested too deeply".into());
        }
        let r = self.expr_inner();
        self.depth -= 1;
        r
    }

    fn let_bindings(&mut self) -> R<(Vec<(String, Expr)>, Option<usize>, usize)> {
        let mut bindings = Vec::new();
        let mut last_comma = None;
        loop {
            let name = self.name()?;
            self.need("=")?;
            bindings.push((name, self.expr()?));
            let token = self.i;
            if !self.sym(",") {
                self.needkw("in")?;
                return Ok((bindings, last_comma, token));
            }
            last_comma = Some(token);
        }
    }

    fn expr_inner(&mut self) -> R<Expr> {
        if self.kw("each") {
            let body = self.expr()?;
            return Ok(Expr::Fn(Rc::new(FnDef { params: vec![("_".into(), false)], ptys: vec![None], ret: None, body })));
        }
        if self.kw("let") {
            let (b, _, _) = self.let_bindings()?;
            return Ok(Expr::Let(b, Box::new(self.expr()?)));
        }
        if self.kw("if") {
            let c = self.expr()?;
            self.needkw("then")?;
            let a = self.expr()?;
            self.needkw("else")?;
            return Ok(Expr::If(Box::new(c), Box::new(a), Box::new(self.expr()?)));
        }
        if self.kw("try") {
            let e = self.expr()?;
            let o = if self.kw("otherwise") { Some(Box::new(self.expr()?)) } else { None };
            return Ok(Expr::Try(Box::new(e), o));
        }
        if self.kw("error") {
            return Ok(Expr::Error(Box::new(self.expr()?)));
        }
        if let Some(f) = self.try_fn()? {
            return Ok(f);
        }
        self.bin(0)
    }

    /// `(a, b as number, optional c) [as type] => body`
    fn try_fn(&mut self) -> R<Option<Expr>> {
        if !matches!(self.peek(), Tok::Sym("(")) {
            return Ok(None);
        }
        let save = self.i;
        self.i += 1;
        let mut params = vec![];
        let mut ptys = vec![];
        if !self.sym(")") {
            loop {
                let opt = matches!(self.peek(), Tok::Id(s) if s == "optional");
                if opt {
                    self.i += 1;
                }
                match self.next() {
                    Tok::Id(n) => {
                        ptys.push(if self.kw("as") { Some(self.ty()?) } else { None });
                        params.push((n, opt));
                    }
                    _ => {
                        self.i = save;
                        return Ok(None);
                    }
                }
                if self.sym(",") {
                    continue;
                }
                if self.sym(")") {
                    break;
                }
                self.i = save;
                return Ok(None);
            }
        }
        let ret = if self.kw("as") { Some(self.ty()?) } else { None };
        if !self.sym("=>") {
            self.i = save;
            return Ok(None);
        }
        let body = self.expr()?;
        Ok(Some(Expr::Fn(Rc::new(FnDef { params, ptys, ret, body }))))
    }

    fn name(&mut self) -> R<String> {
        match self.next() {
            Tok::Id(n) => Ok(n),
            t => Err(format!("expected a name, found {t:?}")),
        }
    }

    /// A type: `nullable T`, `{T}`, `[fields]`, `table [..]`, `function (..) as T`, a name, or a parenthesized expression.
    fn ty(&mut self) -> R<TyX> {
        if matches!(self.peek(), Tok::Id(n) if n == "nullable") {
            self.i += 1;
            return Ok(TyX::Nullable(Box::new(self.ty()?)));
        }
        match self.next() {
            Tok::Id(n) if n == "table" && matches!(self.peek(), Tok::Sym("[")) => Ok(TyX::Table(self.fields()?.0)),
            Tok::Id(n) if n == "table" && matches!(self.peek(), Tok::Id(x) if x != "nullable" && x != "as" && x != "meta") => Ok(TyX::TableOf(Box::new(self.ty()?))),
            Tok::Id(n) if n == "table" && matches!(self.peek(), Tok::Sym("(")) => Ok(TyX::TableOf(Box::new(self.ty()?))),
            Tok::Id(n) if n == "function" && matches!(self.peek(), Tok::Sym("(")) => {
                self.i += 1;
                let mut ps = vec![];
                if !self.sym(")") {
                    loop {
                        let opt = matches!(self.peek(), Tok::Id(s) if s == "optional");
                        if opt {
                            self.i += 1;
                        }
                        let name = self.name()?;
                        let t = if self.kw("as") { self.ty()? } else { TyX::Name("any".into()) };
                        ps.push((name, t, opt));
                        if self.sym(",") {
                            continue;
                        }
                        self.need(")")?;
                        break;
                    }
                }
                let ret = if self.kw("as") { Some(Box::new(self.ty()?)) } else { None };
                Ok(TyX::Func(ps, ret))
            }
            Tok::Id(n) => Ok(TyX::Name(n)),
            Tok::Kw("null") => Ok(TyX::Name("null".into())),
            Tok::Kw("type") => Ok(TyX::Name("type".into())),
            Tok::Sym("{") => {
                let t = self.ty()?;
                self.need("}")?;
                Ok(TyX::List(Box::new(t)))
            }
            Tok::Sym("[") => {
                self.i -= 1;
                let (f, open) = self.fields()?;
                Ok(TyX::Rec(f, open))
            }
            Tok::Sym("(") => {
                let e = self.expr()?;
                self.need(")")?;
                Ok(TyX::Expr(Box::new(e)))
            }
            t => Err(format!("expected a type, found {t:?}")),
        }
    }

    /// `[a = type, optional b = type, ...]`
    fn fields(&mut self) -> R<(Vec<(String, TyX, bool)>, bool)> {
        self.need("[")?;
        let (mut out, mut open) = (vec![], false);
        if self.sym("]") {
            return Ok((out, open));
        }
        loop {
            if self.sym("...") {
                open = true;
            } else {
                let opt = matches!(self.peek(), Tok::Id(s) if s == "optional") && !matches!(self.t.get(self.i + 1), Some(Tok::Sym("=" | "," | "]")));
                if opt {
                    self.i += 1;
                }
                let n = self.field_name()?;
                let t = if self.sym("=") { self.ty()? } else { TyX::Name("any".into()) };
                out.push((n, t, opt));
            }
            if self.sym(",") {
                continue;
            }
            self.need("]")?;
            return Ok((out, open));
        }
    }

    fn bin(&mut self, level: usize) -> R<Expr> {
        // lowest to highest: ??, or, and, is/as, equality, relational, additive, multiplicative, meta
        const LV: &[&[&str]] = &[&["??"], &["or"], &["and"], &[], &["=", "<>"], &["<", ">", "<=", ">="], &["+", "-", "&"], &["*", "/"], &["meta"]];
        const TYPE_PRECEDENCE: usize = 3;
        let mut l = self.unary()?;
        let mut chains = [0; LV.len()];
        let mut max_precedence = LV.len() - 1;
        loop {
            let op = match self.peek() {
                Tok::Sym(s) | Tok::Kw(s) => *s,
                _ => return Ok(l),
            };
            let precedence = if matches!(op, "is" | "as") {
                TYPE_PRECEDENCE
            } else if let Some(precedence) = LV.iter().position(|ops| ops.contains(&op)) {
                precedence
            } else {
                return Ok(l);
            };
            if precedence < level {
                return Ok(l);
            }
            if precedence > max_precedence {
                return Err(format!("unexpected operator {op} after a type"));
            }
            chains[precedence] += 1;
            if chains[precedence] > MAX_CHAIN {
                return Err("the expression has too many chained operators".into());
            }
            self.i += 1;
            // A type operand ends at its own precedence. A tighter operator needs parentheses.
            max_precedence = if precedence == TYPE_PRECEDENCE { TYPE_PRECEDENCE } else { LV.len() - 1 };
            l = match op {
                "is" => Expr::Is(Box::new(l), self.ty()?),
                "as" => Expr::As(Box::new(l), self.ty()?),
                "meta" => Expr::Meta(Box::new(l), Box::new(self.bin(precedence + 1)?)),
                _ => Expr::Bin(op, Box::new(l), Box::new(self.bin(precedence + 1)?)),
            };
        }
    }

    fn unary(&mut self) -> R<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("the expression is nested too deeply".into());
        }
        let r = self.unary_inner();
        self.depth -= 1;
        r
    }

    fn unary_inner(&mut self) -> R<Expr> {
        if self.sym("-") {
            return Ok(Expr::Un("-", Box::new(self.unary()?)));
        }
        if self.sym("+") {
            return Ok(Expr::Un("+", Box::new(self.unary()?)));
        }
        if self.kw("not") {
            return Ok(Expr::Un("not", Box::new(self.unary()?)));
        }
        if self.kw("type") {
            return Ok(Expr::Type(self.ty()?));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> R<Expr> {
        let mut e = self.primary()?;
        loop {
            if self.sym("(") {
                let mut a = vec![];
                if !self.sym(")") {
                    loop {
                        a.push(self.expr()?);
                        if self.sym(",") {
                            continue;
                        }
                        self.need(")")?;
                        break;
                    }
                }
                e = Expr::Call(Box::new(e), a);
            } else if self.sym("{") {
                let i = self.expr()?;
                self.need("}")?;
                let opt = self.sym("?");
                e = Expr::Index(Box::new(e), Box::new(i), opt);
            } else if matches!(self.peek(), Tok::Sym("[")) {
                self.i += 1;
                let n = self.field_name()?;
                self.need("]")?;
                let opt = self.sym("?");
                e = Expr::Field(Box::new(e), n, opt);
            } else {
                return Ok(e);
            }
        }
    }

    fn field_name(&mut self) -> R<String> {
        // field names may contain spaces: join consecutive id/keyword tokens
        let mut parts = vec![];
        loop {
            match self.peek().clone() {
                Tok::Id(n) => parts.push(n),
                Tok::Kw(k) => parts.push(k.to_string()),
                Tok::Num(n) => parts.push(n.to_string()),
                _ => break,
            }
            self.i += 1;
        }
        if parts.is_empty() {
            return Err(format!("expected a field name, found {:?}", self.peek()));
        }
        Ok(parts.join(" "))
    }

    fn primary(&mut self) -> R<Expr> {
        match self.next() {
            Tok::Num(n) => Ok(Expr::Num(n)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Kw("null") => Ok(Expr::Null),
            Tok::Kw("true") => Ok(Expr::Bool(true)),
            Tok::Kw("false") => Ok(Expr::Bool(false)),
            Tok::Sym("@") => Ok(Expr::Incl(self.name()?)),
            Tok::Sym("...") => Ok(Expr::Error(Box::new(Expr::Str("Not implemented".into())))),
            Tok::Id(n) if n == "_" => Ok(Expr::Implicit),
            Tok::Id(n) => Ok(Expr::Id(n)),
            Tok::Sym("(") => {
                let e = self.expr()?;
                self.need(")")?;
                Ok(e)
            }
            Tok::Sym("{") => {
                let mut v = vec![];
                if !self.sym("}") {
                    loop {
                        let a = self.expr()?;
                        if self.sym("..") {
                            v.push(Expr::Range(Box::new(a), Box::new(self.expr()?)));
                        } else {
                            v.push(a);
                        }
                        if self.sym(",") {
                            continue;
                        }
                        self.need("}")?;
                        break;
                    }
                }
                Ok(Expr::List(v))
            }
            Tok::Sym("[") => {
                // record literal, or implicit field access `[name]`
                let save = self.i;
                if self.sym("]") {
                    return Ok(Expr::Record(vec![]));
                }
                let n = self.field_name()?;
                if self.sym("]") {
                    let opt = self.sym("?");
                    return Ok(Expr::ImplicitField(n, opt));
                }
                self.i = save;
                let mut f = vec![];
                loop {
                    let n = self.field_name()?;
                    self.need("=")?;
                    f.push((n, self.expr()?));
                    if self.sym(",") {
                        continue;
                    }
                    self.need("]")?;
                    break;
                }
                Ok(Expr::Record(f))
            }
            t => Err(format!("unexpected token {t:?}")),
        }
    }
}
