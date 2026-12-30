//! Financial functions: annuities, depreciation, rate conversions, bonds, bills and French depreciation.
//! Formulas follow the public Excel/DAX documentation; every function is compared with the live engine (oracle/scalar_cases3.py).

use crate::scalar::{dax_err, OLE_EPOCH};
use crate::{add_months, civil_from_days, days_from_civil, days_in_month, month_end, Unsupported, Value};

type R<T> = Result<T, Unsupported>;

fn num(v: &Value) -> R<f64> {
    match v {
        Value::Num(n) | Value::Currency(n) => Ok(*n),
        Value::Int(n) => Ok(*n as f64),
        Value::Bool(b) => Ok(*b as u8 as f64),
        Value::Blank => Ok(0.0),
        Value::Str(s) => s.trim().parse::<f64>().or_else(|_| dax_err("cannot convert text to number")),
        Value::Date(d) => Ok((*d - OLE_EPOCH) as f64 / 86400.0),
    }
}

/// A date argument as a day count since 1970-01-01.
fn day(v: &Value) -> R<i64> {
    match v {
        Value::Date(d) => Ok(d.div_euclid(86400)),
        other => Ok(num(other)?.floor() as i64 + OLE_EPOCH.div_euclid(86400)),
    }
}

fn opt(a: &[Value], i: usize, default: f64) -> R<f64> {
    a.get(i).map_or(Ok(default), num)
}

fn ok(x: f64) -> R<Option<Value>> {
    Ok(Some(Value::Num(x)))
}

fn date_val(d: i64) -> R<Option<Value>> {
    Ok(Some(Value::Date(d * 86400)))
}

// ------------------------------------------------------------------------------------------------ day counts

fn is_leap(y: i64) -> bool {
    days_in_month(y, 2) == 29
}

fn ymd(d: i64) -> (i64, i64, i64) {
    civil_from_days(d)
}

fn last_feb(y: i64, m: i64, d: i64) -> bool {
    m == 2 && d == days_in_month(y, 2)
}

/// Days between two dates under a basis (0 = US 30/360, 4 = European 30/360, otherwise actual).
fn dc(d1: i64, d2: i64, basis: i64) -> f64 {
    match basis {
        0 => {
            let ((y1, m1, mut e1), (y2, m2, mut e2)) = (ymd(d1), ymd(d2));
            if last_feb(y1, m1, e1) {
                if last_feb(y2, m2, e2) {
                    e2 = 30;
                }
                e1 = 30;
            }
            if e2 == 31 && e1 >= 30 {
                e2 = 30;
            }
            if e1 == 31 {
                e1 = 30;
            }
            ((y2 - y1) * 360 + (m2 - m1) * 30 + (e2 - e1)) as f64
        }
        4 => {
            let ((y1, m1, e1), (y2, m2, e2)) = (ymd(d1), ymd(d2));
            ((y2 - y1) * 360 + (m2 - m1) * 30 + (e2.min(30) - e1.min(30))) as f64
        }
        _ => (d2 - d1) as f64,
    }
}

/// Year fraction between two dates (YEARFRAC rules).
fn yf(d1: i64, d2: i64, basis: i64) -> f64 {
    let (a, b) = if d1 <= d2 { (d1, d2) } else { (d2, d1) };
    match basis {
        1 => {
            let ((y1, ..), (y2, ..)) = (ymd(a), ymd(b));
            let days = (b - a) as f64;
            if y1 == y2 {
                days / if is_leap(y1) { 366.0 } else { 365.0 }
            } else {
                let total: i64 = (y1..=y2).map(|y| if is_leap(y) { 366 } else { 365 }).sum();
                days / (total as f64 / (y2 - y1 + 1) as f64)
            }
        }
        2 => (b - a) as f64 / 360.0,
        3 => (b - a) as f64 / 365.0,
        _ => dc(a, b, basis) / 360.0,
    }
}

fn check_basis(basis: i64) -> R<()> {
    if (0..=4).contains(&basis) { Ok(()) } else { dax_err("basis must be between 0 and 4") }
}

// ------------------------------------------------------------------------------------------------ coupons

struct Coup {
    pcd: i64,
    ncd: i64,
    n: i64,
    freq: f64,
}

