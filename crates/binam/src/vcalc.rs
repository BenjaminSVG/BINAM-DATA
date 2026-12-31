//! Visual calculations: DAX expressions evaluated over the rows of a visual's result (the calculation window).
//! There is no oracle: the engine refuses these functions outside a visual ("RUNNINGSUM can only be used in the expression
//! of a visual calculation"), so semantics follow the public documentation; see notes/22-calculo-visual.md for what is
//! measured and what is not. The visual result is flat (leaf rows: the first `ng` columns are the groups, then the measures),
//! so the ROWS axis is the row order, the "levels" are the group columns, and COLUMNS is rejected (it exists only in matrix mode, `eval_matrix`).

use dax_eval::Value;
use dax_parser::{parse, Expr};

type Cell = Option<f64>;

struct Win<'a> {
    cols: &'a [String],
    rows: &'a [Vec<Value>],
    ng: usize,
    mx: Option<Mx>,
}

/// Matrix mode (measured in Desktop 2.159, notes/25): every cell of the matrix (leaves plus row/column/grand totals) is one flat row,
/// row-major; the ROWS axis of a cell is the column of cells with the same column key and total-row flag, COLUMNS the row of cells
/// with the same row key and total-column flag. Four synthetic key columns sit after the visible ones.
#[derive(Clone, Copy)]
struct Mx {
    nrl: usize,
    nc1: usize,
    kr: usize,
    kc: usize,
    krt: usize,
    kct: usize,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Axis {
    #[default]
    Rows,
    Cols,
}

fn num(v: &Value) -> Cell {
    match v {
        Value::Int(n) => Some(*n as f64),
        Value::Num(n) | Value::Currency(n) => Some(*n),
        Value::Bool(b) => Some(*b as u8 as f64),
        _ => None,
    }
}

/// Options shared by the window functions: the partition (reset + PARTITIONBY), steps and RANK's ordering.
#[derive(Default)]
struct O {
    steps: Option<i64>,
    reset: Option<usize>,
    part: Vec<usize>,
    order: Vec<(Expr, bool)>,
    dense: bool,
    axis: Axis,
}

fn int_lit(e: &Expr) -> Option<i64> {
    match e {
        Expr::Num(s) => s.parse::<f64>().ok().map(|x| x as i64),
        Expr::Unary { op, e } if op == "-" => int_lit(e).map(|x| -x),
        _ => None,
    }
}

fn is_win(e: &Expr) -> bool {
    match e {
        Expr::Ident(n) => matches!(n.to_uppercase().as_str(), "ROWS" | "COLUMNS"),
        Expr::Call { name, .. } => name.eq_ignore_ascii_case("RANGE"),
        _ => false,
    }
}

impl Win<'_> {
    fn n(&self) -> usize {
        self.rows.len()
    }

    fn col(&self, name: &str) -> Result<usize, String> {
        self.cols.iter().position(|c| c.eq_ignore_ascii_case(name)).ok_or_else(|| format!("la columna [{name}] no está en el visual"))
    }

    fn series(&self, e: &Expr, idx: &[usize]) -> Result<Vec<Cell>, String> {
        idx.iter().map(|&j| self.ev(e, j)).collect()
    }

