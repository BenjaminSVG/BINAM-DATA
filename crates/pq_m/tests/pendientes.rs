//! Falsos positivos del recuento M (notes/06 §5, notes/39): estas funciones ya estan medidas contra el motor
//! (oracle/m/10_misc.txt, 11_split.txt, 13_dates_rel.txt); aqui se fija su comportamiento sin necesitar el corpus.
use pq_m::{eval_str, Value};

fn ok(src: &str) -> Value {
    eval_str(src).unwrap_or_else(|e| panic!("{src}: {e}"))
}

fn reason(src: &str) -> String {
    eval_str(src).err().unwrap_or_else(|| panic!("{src}: debia fallar")).reason
}

#[test]
fn combine_text_by_positions_medido() {
    assert_eq!(ok(r#"Combiner.CombineTextByPositions({0,4})({"ab","cd"})"#), Value::text("ab  cd"));
    assert_eq!(ok(r#"Combiner.CombineTextByPositions({0,4}, "*")({"ab","cd"})"#), Value::text("ab  cd"));
    assert_eq!(ok(r#"Combiner.CombineTextByPositions({0,1})({"abc","d"})"#), Value::text("ad"));
    assert_eq!(ok(r#"Combiner.CombineTextByPositions({0,2}, "-")({"ab"})"#), Value::text("ab"));
    assert_eq!(reason(r#"Combiner.CombineTextByPositions({4,0})({"ab","cd"})"#), "Expression.Error");
}

#[test]
fn is_in_previous_day_medido() {
    pq_m::pin_clock_utc(2026, 10, 29, 18);
    assert_eq!(ok("Date.IsInPreviousDay(5)"), Value::Bool(false));
    assert_eq!(ok("Date.IsInPreviousDay(#date(2020,1,1))"), Value::Bool(false));
    assert_eq!(ok("Date.IsInPreviousDay(Date.AddDays(Date.From(DateTime.FixedLocalNow()), -1))"), Value::Bool(true));
    assert_eq!(ok("Date.IsInPreviousDay(Date.From(DateTime.FixedLocalNow()))"), Value::Bool(false));
}

#[test]
fn fixed_local_now_no_es_cero() {
    assert_eq!(ok("DateTime.FixedLocalNow() > #datetime(2024,1,1,0,0,0)"), Value::Bool(true));
    assert_eq!(ok("DateTime.FixedLocalNow() = DateTime.FixedLocalNow()"), Value::Bool(true));
}

#[test]
fn value_versions_medido() {
    assert_eq!(reason("Value.Versions(1)"), "Expression.Error");
    assert_eq!(reason("Value.Firewall(1)"), "Expression.Error");
}