fn shift_months(d: i64, m: i64, eom: bool) -> i64 {
    let s = add_months(d * 86400, m).div_euclid(86400);
    if eom { month_end(s * 86400).div_euclid(86400) } else { s }
}

fn coupons(settle: i64, mat: i64, freq: i64) -> R<Coup> {
    if ![1, 2, 4].contains(&freq) {
        return dax_err("frequency must be 1, 2 or 4");
    }
    if settle >= mat {
        return dax_err("settlement must be before maturity");
    }
    let step = 12 / freq;
    let eom = mat == month_end(mat * 86400).div_euclid(86400);
    let (mut i, mut ncd) = (0, mat);
    loop {
        let prev = shift_months(mat, -(i + 1) * step, eom);
        if prev <= settle {
            return Ok(Coup { pcd: prev, ncd, n: i + 1, freq: freq as f64 });
        }
        ncd = prev;
        i += 1;
    }
}

impl Coup {
    /// E: days in the coupon period.
    fn e(&self, basis: i64) -> f64 {
        match basis {
            1 => (self.ncd - self.pcd) as f64,
            3 => 365.0 / self.freq,
            _ => 360.0 / self.freq,
        }
    }
    /// A: days from the previous coupon to settlement.
    fn a(&self, settle: i64, basis: i64) -> f64 {
        dc(self.pcd, settle, basis)
    }
    /// DSC: days from settlement to the next coupon.
    fn dsc(&self, settle: i64, basis: i64) -> f64 {
        if basis == 0 { self.e(basis) - self.a(settle, basis) } else { dc(settle, self.ncd, basis) }
    }
}

fn bond_price(c: &Coup, settle: i64, rate: f64, yld: f64, redemption: f64, basis: i64) -> f64 {
    // the price formulas take DSC = E - A for every basis (engine-verified)
    let (e, a) = (c.e(basis), c.a(settle, basis));
    let dsc = e - a;
    let (f, n) = (c.freq, c.n);
    let (cpn, y) = (100.0 * rate / f, yld / f);
    if n == 1 {
        return (redemption + cpn) / (1.0 + dsc / e * y) - cpn * a / e;
    }
    let mut p = redemption / (1.0 + y).powf(n as f64 - 1.0 + dsc / e) - cpn * a / e;
    for k in 1..=n {
        p += cpn / (1.0 + y).powf(k as f64 - 1.0 + dsc / e);
    }
    p
}

/// Root of a decreasing function `f(y) - target` by bisection on [lo, hi].
fn solve_decreasing(f: impl Fn(f64) -> f64, target: f64, lo: f64, hi: f64) -> R<f64> {
    let (mut lo, mut hi) = (lo, hi);
    if f(lo) < target || f(hi) > target {
        return dax_err("no solution");
    }
    for _ in 0..300 {
        let mid = 0.5 * (lo + hi);
        if f(mid) > target { lo = mid } else { hi = mid }
    }
    Ok(0.5 * (lo + hi))
}

// ------------------------------------------------------------------------------------------------ annuities

fn fv(r: f64, n: f64, pmt: f64, pv: f64, t: f64) -> f64 {
    if r == 0.0 { -(pv + pmt * n) } else { -(pv * (1.0 + r).powf(n) + pmt * (1.0 + r * t) * ((1.0 + r).powf(n) - 1.0) / r) }
}

fn pv_(r: f64, n: f64, pmt: f64, fv: f64, t: f64) -> f64 {
    if r == 0.0 { -(fv + pmt * n) } else { -(fv + pmt * (1.0 + r * t) * ((1.0 + r).powf(n) - 1.0) / r) / (1.0 + r).powf(n) }
}

fn pmt_(r: f64, n: f64, pv: f64, fv: f64, t: f64) -> f64 {
    if r == 0.0 { -(pv + fv) / n } else { -(fv + pv * (1.0 + r).powf(n)) * r / ((1.0 + r * t) * ((1.0 + r).powf(n) - 1.0)) }
}

fn ipmt_(r: f64, per: f64, n: f64, pv: f64, fv_: f64, t: f64) -> f64 {
    let p = pmt_(r, n, pv, fv_, t);
    if t == 1.0 {
        if per == 1.0 { 0.0 } else { (fv(r, per - 2.0, p, pv, 1.0) - p) * r }
    } else {
        fv(r, per - 1.0, p, pv, 0.0) * r
    }
}

