//! Time-intelligence functions: each returns a set of dates of a date column (used as CALCULATE filters or as tables).
//! Behavior is verified against the live engine: oracle/model_cases2.py -> corpus/eval/adventureworks_exprs2.json.

use super::*;

pub(crate) const TIME_FNS: &[&str] = &[
    "DATESYTD", "DATESQTD", "DATESMTD", "SAMEPERIODLASTYEAR", "DATEADD", "PARALLELPERIOD", "DATESINPERIOD", "PREVIOUSDAY", "NEXTDAY", "PREVIOUSMONTH", "NEXTMONTH", "PREVIOUSQUARTER", "NEXTQUARTER",
    "PREVIOUSYEAR", "NEXTYEAR", "DATESBETWEEN", "FIRSTDATE", "LASTDATE", "STARTOFMONTH", "ENDOFMONTH", "STARTOFQUARTER", "ENDOFQUARTER", "STARTOFYEAR", "ENDOFYEAR",
];

const DAY: i64 = 86400;

/// 'Y' / 'Q' / 'M' from a unit keyword.
fn unit_kind(u: &str) -> Option<char> {
    match u {
        "YEAR" => Some('Y'),
        "QUARTER" => Some('Q'),
        "MONTH" => Some('M'),
        _ => None,
    }
}

fn kind_months(k: char) -> i64 {
    match k {
        'Y' => 12,
        'Q' => 3,
        _ => 1,
    }
}

/// Last day of the period (year/quarter/month) that starts at `start`.
fn period_end(start: i64, k: char) -> i64 {
    month_end(add_months(start, kind_months(k) - 1))
}

/// Month and day of a year_end_date text; "6/30" as the engine writes it, "30/6" when only that order makes a date.
fn year_end_date(s: &str) -> Option<(i64, i64)> {
    let mut parts: Vec<i64> = s.split(['/', '-', '.']).map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    match parts.len() {
        3 if parts[0] > 31 => drop(parts.remove(0)),
        3 => parts.truncate(2),
        2 => {}
        _ => return None,
    }
    let (m, d) = if parts[0] > 12 { (parts[1], parts[0]) } else { (parts[0], parts[1]) };
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((m, d))
}

fn ident_upper(e: &Expr) -> Option<String> {
    match e {
        Expr::Ident(i) => Some(i.to_uppercase()),
        _ => None,
    }
}

