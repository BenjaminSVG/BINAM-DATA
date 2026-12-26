//! Transformaciones habituales de un usuario, sin corpus: lo esperado se calcula a mano o esta medido en oracle/m.
use pq_m::{eval_str, Value};

fn ok(src: &str) -> Value {
    eval_str(src).unwrap_or_else(|e| panic!("{src}: {e}"))
}

/// Los seis JoinKind, con claves repetidas: `Table.NestedJoin` y `Table.Join`.
#[test]
fn cada_joinkind_conserva_las_filas_que_le_tocan() {
    let a = r#"#table({"k","a"},{{1,"x"},{2,"y"},{3,"z"}})"#;
    let b = r#"#table({"j","b"},{{3,"p"},{1,"q"},{1,"r"},{4,"w"}})"#;
    for (kind, nested, flat) in [
        ("Inner", "1x:q,r|3z:p", "1xq|1xr|3zp"),
        ("LeftOuter", "1x:q,r|2y:|3z:p", "1xq|1xr|3zp|2y"),
        ("RightOuter", "1x:q,r|3z:p|:w", "1xq|1xr|3zp|w"),
        ("FullOuter", "1x:q,r|3z:p|:w|2y:", "1xq|1xr|3zp|w|2y"),
        ("LeftAnti", "2y:", "2y"),
        ("RightAnti", ":w", "w"),
    ] {
        let fila = r#"(if [k] = null then "" else Text.From([k])) & (if [a] = null then "" else [a])"#;
        let q = format!(r#"Text.Combine(Table.TransformRows(Table.NestedJoin({a}, "k", {b}, "j", "n", JoinKind.{kind}), each {fila} & ":" & Text.Combine(List.RemoveNulls([n][b]), ",")), "|")"#);
        assert_eq!(ok(&q), Value::text(nested), "NestedJoin {kind}");
        let q = format!(r#"Text.Combine(Table.TransformRows(Table.Join({a}, "k", {b}, "j", JoinKind.{kind}), each {fila} & (if [b] = null then "" else [b])), "|")"#);
        assert_eq!(ok(&q), Value::text(flat), "Join {kind}");
    }
}

#[test]
fn unir_tablas_de_miles_de_filas_no_es_cuadratico() {
    let t = std::time::Instant::now();
    let q = r#"let A = Table.FromColumns({List.Numbers(1, 20000)}, {"k"}), B = Table.FromColumns({List.Numbers(10001, 20000), List.Numbers(1, 20000)}, {"j","v"}),
        N = Table.ExpandTableColumn(Table.NestedJoin(A, {"k"}, B, {"j"}, "n", JoinKind.LeftOuter), "n", {"v"}) in {Table.RowCount(N), List.Sum(N[v])}"#;
    assert_eq!(ok(q), ok("{20000, 50005000}"));
    println!("{} ms", t.elapsed().as_millis());
    assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
}

#[test]
fn agrupar_quitar_duplicados_y_dinamizar_no_son_cuadraticos() {
    let a = r#"A = Table.FromColumns({List.Transform({1..40000}, each "c" & Text.From(Number.Mod(_, 20000))), {1..40000}}, {"k","v"})"#;
    for (q, esperado) in [
        (r#"let g = Table.Group(A, {"k"}, {{"s", each List.Sum([v])}}) in {Table.RowCount(g), List.Sum(g[s])}"#, "{20000, 800020000}"),
        (r#"{Table.RowCount(Table.Distinct(A, {"k"})), 0}"#, "{20000, 0}"),
        (r#"{List.Count(List.Distinct(A[k])), 0}"#, "{20000, 0}"),
        (r#"let p = Table.Pivot(Table.AddColumn(A, "c", each if [v] > 20000 then "x" else "y"), {"x","y"}, "c", "v") in {Table.RowCount(p), List.Sum(p[x])}"#, "{20000, 600010000}"),
        (r#"{Table.RowCount(Table.Sort(A, {{"k", Order.Descending}, {"v", Order.Ascending}})), 0}"#, "{40000, 0}"),
    ] {
        let t = std::time::Instant::now();
        assert_eq!(ok(&format!("let {a} in {q}")), ok(esperado), "{q}");
        println!("{:>6} ms {}", t.elapsed().as_millis(), q);
        assert!(t.elapsed().as_secs() < 5, "{q}: {:?}", t.elapsed());
    }
}