fn ddb_period(cost: f64, salvage: f64, life: f64, period: f64, factor: f64) -> f64 {
    let (mut acc, mut last) = (0.0, 0.0);
    let n = period.ceil() as i64;
    for _ in 0..n {
        last = ((cost - acc) * factor / life).min(cost - salvage - acc).max(0.0);
        acc += last;
    }
    last
}

/// Eager financial functions. `None` when the name is not one of them.
pub fn call(f: &str, a: &[Value]) -> Option<R<Value>> {
    call_inner(f, a).transpose()
}

fn call_inner(f: &str, a: &[Value]) -> R<Option<Value>> {
    let need = |k: usize| if a.len() >= k { Ok(()) } else { dax_err("too few arguments") };
    let x = |i: usize| num(&a[i]);
    match f {
        "FV" => { need(3)?; ok(fv(x(0)?, x(1)?, x(2)?, opt(a, 3, 0.0)?, opt(a, 4, 0.0)?)) }
        "PV" => { need(3)?; ok(pv_(x(0)?, x(1)?, x(2)?, opt(a, 3, 0.0)?, opt(a, 4, 0.0)?)) }
        "PMT" => { need(3)?; let (r, n) = (x(0)?, x(1)?); if n == 0.0 { dax_err("nper is zero") } else { ok(pmt_(r, n, x(2)?, opt(a, 3, 0.0)?, opt(a, 4, 0.0)?)) } }
        "IPMT" | "PPMT" => {
            need(4)?;
            let (r, per, n, pv) = (x(0)?, x(1)?, x(2)?, x(3)?);
            let (fv_, t) = (opt(a, 4, 0.0)?, opt(a, 5, 0.0)?);
            if per < 1.0 || per > n { return dax_err("period out of range"); }
            let i = ipmt_(r, per, n, pv, fv_, t);
            ok(if f == "IPMT" { i } else { pmt_(r, n, pv, fv_, t) - i })
        }
        "NPER" => {
            need(3)?;
            let (r, pmt, pv, fv_, t) = (x(0)?, x(1)?, x(2)?, opt(a, 3, 0.0)?, opt(a, 4, 0.0)?);
            if r == 0.0 { if pmt == 0.0 { dax_err("pmt is zero") } else { ok(-(pv + fv_) / pmt) } } else {
                let q = (pmt * (1.0 + r * t) - fv_ * r) / (pv * r + pmt * (1.0 + r * t));
                if q <= 0.0 { dax_err("NPER has no solution") } else { ok(q.ln() / (1.0 + r).ln()) }
            }
        }
        "RATE" => {
            need(3)?;
            let (n, pmt, pv, fv_, t, guess) = (x(0)?, x(1)?, x(2)?, opt(a, 3, 0.0)?, opt(a, 4, 0.0)?, opt(a, 5, 0.1)?);
            let g = |r: f64| if r.abs() < 1e-12 { pv + pmt * n + fv_ } else { pv * (1.0 + r).powf(n) + pmt * (1.0 + r * t) * ((1.0 + r).powf(n) - 1.0) / r + fv_ };
            let mut r = guess;
            for _ in 0..200 {
                let h = 1e-7;
                let (v, d) = (g(r), (g(r + h) - g(r - h)) / (2.0 * h));
                if d == 0.0 { break; }
                let nr = r - v / d;
                if (nr - r).abs() < 1e-15 { r = nr; break; }
                r = nr.max(-0.999999);
            }
            if g(r).abs() > 1e-6 * (1.0 + pv.abs() + fv_.abs() + (pmt * n).abs()) { dax_err("RATE did not converge") } else { ok(r) }
        }
        "ISPMT" => { need(4)?; let (r, per, n, pv) = (x(0)?, x(1)?, x(2)?, x(3)?); if n == 0.0 { dax_err("nper is zero") } else { ok(-pv * r * (1.0 - per / n)) } }
        "SLN" => { need(3)?; let life = x(2)?; if life == 0.0 { dax_err("life is zero") } else { ok((x(0)? - x(1)?) / life) } }
        "SYD" => {
            need(4)?;
            let (cost, salv, life, per) = (x(0)?, x(1)?, x(2)?, x(3)?);
            if life <= 0.0 || per < 1.0 || per > life { dax_err("SYD arguments") } else { ok((cost - salv) * (life - per + 1.0) * 2.0 / (life * (life + 1.0))) }
        }
        "DB" => {
            need(4)?;
            let (cost, salv, life, per, month) = (x(0)?, x(1)?, x(2)?, x(3)?, opt(a, 4, 12.0)?);
            if cost < 0.0 || salv < 0.0 || life <= 0.0 || per < 1.0 || !(1.0..=12.0).contains(&month) || per > life + if month < 12.0 { 1.0 } else { 0.0 } { return dax_err("DB arguments"); }
            let rate = ((1.0 - (salv / cost).powf(1.0 / life)) * 1000.0).round() / 1000.0;
            let mut total = cost * rate * month / 12.0;
            if per == 1.0 { return ok(total); }
            let mut dep = 0.0;
            for p in 2..=(per as i64) {
                dep = if p as f64 == life + 1.0 { (cost - total) * rate * (12.0 - month) / 12.0 } else { (cost - total) * rate };
                total += dep;
            }
            ok(dep)
        }
        "DDB" => {
            need(4)?;
            let (cost, salv, life, per, factor) = (x(0)?, x(1)?, x(2)?, x(3)?, opt(a, 4, 2.0)?);
            if cost < 0.0 || salv < 0.0 || life <= 0.0 || per < 1.0 || per > life || factor <= 0.0 { dax_err("DDB arguments") } else { ok(ddb_period(cost, salv, life, per, factor)) }
        }
        "VDB" => {
            need(5)?;
            let (cost, salv, life, start, end, factor) = (x(0)?, x(1)?, x(2)?, x(3)?, x(4)?, opt(a, 5, 2.0)?);
            let no_switch = a.get(6).is_some_and(|v| matches!(v, Value::Bool(true)) || num(v).is_ok_and(|n| n != 0.0));
            if cost < 0.0 || salv < 0.0 || life <= 0.0 || start < 0.0 || end < start || end > life || factor <= 0.0 { return dax_err("VDB arguments"); }
            let (mut total, mut acc) = (0.0, 0.0);
            for i in 1..=(end.ceil() as i64) {
                let ddb = ((cost - acc) * factor / life).min(cost - salv - acc).max(0.0);
                let sl = (cost - acc - salv) / (life - (i as f64 - 1.0));
                let value = if !no_switch && sl > ddb { sl } else { ddb };
                let (lo, hi) = (start.max(i as f64 - 1.0), end.min(i as f64));
                if hi > lo { total += value * (hi - lo); }
                acc += value;
            }
            ok(total)
        }
        "EFFECT" => { need(2)?; let (nom, n) = (x(0)?, x(1)?.trunc()); if nom <= 0.0 || n < 1.0 { dax_err("EFFECT arguments") } else { ok((1.0 + nom / n).powf(n) - 1.0) } }
        "NOMINAL" => { need(2)?; let (eff, n) = (x(0)?, x(1)?.trunc()); if eff <= 0.0 || n < 1.0 { dax_err("NOMINAL arguments") } else { ok(n * ((1.0 + eff).powf(1.0 / n) - 1.0)) } }
        "RRI" => { need(3)?; let (n, pv, fv_) = (x(0)?, x(1)?, x(2)?); if n <= 0.0 || pv == 0.0 { dax_err("RRI arguments") } else { ok((fv_ / pv).powf(1.0 / n) - 1.0) } }
        "PDURATION" => { need(3)?; let (r, pv, fv_) = (x(0)?, x(1)?, x(2)?); if r <= 0.0 || pv <= 0.0 || fv_ <= 0.0 { dax_err("PDURATION arguments") } else { ok((fv_.ln() - pv.ln()) / (1.0 + r).ln()) } }
        "CUMIPMT" | "CUMPRINC" => {
            need(6)?;
            let (r, n, pv, s, e, t) = (x(0)?, x(1)?, x(2)?, x(3)?.trunc(), x(4)?.trunc(), x(5)?);
            if r <= 0.0 || n <= 0.0 || pv <= 0.0 || s < 1.0 || e < s || e > n || (t != 0.0 && t != 1.0) { return dax_err("CUMIPMT arguments"); }
            let mut sum = 0.0;
            for per in (s as i64)..=(e as i64) {
                let i = ipmt_(r, per as f64, n, pv, 0.0, t);
                sum += if f == "CUMIPMT" { i } else { pmt_(r, n, pv, 0.0, t) - i };
            }
            ok(sum)
        }
        "DOLLARDE" | "DOLLARFR" => {
            need(2)?;
            let (d, frac) = (x(0)?, x(1)?.trunc());
            if frac < 1.0 { return dax_err("fraction must be at least 1"); }
            let digits = frac.log10().ceil().max(1.0) as i32;
            let (ip, fp) = (d.trunc(), d - d.trunc());
            ok(if f == "DOLLARDE" { ip + fp * 10f64.powi(digits) / frac } else { ip + fp * frac / 10f64.powi(digits) })
        }
        "COUPNUM" | "COUPPCD" | "COUPNCD" | "COUPDAYBS" | "COUPDAYS" | "COUPDAYSNC" => {
            need(3)?;
            let (settle, mat, freq, basis) = (day(&a[0])?, day(&a[1])?, x(2)?.trunc() as i64, opt(a, 3, 0.0)? as i64);
            check_basis(basis)?;
            let c = coupons(settle, mat, freq)?;
            match f {
                "COUPNUM" => ok(c.n as f64),
                "COUPPCD" => date_val(c.pcd),
                "COUPNCD" => date_val(c.ncd),
                "COUPDAYBS" => ok(c.a(settle, basis)),
                "COUPDAYS" => ok(c.e(basis)),
                _ => ok(c.dsc(settle, basis)),
            }
        }
        "PRICE" | "YIELD" | "DURATION" | "MDURATION" => {
            need(if f == "DURATION" || f == "MDURATION" { 5 } else { 6 })?;
            let (settle, mat, rate, third, redemption, freq, basis) = (day(&a[0])?, day(&a[1])?, x(2)?, x(3)?, if f == "DURATION" || f == "MDURATION" { 100.0 } else { x(4)? }, if f == "DURATION" || f == "MDURATION" { x(4)? } else { x(5)? }, opt(a, if f == "DURATION" || f == "MDURATION" { 5 } else { 6 }, 0.0)? as i64);
            check_basis(basis)?;
            if rate < 0.0 || third < 0.0 || redemption <= 0.0 { return dax_err("bond arguments"); }
            let c = coupons(settle, mat, freq.trunc() as i64)?;
            match f {
                "PRICE" => ok(bond_price(&c, settle, rate, third, redemption, basis)),
                "YIELD" => ok(solve_decreasing(|y| bond_price(&c, settle, rate, y, redemption, basis), third, -c.freq * 0.999999, 1e4)?),
                _ => {
                    let (e, fq, n) = (c.e(basis), c.freq, c.n);
                    let dsc = e - c.a(settle, basis);
                    let (cpn, y) = (100.0 * rate / fq, third / fq);
                    let (mut num_, mut den) = (0.0, 0.0);
                    for k in 1..=n {
                        let cf = if k == n { cpn + 100.0 } else { cpn };
                        let t = k as f64 - 1.0 + dsc / e;
                        let pv = cf / (1.0 + y).powf(t);
                        num_ += t * pv;
                        den += pv;
                    }
                    let d = num_ / den / fq;
                    ok(if f == "MDURATION" { d / (1.0 + y) } else { d })
                }
            }
        }
        "PRICEDISC" | "YIELDDISC" | "DISC" | "INTRATE" | "RECEIVED" => {
            need(4)?;
            let (settle, mat, p3, p4, basis) = (day(&a[0])?, day(&a[1])?, x(2)?, x(3)?, opt(a, 4, 0.0)? as i64);
            check_basis(basis)?;
            if settle >= mat || p3 <= 0.0 || p4 <= 0.0 { return dax_err("discount security arguments"); }
            let t = yf(settle, mat, basis);
            ok(match f {
                "PRICEDISC" => p4 - p3 * p4 * t,
                "YIELDDISC" => (p4 - p3) / p3 / t,
                "DISC" => (p4 - p3) / p4 / t,
                "INTRATE" => (p4 - p3) / p3 / t,
                _ => p3 / (1.0 - p4 * t),
            })
        }
        "PRICEMAT" | "YIELDMAT" => {
            need(5)?;
            let (settle, mat, issue, rate, p5, basis) = (day(&a[0])?, day(&a[1])?, day(&a[2])?, x(3)?, x(4)?, opt(a, 5, 0.0)? as i64);
            check_basis(basis)?;
            if settle >= mat || issue > settle || rate < 0.0 || p5 < 0.0 { return dax_err("maturity security arguments"); }
            // basis 1 here uses one year length: 366 when a leap day lies between issue and settlement, else 365 (engine-verified on two cases)
            let leap_day = (ymd(issue).0..=ymd(settle).0).any(|y| is_leap(y) && days_from_civil(y, 2, 29) >= issue && days_from_civil(y, 2, 29) <= settle);
            let year_len = if basis == 1 { if leap_day { 366.0 } else { 365.0 } } else { 0.0 };
            let ratio = |d1: i64, d2: i64| if basis == 1 { (d2 - d1) as f64 / year_len } else { yf(d1, d2, basis) };
            let (dim, dsm, ai) = (ratio(issue, mat), ratio(settle, mat), ratio(issue, settle));
            ok(if f == "PRICEMAT" { (100.0 + dim * rate * 100.0) / (1.0 + dsm * p5) - ai * rate * 100.0 } else { let pr = p5 / 100.0 + ai * rate; ((1.0 + dim * rate) - pr) / pr / dsm })
        }
        "ACCRINTM" => {
            need(4)?;
            let (issue, settle, rate, par, basis) = (day(&a[0])?, day(&a[1])?, x(2)?, x(3)?, opt(a, 4, 0.0)? as i64);
            check_basis(basis)?;
            if rate <= 0.0 || par <= 0.0 || issue >= settle { return dax_err("ACCRINTM arguments"); }
            ok(par * rate * yf(issue, settle, basis))
        }
        "ACCRINT" => {
            need(6)?;
            let (issue, first, settle, rate, par, freq, basis) = (day(&a[0])?, day(&a[1])?, day(&a[2])?, x(3)?, x(4)?, x(5)?.trunc() as i64, opt(a, 6, 0.0)? as i64);
            let calc = a.get(7).is_none_or(|v| matches!(v, Value::Bool(true)) || num(v).is_ok_and(|n| n != 0.0));
            check_basis(basis)?;
            if ![1, 2, 4].contains(&freq) || rate <= 0.0 || par <= 0.0 || issue >= settle { return dax_err("ACCRINT arguments"); }
            let step = 12 / freq;
            // quasi coupon dates anchored at the first interest date
            let eom = first == month_end(first * 86400).div_euclid(86400);
            let nth = |k: i64| shift_months(first, k * step, eom);
            let start = if calc { issue } else if settle < first { let mut k = -1; while nth(k) > settle { k -= 1; } nth(k) } else { issue };
            let mut k = 0;
            while nth(k) > start { k -= 1; }
            let nl = match basis { 1 => (if is_leap(ymd(first).0) { 366.0 } else { 365.0 }) / freq as f64, 3 => 365.0 / freq as f64, _ => 360.0 / freq as f64 };
            let mut total = 0.0;
            loop {
                let (p0, p1) = (nth(k), nth(k + 1));
                if p0 >= settle { break; }
                let (lo, hi) = (start.max(p0), settle.min(p1));
                if hi > lo {
                    total += if lo == p0 && hi == p1 { 1.0 } else { dc(lo, hi, basis) / nl };
                }
                k += 1;
            }
            ok(par * rate / freq as f64 * total)
        }
        "TBILLPRICE" | "TBILLYIELD" | "TBILLEQ" => {
            need(3)?;
            let (settle, mat, v) = (day(&a[0])?, day(&a[1])?, x(2)?);
            let dsm = (mat - settle) as f64;
            if settle >= mat || dsm > 365.0 || v <= 0.0 { return dax_err("T-bill arguments"); }
            match f {
                "TBILLPRICE" => ok(100.0 * (1.0 - v * dsm / 360.0)),
                "TBILLYIELD" => ok((100.0 - v) / v * 360.0 / dsm),
                _ => {
                    if dsm <= 182.0 { ok(365.0 * v / (360.0 - v * dsm)) } else {
                        let price = 100.0 - v * 100.0 * dsm / 360.0;
                        let (t, p) = (dsm / 365.0, price / 100.0);
                        ok((-2.0 * t + 2.0 * (t * t - (2.0 * t - 1.0) * (1.0 - 1.0 / p)).sqrt()) / (2.0 * t - 1.0))
                    }
                }
            }
        }
        "AMORLINC" | "AMORDEGRC" => {
            need(6)?;
            let (cost, purchase, first, salv, period, rate, basis) = (x(0)?, day(&a[1])?, day(&a[2])?, x(3)?, x(4)?.trunc(), x(5)?, opt(a, 6, 0.0)? as i64);
            check_basis(basis)?;
            if cost <= 0.0 || salv < 0.0 || salv > cost || period < 0.0 || rate <= 0.0 || purchase > first { return dax_err("amortization arguments"); }
            if f == "AMORLINC" {
                let one = cost * rate;
                let first_dep = yf(purchase, first, basis) * rate * cost;
                let full = ((cost - salv - first_dep) / one).floor();
                ok(if period == 0.0 { first_dep } else if period <= full { one } else if period == full + 1.0 { cost - salv - one * full - first_dep } else { 0.0 })
            } else {
                // engine-verified (Desktop 2.158, ~200 data points): not Excel's loop.
                // coefficient 1.5 for life <= 4 (also < 3), 2 up to 6, else 2.5; a rate >= 0.5 is an error
                let life = 1.0 / rate;
                if rate >= 0.5 { return dax_err("AMORDEGRC rate"); }
                let coeff = if life <= 4.0 { 1.5 } else if life <= 6.0 { 2.0 } else { 2.5 };
                let r = rate * coeff;
                let n_life = life.ceil() as i64;
                let pool = cost - salv;
                // the first (partial) period is capped by the depreciable amount
                let dep0 = (yf(purchase, first, basis) * r * cost).round().min(pool);
                if period == 0.0 { return ok(dep0); }
                let (mut c, mut cum, mut half, mut out) = (cost - dep0, dep0, None, 0.0);
                for k in 1..=(period as i64) {
                    // nothing once the depreciable amount is used up or the life has passed; the last two periods
                    // each take half of the cost left at the start of the first of them
                    // the cost left is tracked unrounded after the first period; only the paid amounts are rounded
                    let pay = if k >= n_life || cum > pool { 0.0 } else if k >= n_life - 2 { *half.get_or_insert((c * 0.5).round()) } else { (r * c).round() };
                    cum += pay;
                    c -= r * c;
                    out = pay;
                }
                ok(out)
            }
        }
        "ODDFPRICE" | "ODDFYIELD" | "ODDLPRICE" | "ODDLYIELD" => odd(f, a),
        _ => Ok(None),
    }
}

