//! Math, trigonometry, combinatorics, bit operations, type tests, text helpers and statistical distributions.
//! Special functions (log-gamma, incomplete gamma/beta, normal quantile) are standard numerical algorithms written from the public
//! literature; results are compared against the live engine (oracle/scalar_cases2.py).

use crate::scalar::{dax_err, text};
use crate::{Unsupported, Value};

type R<T> = Result<T, Unsupported>;

fn num(v: &Value) -> R<f64> {
    match v {
        Value::Num(n) | Value::Currency(n) => Ok(*n),
        Value::Int(n) => Ok(*n as f64),
        Value::Bool(b) => Ok(*b as u8 as f64),
        Value::Blank => Ok(0.0),
        Value::Str(s) => s.trim().parse::<f64>().or_else(|_| dax_err("cannot convert text to number")),
        Value::Date(d) => Ok((*d - crate::scalar::OLE_EPOCH) as f64 / 86400.0),
    }
}

fn n(x: f64) -> R<Option<Value>> {
    Ok(Some(Value::Num(x)))
}
fn b(x: bool) -> R<Option<Value>> {
    Ok(Some(Value::Bool(x)))
}
fn s(x: String) -> R<Option<Value>> {
    Ok(Some(Value::Str(x.into())))
}

fn round_half_away(x: f64) -> f64 {
    x.signum() * (x.abs() + 0.5).floor()
}

// ------------------------------------------------------------------------------------------------ special functions

fn lgamma(x: f64) -> f64 {
    // Lanczos approximation (g = 7, n = 9), reflection for x < 0.5
    const G: [f64; 9] = [0.999_999_999_999_809_9, 676.520_368_121_885_1, -1_259.139_216_722_402_8, 771.323_428_777_653_1, -176.615_029_162_140_6, 12.507_343_278_686_905, -0.138_571_095_265_720_12, 9.984_369_578_019_572e-6, 1.505_632_735_149_311_6e-7];
    if x < 0.5 {
        return (std::f64::consts::PI / (std::f64::consts::PI * x).sin().abs()).ln() - lgamma(1.0 - x);
    }
    let x = x - 1.0;
    let t = x + 7.5;
    let a = G[1..].iter().enumerate().fold(G[0], |acc, (i, g)| acc + g / (x + i as f64 + 1.0));
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// Regularized lower incomplete gamma P(a, x).
fn gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x < a + 1.0 {
        let (mut sum, mut term, mut ap) = (1.0 / a, 1.0 / a, a);
        for _ in 0..1000 {
            ap += 1.0;
            term *= x / ap;
            sum += term;
            if term.abs() < sum.abs() * 1e-17 {
                break;
            }
        }
        sum * (-x + a * x.ln() - lgamma(a)).exp()
    } else {
        1.0 - gamma_q_cf(a, x)
    }
}

fn gamma_q_cf(a: f64, x: f64) -> f64 {
    let tiny = 1e-300;
    let (mut bb, mut c, mut d) = (x + 1.0 - a, 1.0 / tiny, 1.0 / (x + 1.0 - a));
    let mut h = d;
    for i in 1..1000 {
        let an = -(i as f64) * (i as f64 - a);
        bb += 2.0;
        d = an * d + bb;
        if d.abs() < tiny {
            d = tiny;
        }
        c = bb + an / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-16 {
            break;
        }
    }
    (-x + a * x.ln() - lgamma(a)).exp() * h
}

/// Regularized upper incomplete gamma Q(a, x).
fn gamma_q(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        1.0
    } else if x < a + 1.0 {
        1.0 - gamma_p(a, x)
    } else {
        gamma_q_cf(a, x)
    }
}

/// Regularized incomplete beta I_x(a, b).
fn beta_reg(x: f64, a: f64, bb: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let front = (lgamma(a + bb) - lgamma(a) - lgamma(bb) + a * x.ln() + bb * (1.0 - x).ln()).exp();
    if x < (a + 1.0) / (a + bb + 2.0) {
        front * beta_cf(x, a, bb) / a
    } else {
        1.0 - front * beta_cf(1.0 - x, bb, a) / bb
    }
}

