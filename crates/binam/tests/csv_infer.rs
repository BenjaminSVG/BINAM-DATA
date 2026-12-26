use binam::parse_csv;
use dax_eval::Value;

fn col(csv: &str) -> Vec<Value> {
    parse_csv(&format!("c\n{csv}")).unwrap().remove(0).1
}

// Expected readings come from the M engine (oracle/m_probe.ps1, Number.FromText / Date.FromText with en-US).
#[test]
fn numbers_follow_number_fromtext() {
    let n = |s: &str| match col(s).first() { Some(Value::Num(x)) => Some(*x), _ => None };
    assert_eq!(n("1,234.5"), Some(1234.5));
    assert_eq!(n("12%"), Some(0.12));
    assert_eq!(n("$5.25"), Some(5.25));
    assert_eq!(n("(5)"), Some(-5.0));
    assert_eq!(n("+5"), Some(5.0));
    assert_eq!(n("1e3"), Some(1000.0));
    assert_eq!(n("1,23"), Some(123.0));
    assert_eq!(n("007"), Some(7.0));
    assert_eq!(n("-$5"), Some(-5.0));
    assert_eq!(n("5-"), Some(-5.0));
    for text in ["inf", "NaN", "€5", "1-2", "e", "--5", ".", "$", "5 5", "0x10"] {
        assert!(matches!(col(text).first(), Some(Value::Str(_))), "{text} must stay text");
    }
}

#[test]
fn dates_and_booleans() {
    let is_date = |s: &str| matches!(col(s).first(), Some(Value::Date(_)));
    for ok in ["2024-03-05", "3/5/2024", "3/5/24", "2024-3-5", "2024-03-05 14:07:09", "3/5/2024 2:07 PM", "2024-03-05T14:07:09", "2024/03/05"] {
        assert!(is_date(ok), "{ok}");
    }
    for bad in ["2024-02-30", "13/5/2024", "5/13/24x", "2024-13-01", "24:00", "2024.01.02"] {
        assert!(!is_date(bad), "{bad} is not a date for en-US");
    }
    // leap years and the two-digit year pivot
    assert!(is_date("2024-02-29") && !is_date("2023-02-29") && is_date("2/29/2000") && !is_date("2/29/1900"));
    assert_eq!(col("3/5/24\n3/5/99")[0], col("2024-03-05")[0]);
    assert_eq!(col("true\nFALSE\n\nTrue"), vec![Value::Bool(true), Value::Bool(false), Value::Blank, Value::Bool(true)]);
    // one bad cell makes the whole column text
    assert!(matches!(col("1\n2\nx").first(), Some(Value::Str(_))));
    assert!(matches!(col("true\nyes").first(), Some(Value::Str(_))));
    assert!(matches!(col("1\n\n3")[1], Value::Blank));
}
