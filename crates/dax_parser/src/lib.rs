//! DAX lexer + parser + printer. Grammar from public DAX documentation and observed corpus expressions.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(String),
    Str(String),
    Bool(bool),
    /// `[Name]` (column or measure, resolved later).
    Bracket(String),
    /// `Table[Col]` / `'Table'[Col]` with optional hierarchy level `.[Level]`.
    Column { table: String, col: String, level: Option<String> },
    /// Bare table name or variable reference; empty = omitted argument.
    Ident(String),
    Call { name: String, args: Vec<Expr> },
    Unary { op: String, e: Box<Expr> },
    Binary { op: String, l: Box<Expr>, r: Box<Expr> },
    /// `x IN {...}` / `x IN table`.
    In { l: Box<Expr>, r: Box<Expr> },
    Table(Vec<Expr>),
    /// Row constructor `(a, b, c)` inside a table constructor.
    Tuple(Vec<Expr>),
    Var { vars: Vec<(String, Expr)>, ret: Box<Expr> },
    /// Firma y cuerpo de una función DAX de usuario.
    Lambda { params: Vec<Parameter>, body: Box<Expr> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub hints: Vec<String>,
    pub default: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(String),
    Str(String),
    Id(String),
    Quoted(String),
    Bracket(String),
    Op(String),
}

#[derive(Debug)]
pub struct ParseError(pub String);
impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
type R<T> = Result<T, ParseError>;
fn err<T>(m: impl Into<String>) -> R<T> {
    Err(ParseError(m.into()))
}

/// Reads a delimited name starting after the opening char; doubled closing char is an escape.
fn delimited(c: &[char], i: &mut usize, close: char, what: &str) -> R<String> {
    let mut v = String::new();
    loop {
        match c.get(*i) {
            None => return err(format!("unterminated {what}")),
            Some(x) if *x == close && c.get(*i + 1) == Some(&close) => {
                v.push(close);
                *i += 2;
            }
            Some(x) if *x == close => {
                *i += 1;
                return Ok(v);
            }
            Some(x) => {
                v.push(*x);
                *i += 1;
            }
        }
    }
}

