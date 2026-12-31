use dax_eval::{fold_shape, needs, push_safe, AggKind, FoldMode, Model, Query, Value};
use serde_json::json;
use std::collections::{BTreeSet, HashSet};

fn model() -> Model {
    Model::from_case(&json!({
        "tables": {
            "Fact": { "columns": [
                { "name": "id", "values": [1, 2, 3, 4] },
                { "name": "cat", "values": ["A", "A", "B", "B"] },
                { "name": "amount", "values": [10, 20, 30, 40] },
                { "name": "cost", "values": [1, 2, 3, 4] },
                { "name": "fk", "values": [1, 1, 2, 2] },
                { "name": "unused", "values": [9, 9, 9, 9] }
            ]},
            "Dim": { "columns": [
                { "name": "id", "values": [1, 2] },
                { "name": "country", "values": ["ES", "PT"] },
                { "name": "region", "values": ["N", "S"] }
            ]}
        },
        "relationships": [
            { "from": ["Fact", "fk"], "to": ["Dim", "id"], "active": true, "both": false }
        ],
        "measures": {
            "Sales": { "home": "Fact", "expression": "SUM(Fact[amount])" },
            "Margin": { "home": "Fact", "expression": "DIVIDE([Sales], [Sales] + SUM(Fact[cost]))" },
            "Rows": { "home": "Fact", "expression": "COUNTROWS(Fact)" }
        }
    }))
    .unwrap()
}

