use dax_eval::{Model, Query, Table, Value};
use serde_json::Value as Json;

/// DEFINE/EVALUATE/ORDER BY/START AT results of the real engine (oracle/query_cases.py): same columns, same rows, same order.
const MAX_BAD: usize = 0;

#[cfg(windows)]
#[test]
fn r112_spanish_text_collation() {
    let mut model = Model::from_case(&serde_json::json!({
        "tables": {}, "relationships": [], "measures": {}, "meta": { "culture": "es-MX" }
    })).unwrap();
    for expected in [
        "ano,anz,año,ao,cana,canz,caña,cao,Nube,Nzz,Ñandú,Oso",
        "a,å,æ,az,b,c,ç,ch,ci,cz,d,ll,lm,o,ö,ø,oz,p,ß,st,u,ü,uz,v",
        ",a b,á b,a.b,a_b,A1,a10,a2,ab,a'b,a-b",
    ] {
        // Feed the rows in reverse so preserving input order cannot pass.
        let rows = expected.split(',').rev().map(|s| format!(r#"{{"{s}"}}"#))
            .collect::<Vec<_>>().join(",");
        let query = format!(r#"DEFINE TABLE T = DATATABLE("Texto", STRING, {{{rows}}}) EVALUATE T ORDER BY T[Texto]"#);
        let result = model.run_dax(&query).unwrap();
        let expected = expected.split(',').map(|s| vec![Value::Str(s.into())])
            .collect::<Vec<_>>();
        assert_eq!(result[0].rows, expected, "{query}");
    }

    let query = r#"DEFINE TABLE T = DATATABLE("Texto", STRING, {{"nz"}, {"ñ"}, {"n"}})
        EVALUATE ROW("eq", "año" = "ano", "lt", "ñ" < "nz",
                     "min", MIN(T[Texto]), "max", MAX(T[Texto]),
                     "scalar", MAX("nz", "ñ"), "maxx", MAXX(T, T[Texto]),
                     "minx", MINX(FILTER(T, T[Texto] <> "n"), T[Texto]))"#;
    let result = model.run_dax(query).unwrap();
    let enye = Value::Str("ñ".into());
    assert_eq!(result[0].rows, vec![vec![Value::Bool(false), Value::Bool(false),
        Value::Str("n".into()), enye.clone(), enye.clone(), enye, Value::Str("nz".into())]]);
}

#[test]
#[cfg(windows)]
fn r112_spanish_collation_ties_and_distinct() {
    let mut model = Model::from_case(&serde_json::json!({
        "tables": {}, "relationships": [], "measures": {}, "meta": { "culture": "es-MX" }
    })).unwrap();
    let rows = |values: &[&str]| values.iter().map(|s| vec![Value::Str((*s).into())]).collect::<Vec<_>>();
    let result = model.run_dax(r#"EVALUATE ROW("eq", "ss" = "ß", "lt", "ss" < "ß",
        "gt", "ss" > "ß", "exact", EXACT("ss","ß"), "ae", "ae" = "æ", "oe", "oe" = "ø")"#).unwrap();
    assert_eq!(result[0].rows, vec![[true, false, false, false, true, false].map(Value::Bool).to_vec()]);
    assert_eq!(model.run_dax(r#"EVALUATE DISTINCT({"ss","ß","SS"})"#).unwrap()[0].rows, rows(&["ss", "ß"]));
    for [first, second] in [["ss", "ß"], ["ß", "ss"]] {
        let table = format!(r#"DEFINE TABLE T = DATATABLE("Texto", STRING, {{{{"{first}"}}, {{"{second}"}}}})"#);
        for direction in ["ASC", "DESC"] {
            let query = format!("{table} EVALUATE T ORDER BY T[Texto] {direction}");
            assert_eq!(model.run_dax(&query).unwrap()[0].rows, rows(&[first, second]));
        }
        let query = format!(r#"{table} EVALUATE ROW("min", MINX(T, T[Texto]), "max", MAXX(T, T[Texto]))"#);
        assert_eq!(model.run_dax(&query).unwrap()[0].rows, vec![vec![Value::Str(first.into()); 2]]);
    }
}

#[test]
fn r100_accented_text_order() {
    let mut model = Model::empty();
    let table = r#"DEFINE TABLE T = DATATABLE("Producto", STRING, {{"Teléfono"}, {"Té verde"}})"#;
    let tea = Value::Str("Té verde".into());
    let phone = Value::Str("Teléfono".into());
    // R100 records Desktop's ORDER BY and MAX. The other cases check Binam Data's
    // shared ordering across entry points.
    let cases = [
        ("EVALUATE T ORDER BY T[Producto]", vec![vec![tea.clone()], vec![phone.clone()]]),
        (r#"EVALUATE ROW("min", MIN(T[Producto]), "max", MAX(T[Producto]))"#, vec![vec![tea.clone(), phone.clone()]]),
        (r#"EVALUATE ROW("min", MIN("Té verde", "Teléfono"), "max", MAX("Té verde", "Teléfono"), "minx", MINX(T,T[Producto]), "maxx", MAXX(T,T[Producto]))"#, vec![vec![tea.clone(), phone.clone(), tea.clone(), phone.clone()]]),
        ("EVALUATE TOPN(1, T, T[Producto], ASC)", vec![vec![tea.clone()]]),
        (r#"EVALUATE ADDCOLUMNS(T, "rank", RANKX(T, T[Producto], , ASC)) ORDER BY [rank]"#, vec![vec![tea, Value::Num(1.0)], vec![phone, Value::Num(2.0)]]),
    ];
    for (query, expected) in cases {
        let result = model.run_dax(&format!("{table} {query}")).unwrap();
        assert_eq!(result[0].rows, expected, "{query}");
    }
}

#[test]
fn visual_query_orders_accented_categories() {
    let tea = Value::Str("Té verde".into());
    let phone = Value::Str("Teléfono".into());
    let mut model = Model::empty();
    model.tables.push(Table {
        name: "T".into(),
        cols: vec![("Producto".into(), vec![phone.clone(), tea.clone()])],
    });
    let query = Query {
        groups: vec![("T".into(), "Producto".into())],
        ..Query::default()
    };
    assert_eq!(
        model.query(&query).unwrap().rows,
        vec![vec![tea], vec![phone]],
    );
}

#[test]
fn visual_sum_groups_sparse_fact_rows_when_dimension_product_exceeds_limit() {
    let mut model = Model::empty();
    let keys: Vec<_> = (1..=1500).map(Value::Int).collect();
    for name in ["Clientes", "Productos"] {
        model.tables.push(Table { name: name.into(), cols: vec![("ID".into(), keys.clone())] });
    }
    model.tables.push(Table {
        name: "Ventas".into(),
        cols: vec![
            ("Cliente".into(), vec![Value::Int(1), Value::Int(1), Value::Int(2)]),
            ("Producto".into(), vec![Value::Int(5), Value::Int(5), Value::Int(9)]),
            ("Importe".into(), vec![Value::Int(10), Value::Int(20), Value::Int(40)]),
        ],
    });
    for (fk, table) in [("Cliente", "Clientes"), ("Producto", "Productos")] {
        model.add_relationship(("Ventas".into(), fk.into()), (table.into(), "ID".into())).unwrap();
    }
    model.set_measure("Total", "Ventas", "SUM(Ventas[Importe])");
    let mut q = Query {
        groups: vec![("Clientes".into(), "ID".into()), ("Productos".into(), "ID".into())],
        measures: vec![("Total".into(), "[Total]".into(), "Ventas".into())],
        ..Query::default()
    };
    let expected = vec![
        vec![Value::Int(1), Value::Int(5), Value::Int(30)],
        vec![Value::Int(2), Value::Int(9), Value::Int(40)],
    ];
    assert_eq!(model.query(&q).unwrap().rows, expected);
    q.filters = vec![("Ventas".into(), "Importe".into(), vec![Value::Int(40)])];
    assert_eq!(model.query(&q).unwrap().rows, expected[1..]);
    q.filters.clear();
    q.measures.push(("Literal".into(), "1".into(), "Ventas".into()));
    assert!(model.query(&q).unwrap_err().0.contains("Demasiadas combinaciones"));
}

fn same(v: &Value, j: &Json) -> bool {
    match (v, j) {
        (Value::Blank, Json::Null) => true,
        (Value::Int(a), Json::Number(b)) if b.is_i64() => b.as_i64() == Some(*a),
        (Value::Int(a), Json::Number(b)) => b.as_f64() == Some(*a as f64),
        (Value::Num(a) | Value::Currency(a), Json::Number(b)) => {
            let b = b.as_f64().unwrap();
            (a - b).abs() <= 1e-9 * b.abs().max(1.0)
        }
        (Value::Str(a), Json::String(b)) => a.as_ref() == b.as_str(),
        (Value::Bool(a), Json::Bool(b)) => a == b,
        (Value::Date(d), Json::String(b)) => dax_eval::iso(*d) == *b,
        _ => false,
    }
}

#[test]
fn dax_queries_match_engine() {
    if !std::path::Path::new("/w/corpus/eval/adventureworks_queries.json").exists() || !std::path::Path::new("/w/corpus/eval/adventureworks_sales.json").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }
    let model: Json = serde_json::from_str(&std::fs::read_to_string("/w/corpus/eval/adventureworks_sales.json").unwrap()).unwrap();
    let mut m = Model::from_case(&model).unwrap();
    let j: Json = serde_json::from_str(&std::fs::read_to_string("/w/corpus/eval/adventureworks_queries.json").unwrap()).unwrap();
    let mut bad = vec![];
    let cases = j["cases"].as_array().unwrap();
    for c in cases {
        let q = c["query"].as_str().unwrap();
        if c.get("error").is_some() {
            if m.run_dax(q).is_ok() {
                bad.push(format!("{q}: engine rejects it, we accept"));
            }
            continue;
        }
        match m.run_dax(q) {
            Err(e) => bad.push(format!("{q}: {}", e.0)),
            Ok(rs) => {
                let r = &rs[0];
                let want_cols: Vec<&str> = c["columns"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
                let want_rows = c["rows"].as_array().unwrap();
                if r.columns != want_cols {
                    bad.push(format!("{q}: columns {:?} vs engine {:?}", r.columns, want_cols));
                } else if r.rows.len() != c["total"].as_u64().unwrap() as usize {
                    bad.push(format!("{q}: {} rows vs engine {}", r.rows.len(), c["total"]));
                } else if let Some((i, _)) = r.rows.iter().zip(want_rows).enumerate().find(|(_, (a, b))| !a.iter().zip(b.as_array().unwrap()).all(|(x, y)| same(x, y))) {
                    bad.push(format!("{q}: first differing row {i}: {:?} vs engine {}", r.rows[i], want_rows[i]));
                }
            }
        }
    }
    eprintln!("queries: {} / {} differ", bad.len(), cases.len());
    for b in &bad {
        eprintln!("   {b}");
    }
    assert!(bad.len() <= MAX_BAD, "{} > {MAX_BAD}", bad.len());
}