    /// Parse the optional arguments after the expression: axis, blanks, reset, steps, PARTITIONBY, ORDERBY, MATCHBY, ties.
    fn opts(&self, f: &str, args: &[Expr], start: usize, steps_ok: bool) -> Result<O, String> {
        let mut o = O::default();
        for a in args.iter().skip(start) {
            match a {
                Expr::Ident(n) => match n.to_uppercase().as_str() {
                    "ROWS" => o.axis = Axis::Rows,
                    "COLUMNS" if self.mx.is_none() => return Err(format!("{f}: el eje COLUMNS solo está disponible en una matriz con un campo en Columnas")),
                    "COLUMNS" => o.axis = Axis::Cols,
                    "HIGHESTPARENT" => o.reset = Some(1),
                    "LOWESTPARENT" => o.reset = Some(self.ng.saturating_sub(1)),
                    "NONE" => o.reset = Some(0),
                    "DENSE" => o.dense = true,
                    "SKIP" | "DEFAULT" | "FIRST" | "LAST" | "KEEP" => {}
                    "IGNORE" => return Err(format!("'IGNORE' is not a valid value for {f}'s Blanks parameter. The admissible values are: KEEP, DEFAULT, FIRST, LAST.")),
                    other => return Err(format!("{f}: argumento {other} no reconocido")),
                },
                Expr::Call { name, args: ca } => match name.to_uppercase().as_str() {
                    "PARTITIONBY" => {
                        for c in ca {
                            match c {
                                Expr::Bracket(n) => o.part.push(self.col(n)?),
                                _ => return Err("PARTITIONBY solo admite campos del visual".into()),
                            }
                        }
                    }
                    "MATCHBY" => {
                        for c in ca {
                            match c {
                                Expr::Bracket(n) => {
                                    self.col(n)?;
                                }
                                _ => return Err("MATCHBY solo admite campos del visual".into()),
                            }
                        }
                    }
                    "ORDERBY" => {
                        let mut it = ca.iter().peekable();
                        while let Some(k) = it.next() {
                            let dir = match it.peek() {
                                Some(Expr::Ident(d)) if d.eq_ignore_ascii_case("DESC") => Some(true),
                                Some(Expr::Ident(d)) if d.eq_ignore_ascii_case("ASC") => Some(false),
                                _ => None,
                            };
                            if dir.is_some() {
                                it.next();
                            }
                            o.order.push((k.clone(), dir.unwrap_or(false)));
                        }
                    }
                    other => return Err(format!("{f}: argumento {other}(...) no admitido")),
                },
                _ => match int_lit(a) {
                    Some(k) if steps_ok && o.steps.is_none() => o.steps = Some(k),
                    Some(k) => o.reset = Some(if k > 0 { (k as usize).min(self.ng) } else { self.ng.saturating_sub((-k) as usize) }),
                    None => return Err(format!("{f}: el argumento debe ser un número literal")),
                },
            }
        }
        if o.reset.is_some() && (!o.order.is_empty() || !o.part.is_empty()) {
            return Err("The RESET parameter cannot be used in combination with ORDERBY or PARTITIONBY.".into());
        }
        // (columns axis: a single level, so a reset never partitions it)
        let rst: Vec<usize> = match o.reset {
            Some(k) if o.axis == Axis::Rows => (0..k.min(self.ng.saturating_sub(1))).collect(),
            _ => vec![],
        };
        o.part.splice(0..0, self.base(o.axis).into_iter().chain(rst));
        Ok(o)
    }

    /// Key columns that tie a cell to its axis line (matrix mode); none for the flat result.
    fn base(&self, axis: Axis) -> Vec<usize> {
        match (self.mx, axis) {
            (None, _) => vec![],
            (Some(m), Axis::Rows) => vec![m.kc, m.krt],
            (Some(m), Axis::Cols) => vec![m.kr, m.kct],
        }
    }

    /// Rows (in order) that share the partition key of row `i`.
    fn part(&self, i: usize, cols: &[usize]) -> Vec<usize> {
        (0..self.n()).filter(|&j| cols.iter().all(|&c| self.rows[j][c] == self.rows[i][c])).collect()
    }