/// Day count of a quasi coupon period and the normal period length for a basis.
fn normal_len(p0: i64, p1: i64, freq: f64, basis: i64, last: bool) -> f64 {
    match basis {
        1 => (p1 - p0) as f64,
        // engine-verified: the odd-first formula uses 365/f, the odd-last one the actual period length
        3 if last => (p1 - p0) as f64,
        3 => 365.0 / freq,
        _ => 360.0 / freq,
    }
}

/// Price of a security with an odd first coupon period (Excel formula over quasi coupon periods).
fn oddf_price(settle: i64, mat: i64, issue: i64, first: i64, rate: f64, yld: f64, redemption: f64, freq: i64, basis: i64) -> R<f64> {
    if !(issue < settle && settle < first && first < mat) {
        return dax_err("odd first coupon dates out of order");
    }
    let f = freq as f64;
    let step = 12 / freq;
    let eom = first == month_end(first * 86400).div_euclid(86400);
    let q = |k: i64| shift_months(first, k * step, eom);
    // quasi coupon periods covering [issue, first], earliest first
    let mut k0 = -1;
    while q(k0) > issue { k0 -= 1; }
    let periods: Vec<(i64, i64)> = (k0..0).map(|k| (q(k), q(k + 1))).collect();
    let (cpn, y) = (100.0 * rate / f, yld / f);
    let (mut sum_dc, mut sum_a) = (0.0, 0.0);
    for &(p0, p1) in &periods {
        let nl = normal_len(p0, p1, f, basis, false);
        let (lo, hi) = (issue.max(p0), first.min(p1));
        sum_dc += dc(lo, hi, basis) / nl;
        if settle > p0 { sum_a += dc(lo.max(p0), settle.min(p1), basis) / nl; }
    }
    let last = *periods.last().ok_or_else(|| Unsupported("#no quasi period".into()))?;
    let e = normal_len(last.0, last.1, f, basis, false);
    let dsc = if basis == 0 || basis == 4 { dc(settle, first, basis) } else { dc(settle, first, basis) };
    // coupons after the first: from `first` to maturity
    let n = { let mut i = 0; while shift_months(mat, -i * step, mat == month_end(mat * 86400).div_euclid(86400)) > first { i += 1; } i + 1 };
    let mut p = redemption / (1.0 + y).powf(n as f64 - 1.0 + dsc / e) + cpn * sum_dc / (1.0 + y).powf(dsc / e) - cpn * sum_a;
    for k in 2..=n {
        p += cpn / (1.0 + y).powf(k as f64 - 1.0 + dsc / e);
    }
    Ok(p)
}