fn lex(s: &str) -> R<Vec<Tok>> {
    let c: Vec<char> = s.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() || ch == '\u{feff}' {
            i += 1;
        } else if (ch == '/' && c.get(i + 1) == Some(&'/')) || (ch == '-' && c.get(i + 1) == Some(&'-')) {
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
            i += 1;
            out.push(Tok::Str(delimited(&c, &mut i, '"', "string")?));
        } else if ch == '\'' {
            i += 1;
            out.push(Tok::Quoted(delimited(&c, &mut i, '\'', "table name")?));
        } else if ch == '[' {
            i += 1;
            out.push(Tok::Bracket(delimited(&c, &mut i, ']', "bracket name")?));
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
                let mut j = i + 1;
                if matches!(c.get(j), Some('+') | Some('-')) {
                    j += 1;
                }
                if c.get(j).is_some_and(|d| d.is_ascii_digit()) {
                    i = j;
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            out.push(Tok::Num(c[st..i].iter().collect()));
        } else if ch.is_alphabetic() || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
            // a trailing '.' belongs to the next token (hierarchy access), not the identifier
            while c[st..i].last() == Some(&'.') {
                i -= 1;
            }
            out.push(Tok::Id(c[st..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            if ["<>", "<=", ">=", "&&", "||", "==", "!=", "=>"].contains(&two.as_str()) {
                out.push(Tok::Op(two));
                i += 2;
            } else if "+-*/^&=<>!,(){}.:;".contains(ch) {
                out.push(Tok::Op(ch.to_string()));
                i += 1;
            } else {
                return err(format!("unexpected character {ch:?}"));
            }
        }
    }
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

fn is_kw(t: &Tok, k: &str) -> bool {
    matches!(t, Tok::Id(s) if s.eq_ignore_ascii_case(k))
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn peek_op(&self, o: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(x)) if x == o)
    }
    fn op(&mut self, o: &str) -> bool {
        let hit = self.peek_op(o);
        self.i += hit as usize;
        hit
    }
    fn kw(&mut self, k: &str) -> bool {
        let hit = self.peek().is_some_and(|t| is_kw(t, k));
        self.i += hit as usize;
        hit
    }

    fn expr(&mut self) -> R<Expr> {
        if self.peek().is_some_and(|t| is_kw(t, "VAR")) {
            let mut vars = vec![];
            while self.kw("VAR") {
                let name = match self.t.get(self.i) {
                    Some(Tok::Id(n)) => n.clone(),
                    _ => return err("VAR name expected"),
                };
                self.i += 1;
                if !self.op("=") {
                    return err("= expected after VAR name");
                }
                vars.push((name, self.or()?));
            }
            if !self.kw("RETURN") {
                return err("RETURN expected");
            }
            return Ok(Expr::Var { vars, ret: Box::new(self.expr()?) });
        }
        self.or()
    }
    fn bin(&mut self, ops: &[&str], next: fn(&mut P) -> R<Expr>) -> R<Expr> {
        let mut l = next(self)?;
        'outer: loop {
            for o in ops {
                if self.op(o) {
                    let r = next(self)?;
                    l = Expr::Binary { op: o.to_string(), l: Box::new(l), r: Box::new(r) };
                    continue 'outer;
                }
            }
            return Ok(l);
        }
    }
    fn or(&mut self) -> R<Expr> {
        self.bin(&["||"], P::and)
    }
    fn and(&mut self) -> R<Expr> {
        self.bin(&["&&"], P::cmp)
    }
    fn cmp(&mut self) -> R<Expr> {
        let mut l = self.concat()?;
        loop {
            if self.kw("IN") {
                let r = self.concat()?;
                l = Expr::In { l: Box::new(l), r: Box::new(r) };
                continue;
            }
            let hit = ["<>", "<=", ">=", "==", "!=", "=", "<", ">"].into_iter().find(|o| self.op(o));
            match hit {
                Some(o) => {
                    let r = self.concat()?;
                    // `==` (strict equality) is evaluated as `=`: same result except for BLANK/0 coercion
                    l = Expr::Binary { op: o.into(), l: Box::new(l), r: Box::new(r) };
                }
                None => return Ok(l),
            }
        }
    }
    fn concat(&mut self) -> R<Expr> {
        self.bin(&["&"], P::add)
    }
    fn add(&mut self) -> R<Expr> {
        self.bin(&["+", "-"], P::mul)
    }
    fn mul(&mut self) -> R<Expr> {
        self.bin(&["*", "/"], P::unary)
    }
    /// `^` is right-associative (2^3^2 = 512) and binds tighter than unary minus (-2^2 = -4); both verified against the engine.
    fn power(&mut self) -> R<Expr> {
        let base = self.atom()?;
        if self.op("^") {
            let exp = self.unary()?;
            return Ok(Expr::Binary { op: "^".into(), l: Box::new(base), r: Box::new(exp) });
        }
        Ok(base)
    }
    fn unary(&mut self) -> R<Expr> {
        for o in ["-", "+", "!"] {
            if self.op(o) {
                return Ok(Expr::Unary { op: o.into(), e: Box::new(self.unary()?) });
            }
        }
        if self.kw("NOT") {
            let start = self.i;
            let mut e = self.unary()?;
            // `NOT x IN {...}` and `NOT x = y` negate the whole comparison
            let compares = |t: &Tok| is_kw(t, "IN") || matches!(t, Tok::Op(o) if ["<>", "<=", ">=", "==", "!=", "=", "<", ">"].contains(&o.as_str()));
            if self.peek().is_some_and(compares) {
                self.i = start;
                e = self.cmp()?;
            }
            return Ok(Expr::Unary { op: "NOT".into(), e: Box::new(e) });
        }
        self.power()
    }
    fn level(&mut self) -> Option<String> {
        if self.peek_op(".") {
            if let Some(Tok::Bracket(b)) = self.t.get(self.i + 1) {
                let b = b.clone();
                self.i += 2;
                return Some(b);
            }
        }
        None
    }
    fn column(&mut self, table: String) -> Option<Expr> {
        if let Some(Tok::Bracket(b)) = self.t.get(self.i) {
            let col = b.clone();
            self.i += 1;
            let level = self.level();
            return Some(Expr::Column { table, col, level });
        }
        None
    }
    fn lambda_ahead(&self) -> bool {
        if !matches!(self.peek(), Some(Tok::Id(_))) && !self.peek_op(")") {
            return false;
        }
        let mut depth = 0;
        for (index, token) in self.t.iter().enumerate().skip(self.i) {
            match token {
                Tok::Op(op) if op == "(" => depth += 1,
                Tok::Op(op) if op == ")" && depth == 0 => {
                    return matches!(self.t.get(index + 1), Some(Tok::Op(op)) if op == "=>");
                }
                Tok::Op(op) if op == ")" => depth -= 1,
                _ => {}
            }
        }
        false
    }

    fn lambda(&mut self) -> R<Expr> {
        let mut params: Vec<Parameter> = Vec::new();
        if !self.op(")") {
            loop {
                let Some(Tok::Id(name)) = self.peek().cloned() else {
                    return err("Se esperaba un nombre de parámetro DAX");
                };
                self.i += 1;
                if params.iter().any(|parameter| parameter.name.eq_ignore_ascii_case(&name)) {
                    return err(format!("El parámetro DAX «{name}» está repetido"));
                }
                if params.len() == 256 {
                    return err("Una función DAX admite hasta 256 parámetros");
                }
                let mut hints = Vec::new();
                if self.op(":") {
                    while let Some(Tok::Id(hint)) = self.peek().cloned() {
                        self.i += 1;
                        hints.push(hint.to_ascii_uppercase());
                    }
                    if hints.is_empty() {
                        return err("Se esperaba un tipo o modo de parámetro DAX");
                    }
                }
                let default = if self.op("=") { Some(self.expr()?) } else { None };
                params.push(Parameter { name, hints, default });
                if self.op(")") {
                    break;
                }
                if !self.op(",") {
                    return err("Se esperaba «,» o «)» en la firma de la función DAX");
                }
            }
        }
        if !self.op("=>") {
            return err("Se esperaba «=>» antes del cuerpo de la función DAX");
        }
        Ok(Expr::Lambda { params, body: Box::new(self.expr()?) })
    }

    fn atom(&mut self) -> R<Expr> {
        let Some(t) = self.t.get(self.i).cloned() else { return err("unexpected end") };
        self.i += 1;
        match t {
            Tok::Num(n) => Ok(Expr::Num(n)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Bracket(b) => Ok(Expr::Bracket(b)),
            Tok::Quoted(q) => Ok(self.column(q.clone()).unwrap_or(Expr::Ident(q))),
            Tok::Op(o) if o == "(" => {
                if self.lambda_ahead() {
                    return self.lambda();
                }
                let e = self.expr()?;
                let mut items = vec![e];
                let mut multi = false;
                while self.op(",") {
                    multi = true;
                    items.push(self.expr()?);
                }
                if !self.op(")") {
                    return err(") expected");
                }
                Ok(if multi { Expr::Tuple(items) } else { items.pop().unwrap() })
            }
            Tok::Op(o) if o == "{" => {
                let mut items = vec![];
                while !self.op("}") {
                    items.push(self.expr()?);
                    if !self.op(",") && !self.op(";") && !self.peek_op("}") {
                        return err(", or } expected");
                    }
                }
                Ok(Expr::Table(items))
            }
            Tok::Id(id) => {
                if self.op("(") {
                    let mut args = vec![];
                    if !self.op(")") {
                        loop {
                            // omitted argument, e.g. IF(x,,1)
                            if self.peek_op(",") || self.peek_op(")") {
                                args.push(Expr::Ident(String::new()));
                            } else {
                                args.push(self.expr()?);
                            }
                            if self.op(",") {
                                continue;
                            }
                            if self.op(")") {
                                break;
                            }
                            return err(format!("in call to {id}: , or ) expected at token {}", self.i));
                        }
                    }
                    // Desktop reports this arity error even inside a modifier
                    // that is itself invalid in its surrounding expression.
                    if id.eq_ignore_ascii_case("ROLLUPISSUBTOTAL") && args.len() < 2 {
                        return err("Too few arguments were passed to the ROLLUPISSUBTOTAL function. The minimum argument count for the function is 2.");
                    }
                    return Ok(Expr::Call { name: id, args });
                }
                if let Some(c) = self.column(id.clone()) {
                    return Ok(c);
                }
                if id.eq_ignore_ascii_case("TRUE") {
                    return Ok(Expr::Bool(true));
                }
                if id.eq_ignore_ascii_case("FALSE") {
                    return Ok(Expr::Bool(false));
                }
                Ok(Expr::Ident(id))
            }
            Tok::Op(o) => err(format!("unexpected {o:?}")),
        }
    }
}

/// Parse a DAX expression (the leading `name =` of a measure definition must already be stripped).
pub fn parse(src: &str) -> R<Expr> {
    let mut p = P { t: lex(src)?, i: 0 };
    let e = p.expr()?;
    if p.i != p.t.len() {
        return err(format!("trailing tokens from {}: {:?}", p.i, &p.t[p.i..(p.i + 3).min(p.t.len())]));
    }
    Ok(e)
}

fn qname(n: &str) -> String {
    let plain = !n.is_empty() && !n.starts_with(|c: char| c.is_ascii_digit()) && n.chars().all(|c| c.is_alphanumeric() || c == '_');
    if plain {
        n.to_string()
    } else {
        format!("'{}'", n.replace('\'', "''"))
    }
}

fn list(f: &mut fmt::Formatter, items: &[Expr]) -> fmt::Result {
    for (i, a) in items.iter().enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        write!(f, "{a}")?;
    }
    Ok(())
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Str(s) => write!(f, "\"{}\"", s.replace('"', "\"\"")),
            Expr::Bool(b) => write!(f, "{}", if *b { "TRUE" } else { "FALSE" }),
            Expr::Bracket(b) => write!(f, "[{}]", b.replace(']', "]]")),
            Expr::Column { table, col, level } => {
                write!(f, "{}[{}]", qname(table), col.replace(']', "]]"))?;
                match level {
                    Some(l) => write!(f, ".[{}]", l.replace(']', "]]")),
                    None => Ok(()),
                }
            }
            Expr::Ident(i) if i.is_empty() => Ok(()),
            Expr::Ident(i) => write!(f, "{}", qname(i)),
            Expr::Call { name, args } => {
                write!(f, "{name}(")?;
                list(f, args)?;
                write!(f, ")")
            }
            Expr::Unary { op, e } => write!(f, "{op}{}({e})", if op == "NOT" { " " } else { "" }),
            Expr::Binary { op, l, r } => write!(f, "({l} {op} {r})"),
            Expr::In { l, r } => write!(f, "({l} IN {r})"),
            Expr::Table(items) => {
                write!(f, "{{")?;
                list(f, items)?;
                write!(f, "}}")
            }
            Expr::Tuple(items) => {
                write!(f, "(")?;
                list(f, items)?;
                write!(f, ")")
            }
            Expr::Var { vars, ret } => {
                for (n, e) in vars {
                    write!(f, "VAR {n} = {e} ")?;
                }
                write!(f, "RETURN {ret}")
            }
            Expr::Lambda { params, body } => {
                write!(f, "(")?;
                for (i, parameter) in params.iter().enumerate() {
                    if i != 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", parameter.name)?;
                    if !parameter.hints.is_empty() {
                        write!(f, " : {}", parameter.hints.join(" "))?;
                    }
                    if let Some(default) = &parameter.default {
                        write!(f, " = {default}")?;
                    }
                }
                write!(f, ") => {body}")
            }
        }
    }
}