    // La inferencia usa las coordenadas del visual. La paridad en Desktop queda sin medir.
    fn lookup_inferred(&self, expr: &Expr, i: usize, keys: &[(usize, Value)]) -> Result<Cell, String> {
        let axis_count = self.ng + self.mx.is_some() as usize;
        let flags = self.mx.map(|m| [m.krt, m.kct]);
        let candidates = self.part(i, flags.as_ref().map_or(&[], |flags| &flags[..]));
        let matches: Vec<_> = candidates.into_iter().filter(|&j| {
            keys.iter().all(|(c, wanted)| self.rows[j][*c].key() == wanted.key())
        }).collect();
        let Some(&first) = matches.first() else { return Ok(None) };
        let retain: Vec<_> = (0..axis_count).filter(|&c| {
            !keys.iter().any(|(k, _)| *k == c)
                && matches.iter().any(|&j| self.rows[j][c].key() != self.rows[first][c].key())
        }).collect();
        let mut matches = matches.into_iter().filter(|&j| {
            retain.iter().all(|&c| self.rows[j][c].key() == self.rows[i][c].key())
        });
        let Some(j) = matches.next() else { return Ok(None) };
        if matches.next().is_some() {
            return Err("LOOKUP encontró varias celdas para las coordenadas".into());
        }
        self.ev(expr, j)
    }

    fn pos(idx: &[usize], i: usize) -> usize {
        idx.iter().position(|&j| j == i).unwrap_or(0)
    }

    fn window(&self, e: &Expr, i: usize, idx: &[usize]) -> Result<Vec<usize>, String> {
        let pos = Self::pos(idx, i);
        let last = idx.len() - 1;
        Ok(match e {
            Expr::Call { args, .. } => {
                let step = args.first().and_then(int_lit).ok_or("RANGE necesita un paso numérico literal")?;
                if let Some(b) = args.get(1) {
                    match b {
                        Expr::Ident(m) if matches!(m.to_uppercase().as_str(), "KEEP" | "DEFAULT" | "FIRST" | "LAST" | "ROWS" | "COLUMNS") => {}
                        Expr::Ident(m) => return Err(format!("'{}' is not a valid value for RANGE's Blanks parameter. The admissible values are: KEEP, DEFAULT, FIRST, LAST.", m.to_uppercase())),
                        _ => return Err("RANGE: el segundo argumento debe ser KEEP, DEFAULT, FIRST o LAST".into()),
                    }
                }
                // measured: RANGE(n) = the current row and the n following ones; RANGE(-n) = the n previous ones and the current
                let (a, b) = if step >= 0 { (pos, (pos + step as usize).min(last)) } else { (pos.saturating_sub((-step) as usize), pos) };
                idx[a..=b].to_vec()
            }
            _ => idx.to_vec(),
        })
    }

