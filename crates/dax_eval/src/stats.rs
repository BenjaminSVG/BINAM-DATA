//! Statistical aggregations over numbers (MEDIAN, STDEV, VAR, PERCENTILE, GEOMEAN, PRODUCT) shared by the column and iterator forms.

use crate::{Unsupported, Value};

type R<T> = Result<T, Unsupported>;

fn err<T>(m: &str) -> R<T> {
    Err(Unsupported(format!("#{m}")))
}

fn sorted(v: &[f64]) -> Vec<f64> {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    s
}

pub fn percentile(v: &[f64], k: f64, exclusive: bool) -> R<f64> {
    if v.is_empty() {
        return Ok(f64::NAN);
    }
    let s = sorted(v);
    let n = s.len() as f64;
    let pos = if exclusive {
        if k <= 0.0 || k >= 1.0 || k < 1.0 / (n + 1.0) || k > n / (n + 1.0) {
            return err("PERCENTILE.EXC: k out of range");
        }
        k * (n + 1.0) - 1.0
    } else {
        if !(0.0..=1.0).contains(&k) {
            return err("PERCENTILE.INC: k out of range");
        }
        k * (n - 1.0)
    };
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    Ok(s[lo] + (s[hi] - s[lo]) * (pos - lo as f64))
}

pub fn variance(v: &[f64], sample: bool) -> R<f64> {
    let n = v.len();
    if n == 0 || (sample && n < 2) {
        return err("not enough values");
    }
    let mean = v.iter().sum::<f64>() / n as f64;
    Ok(v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / if sample { (n - 1) as f64 } else { n as f64 })
}

/// `name` is the DAX function name without the X suffix decision (e.g. "MEDIAN", "STDEV.S", "PERCENTILE.INC", "GEOMEAN", "PRODUCT").
/// `k` is the percentile argument. Blank result for no values (engine behavior).
pub fn aggregate(name: &str, v: &[f64], k: Option<f64>) -> R<Value> {
    if v.is_empty() {
        return Ok(Value::Blank);
    }
    Ok(Value::Num(match name {
        "MEDIAN" => percentile(v, 0.5, false)?,
        "STDEV.S" => variance(v, true)?.sqrt(),
        "STDEV.P" => variance(v, false)?.sqrt(),
        "VAR.S" => variance(v, true)?,
        "VAR.P" => variance(v, false)?,
        "PERCENTILE.INC" => percentile(v, k.ok_or_else(|| Unsupported("percentile k".into()))?, false)?,
        "PERCENTILE.EXC" => percentile(v, k.ok_or_else(|| Unsupported("percentile k".into()))?, true)?,
        "GEOMEAN" => {
            if v.iter().any(|x| *x <= 0.0) {
                return err("GEOMEAN needs positive values");
            }
            (v.iter().map(|x| x.ln()).sum::<f64>() / v.len() as f64).exp()
        }
        "PRODUCT" => v.iter().product(),
        other => return Err(Unsupported(format!("statistic {other}"))),
    }))
}

/// Maps iterator function names (MEDIANX, STDEVX.S, ...) to the statistic they compute.
pub fn x_to_plain(f: &str) -> Option<&'static str> {
    Some(match f {
        "MEDIANX" => "MEDIAN",
        "STDEVX.S" => "STDEV.S",
        "STDEVX.P" => "STDEV.P",
        "VARX.S" => "VAR.S",
        "VARX.P" => "VAR.P",
        "PERCENTILEX.INC" => "PERCENTILE.INC",
        "PERCENTILEX.EXC" => "PERCENTILE.EXC",
        "GEOMEANX" => "GEOMEAN",
        "PRODUCTX" => "PRODUCT",
        _ => return None,
    })
}

pub const COLUMN_STATS: &[&str] = &["MEDIAN", "STDEV.S", "STDEV.P", "VAR.S", "VAR.P", "PERCENTILE.INC", "PERCENTILE.EXC", "GEOMEAN", "PRODUCT"];