/// One definition inside `DEFINE`.
#[derive(Debug, Clone, PartialEq)]
pub enum Define {
    Measure { table: String, name: String, expr: Expr },
    Column { table: String, name: String, expr: Expr },
    Table { name: String, expr: Expr },
    Var { name: String, expr: Expr },
    /// `DEFINE FUNCTION name = (params) => expr` (notes/44).
    Function { name: String, expr: Expr },
}

/// `EVALUATE <table expr> [ORDER BY e [ASC|DESC], ...] [START AT v, ...]`
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluate {
    pub expr: Expr,
    pub order_by: Vec<(Expr, bool)>,
    pub start_at: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    pub defines: Vec<Define>,
    pub evaluates: Vec<Evaluate>,
}

impl P {
    fn name(&mut self) -> R<String> {
        let t = self.t.get(self.i).cloned();
        self.i += 1;
        match t {
            Some(Tok::Id(n)) | Some(Tok::Quoted(n)) => Ok(n),
            _ => err("name expected"),
        }
    }

    fn table_and_name(&mut self) -> R<(String, String)> {
        let table = self.name()?;
        match self.t.get(self.i) {
            Some(Tok::Bracket(b)) => {
                let n = b.clone();
                self.i += 1;
                Ok((table, n))
            }
            _ => err("[name] expected after the table name"),
        }
    }

