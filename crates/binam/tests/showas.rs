// «Mostrar valor como» en el motor (campo `show` de la medida en /api/query): cada modo de porcentaje se valida contra la
// medida DAX equivalente DIVIDE([m], CALCULATE([m], ALL(...))) evaluada por el propio motor. No medido contra Desktop: ver notes/16-mostrar-valor-como.md.
use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, body: Value) -> (u16, Value) {
    let r = app.handle("POST", "/api/query", body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn sample() -> App {
    let mut a = App::new();
    a.load_sample();
    a
}

fn col(r: &Value, c: usize) -> Vec<Option<f64>> {
    r["rows"].as_array().unwrap().iter().map(|x| x[c].as_f64()).collect()
}

fn same(a: &[Option<f64>], b: &[Option<f64>], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}: filas");
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        match (x, y) {
            (Some(x), Some(y)) => assert!((x - y).abs() < 1e-9 * y.abs().max(1.0), "{what} fila {i}: {x} vs {y}"),
            _ => assert_eq!(x, y, "{what} fila {i}"),
        }
    }
}

#[test]
fn percent_modes_match_equivalent_dax() {
    let mut a = sample();
    let g2 = json!([["Productos", "Categoria"], ["Calendario", "Año"]]);
    let g3 = json!([["Productos", "Categoria"], ["Productos", "Subcategoria"], ["Calendario", "Año"]]);
    for m in ["Ventas", "Margen %"] {
        let d = |all: &str| json!({ "dax": format!("DIVIDE([{m}], CALCULATE([{m}], {all}))"), "label": "d" });
        let cat = "ALL(Productos[Categoria])";
        let sub = "ALL(Productos[Subcategoria])";
        let yr = "ALL(Calendario[Año])";
        // (groups, nrow, mode, equivalent ALL list)
        let cases = [
            (&g2, 2, "pct", format!("{cat}, {yr}")),
            (&g2, 1, "pct", format!("{cat}, {yr}")),
            (&g2, 1, "pctcol", cat.to_string()),
            (&g2, 1, "pctrow", yr.to_string()),
            (&g2, 1, "pctparent", cat.to_string()),
            (&g3, 2, "pctparent", sub.to_string()),
            (&g3, 2, "pctrow", format!("{yr}")),
            (&g3, 2, "pctcol", yr.to_string()),
        ];
        for (g, nrow, mode, all) in cases {
            // pctrow with nrow=2 divides by the total of rows (category+subcategory) across years; pctcol by the year total
            let all = match (mode, nrow, g.as_array().unwrap().len()) {
                ("pctrow", 2, 3) => format!("{yr}"),
                ("pctcol", 2, 3) => format!("{cat}, {sub}"),
                _ => all,
            };
            let (s1, got) = call(&mut a, json!({ "groups": g, "measures": [{ "name": m, "show": mode }], "nrow": nrow, "limit": 500 }));
            assert_eq!(s1, 200, "{got}");
            let (s2, want) = call(&mut a, json!({ "groups": g, "measures": [d(&all)], "limit": 500 }));
            assert_eq!(s2, 200, "{want}");
            let n = g.as_array().unwrap().len();
            same(&col(&got, n), &col(&want, n), &format!("{m} {mode} nrow={nrow} ng={n}"));
        }
    }
}

#[test]
fn percent_respects_filters_and_sums_to_one() {
    let mut a = sample();
    let f = json!([{ "table": "Productos", "column": "Categoria", "values": ["Bicicletas"] }]);
    let (_, all) = call(&mut a, json!({ "groups": [["Calendario", "Año"]], "measures": [{ "name": "Ventas", "show": "pct" }], "filters": f }));
    let s: f64 = col(&all, 1).iter().flatten().sum();
    assert!((s - 1.0).abs() < 1e-9, "suma {s}");
}

#[test]
fn sequence_modes_walk_the_rows() {
    let mut a = sample();
    let g = json!([["Productos", "Subcategoria"]]);
    let (_, base) = call(&mut a, json!({ "groups": g, "measures": [{ "name": "Ventas" }] }));
    let v: Vec<f64> = col(&base, 1).into_iter().map(|x| x.unwrap()).collect();
    assert!(v.len() >= 3);
    let run = |a: &mut App, mode: &str| col(&call(a, json!({ "groups": g, "measures": [{ "name": "Ventas", "show": mode }] })).1, 1);
    let n = v.len();
    let opt = |f: &dyn Fn(usize) -> Option<f64>| (0..n).map(f).collect::<Vec<_>>();
    same(&run(&mut a, "diffprev"), &opt(&|i| (i > 0).then(|| v[i] - v[i - 1])), "diffprev");
    same(&run(&mut a, "diffnext"), &opt(&|i| (i + 1 < n).then(|| v[i] - v[i + 1])), "diffnext");
    same(&run(&mut a, "difffirst"), &opt(&|i| Some(v[i] - v[0])), "difffirst");
    same(&run(&mut a, "difflast"), &opt(&|i| Some(v[i] - v[n - 1])), "difflast");
    same(&run(&mut a, "pctdiffprev"), &opt(&|i| (i > 0).then(|| (v[i] - v[i - 1]) / v[i - 1].abs())), "pctdiffprev");
    same(&run(&mut a, "running"), &opt(&|i| Some(v[..=i].iter().sum())), "running");
    same(&run(&mut a, "rank"), &opt(&|i| Some(1.0 + v.iter().filter(|o| **o > v[i]).count() as f64)), "rank");
}

#[test]
fn sequence_restarts_per_series_and_bad_mode_is_rejected() {
    let mut a = sample();
    let g = json!([["Calendario", "Año"], ["Productos", "Categoria"]]);
    let (_, r) = call(&mut a, json!({ "groups": g, "measures": [{ "name": "Ventas", "show": "diffprev" }], "nrow": 1 }));
    let mut seen = std::collections::HashSet::new();
    for x in r["rows"].as_array().unwrap() {
        if seen.insert(x[1].as_str().unwrap()) {
            assert!(x[2].is_null(), "la primera fila de cada serie no tiene anterior: {x}");
        }
    }
    assert!(seen.len() >= 2 && r["rows"].as_array().unwrap().iter().any(|x| !x[2].is_null()));
    let (st, _) = call(&mut a, json!({ "groups": [], "measures": [{ "name": "Ventas", "show": "bogus" }] }));
    assert_eq!(st, 400);
    let (st, plain) = call(&mut a, json!({ "groups": [], "measures": [{ "name": "Ventas", "show": "pct" }] }));
    assert_eq!(st, 200);
    assert_eq!(plain["rows"][0][0].as_f64(), Some(1.0));
}