fn beta_cf(x: f64, a: f64, bb: f64) -> f64 {
    let tiny = 1e-300;
    let (qab, qap, qam) = (a + bb, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < tiny {
        d = tiny;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..1000 {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (bb - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1.0 + aa / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1.0 + aa / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

fn norm_cdf(x: f64) -> f64 {
    let z = x / std::f64::consts::SQRT_2;
    let e = z * z;
    // erfc via incomplete gamma keeps relative accuracy in the tails
    // Phi(x) = erfc(-z)/2; for z >= 0 that is 1 + erf(z), for z < 0 it is the (accurate) upper tail Q(1/2, z^2)
    let erfc = if z >= 0.0 { 1.0 + gamma_p(0.5, e) } else { gamma_q(0.5, e) };
    0.5 * erfc
}

fn norm_pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

fn norm_inv(p: f64) -> f64 {
    // Acklam's rational approximation refined with Halley steps on the exact CDF
    const A: [f64; 6] = [-3.969_683_028_665_376e1, 2.209_460_984_245_205e2, -2.759_285_104_469_687e2, 1.383_577_518_672_69e2, -3.066_479_806_614_716e1, 2.506_628_277_459_239];
    const B: [f64; 5] = [-5.447_609_879_822_406e1, 1.615_858_368_580_409e2, -1.556_989_798_598_866e2, 6.680_131_188_771_972e1, -1.328_068_155_288_572e1];
    const C: [f64; 6] = [-7.784_894_002_430_293e-3, -3.223_964_580_411_365e-1, -2.400_758_277_161_838, -2.549_732_539_343_734, 4.374_664_141_464_968, 2.938_163_982_698_783];
    const D: [f64; 4] = [7.784_695_709_041_462e-3, 3.224_671_290_700_398e-1, 2.445_134_137_142_996, 3.754_408_661_907_416];
    let plow = 0.02425;
    let mut x = if p < plow {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - plow {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    for _ in 0..3 {
        let e = norm_cdf(x) - p;
        let u = e / norm_pdf(x);
        x -= u / (1.0 + x * u / 2.0);
    }
    x
}

/// Monotone-increasing function inverse by bisection on [lo, hi] (expanded if needed).
fn invert(f: impl Fn(f64) -> f64, p: f64, mut lo: f64, mut hi: f64) -> f64 {
    while f(hi) < p && hi < 1e300 {
        hi *= 2.0;
    }
    while f(lo) > p && lo > -1e300 {
        lo = if lo < 0.0 { lo * 2.0 } else { lo - 1.0 };
    }
    for _ in 0..300 {
        let mid = 0.5 * (lo + hi);
        if mid == lo || mid == hi {
            break;
        }
        if f(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn t_cdf(x: f64, df: f64) -> f64 {
    // P(|T| < |x|) = I_w(1/2, df/2) with w = x^2 / (df + x^2): well conditioned around 0
    let w = x * x / (df + x * x);
    0.5 + x.signum() * 0.5 * beta_reg(w, 0.5, df / 2.0)
}

fn t_pdf(x: f64, df: f64) -> f64 {
    (lgamma((df + 1.0) / 2.0) - lgamma(df / 2.0)).exp() / (df * std::f64::consts::PI).sqrt() * (1.0 + x * x / df).powf(-(df + 1.0) / 2.0)
}

fn chisq_cdf(x: f64, k: f64) -> f64 {
    gamma_p(k / 2.0, x / 2.0)
}

fn chisq_pdf(x: f64, k: f64) -> f64 {
    if x < 0.0 { 0.0 } else if x == 0.0 { if k == 2.0 { 0.5 } else if k < 2.0 { f64::INFINITY } else { 0.0 } } else { ((k / 2.0 - 1.0) * x.ln() - x / 2.0 - (k / 2.0) * 2f64.ln() - lgamma(k / 2.0)).exp() }
}

fn fact(x: f64) -> f64 {
    (1..=(x as u32)).fold(1.0, |a, i| a * i as f64)
}

fn gcd(a: u64, bb: u64) -> u64 {
    if bb == 0 { a } else { gcd(bb, a % bb) }
}

fn bit_arg(v: &Value) -> R<i64> {
    let x = round_half_away(num(v)?);
    if x.abs() >= 2f64.powi(48) {
        return dax_err("bit operand out of range");
    }
    Ok(x as i64)
}

fn path_items(p: &str) -> Vec<&str> {
    if p.is_empty() { vec![] } else { p.split('|').collect() }
}

/// Eager scalar functions handled here. `None` when the name is not one of them.
pub fn call(f: &str, a: &[Value]) -> Option<R<Value>> {
    call_inner(f, a).transpose()
}

fn call_inner(f: &str, a: &[Value]) -> R<Option<Value>> {
    let need = |k: usize| if a.len() >= k { Ok(()) } else { dax_err("too few arguments") };
    let x = || num(&a[0]);
    macro_rules! y {
        () => {
            num(&a[1])
        };
    }
    match f {
        "PI" => n(std::f64::consts::PI),
        "SIN" => { need(1)?; n(x()?.sin()) }
        "COS" => { need(1)?; n(x()?.cos()) }
        "TAN" => { need(1)?; n(x()?.tan()) }
        "COT" => { need(1)?; let t = x()?.tan(); if t == 0.0 { dax_err("COT(0)") } else { n(1.0 / t) } }
        "ASIN" => { need(1)?; let v = x()?; if v.abs() > 1.0 { dax_err("ASIN domain") } else { n(v.asin()) } }
        "ACOS" => { need(1)?; let v = x()?; if v.abs() > 1.0 { dax_err("ACOS domain") } else { n(v.acos()) } }
        "ATAN" => { need(1)?; n(x()?.atan()) }
        "ACOT" => { need(1)?; n(std::f64::consts::FRAC_PI_2 - x()?.atan()) }
        "SINH" => { need(1)?; n(x()?.sinh()) }
        "COSH" => { need(1)?; n(x()?.cosh()) }
        "TANH" => { need(1)?; n(x()?.tanh()) }
        "COTH" => { need(1)?; let v = x()?; if v == 0.0 { dax_err("COTH(0)") } else { n(1.0 / v.tanh()) } }
        "ASINH" => { need(1)?; n(x()?.asinh()) }
        "ACOSH" => { need(1)?; let v = x()?; if v < 1.0 { dax_err("ACOSH domain") } else { n(v.acosh()) } }
        "ATANH" => { need(1)?; let v = x()?; if v.abs() >= 1.0 { dax_err("ATANH domain") } else { n(v.atanh()) } }
        "ACOTH" => { need(1)?; let v = x()?; if v.abs() <= 1.0 { dax_err("ACOTH domain") } else { n((1.0 / v).atanh()) } }
        "DEGREES" => { need(1)?; n(x()?.to_degrees()) }
        "RADIANS" => { need(1)?; n(x()?.to_radians()) }
        "SQRTPI" => { need(1)?; let v = x()?; if v < 0.0 { dax_err("SQRTPI of a negative number") } else { n((v * std::f64::consts::PI).sqrt()) } }
        "FACT" => { need(1)?; let v = x()?.trunc(); if v < 0.0 || v > 170.0 { dax_err("FACT domain") } else { n(fact(v)) } }
        "COMBIN" | "COMBINA" | "PERMUT" => {
            need(2)?;
            let (nn, k) = (round_half_away(x()?), round_half_away(y!()?));
            if nn > 2147483647.0 || k > 2147483647.0 || nn < 0.0 || k < 0.0 || (f != "COMBINA" && nn < k) || (f == "COMBINA" && nn == 0.0 && k > 0.0) {
                return dax_err("combinatorics domain");
            }
            let (top, kk) = if f == "COMBINA" { (nn + k - 1.0, k) } else { (nn, k) };
            let kk = if f == "COMBIN" && nn - k < k { nn - k } else { kk };
            let v = if f == "PERMUT" { (0..kk as u64).fold(1.0, |acc, i| acc * (top - i as f64)) } else { (0..kk as u64).fold(1.0, |acc, i| acc * (top - i as f64) / (i as f64 + 1.0)) };
            n(v.round())
        }
        "GCD" | "LCM" => {
            need(2)?;
            let mut vals = vec![];
            if a.iter().all(|v| matches!(v, Value::Blank)) {
                return Ok(Some(Value::Blank));
            }
            for v in a {
                let t = round_half_away(num(v)?);
                if t >= 9.2e18 {
                    return dax_err("GCD/LCM overflow");
                }
                if t < 0.0 {
                    return dax_err("GCD/LCM need non-negative numbers");
                }
                vals.push(t as u64);
            }
            n(vals.iter().copied().reduce(|p, q| if f == "GCD" { gcd(p, q) } else if p == 0 || q == 0 { 0 } else { p / gcd(p, q) * q }).unwrap_or(0) as f64)
        }
        "EVEN" => { need(1)?; let v = x()?; n(if v == 0.0 { 0.0 } else { v.signum() * 2.0 * (v.abs() / 2.0).ceil() }) }
        "ODD" => { need(1)?; let v = x()?; n(if v == 0.0 { 1.0 } else { v.signum() * (2.0 * ((v.abs() - 1.0) / 2.0).ceil() + 1.0) }) }
        "ISO.CEILING" => {
            need(1)?;
            let sig = if a.len() > 1 { y!()?.abs() } else { 1.0 };
            n(if sig == 0.0 { 0.0 } else { (x()? / sig).ceil() * sig })
        }
        "ISEVEN" | "ISODD" => {
            need(1)?;
            let even = match &a[0] {
                Value::Int(n) => n % 2 == 0,
                _ => round_half_away(x()?).rem_euclid(2.0) == 0.0,
            };
            b(if f == "ISEVEN" { even } else { !even })
        }
        "BITAND" | "BITOR" | "BITXOR" => {
            need(2)?;
            let (p, q) = (bit_arg(&a[0])?, bit_arg(&a[1])?);
            n((match f { "BITAND" => p & q, "BITOR" => p | q, _ => p ^ q }) as f64)
        }
        "BITLSHIFT" | "BITRSHIFT" => {
            need(2)?;
            let (p, sh) = (bit_arg(&a[0])?, bit_arg(&a[1])?);
            if sh.abs() > 53 {
                return dax_err("shift out of range");
            }
            let left = (f == "BITLSHIFT") == (sh >= 0);
            n(if left { p << sh.abs() } else { p >> sh.abs() } as f64)
        }
        // type tests
        "ISNUMERIC" => { need(1)?; b(a[0].is_number()) }
        "ISSTRING" => { need(1)?; b(matches!(a[0], Value::Str(_))) }
        "ISBOOLEAN" => { need(1)?; b(matches!(a[0], Value::Bool(_))) }
        "ISDATETIME" => { need(1)?; b(matches!(a[0], Value::Date(_))) }
        "ISDOUBLE" => { need(1)?; b(matches!(&a[0], Value::Num(v) if v.fract() != 0.0)) }
        "ISINT64" | "ISINTEGER" => { need(1)?; b(matches!(&a[0], Value::Int(_)) || matches!(&a[0], Value::Num(v) if v.fract() == 0.0)) }
        "ISDECIMAL" | "ISCURRENCY" => { need(1)?; b(matches!(a[0], Value::Currency(_))) }
        "ISNONTEXT" => { need(1)?; b(!matches!(a[0], Value::Str(_))) }
        // text
        "CONTAINSSTRING" => { need(2)?; b(crate::scalar::contiene(&text(&a[0]), &text(&a[1]))) }
        "CONTAINSSTRINGEXACT" => { need(2)?; b(text(&a[0]).contains(&text(&a[1]))) }
        "COMBINEVALUES" => { need(2)?; s(a[1..].iter().map(text).collect::<Vec<_>>().join(&text(&a[0]))) }
        // hierarchy paths
        "PATHLENGTH" => { need(1)?; n(path_items(&text(&a[0])).len() as f64) }
        "PATHCONTAINS" => { need(2)?; let item = text(&a[1]); b(path_items(&text(&a[0])).iter().any(|p| *p == item)) }
        "PATHITEM" | "PATHITEMREVERSE" => {
            need(2)?;
            let p = text(&a[0]);
            let items = path_items(&p);
            let pos = x2(&a[1])?;
            let idx = if f == "PATHITEM" { pos.checked_sub(1) } else { items.len().checked_sub(pos) };
            match idx.and_then(|i| items.get(i)) {
                None => Ok(Some(Value::Blank)),
                Some(it) => match a.get(2) {
                    Some(Value::Str(t)) if t.eq_ignore_ascii_case("INTEGER") => Value::number_literal(it.trim()).map_or_else(|| dax_err("path item is not an integer"), |v| Ok(Some(v))),
                    _ => s(it.to_string()),
                },
            }
        }
        "RAND" => n(next_rand()),
        "RANDBETWEEN" => {
            need(2)?;
            let (lo, hi) = (x()?.ceil(), y!()?.floor());
            if lo > hi { dax_err("RANDBETWEEN bounds") } else { n(lo + (next_rand() * (hi - lo + 1.0)).floor().min(hi - lo)) }
        }
        "USERNAME" | "USERPRINCIPALNAME" => s(USER.with(|u| u.borrow().clone()).unwrap_or_else(|| "binam@localhost".into())),
        "USERCULTURE" => s("es-ES".into()),
        "USEROBJECTID" => s("00000000-0000-0000-0000-000000000000".into()),
        // distributions
        "NORM.S.DIST" => {
            need(2)?;
            let z = x()?;
            n(if matches!(a[1], Value::Bool(false)) || num(&a[1])? == 0.0 { norm_pdf(z) } else { norm_cdf(z) })
        }
        "NORM.S.INV" => { need(1)?; let p = x()?; if p <= 0.0 || p >= 1.0 { dax_err("probability out of range") } else { n(norm_inv(p)) } }
        "NORM.DIST" => {
            need(4)?;
            let (v, mean, sd) = (x()?, y!()?, num(&a[2])?);
            if sd <= 0.0 { return dax_err("standard deviation must be positive"); }
            let z = (v - mean) / sd;
            n(if num(&a[3])? == 0.0 { norm_pdf(z) / sd } else { norm_cdf(z) })
        }
        "NORM.INV" => {
            need(3)?;
            let (p, mean, sd) = (x()?, y!()?, num(&a[2])?);
            if p <= 0.0 || p >= 1.0 || sd <= 0.0 { return dax_err("NORM.INV arguments"); }
            n(mean + sd * norm_inv(p))
        }
        "EXPON.DIST" => {
            need(3)?;
            let (v, lambda) = (x()?, y!()?);
            if v < 0.0 || lambda <= 0.0 { return dax_err("EXPON.DIST arguments"); }
            n(if num(&a[2])? == 0.0 { lambda * (-lambda * v).exp() } else { 1.0 - (-lambda * v).exp() })
        }
        "POISSON.DIST" => {
            need(3)?;
            let (k, mean) = (x()?.trunc(), y!()?);
            if k < 0.0 || mean < 0.0 { return dax_err("POISSON.DIST arguments"); }
            n(if num(&a[2])? == 0.0 { (-mean + k * mean.ln() - lgamma(k + 1.0)).exp() } else { gamma_q(k + 1.0, mean) })
        }
        "T.DIST" => {
            if a.len() != 3 { return dax_err("T.DIST takes 3 arguments"); }
            let (v, df) = (x()?, y!()?.trunc());
            if df < 1.0 { return dax_err("degrees of freedom"); }
            n(if num(&a[2])? == 0.0 { t_pdf(v, df) } else { t_cdf(v, df) })
        }
        "T.DIST.2T" | "T.DIST.RT" => {
            need(2)?;
            let (v, df) = (x()?, y!()?.trunc());
            if df < 1.0 || (f == "T.DIST.2T" && v < 0.0) { return dax_err("T.DIST arguments"); }
            n(if f == "T.DIST.2T" { 2.0 * (1.0 - t_cdf(v, df)) } else { 1.0 - t_cdf(v, df) })
        }
        "T.INV" | "T.INV.2T" => {
            need(2)?;
            let (p, df) = (x()?, y!()?.trunc());
            if p <= 0.0 || p >= 1.0 || df < 1.0 { return dax_err("T.INV arguments"); }
            let target = if f == "T.INV.2T" { 1.0 - p / 2.0 } else { p };
            let v = invert(|t| t_cdf(t, df), target, -10.0, 10.0);
            n(v)
        }
        "CHISQ.DIST" => {
            need(3)?;
            let (v, df) = (x()?, y!()?.trunc());
            if v < 0.0 || df < 1.0 { return dax_err("CHISQ.DIST arguments"); }
            n(if num(&a[2])? == 0.0 { chisq_pdf(v, df) } else { chisq_cdf(v, df) })
        }
        "CHISQ.DIST.RT" => {
            need(2)?;
            let (v, df) = (x()?, y!()?.trunc());
            if v < 0.0 || df < 1.0 { return dax_err("CHISQ.DIST.RT arguments"); }
            n(gamma_q(df / 2.0, v / 2.0))
        }
        "CHISQ.INV" | "CHISQ.INV.RT" => {
            need(2)?;
            let (p, df) = (x()?, y!()?.trunc());
            if p < 0.0 || p >= 1.0 || df < 1.0 { return dax_err("CHISQ.INV arguments"); }
            let target = if f == "CHISQ.INV.RT" { 1.0 - p } else { p };
            n(invert(|v| chisq_cdf(v, df), target, 0.0, 10.0))
        }
        "BETA.DIST" => {
            need(4)?;
            let (v, al, be) = (x()?, y!()?, num(&a[2])?);
            let (lo, hi) = (if a.len() > 4 { num(&a[4])? } else { 0.0 }, if a.len() > 5 { num(&a[5])? } else { 1.0 });
            if al <= 0.0 || be <= 0.0 || v < lo || v > hi || lo >= hi { return dax_err("BETA.DIST arguments"); }
            let t = (v - lo) / (hi - lo);
            n(if num(&a[3])? == 0.0 { (lgamma(al + be) - lgamma(al) - lgamma(be) + (al - 1.0) * t.ln() + (be - 1.0) * (1.0 - t).ln()).exp() / (hi - lo) } else { beta_reg(t, al, be) })
        }
        "BETA.INV" => {
            need(3)?;
            let (p, al, be) = (x()?, y!()?, num(&a[2])?);
            let (lo, hi) = (if a.len() > 3 { num(&a[3])? } else { 0.0 }, if a.len() > 4 { num(&a[4])? } else { 1.0 });
            if p <= 0.0 || p >= 1.0 || al <= 0.0 || be <= 0.0 { return dax_err("BETA.INV arguments"); }
            let t = invert(|t| beta_reg(t.clamp(0.0, 1.0), al, be), p, 0.0, 1.0);
            n(lo + t.clamp(0.0, 1.0) * (hi - lo))
        }
        "CONFIDENCE.NORM" => {
            need(3)?;
            let (al, sd, sz) = (x()?, y!()?, num(&a[2])?.trunc());
            if al <= 0.0 || al >= 1.0 || sd <= 0.0 || sz < 1.0 { return dax_err("CONFIDENCE.NORM arguments"); }
            n(norm_inv(1.0 - al / 2.0) * sd / sz.sqrt())
        }
        "CONFIDENCE.T" => {
            need(3)?;
            let (al, sd, sz) = (x()?, y!()?, num(&a[2])?.trunc());
            if al <= 0.0 || al >= 1.0 || sd <= 0.0 || sz < 1.0 { return dax_err("CONFIDENCE.T arguments"); }
            if sz == 1.0 { return dax_err("CONFIDENCE.T needs at least 2 values"); }
            n(invert(|t| t_cdf(t, sz - 1.0), 1.0 - al / 2.0, -10.0, 10.0) * sd / sz.sqrt())
        }
        _ => Ok(None),
    }
}

fn x2(v: &Value) -> R<usize> {
    let p = num(v)?.trunc();
    if p < 1.0 { dax_err("position must be positive") } else { Ok(p as usize) }
}

thread_local! {
    /// Simulated user for USERNAME()/USERPRINCIPALNAME() ("Ver como > Otro usuario"); None = the default local user.
    static USER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Sets (or clears) the simulated user of the current thread; returns the previous value so callers can restore it.
pub fn set_user_name(name: Option<String>) -> Option<String> {
    USER.with(|u| std::mem::replace(&mut *u.borrow_mut(), name))
}

fn next_rand() -> f64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0);
    let mut s = STATE.load(Ordering::Relaxed);
    if s == 0 {
        s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(88172645463325252, |d| d.as_nanos() as u64) | 1;
    }
    s ^= s << 13;
    s ^= s >> 7;
    s ^= s << 17;
    STATE.store(s, Ordering::Relaxed);
    (s >> 11) as f64 / (1u64 << 53) as f64
}