    fn ev(&self, e: &Expr, i: usize) -> Result<Cell, String> {
        Ok(match e {
            Expr::Num(s) => Some(s.parse::<f64>().map_err(|_| format!("número inválido {s}"))?),
            Expr::Bool(b) => Some(*b as u8 as f64),
            Expr::Bracket(name) => num(&self.rows[i][self.col(name)?]),
            Expr::Unary { op, e } if op == "-" => self.ev(e, i)?.map(|x| -x),
            Expr::Binary { op, l, r } => {
                let (a, b) = (self.ev(l, i)?, self.ev(r, i)?);
                let truth = |x: Cell| x.is_some_and(|x| x != 0.0);
                let cmp = |f: fn(f64, f64) -> bool| Some(f(a.unwrap_or(0.0), b.unwrap_or(0.0)) as u8 as f64);
                match op.as_str() {
                    "=" => return Ok(cmp(|x, y| x == y)),
                    "<>" => return Ok(cmp(|x, y| x != y)),
                    "<" => return Ok(cmp(|x, y| x < y)),
                    ">" => return Ok(cmp(|x, y| x > y)),
                    "<=" => return Ok(cmp(|x, y| x <= y)),
                    ">=" => return Ok(cmp(|x, y| x >= y)),
                    "&&" => return Ok(Some((truth(a) && truth(b)) as u8 as f64)),
                    "||" => return Ok(Some((truth(a) || truth(b)) as u8 as f64)),
                    _ => {}
                }
                if a.is_none() && b.is_none() {
                    return Ok(None);
                }
                let (a, b) = (a.unwrap_or(0.0), b.unwrap_or(0.0));
                Some(match op.as_str() {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" => a / b,
                    "^" => a.powf(b),
                    o => return Err(format!("operador {o} no admitido en cálculos visuales")),
                })
            }
            Expr::Call { name, args } => {
                let f = name.to_uppercase();
                let arg = |k: usize| args.get(k).ok_or_else(|| format!("{f}: faltan argumentos"));
                match f.as_str() {
                    "DIVIDE" => {
                        let (a, b) = (self.ev(arg(0)?, i)?, self.ev(arg(1)?, i)?);
                        match (a, b) {
                            (Some(a), Some(b)) if b != 0.0 => Some(a / b),
                            _ => match args.get(2) {
                                Some(alt) => self.ev(alt, i)?,
                                None => None,
                            },
                        }
                    }
                    "ABS" => self.ev(arg(0)?, i)?.map(f64::abs),
                    "ROUND" => {
                        let d = args.get(1).and_then(int_lit).unwrap_or(0);
                        self.ev(arg(0)?, i)?.map(|x| {
                            let p = 10f64.powi(d as i32);
                            (x * p).signum() * ((x * p).abs() + 0.5).floor() / p
                        })
                    }
                    "BLANK" => None,
                    "ISBLANK" => Some(self.ev(arg(0)?, i)?.is_none() as u8 as f64),
                    "IF" => {
                        if self.ev(arg(0)?, i)?.is_some_and(|x| x != 0.0) {
                            self.ev(arg(1)?, i)?
                        } else {
                            match args.get(2) {
                                Some(e) => self.ev(e, i)?,
                                None => None,
                            }
                        }
                    }
                    "RUNNINGSUM" => {
                        let o = self.opts(&f, args, 1, false)?;
                        let idx = self.part(i, &o.part);
                        let s = self.series(arg(0)?, &idx[..=Self::pos(&idx, i)])?;
                        if s.iter().all(|x| x.is_none()) { None } else { Some(s.iter().flatten().sum()) }
                    }
                    "MOVINGAVERAGE" => {
                        let o = self.opts(&f, args, 1, true)?;
                        let w = o.steps.unwrap_or(0);
                        if w < 1 {
                            return Err("MOVINGAVERAGE necesita un tamaño de ventana >= 1".into());
                        }
                        let idx = self.part(i, &o.part);
                        let pos = Self::pos(&idx, i);
                        let s = self.series(arg(0)?, &idx[(pos + 1).saturating_sub(w as usize)..=pos])?;
                        let v: Vec<f64> = s.into_iter().flatten().collect();
                        if v.is_empty() { None } else { Some(v.iter().sum::<f64>() / v.len() as f64) }
                    }
                    "PREVIOUS" | "NEXT" => {
                        let o = self.opts(&f, args, 1, true)?;
                        let k = o.steps.unwrap_or(1);
                        let idx = self.part(i, &o.part);
                        let pos = Self::pos(&idx, i) as i64 + if f == "NEXT" { k } else { -k };
                        if pos < 0 || pos >= idx.len() as i64 { None } else { self.ev(arg(0)?, idx[pos as usize])? }
                    }
                    "FIRST" | "LAST" => {
                        let o = self.opts(&f, args, 1, false)?;
                        let idx = self.part(i, &o.part);
                        self.ev(arg(0)?, if f == "FIRST" { idx[0] } else { idx[idx.len() - 1] })?
                    }
                    "RANK" => {
                        let o = self.opts(&f, args, 0, false)?;
                        let idx = self.part(i, &o.part);
                        if o.order.is_empty() {
                            // measured: without ORDERBY the rank follows the axis order (the grouping fields, ascending)
                            return Ok(Some((Self::pos(&idx, i) + 1) as f64));
                        }
                        let order = o.order.clone();
                        let key = |j: usize| order.iter().map(|(e, _)| self.ev(e, j)).collect::<Result<Vec<_>, _>>();
                        let mine = key(i)?;
                        // blank sorts last
                        let ahead = |a: &[Cell], b: &[Cell]| -> bool {
                            for (k, (x, y)) in a.iter().zip(b).enumerate() {
                                if x == y {
                                    continue;
                                }
                                let desc = order[k].1;
                                let blank = if desc { f64::NEG_INFINITY } else { f64::INFINITY };
                                let (x, y) = (x.unwrap_or(blank), y.unwrap_or(blank));
                                return if desc { x > y } else { x < y };
                            }
                            false
                        };
                        let mut before: Vec<Vec<Cell>> = vec![];
                        for &j in &idx {
                            let kj = key(j)?;
                            if ahead(&kj, &mine) {
                                before.push(kj);
                            }
                        }
                        let n = if o.dense {
                            before.sort_by_key(|a| format!("{a:?}"));
                            before.dedup();
                            before.len()
                        } else {
                            before.len()
                        };
                        Some((n + 1) as f64)
                    }
                    "LOOKUP" | "LOOKUPWITHTOTALS" => {
                        let (coordinates, inferred) = if f == "LOOKUP" && args.len() >= 2 && args.len() % 2 == 0 {
                            let inferred = match args.last() {
                                Some(Expr::Ident(mode)) if mode.eq_ignore_ascii_case("INFERRED") => true,
                                Some(Expr::Ident(mode)) if mode.eq_ignore_ascii_case("EXPLICIT") => false,
                                _ => return Err("LOOKUP admite los modos EXPLICIT e INFERRED".into()),
                            };
                            (&args[1..args.len() - 1], inferred)
                        } else if args.len() >= 3 && args.len() % 2 == 1 {
                            (&args[1..], false)
                        } else {
                            return Err(format!("{f} requiere una expresión y pares de campo y valor"));
                        };
                        let mut keys = vec![];
                        for p in coordinates.chunks_exact(2) {
                            let c = match &p[0] {
                                Expr::Bracket(n) => self.col(n)?,
                                _ => return Err(format!("{f}: la clave debe ser un campo [..] del visual")),
                            };
                            let want = match &p[1] {
                                Expr::Str(s) => Value::Str(s.clone().into()),
                                Expr::Bool(b) if inferred => Value::Bool(*b),
                                Expr::Bracket(n) if inferred && self.col(n)? < self.ng + self.mx.is_some() as usize => {
                                    self.rows[i][self.col(n)?].clone()
                                }
                                other => self.ev(other, i)?.map_or(Value::Blank, Value::Num),
                            };
                            keys.push((c, want));
                        }
                        if inferred {
                            self.lookup_inferred(arg(0)?, i, &keys)?
                        } else {
                            let line = self.part(i, &self.base(Axis::Rows));
                            match line.into_iter().find(|&j| keys.iter().all(|(c, w)| &self.rows[j][*c] == w)) {
                                Some(j) => self.ev(arg(0)?, j)?,
                                None => None,
                            }
                        }
                    }
                    "ISATLEVEL" => match arg(0)? {
                        Expr::Bracket(n) => {
                            let c = self.col(n)?;
                            Some(match self.mx {
                                // matrix: a row field is at level unless the cell is in the total row; the column field unless in the total column
                                Some(m) if c < self.ng => (self.rows[i][m.krt] == Value::Num(0.0)) as u8 as f64,
                                Some(m) if c == self.ng => (self.rows[i][m.kct] == Value::Num(0.0)) as u8 as f64,
                                Some(_) => 0.0,
                                None => (c < self.ng) as u8 as f64,
                            })
                        }
                        _ => return Err("ISATLEVEL necesita un campo [..] del visual".into()),
                    },
                    "COLLAPSE" | "COLLAPSEALL" | "EXPAND" | "EXPANDALL" => {
                        let o = self.opts(&f, args, 1, true)?;
                        if f.starts_with("EXPAND") {
                            if matches!(arg(0)?, Expr::Bracket(_)) {
                                return Err("Column reference cannot be used unless it is guaranteed to be unique in the context.".into());
                            }
                            self.ev(arg(0)?, i)? // the rows of the result are already the lowest level
                        } else {
                            let nlev = if o.axis == Axis::Rows { self.ng } else { 1 };
                            let up = if f == "COLLAPSEALL" { nlev } else { o.steps.unwrap_or(1).max(1) as usize };
                            if let Some(m) = self.mx {
                                if up >= nlev {
                                    // measured: collapsing to the top is the total of the axis (the measure in the total cell, not a sum of leaves)
                                    let (r, c) = (i / m.nc1, i % m.nc1);
                                    return self.ev(arg(0)?, if o.axis == Axis::Rows { m.nrl * m.nc1 + c } else { r * m.nc1 + m.nc1 - 1 });
                                }
                            }
                            let mut keep: Vec<usize> = self.base(o.axis);
                            if o.axis == Axis::Rows {
                                keep.extend(0..self.ng.saturating_sub(up));
                            }
                            let s = self.series(arg(0)?, &self.part(i, &keep))?;
                            if s.iter().all(|x| x.is_none()) { None } else { Some(s.iter().flatten().sum()) }
                        }
                    }
                    // measured: the aggregates take a single argument; windows go in SUMX(RANGE(..), expr)
                    "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT" if args.len() > 1 && (args.len() > 2 || is_win(&args[1]) || !matches!(f.as_str(), "MIN" | "MAX")) => {
                        return Err(format!("Too many arguments were passed to the {f} function. The maximum argument count for the function is 1."))
                    }
                    "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT" if args.len() == 1 => {
                        match (self.ev(arg(0)?, i)?, f.as_str()) {
                            (None, "COUNT") => Some(0.0),
                            (None, _) => None,
                            (Some(_), "COUNT") => Some(1.0),
                            (Some(x), _) => Some(x),
                        }
                    }
                    "SUMX" | "AVERAGEX" | "MINX" | "MAXX" | "COUNTX" => {
                        let w = arg(0)?;
                        if !is_win(w) {
                            return Err(format!("{f}: el primer argumento debe ser RANGE(...)"));
                        }
                        let axis = match w {
                            Expr::Call { args, .. } if self.mx.is_some() && args.iter().any(|a| matches!(a, Expr::Ident(n) if n.eq_ignore_ascii_case("COLUMNS"))) => Axis::Cols,
                            _ => Axis::Rows,
                        };
                        let idx = self.window(w, i, &self.part(i, &self.base(axis)))?;
                        let v: Vec<f64> = self.series(arg(1)?, &idx)?.into_iter().flatten().collect();
                        if v.is_empty() {
                            if f == "COUNTX" { Some(0.0) } else { None }
                        } else {
                            Some(match f.as_str() {
                                "SUMX" => v.iter().sum(),
                                "AVERAGEX" => v.iter().sum::<f64>() / v.len() as f64,
                                "MINX" => v.iter().cloned().fold(f64::INFINITY, f64::min),
                                "MAXX" => v.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                                _ => v.len() as f64,
                            })
                        }
                    }
                    "RANGE" => return Err("The expression refers to multiple columns. Multiple columns cannot be converted to a scalar value.".into()),
                    "MIN" | "MAX" => {
                        let (a, b) = (self.ev(arg(0)?, i)?, self.ev(arg(1)?, i)?);
                        match (a, b) {
                            (Some(a), Some(b)) => Some(if f == "MIN" { a.min(b) } else { a.max(b) }),
                            (x, None) | (None, x) => x,
                        }
                    }
                    other => return Err(format!("{other} no está admitida en cálculos visuales (sin oráculo)")),
                }
            }
            _ => return Err("expresión no admitida en cálculos visuales".into()),
        })
    }
}