/// Price of a security with an odd last coupon period.
fn oddl_price(settle: i64, mat: i64, last: i64, rate: f64, yld: f64, redemption: f64, freq: i64, basis: i64) -> R<f64> {
    if !(last < settle && settle < mat) {
        return dax_err("odd last coupon dates out of order");
    }
    let f = freq as f64;
    let step = 12 / freq;
    let eom = last == month_end(last * 86400).div_euclid(86400);
    let q = |k: i64| shift_months(last, k * step, eom);
    let (cpn, y) = (100.0 * rate / f, yld / f);
    let (mut sum_dc, mut sum_dsc, mut sum_a) = (0.0, 0.0, 0.0);
    let mut k = 0;
    while q(k) < mat {
        let (p0, p1) = (q(k), q(k + 1));
        let nl = normal_len(p0, p1, f, basis, true);
        let (lo, hi) = (last.max(p0), mat.min(p1));
        sum_dc += dc(lo, hi, basis) / nl;
        if settle < p1 { sum_dsc += dc(settle.max(p0), hi, basis) / nl; }
        if settle > p0 { sum_a += dc(lo, settle.min(p1), basis) / nl; }
        k += 1;
    }
    Ok((redemption + 100.0 * rate / f * sum_dc) / (1.0 + sum_dsc * y) - sum_a * cpn)
}

