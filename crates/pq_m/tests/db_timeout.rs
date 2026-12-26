//! The evaluation time limit also bounds the database sources (own test binary: the limit is process-wide).

#[test]
fn sqlite_query_is_interrupted_by_the_time_limit() {
    pq_m::allow_files(true);
    let p = format!("{}/../../oracle/fixtures/t.db", env!("CARGO_MANIFEST_DIR"));
    pq_m::set_timeout_secs(1);
    let t = std::time::Instant::now();
    let q = "with recursive c(x) as (select 1 union all select x + 1 from c) select count(*) from c";
    let r = pq_m::eval_queries(&format!("Sqlite.Database(\"{p}\", [Query=\"{q}\"])"), &[], None);
    let el = t.elapsed();
    pq_m::set_timeout_secs(60);
    let e = r.expect_err("an endless query must be cancelled");
    assert_eq!(e.reason, "Evaluation.Timeout", "{}", e.message);
    assert!(el.as_secs() < 20, "cancelled late: {el:?}");
}