/// Evaluate `expr` for every row of a visual result whose first `ng` columns are the groups.
pub fn eval(expr: &str, cols: &[String], rows: &[Vec<Value>], ng: usize) -> Result<Vec<Value>, String> {
    // ponytail: window functions rescan the rows per cell (O(n^2)); visuals are capped, add caching if bigger windows are needed
    if rows.len() > 5000 {
        return Err("demasiadas filas para un cálculo visual (máx. 5000)".into());
    }
    if expr.trim().is_empty() {
        return Err("el cálculo está vacío".into());
    }
    let e = parse(expr).map_err(|e| format!("DAX inválido: {e}"))?;
    let w = Win { cols, rows, ng: ng.min(cols.len()), mx: None };
    run(&e, &w)
}

/// Matrix cells (see `Mx`): `rows` is row-major over (`nrl` leaf rows + total) x (`ncl` leaf columns + total); each row is
/// [`nr` row-field values | column-field value | measures and earlier calculations...]. Returns one value per cell.
pub fn eval_matrix(expr: &str, cols: &[String], rows: &[Vec<Value>], nr: usize, nrl: usize, ncl: usize) -> Result<Vec<Value>, String> {
    if rows.len() > 5000 {
        return Err("demasiadas celdas para un cálculo visual (máx. 5000)".into());
    }
    if expr.trim().is_empty() {
        return Err("el cálculo está vacío".into());
    }
    let e = parse(expr).map_err(|e| format!("DAX inválido: {e}"))?;
    let nc1 = ncl + 1;
    let k0 = cols.len();
    let mut cols2 = cols.to_vec();
    cols2.extend(["\u{1}kr", "\u{1}kc", "\u{1}krt", "\u{1}kct"].map(String::from));
    let rows2: Vec<Vec<Value>> = rows
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let (i, j) = (k / nc1, k % nc1);
            let mut r = r.clone();
            r.extend([Value::Num(i as f64), Value::Num(j as f64), Value::Num((i == nrl) as u8 as f64), Value::Num((j == ncl) as u8 as f64)]);
            r
        })
        .collect();
    let w = Win { cols: &cols2, rows: &rows2, ng: nr, mx: Some(Mx { nrl, nc1, kr: k0, kc: k0 + 1, krt: k0 + 2, kct: k0 + 3 }) };
    run(&e, &w)
}