    fn at_keyword(&self, kws: &[&str]) -> bool {
        self.peek().is_some_and(|t| kws.iter().any(|k| is_kw(t, k)))
    }
}

/// Parse a DAX query: optional `DEFINE` block and one or more `EVALUATE` statements.
pub fn parse_query(src: &str) -> R<Query> {
    let mut p = P { t: lex(src)?, i: 0 };
    let mut q = Query::default();
    while p.i < p.t.len() {
        if p.kw("DEFINE") {
            loop {
                if p.kw("MEASURE") {
                    let (table, name) = p.table_and_name()?;
                    if !p.op("=") { return err("= expected in MEASURE"); }
                    q.defines.push(Define::Measure { table, name, expr: p.expr()? });
                } else if p.kw("COLUMN") {
                    let (table, name) = p.table_and_name()?;
                    if !p.op("=") { return err("= expected in COLUMN"); }
                    q.defines.push(Define::Column { table, name, expr: p.expr()? });
                } else if p.kw("TABLE") {
                    let name = p.name()?;
                    if !p.op("=") { return err("= expected in TABLE"); }
                    q.defines.push(Define::Table { name, expr: p.expr()? });
                } else if p.kw("VAR") {
                    let name = p.name()?;
                    if !p.op("=") { return err("= expected in VAR"); }
                    q.defines.push(Define::Var { name, expr: p.or()? });
                } else if p.kw("FUNCTION") {
                    let name = p.name()?;
                    if !p.op("=") { return err("= expected in FUNCTION"); }
                    let e = p.expr()?;
                    if !matches!(e, Expr::Lambda { .. }) { return err("DEFINE FUNCTION needs a lambda: (params) => expr"); }
                    q.defines.push(Define::Function { name, expr: e });
                } else {
                    break;
                }
            }
        } else if p.kw("EVALUATE") {
            let expr = p.expr()?;
            let (mut order_by, mut start_at) = (vec![], vec![]);
            if p.kw("ORDER") {
                if !p.kw("BY") { return err("BY expected after ORDER"); }
                loop {
                    let e = p.concat()?;
                    let desc = if p.kw("DESC") { true } else { p.kw("ASC"); false };
                    order_by.push((e, desc));
                    if !p.op(",") { break; }
                }
            }
            if p.kw("START") {
                if !p.kw("AT") { return err("AT expected after START"); }
                loop {
                    start_at.push(p.concat()?);
                    if !p.op(",") { break; }
                }
            }
            q.evaluates.push(Evaluate { expr, order_by, start_at });
        } else {
            return err(format!("DEFINE or EVALUATE expected at token {}", p.i));
        }
        let _ = p.at_keyword(&[]);
    }
    if q.evaluates.is_empty() {
        return err("a query needs at least one EVALUATE");
    }
    Ok(q)
}


#[cfg(test)]
mod udf_tests {
    use super::*;

    #[test]
    fn firma_dax_con_valor_predeterminado_anidado() {
        let lambda = parse(r#"(a : SCALAR INT64 VAL, b : NUMERIC EXPR = IF(TRUE(), 2, 3)) => a + b"#).unwrap();
        let Expr::Lambda { params, .. } = &lambda else { panic!("Se esperaba una firma DAX"); };
        assert_eq!(params[0].hints, ["SCALAR", "INT64", "VAL"]);
        assert!(params[1].default.is_some());
        assert_eq!(parse(&lambda.to_string()).unwrap(), lambda);
        assert!(parse("(x, X) => x").is_err());
        assert!(matches!(parse("(1, 2)").unwrap(), Expr::Tuple(_)));
    }
}