impl Model {
    fn scalar_date(&self, e: &Expr, ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<Option<i64>> {
        match self.eval(e, ctx, home, vars)? {
            Value::Date(d) => Ok(Some(d)),
            Value::Blank => Ok(None),
            other => unsupported(format!("date expected, got {other:?}")),
        }
    }

    pub(crate) fn date_set(&self, e: &Expr, ctx: &Ctx, home: &str, vars: &HashMap<String, Value>) -> R<DateSet> {
        let dates_of = |t: &str, c: &str, vals: &[Value]| -> DateSet {
            let mut d: Vec<i64> = vals.iter().filter_map(|v| if let Value::Date(x) = v { Some(*x) } else { None }).collect();
            d.sort_unstable();
            d.dedup();
            DateSet { table: t.to_string(), col: c.to_string(), dates: d }
        };
        // a date column argument stands for CALCULATETABLE(DISTINCT(column)): the current rows filter it
        if ctx.rows.len() > ctx.done {
            return self.date_set(e, &self.transition(ctx, true), home, vars);
        }
        let (name, args) = match e {
            Expr::Column { .. } | Expr::Bracket(_) => {
                let (t, c) = self.resolve_col(e, home)?;
                return Ok(dates_of(&t, &c, &self.distinct_visible(&t, &c, ctx)?));
            }
            Expr::Call { name, args } if TIME_FNS.contains(&name.to_uppercase().as_str()) => (name.to_uppercase(), args),
            other => {
                let (cols, rows) = self.to_virt(self.table_expr(other, ctx, home, vars)?)?;
                let Some((_, Some((t, c)))) = cols.first() else { return unsupported(format!("date argument {other}")) };
                let vals: Vec<Value> = rows.into_iter().filter_map(|r| r.into_iter().next()).collect();
                return Ok(dates_of(&self.table(t)?.name, c, &vals));
            }
        };
        let need = match name.as_str() { "DATEADD" | "PARALLELPERIOD" | "DATESBETWEEN" => 3, "DATESINPERIOD" => 4, _ => 1 };
        if args.len() < need {
            return scalar::dax_err(&format!("Too few arguments were passed to the {name} function. The minimum argument count for the function is {need}."));
        }
        let cur = self.date_set(&args[0], ctx, home, vars)?;
        let all = dates_of(&cur.table, &cur.col, &self.distinct_visible(&cur.table, &cur.col, &Ctx::default())?).dates;
        let between = |lo: i64, hi: i64| -> Vec<i64> { all.iter().copied().filter(|d| *d >= lo && *d <= hi).collect() };
        let up = name.as_str();
        // functions that do not need the current dates
        match up {
            "DATESBETWEEN" => {
                let lo = self.scalar_date(&args[1], ctx, home, vars)?.unwrap_or(i64::MIN);
                let hi = self.scalar_date(&args[2], ctx, home, vars)?.unwrap_or(i64::MAX);
                return Ok(DateSet { dates: between(lo, hi), ..cur });
            }
            "DATESINPERIOD" => {
                let start = self.scalar_date(&args[1], ctx, home, vars)?.ok_or_else(|| Unsupported("DATESINPERIOD start".into()))?;
                let n = match self.eval(&args[2], ctx, home, vars)? {
                    Value::Num(n) | Value::Currency(n) => n as i64,
                    Value::Int(n) => n,
                    _ => return unsupported("DATESINPERIOD count"),
                };
                let unit = ident_upper(&args[3]).unwrap_or_default();
                let (lo, hi) = if unit == "DAY" {
                    if n >= 0 { (start, start + (n - 1) * DAY) } else { (start + (n + 1) * DAY, start) }
                } else {
                    let m = kind_months(unit_kind(&unit).ok_or_else(|| Unsupported(format!("unit {unit}")))?) * n;
                    // el ultimo dia de un mes se desplaza al ultimo dia del otro (medido, tests/tienda)
                    let end = if start == month_end(start) { month_end(add_months(start, m)) } else { add_months(start, m) };
                    if n >= 0 { (start, end - DAY) } else { (end + DAY, start) }
                };
                return Ok(DateSet { dates: between(lo, hi), ..cur });
            }
            _ => {}
        }
        let (Some(&mn), Some(&mx)) = (cur.dates.first(), cur.dates.last()) else { return Ok(DateSet { dates: vec![], ..cur }) };
        // fiscal year end "m/d" of the functions that take it: (month, day)
        let year_end = match args.get(1) {
            Some(e) if matches!(up, "DATESYTD" | "PREVIOUSYEAR" | "NEXTYEAR" | "STARTOFYEAR" | "ENDOFYEAR") => match self.eval(e, ctx, home, vars)? {
                Value::Str(s) => Some(year_end_date(&s).ok_or_else(|| Unsupported("year_end_date".into()))?),
                _ => None,
            },
            _ => None,
        };
        // first day of the year, quarter or month of a date; a fiscal year starts the day after its end
        let start_of = |d: i64, k: char| match (k, year_end) {
            ('Y', Some((m, day))) => {
                let (y, _, _) = civil_from_days(d.div_euclid(DAY));
                let end = |y: i64| days_from_civil(y, m, day.min(days_in_month(y, m))) * DAY;
                (if d <= end(y) { end(y - 1) } else { end(y) }) + DAY
            }
            _ => first_of(d, k),
        };
        let end_of = |start: i64, k: char| if k == 'Y' && year_end.is_some() { add_months(start, 12) - DAY } else { period_end(start, k) };
        let dates: Vec<i64> = match up {
            "DATESYTD" | "DATESQTD" | "DATESMTD" => {
                let k = up.chars().nth(5).unwrap();
                let lo = start_of(mx, k);
                between(lo, mx)
            }
            "SAMEPERIODLASTYEAR" | "DATEADD" => {
                let (n, unit) = if up == "DATEADD" {
                    let n = match self.eval(&args[1], ctx, home, vars)? {
                        Value::Num(n) | Value::Currency(n) => n as i64,
                        Value::Int(n) => n,
                        _ => return unsupported("DATEADD count"),
                    };
                    (n, ident_upper(&args[2]).unwrap_or_default())
                } else {
                    (-1, "YEAR".to_string())
                };
                // tramos seguidos de la seleccion; con mas de uno Desktop da error si la tabla de fechas filtra en ambos sentidos o es de
                // la consulta (medido, tests/tienda), y si no se desplaza cada tramo (sin medir)
                let mut runs: Vec<(i64, i64)> = vec![];
                let mut at = all.partition_point(|d| *d < mn);
                for &d in &cur.dates {
                    match runs.last_mut() {
                        Some(r) if all.get(at) == Some(&d) => r.1 = d,
                        _ => {
                            at = all.partition_point(|x| *x < d);
                            runs.push((d, d));
                        }
                    }
                    at += 1;
                }
                if runs.len() > 1 {
                    let both = self.rels.iter().any(|r| r.active && r.both && r.to.0.eq_ignore_ascii_case(&cur.table));
                    if both || self.query_tables.contains(&cur.table.to_lowercase()) {
                        let why = if both { "comes from a table on the 1-side of a bi-directional relationship" } else { "is not unique, has gaps or it contains time portion" };
                        return scalar::dax_err(&format!("Function '{up}' expects a contiguous selection when the date column {why}."));
                    }
                }
                let mut out = vec![];
                for (mn, mx) in runs {
                    out.extend(if unit == "DAY" {
                        between(mn + n * DAY, mx + n * DAY)
                    } else {
                        // a run is shifted as a range; a month-end last date stays a month end, but a single day keeps its number (measured)
                        let m = kind_months(unit_kind(&unit).ok_or_else(|| Unsupported(format!("unit {unit}")))?) * n;
                        let hi = if mn < mx && mx == month_end(mx) { month_end(add_months(mx, m)) } else { add_months(mx, m) };
                        between(add_months(mn, m), hi)
                    });
                }
                out.sort_unstable();
                out.dedup();
                out
            }
            "PARALLELPERIOD" => {
                let n = match self.eval(&args[1], ctx, home, vars)? {
                    Value::Num(n) | Value::Currency(n) => n as i64,
                    Value::Int(n) => n,
                    _ => return unsupported("PARALLELPERIOD count"),
                };
                let unit = ident_upper(&args[2]).unwrap_or_default();
                let k = unit_kind(&unit).ok_or_else(|| Unsupported(format!("unit {unit}")))?;
                let m = kind_months(k) * n;
                between(add_months(first_of(mn, k), m), period_end(add_months(first_of(mx, k), m), k))
            }
            "PREVIOUSDAY" => between(mn - DAY, mn - DAY),
            "NEXTDAY" => between(mx + DAY, mx + DAY),
            "PREVIOUSMONTH" | "PREVIOUSQUARTER" | "PREVIOUSYEAR" | "NEXTMONTH" | "NEXTQUARTER" | "NEXTYEAR" => {
                let k = match &up[up.len() - 5..] {
                    "MONTH" => 'M',
                    _ if up.ends_with("QUARTER") => 'Q',
                    _ => 'Y',
                };
                let sign = if up.starts_with("PREVIOUS") { -1 } else { 1 };
                let base = if sign < 0 { mn } else { mx };
                let start = add_months(start_of(base, k), sign * kind_months(k));
                between(start, end_of(start, k))
            }
            "FIRSTDATE" => vec![mn],
            "LASTDATE" => vec![mx],
            // engine-verified: the period of the first/last date of the context, taken from the whole date column
            "STARTOFMONTH" | "STARTOFQUARTER" | "STARTOFYEAR" => {
                let k = if up.ends_with("MONTH") { 'M' } else if up.ends_with("QUARTER") { 'Q' } else { 'Y' };
                let lo = start_of(mn, k);
                all.iter().copied().filter(|d| *d >= lo).take(1).collect()
            }
            "ENDOFMONTH" | "ENDOFQUARTER" | "ENDOFYEAR" => {
                let k = if up.ends_with("MONTH") { 'M' } else if up.ends_with("QUARTER") { 'Q' } else { 'Y' };
                let hi = end_of(start_of(mx, k), k);
                all.iter().copied().filter(|d| *d <= hi).last().into_iter().collect()
            }
            other => return unsupported(format!("date function {other}")),
        };
        Ok(DateSet { dates, ..cur })
    }
}