fn run(e: &Expr, w: &Win) -> Result<Vec<Value>, String> {
    let rows = w.rows;
    // measured: logical results (ISATLEVEL, comparisons) are shown as True/False
    let logical = match e {
        Expr::Bool(_) => true,
        Expr::Binary { op, .. } => matches!(op.as_str(), "=" | "<>" | "<" | ">" | "<=" | ">=" | "&&" | "||"),
        Expr::Call { name, .. } => matches!(name.to_uppercase().as_str(), "ISATLEVEL" | "ISBLANK"),
        _ => false,
    };
    (0..rows.len())
        .map(|i| w.ev(e, i).map(|c| match c { Some(x) if logical => Value::Bool(x != 0.0), c => c.map_or(Value::Blank, Value::Num) }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_inferred_replaces_associated_coordinates() {
        let cols = ["Año", "Mes", "Trimestre", "Importe"].map(String::from);
        let rows = [
            vec![Value::Num(2025.0), Value::Str("Enero".into()), Value::Num(1.0), Value::Num(10.0)],
            vec![Value::Num(2025.0), Value::Str("Abril".into()), Value::Num(2.0), Value::Num(20.0)],
        ];
        let infer = r#"LOOKUP([Importe], [Año], 2025, [Mes], "Enero", INFERRED)"#;
        assert_eq!(eval(infer, &cols, &rows, 3).unwrap(), vec![Value::Num(10.0); 2]);
        let conflict = r#"LOOKUP([Importe], [Mes], "Enero", [Trimestre], 2, INFERRED)"#;
        assert_eq!(eval(conflict, &cols, &rows, 3).unwrap(), vec![Value::Blank; 2]);
        let unspecified = r#"LOOKUP([Importe], [Año], 2025, INFERRED)"#;
        assert_eq!(eval(unspecified, &cols, &rows, 3).unwrap(), vec![Value::Num(10.0), Value::Num(20.0)]);
    }
}
