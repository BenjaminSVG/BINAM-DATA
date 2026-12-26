use dax_eval::{with_eval_interrupt, Model, Rel, Value};
use std::{
    cell::Cell,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[test]
fn expensive_aggregate_releases_its_worker_after_deadline() {
    let (done, result) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let mut model = Model::empty();
        model.set_table(
            "Sales",
            vec![(
                "Amount".into(),
                (0..60_000).map(|i| Value::Num(f64::from(i))).collect(),
            )],
        );
        let checks = Cell::new(0);
        let deadline = Cell::new(None);
        let error = with_eval_interrupt(
            move || {
                checks.set(checks.get() + 1);
                if checks.get() == 5 {
                    deadline.set(Some(Instant::now() + Duration::from_millis(20)));
                }
                deadline.get().is_some_and(|limit| Instant::now() >= limit)
            },
            || {
                model
                    .run_dax(
                        "EVALUATE SUMMARIZECOLUMNS(Sales[Amount], \"Total\", SUM(Sales[Amount]))",
                    )
                    .unwrap_err()
            },
        );
        assert_eq!(error.0, "DAX evaluation interrupted");
        assert!(model.run_dax("EVALUATE ROW(\"Ready\", 1)").is_ok());
        done.send(()).unwrap();
    });
    result.recv_timeout(Duration::from_secs(5)).unwrap();
    worker.join().unwrap();
}

#[test]
fn group_combinations_over_the_cap_fail_instead_of_truncating() {
    let column = |n: i32| (0..n).map(|i| Value::Num(f64::from(i))).collect::<Vec<_>>();
    for (left, right, fits) in [(20, 100_000, true), (3, 666_667, false)] {
        let mut model = Model::empty();
        model.set_table("A", vec![("X".into(), column(left))]);
        model.set_table("B", vec![("Y".into(), column(right))]);
        let result = model.run_dax("EVALUATE SUMMARIZECOLUMNS(A[X], B[Y])");
        assert_eq!(result.is_ok(), fits, "{left} x {right}");
    }
}

#[test]
fn row_producing_functions_stop_when_interrupted_even_inside_iferror() {
    let numbers = |n: i32| (0..n).map(|i| Value::Num(f64::from(i))).collect::<Vec<_>>();
    let mut model = Model::empty();
    model.set_table("A", vec![("X".into(), numbers(3000))]);
    model.set_table("B", vec![("Y".into(), numbers(3000))]);
    // same key in every row on both sides: the natural join produces 3000 x 3000 rows
    for table in ["L", "R"] {
        model.set_table(table, vec![("K".into(), vec![Value::Num(1.0); 3000])]);
    }
    model.set_table("D", vec![("Day".into(), vec![Value::Date(0), Value::Date(2_900_000 * 86400)])]);
    model.rels.push(Rel { from: ("L".into(), "K".into()), to: ("R".into(), "K".into()), active: true, both: false });
    for table in [
        "CROSSJOIN(A, B)",
        "GENERATE(A, B)",
        "NATURALINNERJOIN(L, R)",
        "CALENDAR(DATE(1900, 1, 1), DATE(9999, 12, 31))",
        "CALENDARAUTO()",
    ] {
        for query in [
            format!("EVALUATE ROW(\"n\", COUNTROWS({table}))"),
            format!("EVALUATE ROW(\"n\", IFERROR(COUNTROWS({table}), 0))"),
        ] {
            let checks = Cell::new(0);
            let start = Instant::now();
            let error = with_eval_interrupt(
                move || {
                    checks.set(checks.get() + 1);
                    checks.get() > 3
                },
                || model.run_dax(&query).unwrap_err(),
            );
            assert_eq!(error.0, "DAX evaluation interrupted", "{query}");
            assert!(start.elapsed() < Duration::from_secs(5), "{query}");
        }
    }
}
