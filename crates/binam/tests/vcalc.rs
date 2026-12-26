use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, body: Value) -> (u16, Value) {
    let r = app.handle("POST", "/api/query", body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn app() -> App {
    let mut a = App::new();
    assert_eq!(a.handle("POST", "/api/import/csv?name=T", b"g;v\na;10\nb;20\nc;\nd;40\n").status, 200);
    a
}

// No oracle: Desktop's engine only accepts these inside a visual. Values follow the documented semantics.
#[test]
fn visual_calculations_follow_documented_semantics() {
    let mut a = app();
    let q = |a: &mut App, vc: Value| call(a, json!({ "groups": [["T", "g"]], "measures": [{ "agg": "SUM", "table": "T", "column": "v", "label": "V" }], "order": { "col": 0 }, "vcalcs": vc }));
    let (st, r) = q(&mut a, json!([
        { "label": "Acum", "expr": "RUNNINGSUM([V])" },
        { "label": "Prom2", "expr": "MOVINGAVERAGE([V], 2)" },
        { "label": "Ant", "expr": "PREVIOUS([V])" },
        { "label": "Sig", "expr": "NEXT([V])" },
        { "label": "Prim", "expr": "FIRST([V])" },
        { "label": "Ult", "expr": "LAST([V])" },
        { "label": "Delta", "expr": "[V] - PREVIOUS([V])" },
        { "label": "PctAcum", "expr": "DIVIDE([Acum], LAST([Acum]))" },
    ]));
    assert_eq!(st, 200, "{r}");
    // c has no value: the visual drops rows whose measures are all blank, leaving a, b, d
    assert_eq!(r["columns"], json!(["g", "V", "Acum", "Prom2", "Ant", "Sig", "Prim", "Ult", "Delta", "PctAcum"]));
    let rows: Vec<Vec<Option<f64>>> = r["rows"].as_array().unwrap().iter().map(|row| row.as_array().unwrap().iter().skip(1).map(|c| c.as_f64()).collect()).collect();
    assert_eq!(rows[0], [Some(10.0), Some(10.0), Some(10.0), None, Some(20.0), Some(10.0), Some(40.0), Some(10.0), Some(10.0 / 70.0)]);
    assert_eq!(rows[1], [Some(20.0), Some(30.0), Some(15.0), Some(10.0), Some(40.0), Some(10.0), Some(40.0), Some(10.0), Some(30.0 / 70.0)]);
    assert_eq!(rows[2], [Some(40.0), Some(70.0), Some(30.0), Some(20.0), None, Some(10.0), Some(40.0), Some(20.0), Some(1.0)]);
    // errors are 400 with a message, never panics
    for bad in ["RUNNINGSUM(", "NOPE([V])", "[Zz] + 1", "MOVINGAVERAGE([V], 0)", "PREVIOUS([V], [V])", "\"x\""] {
        let (st, r) = q(&mut a, json!([{ "label": "X", "expr": bad }]));
        assert_eq!(st, 400, "{bad}: {r}");
    }
}

// Same: documented semantics, not measured in Desktop (notes/22-calculo-visual.md).
#[test]
fn visual_calculations_extended_functions() {
    let mut a = App::new();
    assert_eq!(a.handle("POST", "/api/import/csv?name=S", b"y;q;v\n2024;1;10\n2024;2;30\n2024;3;20\n2025;1;5\n2025;2;15\n").status, 200);
    let q = |a: &mut App, vc: Value, hide: Value| call(a, json!({ "groups": [["S", "y"], ["S", "q"]], "measures": [{ "agg": "SUM", "table": "S", "column": "v", "label": "V" }], "order": { "col": 0 }, "vcalcs": vc, "hide": hide }));
    let col = |r: &Value, k: usize| -> Vec<Option<f64>> { r["rows"].as_array().unwrap().iter().map(|row| row[k].as_f64()).collect() };
    let (st, r) = q(&mut a, json!([
        { "label": "RunY", "expr": "RUNNINGSUM([V], LOWESTPARENT)" },
        { "label": "RunAll", "expr": "RUNNINGSUM([V], NONE)" },
        { "label": "Rk", "expr": "RANK(SKIP, ROWS, ORDERBY([V], DESC))" },
        { "label": "RkD", "expr": "RANK(DENSE, ROWS, LOWESTPARENT)" },
        { "label": "Tot", "expr": "COLLAPSEALL([V], ROWS)" },
        { "label": "Par", "expr": "DIVIDE([V], COLLAPSE([V], ROWS))" },
        { "label": "Look", "expr": "LOOKUP([V], [q], 2, [y], 2025)" },
        { "label": "Lvl", "expr": "ISATLEVEL([y]) + ISATLEVEL([V])" },
        { "label": "Win", "expr": "SUMX(RANGE(-1), [V])" },
        { "label": "Rest", "expr": "SUMX(RANGE(1), [V])" },
        { "label": "PrevY", "expr": "PREVIOUS([V], 1, PARTITIONBY([y]))" },
        { "label": "Mx", "expr": "IF([V] >= 15, MAX([V], 20), BLANK())" },
    ]), json!([]));
    assert_eq!(st, 200, "{r}");
    let f = |v: &[f64]| v.iter().map(|x| Some(*x)).collect::<Vec<_>>();
    assert_eq!(col(&r, 3), f(&[10.0, 40.0, 60.0, 5.0, 20.0]));
    assert_eq!(col(&r, 4), f(&[10.0, 40.0, 60.0, 65.0, 80.0]));
    assert_eq!(col(&r, 5), f(&[4.0, 1.0, 2.0, 5.0, 3.0]));
    assert_eq!(col(&r, 6), f(&[1.0, 2.0, 3.0, 1.0, 2.0]));
    assert_eq!(col(&r, 7), f(&[80.0; 5]));
    assert_eq!(col(&r, 8), f(&[10.0 / 60.0, 30.0 / 60.0, 20.0 / 60.0, 5.0 / 20.0, 15.0 / 20.0]));
    assert_eq!(col(&r, 9), f(&[15.0; 5]));
    assert_eq!(col(&r, 10), f(&[1.0; 5]));
    assert_eq!(col(&r, 11), f(&[10.0, 40.0, 50.0, 25.0, 20.0]));
    assert_eq!(col(&r, 12), f(&[40.0, 50.0, 25.0, 20.0, 15.0]));
    assert_eq!(col(&r, 13), vec![None, Some(10.0), Some(30.0), None, Some(5.0)]);
    assert_eq!(col(&r, 14), vec![None, Some(30.0), Some(20.0), None, Some(20.0)]);
    // hidden fields stay usable by later calculations but leave the result; groups are never hidden
    let (st, r) = q(&mut a, json!([{ "label": "Acum", "expr": "RUNNINGSUM([V])" }]), json!(["V", "y"]));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["columns"], json!(["y", "q", "Acum"]));
    for bad in ["RUNNINGSUM([V], COLUMNS)", "RANK(SKIP, BOGUS)", "LOOKUP([V], [y])", "ISATLEVEL(1)", "SUM([V], RANGE())", "SUM([V], RANGE(-1))", "RANK(DENSE, ORDERBY([V]), LOWESTPARENT)", "RANK(SKIP, ROWS, ORDERBY([V]), IGNORE)", "SUMX(RANGE(1, ABS), [V])", "SUM(RANGE(1))", "REMAINING()", "EXPAND([V], ROWS)", "   "] {
        let (st, r) = q(&mut a, json!([{ "label": "X", "expr": bad }]), json!([]));
        assert_eq!(st, 400, "{bad}: {r}");
    }
}

// Measured in Desktop 2.159 (notes/23-medicion-final.md): RANK() with no ORDERBY follows the axis order, ties share rank
// (SKIP leaves a gap, DENSE does not), logical results are booleans, SUM takes one argument and windows use SUMX(RANGE()).
#[test]
fn visual_calculations_measured_in_desktop() {
    let mut a = App::new();
    assert_eq!(a.handle("POST", "/api/import/csv?name=M", b"g;v\na;3\nb;3\nc;3\nd;2\ne;8\n").status, 200);
    let q = |a: &mut App, vc: Value| call(a, json!({ "groups": [["M", "g"]], "measures": [{ "agg": "SUM", "table": "M", "column": "v", "label": "V" }], "order": { "col": 0 }, "vcalcs": vc }));
    let (st, r) = q(&mut a, json!([
        { "label": "R0", "expr": "RANK()" },
        { "label": "Sk", "expr": "RANK(SKIP, ROWS, ORDERBY([V], DESC))" },
        { "label": "De", "expr": "RANK(DENSE, ROWS, ORDERBY([V], DESC))" },
        { "label": "L", "expr": "ISATLEVEL([g])" },
        { "label": "W", "expr": "SUMX(RANGE(2), [V])" },
        { "label": "B", "expr": "[V] > 2" },
    ]));
    assert_eq!(st, 200, "{r}");
    let col = |k: usize| -> Vec<Value> { r["rows"].as_array().unwrap().iter().map(|row| row[k].clone()).collect() };
    assert_eq!(col(2), [1, 2, 3, 4, 5].map(|x| json!(x as f64)));
    assert_eq!(col(3), [2, 2, 2, 5, 1].map(|x| json!(x as f64)));
    assert_eq!(col(4), [2, 2, 2, 3, 1].map(|x| json!(x as f64)));
    assert_eq!(col(5), vec![json!(true); 5]);
    assert_eq!(col(6), [9, 8, 13, 10, 8].map(|x| json!(x as f64)));
    assert_eq!(col(7), vec![json!(true), json!(true), json!(true), json!(false), json!(true)]);
    for (bad, msg) in [("SUM([V], RANGE(-1))", "maximum argument count"), ("REMAINING()", "REMAINING"), ("SUMX(RANGE(1, ABS), [V])", "Blanks parameter"), ("RANK(SKIP, ROWS, ORDERBY([V]), LOWESTPARENT)", "RESET"), ("EXPAND([V], ROWS)", "unique")] {
        let (st, r) = q(&mut a, json!([{ "label": "X", "expr": bad }]));
        assert_eq!(st, 400, "{bad}: {r}");
        assert!(r.to_string().contains(msg), "{bad}: {r}");
    }
}

// Matrix (notes/25-medicion-vcalc2.md): measured in Desktop 2.159 on Product Category > Product x Sales Stage.
#[test]
fn matrix_visual_calculations_use_columns_and_totals() {
    let mut a = App::new();
    assert_eq!(a.handle("POST", "/api/import/csv?name=S", b"y;q;v\n2024;1;10\n2024;2;30\n2024;3;20\n2025;1;5\n2025;2;15\n").status, 200);
    let q = |a: &mut App, vc: Value, hide: Value| call(a, json!({ "groups": [["S", "y"], ["S", "q"]], "matrix": 1, "measures": [{ "agg": "SUM", "table": "S", "column": "v", "label": "V" }], "vcalcs": vc, "hide": hide }));
    let (st, r) = q(&mut a, json!([
        { "label": "RunC", "expr": "RUNNINGSUM([V], COLUMNS)" },
        { "label": "Pct", "expr": "DIVIDE([V], COLLAPSE([V], COLUMNS))" },
        { "label": "RunR", "expr": "RUNNINGSUM([V])" },
        { "label": "Lvl", "expr": "ISATLEVEL([q])" },
        { "label": "Dif", "expr": "[V] - PREVIOUS([V], COLUMNS)" },
    ]), json!([]));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["columns"], json!(["y", "q", "V", "RunC", "Pct", "RunR", "Lvl", "Dif"]));
    let cell = |y: i64, qq: i64| r["rows"].as_array().unwrap().iter().find(|x| x[0].as_f64() == Some(y as f64) && x[1].as_f64() == Some(qq as f64)).unwrap().clone();
    // COLUMNS accumulates along the columns of the row; ROWS down the column
    assert_eq!(cell(2024, 1)[3].as_f64(), Some(10.0));
    assert_eq!(cell(2024, 2)[3].as_f64(), Some(40.0));
    assert_eq!(cell(2024, 3)[3].as_f64(), Some(60.0));
    assert_eq!(cell(2025, 2)[3].as_f64(), Some(20.0));
    assert_eq!(cell(2024, 2)[4].as_f64(), Some(0.5));
    assert_eq!(cell(2025, 1)[5].as_f64(), Some(15.0));
    assert_eq!(cell(2025, 2)[7].as_f64(), Some(10.0));
    assert_eq!(cell(2024, 1)[7].as_f64(), Some(10.0));
    assert_eq!(cell(2024, 1)[6], json!(true));
    // totals: the column total evaluates the calculation with its own axis (single member), the row total sits after the last column
    let t = &r["mtot"];
    assert_eq!(t["rows"][0][1], json!(60.0));
    assert_eq!(t["rows"][0][2], json!(60.0));
    assert_eq!(t["rows"][0][3], json!(1.0));
    assert_eq!(t["rows"][0][4], json!(60.0));
    assert_eq!(t["cols"][0][1], json!(15.0));
    assert_eq!(t["cols"][0][4], json!(15.0));
    assert_eq!(t["grand"][0], json!(80.0));
    // COLUMNS outside a matrix is an error with a message
    let (st, r) = call(&mut a, json!({ "groups": [["S", "y"]], "measures": [{ "agg": "SUM", "table": "S", "column": "v", "label": "V" }], "vcalcs": [{ "label": "X", "expr": "RUNNINGSUM([V], COLUMNS)" }] }));
    assert_eq!(st, 400, "{r}");
    // a hidden field leaves the matrix totals too
    let (st, r) = q(&mut a, json!([{ "label": "C", "expr": "[V] * 2" }]), json!(["V"]));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["columns"], json!(["y", "q", "C"]));
    assert_eq!(r["mtot"]["grand"], json!([160.0]));
}
