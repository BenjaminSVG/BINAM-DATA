//! Text.InferNumberType and culture-aware conversions as measured on Desktop (oracle/m/14_inferencia_tipos.txt); needs no corpus.
use pq_m::eval_str;

fn show(e: &str) -> String {
    eval_str(e).map(|v| v.show()).unwrap_or_else(|x| format!("ERR {}", x.reason))
}
fn ty(s: &str, c: &str) -> String {
    show(&format!("Table.Schema(Table.AddColumn(#table({{\"x\"}},{{{{1}}}}), \"c\", each null, Text.InferNumberType(\"{s}\",\"{c}\")))[TypeName]{{1}}"))
}

#[test]
fn infer_number_type_by_culture() {
    let t = |s, c, want: &str| assert_eq!(ty(s, c), format!("\"{want}\""), "{s} in {c}");
    t("1,5", "en-US", "Int8.Type");
    t("1,234", "en-US", "Int16.Type");
    t("1.5", "en-US", "Double.Type");
    t("12%", "en-US", "Percentage.Type");
    t("$5", "en-US", "Currency.Type");
    t("(5)", "en-US", "Int8.Type");
    t("12.0", "en-US", "Int8.Type");
    t("1e3", "en-US", "Int16.Type");
    t("9223372036854775807", "en-US", "Int64.Type");
    t("9223372036854775808", "en-US", "Double.Type");
    t("1,5", "es-ES", "Double.Type");
    t("1.5", "es-ES", "Int8.Type");
    t("1.234", "es-ES", "Int16.Type");
    t("5 €", "es-ES", "Currency.Type");
    assert!(ty("$5", "es-ES").starts_with("ERR"));
    assert!(ty("1.234,56", "en-US").starts_with("ERR"));
}

#[test]
fn conversions_use_the_culture_and_blank_is_null() {
    let n = |s: &str, c: &str| show(&format!("Table.TransformColumnTypes(#table({{\"a\"}},{{{{\"{s}\"}}}}),{{{{\"a\",type number}}}},\"{c}\"){{0}}[a]"));
    assert_eq!(n("1.5", "es-ES"), "15");
    assert_eq!(n("1,5", "es-ES"), "1.5");
    assert_eq!(n("12,5%", "en-US"), "1.25");
    assert_eq!(n("12,5%", "es-ES"), "0.125");
    assert_eq!(n("$5", "en-US"), "5");
    assert_eq!(n("", "es-ES"), "null");
    assert!(n("1 234,5", "es-ES").starts_with("ERR"));
}
