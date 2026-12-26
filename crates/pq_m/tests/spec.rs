use pq_m::run;

fn ok(src: &str, want: &str) {
    match run(src) {
        Ok(got) => assert_eq!(got, want, "{src}"),
        Err(e) => panic!("{src}: {e}"),
    }
}

#[test]
fn basics() {
    ok("1 + 2 * 3", "7");
    ok("{1, 2, 3}", "{1, 2, 3}");
    ok("let a = 1, b = a + 1 in b", "2");
    ok("[a = 1, b = a + 1][b]", "2");
    ok("each _ + 1", "function");
    ok("(x) => x * 2", "function");
    ok("List.Transform({1,2,3}, each _ * 2)", "{2, 4, 6}");
    ok("try error \"x\" otherwise 5", "5");
    ok("null ?? 3", "3");
    ok("{1..4}", "{1, 2, 3, 4}");
    ok("Number.Round(2.5)", "2");
}

#[test]
fn m_default_text_order_is_ordinal() {
    ok(r#"Value.Compare("Teléfono", "Té verde")"#, "-1");
    ok(r#"List.Sort({"Té verde", "Teléfono"})"#, r#"{"Teléfono", "Té verde"}"#);
    ok(r#"List.Max({"Té verde", "Teléfono"})"#, r#""Té verde""#);
    ok(r#"Table.Sort(#table({"Producto"}, {{"Té verde"}, {"Teléfono"}}), "Producto")[Producto]"#, r#"{"Teléfono", "Té verde"}"#);
}

#[test]
fn evaluation_timeout_is_enforced_and_not_swallowed() {
    // runs on a fresh thread: the limit and the deadline are per evaluation
    pq_m::set_timeout_secs(1);
    let t = std::time::Instant::now();
    let r = pq_m::eval_queries("try List.Count(List.Transform({1..19000000}, each _ + 1)) otherwise -1", &[], None);
    let el = t.elapsed();
    pq_m::set_timeout_secs(60);
    let e = r.expect_err("must time out, not be swallowed by try/otherwise");
    assert_eq!(e.reason, "Evaluation.Timeout");
    assert!(e.message.contains("límite de tiempo"), "{}", e.message);
    assert!(el.as_secs() < 20, "cancelled late: {el:?}");
}