#[test]
fn related_in_calculated_columns_keeps_physical_row_indices() {
    let mut m = model();
    for func in ["ADDCOLUMNS", "SELECTCOLUMNS"] {
        let result = m.run_dax(&format!(r#"EVALUATE {func}(FILTER(Fact, Fact[id] > 2), "x", RELATED(Dim[country]))"#)).unwrap();
        assert_eq!(result[0].rows.len(), 2);
        assert!(result[0].rows.iter().all(|r| matches!(r.last(), Some(Value::Str(s)) if s.as_ref() == "PT")));
    }
}

fn dq() -> HashSet<String> {
    HashSet::from(["fact".to_string()])
}

fn query(groups: Vec<(&str, &str)>, measures: Vec<(&str, &str, &str)>, filters: Vec<(&str, &str, Vec<Value>)>) -> Query {
    Query {
        groups: groups.into_iter().map(|(t, c)| (t.to_string(), c.to_string())).collect(),
        measures: measures.into_iter().map(|(l, d, h)| (l.to_string(), d.to_string(), h.to_string())).collect(),
        filters: filters.into_iter().map(|(t, c, v)| (t.to_string(), c.to_string(), v)).collect(),
        ..Query::default()
    }
}

fn cols(set: &BTreeSet<String>) -> Vec<String> {
    let mut v: Vec<String> = set.iter().cloned().collect();
    v.sort();
    v
}

#[test]
fn needs_prunes_columns_and_follows_measure_and_relationship_dependencies() {
    let m = model();
    let q = query(
        vec![("Dim", "country")],
        vec![("Sales", "[Sales]", "Fact"), ("Margin", "[Margin]", "Fact")],
        vec![("Fact", "cat", vec![Value::Str(("A".to_string()).into())])],
    );
    let n = needs(&m, &q, &dq()).unwrap();
    assert_eq!(cols(n.table_columns("Fact").unwrap()), vec!["amount", "cat", "cost", "fk"]);
}

#[test]
fn needs_reads_function_bodies_and_defaults() {
    let mut m = model();
    m.info_meta["USERDEFINEDFUNCTIONS"] = json!([
        {"Name": "F", "Expression": "(Dim = SUM(Fact[cost])) => G() + Dim"},
        {"Name": "G", "Expression": "() => [Sales]"},
        {"Name": "H", "Expression": "(t : TABLEREF) => SUM(t[unused])"}
    ]);
    let q = query(vec![], vec![("total", "F() + H(Fact)", "Fact")], vec![]);
    let n = needs(&m, &q, &dq()).unwrap();
    assert_eq!(cols(n.table_columns("Fact").unwrap()), vec!["amount", "cost", "unused"]);
    assert!(!push_safe(&m, &q, "Fact"));
}

#[test]
fn needs_rejects_two_directquery_tables_and_calculated_columns() {
    let mut m = model();
    m.set_table(
        "Fact2",
        vec![
            ("id".to_string(), vec![Value::Num(1.0)]),
            ("v".to_string(), vec![Value::Num(2.0)]),
        ],
    );
    let q = query(vec![("Fact", "cat"), ("Fact2", "id")], vec![], vec![]);
    let two = HashSet::from(["fact".to_string(), "fact2".to_string()]);
    assert_eq!(needs(&m, &q, &two).unwrap_err().code, "DQ040");

    let mut cm = model();
    cm.col_meta.insert(
        ("fact".to_string(), "calc".to_string()),
        dax_eval::ColMeta { kind: 2, ..Default::default() },
    );
    cm.set_table(
        "Fact",
        vec![
            ("cat".to_string(), vec![Value::Str(("A".to_string()).into())]),
            ("calc".to_string(), vec![Value::Num(1.0)]),
        ],
    );
    let q = query(vec![], vec![("x", "SUM(Fact[calc])", "Fact")], vec![]);
    assert_eq!(needs(&cm, &q, &dq()).unwrap_err().code, "DQ031");
}

#[test]
fn push_safe_follows_the_filter_closure_rule() {
    let m = model();
    let base = query(vec![("Fact", "cat")], vec![("Sales", "[Sales]", "Fact")], vec![("Fact", "cat", vec![Value::Str(("A".to_string()).into())])]);
    assert!(push_safe(&m, &base, "Fact"));

    for dax in [
        "CALCULATE(SUM(Fact[amount]), Fact[cat] = \"A\")",
        "CALCULATE(SUM(Fact[amount]), ALL(Fact))",
        "CALCULATE(SUM(Fact[amount]), ALL())",
        "CALCULATE(SUM(Fact[amount]), REMOVEFILTERS(Fact))",
        "CALCULATE(SUM(Fact[amount]), TREATAS({\"A\"}, Fact[cat]))",
        "SELECTEDVALUE(Fact[cat]) + SUM(Fact[amount])",
        "SUM(Fact[amount]) + EARLIER(Fact[cost])",
    ] {
        let q = query(vec![("Fact", "cat")], vec![("m", dax, "Fact")], vec![]);
        assert!(!push_safe(&m, &q, "Fact"), "{dax}");
    }

    for dax in [
        "CALCULATE(SUM(Fact[amount]), Dim[country] = \"ES\")",
        "CALCULATE(SUM(Fact[amount]), ALL(Dim))",
        "CALCULATE(SUM(Fact[amount]), VALUES(Dim[country]))",
    ] {
        let q = query(vec![("Fact", "cat")], vec![("m", dax, "Fact")], vec![]);
        assert!(push_safe(&m, &q, "Fact"), "{dax}");
    }
}

#[test]
fn fold_shape_accepts_own_and_related_groups_and_rejects_other_shapes() {
    let m = model();
    let own = query(vec![("Fact", "cat")], vec![("Sales", "[Sales]", "Fact"), ("Margin", "[Margin]", "Fact")], vec![]);
    let plan = fold_shape(&m, &own, "Fact").unwrap();
    assert_eq!(plan.mode, FoldMode::Own);
    assert_eq!(plan.groups[0].sql, ("Fact".to_string(), "cat".to_string()));
    assert!(plan.aggregates.iter().any(|a| a.kind == AggKind::Sum && a.column.as_ref().is_some_and(|(t, c)| t == "Fact" && c == "amount")));
    assert!(plan.aggregates.iter().any(|a| a.kind == AggKind::Sum && a.column.as_ref().is_some_and(|(t, c)| t == "Fact" && c == "cost")));

    let related = query(vec![("Dim", "country")], vec![("Sales", "[Sales]", "Fact")], vec![]);
    let plan = fold_shape(&m, &related, "Fact").unwrap();
    assert_eq!(plan.mode, FoldMode::Related);
    assert_eq!(plan.groups[0].local, ("Dim".to_string(), "country".to_string()));
    assert_eq!(plan.groups[0].sql, ("Fact".to_string(), "fk".to_string()));
    assert_eq!(plan.groups[0].rel, Some((("Fact".to_string(), "fk".to_string()), ("Dim".to_string(), "id".to_string()))));

    let avg = query(vec![("Dim", "country")], vec![("Avg", "AVERAGE(Fact[amount])", "Fact")], vec![]);
    let plan = fold_shape(&m, &avg, "Fact").unwrap();
    assert!(plan.aggregates.iter().any(|a| a.kind == AggKind::Sum && a.column.as_ref().is_some_and(|(t, c)| t == "Fact" && c == "amount")));
    assert!(plan.aggregates.iter().any(|a| a.kind == AggKind::Count && a.column.as_ref().is_some_and(|(t, c)| t == "Fact" && c == "amount")));
    assert!(!plan.aggregates.iter().any(|a| a.kind == AggKind::Average));

    for (groups, measures) in [
        (vec![("Fact", "cat")], vec![("m", "CALCULATE(SUM(Fact[amount]))", "Fact")]),
        (vec![("Fact", "cat")], vec![("m", "SUMX(Fact, Fact[amount])", "Fact")]),
        (vec![("Dim", "country")], vec![("m", "DISTINCTCOUNT(Fact[cat])", "Fact")]),
        (vec![("Dim", "region"), ("Fact", "cat")], vec![("m", "[Sales]", "Fact")]),
    ] {
        let q = query(groups, measures, vec![]);
        assert!(fold_shape(&m, &q, "Fact").is_none());
    }
}

#[test]
fn needs_includes_sort_columns_and_used_calculation_items() {
    let mut m = model();
    m.sort_by.insert(("fact".to_string(), "cat".to_string()), ("Fact".to_string(), "cost".to_string()));
    let q = query(vec![("Fact", "cat")], vec![("Sales", "[Sales]", "Fact")], vec![]);
    let n = needs(&m, &q, &dq()).unwrap();
    assert_eq!(cols(n.table_columns("Fact").unwrap()), vec!["amount", "cat", "cost"]);

    m.set_calc_group("Calc", "Item", 0, vec![
        ("Base".to_string(), "SUM(Fact[amount])".to_string(), None),
        ("Extra".to_string(), "SUM(Fact[unused])".to_string(), None),
    ]);
    let q = query(
        vec![("Fact", "cat")],
        vec![("Sales", "[Sales]", "Fact")],
        vec![("Calc", "Item", vec![Value::Str(("Extra".to_string()).into())])],
    );
    let n = needs(&m, &q, &dq()).unwrap();
    assert_eq!(cols(n.table_columns("Fact").unwrap()), vec!["amount", "cat", "cost", "unused"]);
}

#[test]
fn partial_tables_equal_full_model_for_level_two_queries() {
    let m = model();
    let q = query(
        vec![("Dim", "country")],
        vec![("Sales", "[Sales]", "Fact"), ("Margin", "[Margin]", "Fact"), ("Rows", "[Rows]", "Fact")],
        vec![("Fact", "cat", vec![Value::Str(("A".to_string()).into())])],
    );
    let n = needs(&m, &q, &dq()).unwrap();
    let fact = m.tables.iter().find(|t| t.name == "Fact").unwrap();
    let wanted = n.table_columns("Fact").unwrap();
    let cols: Vec<(String, Vec<Value>)> = wanted
        .iter()
        .map(|c| {
            let (name, values) = fact.cols.iter().find(|(n, _)| n == c).unwrap();
            (name.clone(), values.clone())
        })
        .collect();
    let partial = m.with_partial_tables(vec![("Fact".to_string(), cols)]);
    let expected = m.query(&q).unwrap();
    let actual = partial.query(&q).unwrap();
    assert_eq!(actual.columns, expected.columns);
    assert_eq!(actual.rows, expected.rows);
}