fn odd(f: &str, a: &[Value]) -> R<Option<Value>> {
    let x = |i: usize| num(&a[i]);
    let first_kind = f.starts_with("ODDF");
    let need = if first_kind { 8 } else { 7 };
    if a.len() < need {
        return dax_err("too few arguments");
    }
    let (settle, mat) = (day(&a[0])?, day(&a[1])?);
    let basis = opt(a, need, 0.0)? as i64;
    check_basis(basis)?;
    if first_kind {
        let (issue, first, rate, p5, redemption, freq) = (day(&a[2])?, day(&a[3])?, x(4)?, x(5)?, x(6)?, x(7)?.trunc() as i64);
        if rate < 0.0 || p5 < 0.0 || redemption <= 0.0 || ![1, 2, 4].contains(&freq) { return dax_err("ODDF arguments"); }
        if f == "ODDFPRICE" { ok(oddf_price(settle, mat, issue, first, rate, p5, redemption, freq, basis)?) } else {
            ok(solve_decreasing(|y| oddf_price(settle, mat, issue, first, rate, y, redemption, freq, basis).unwrap_or(f64::NAN), p5, -0.99 * freq as f64, 1e4)?)
        }
    } else {
        let (last, rate, p4, redemption, freq) = (day(&a[2])?, x(3)?, x(4)?, x(5)?, x(6)?.trunc() as i64);
        if rate < 0.0 || p4 < 0.0 || redemption <= 0.0 || ![1, 2, 4].contains(&freq) { return dax_err("ODDL arguments"); }
        if f == "ODDLPRICE" { ok(oddl_price(settle, mat, last, rate, p4, redemption, freq, basis)?) } else {
            ok(solve_decreasing(|y| oddl_price(settle, mat, last, rate, y, redemption, freq, basis).unwrap_or(f64::NAN), p4, -0.99 * freq as f64, 1e4)?)
        }
    }
}

#[allow(dead_code)]
fn _days_from_civil_used() -> i64 {
    days_from_civil(1970, 1, 1)
}
