//! Las sumas por grupo hechas en una sola pasada dan exactamente lo mismo que calcular cada combinación por separado.

use dax_eval::{group_scans, set_group_scan, Model, Query, Value};

fn model() -> Model {
    let mut m = Model::empty();
    let t = |s: &str| Value::Str(s.into());
    let n = Value::Num;
    let rows = 600;
    let col = |f: &dyn Fn(usize) -> Value| (0..rows).map(f).collect::<Vec<_>>();
    m.set_table("F", vec![
        // `p9` no existe en D (fila en blanco) y hay claves vacías
        ("prod".into(), col(&|i| if i % 41 == 0 { Value::Blank } else { t(&format!("p{}", i % 10)) })),
        ("zona".into(), col(&|i| [t("norte"), t("Norte"), t("sur"), Value::Blank][i % 4].clone())),
        // céntimos, enteros enormes, -0.0, NaN, infinito y blancos
        ("x".into(), col(&|i| match i % 13 { 0 => n(1e16), 1 => n(-0.0), 2 => Value::Blank, 3 => n(0.1), 4 => n(0.2), 5 => n(-1e16), _ => n(i as f64 * 0.01) })),
        ("raro".into(), col(&|i| if i % 97 == 0 { n(f64::NAN) } else if i % 89 == 0 { n(f64::INFINITY) } else { n(1.5) })),
        ("ent".into(), col(&|i| if i % 7 == 0 { Value::Blank } else { Value::Int(i as i64 + 9_007_199_254_740_000) })),
        ("din".into(), col(&|i| Value::Currency(i as f64 + 0.05))),
        ("fecha".into(), col(&|i| Value::Date(86_400 * (i as i64 % 30)))),
        ("txt".into(), col(&|i| if i == 500 { t("x") } else { n(2.0) })),
        ("log".into(), col(&|i| Value::Bool(i % 2 == 0))),
    ]);
    m.set_table("D", vec![
        ("prod".into(), (0..9).map(|i| t(&format!("P{i}"))).chain([t("sin-ventas")]).collect()),
        ("cat".into(), vec![t("a"), t("b"), t("a"), Value::Blank, t("c"), t("a"), t("b"), t("c"), t("a"), t("z")]),
        ("marca".into(), (0..10).map(|i| t(&format!("m{}", i % 3))).collect()),
    ]);
    m.set_table("Z", vec![("zona".into(), vec![t("norte"), t("sur"), t("este")]), ("resp".into(), vec![t("Ana"), t("Beto"), t("Ana")])]);
    m.add_relationship(("F".into(), "prod".into()), ("D".into(), "prod".into())).unwrap();
    m.add_relationship(("F".into(), "zona".into()), ("Z".into(), "zona".into())).unwrap();
    m
}

fn ask(m: &Model, q: &Query, scan: bool) -> String {
    set_group_scan(scan);
    let out = match m.query(q) {
        Ok(r) => format!("{:?} {:?} {} {:?}", r.columns, r.rows, r.truncated, r.fmts),
        Err(e) => format!("error: {}", e.0),
    };
    set_group_scan(true);
    out
}

fn query(groups: &[(&str, &str)], measures: &[&str], filters: Vec<(&str, &str, Vec<Value>)>) -> Query {
    Query {
        groups: groups.iter().map(|(t, c)| (t.to_string(), c.to_string())).collect(),
        measures: measures.iter().enumerate().map(|(i, e)| (format!("m{i}"), e.to_string(), "F".to_string())).collect(),
        filters: filters.into_iter().map(|(t, c, v)| (t.to_string(), c.to_string(), v)).collect(),
        order: None,
        limit: 0,
    }
}

const GROUPS: &[&[(&str, &str)]] = &[
    &[],
    &[("F", "zona")],
    &[("F", "prod")],
    &[("D", "cat")],
    &[("D", "prod")],
    &[("Z", "resp")],
    &[("D", "cat"), ("D", "marca")],
    &[("D", "cat"), ("F", "zona")],
    &[("D", "cat"), ("Z", "resp")],
    &[("F", "fecha"), ("D", "cat")],
];

fn filters() -> Vec<Vec<(&'static str, &'static str, Vec<Value>)>> {
    let t = |s: &str| Value::Str(s.into());
    vec![
        vec![],
        vec![("D", "cat", vec![t("a"), t("b")])],
        vec![("D", "cat", vec![Value::Blank])],
        vec![("D", "marca", vec![t("m1")])],
        vec![("F", "zona", vec![t("norte")])],
        vec![("F", "zona", vec![t("no hay")])],
    ]
}

#[test]
fn one_pass_equals_combination_by_combination() {
    let m = model();
    let supported = [
        "SUM(F[x])", "SUM(F[raro])", "SUM(F[ent])", "SUM(F[din])", "SUM(F[fecha])", "SUMX(F, F[x] * F[din])",
        "SUMX(F, F[x] + F[ent])", "SUMX(F, F[x] / F[x])", "COUNTROWS(F)",
    ];
    // estas dan error en algunos grupos: el camino nuevo debe rendirse y dejar el error de siempre
    let failing = ["SUM(F[txt])", "SUM(F[log])"];
    let other = ["SUM(F[x]) + 1", "AVERAGE(F[x])", "SUMX(FILTER(F, F[x] > 0), F[x])"];
    let mut used = 0;
    for groups in GROUPS {
        for filter in filters() {
            for measure in supported.iter().chain(&failing).chain(&other) {
                let q = query(groups, &[measure], filter.clone());
                let before = group_scans();
                let fast = ask(&m, &q, true);
                used += group_scans() - before;
                assert_eq!(fast, ask(&m, &q, false), "{groups:?} {filter:?} {measure}");
                if other.contains(measure) {
                    assert_eq!(group_scans(), before, "{measure} no está cubierto");
                }
            }
            let q = query(groups, &["SUM(F[x])", "COUNTROWS(F)", "SUMX(F, F[din] - F[x])"], filter.clone());
            assert_eq!(ask(&m, &q, true), ask(&m, &q, false), "{groups:?} {filter:?} varias medidas");
        }
    }
    assert!(used > 300, "el camino nuevo casi no se usó: {used}");
}

#[test]
fn measures_by_name_and_unsupported_shapes() {
    let mut m = model();
    m.measures.insert("ventas".into(), ("F".into(), "SUMX(F, F[x] * F[din])".into()));
    m.measures.insert("alias".into(), ("F".into(), "[ventas]".into()));
    for groups in GROUPS {
        let q = query(groups, &["[alias]", "[ventas]"], vec![]);
        let before = group_scans();
        assert_eq!(ask(&m, &q, true), ask(&m, &q, false), "{groups:?}");
        assert!(group_scans() > before, "{groups:?}");
    }
    // con un filtro en los dos sentidos el grupo de la dimensión ya no se deduce fila a fila
    m.rels[0].both = true;
    m.invalidate();
    for groups in GROUPS {
        let q = query(groups, &["[ventas]"], vec![]);
        assert_eq!(ask(&m, &q, true), ask(&m, &q, false), "{groups:?} en los dos sentidos");
    }
}

#[test]
fn blank_and_repeated_keys_on_the_one_side() {
    for extra in [Value::Blank, Value::Str("P1".into())] {
        let mut m = model();
        let d = m.tables.iter_mut().find(|t| t.name == "D").unwrap();
        d.cols[0].1.push(extra.clone());
        d.cols[1].1.push(Value::Str("extra".into()));
        d.cols[2].1.push(Value::Str("m9".into()));
        m.invalidate();
        for groups in GROUPS {
            for filter in filters() {
                let q = query(groups, &["SUM(F[x])", "COUNTROWS(F)"], filter.clone());
                assert_eq!(ask(&m, &q, true), ask(&m, &q, false), "{extra:?} {groups:?} {filter:?}");
            }
        }
    }
}

#[test]
fn uneven_columns_keep_the_old_path_instead_of_panicking() {
    let mut m = Model::empty();
    m.set_table("T", vec![("id".into(), vec![Value::Num(1.0), Value::Num(2.0)]), ("x".into(), vec![Value::Num(7.0)])]);
    let q = query(&[], &["SUM(T[x])"], vec![]);
    let before = group_scans();
    assert_eq!(ask(&m, &q, true), ask(&m, &q, false));
    assert_eq!(group_scans(), before);
}

#[test]
fn text_is_read_with_the_model_culture_on_a_new_thread() {
    std::thread::spawn(|| {
        let mut m = Model::empty();
        m.info_meta = serde_json::json!({ "_culture": "es-ES" });
        m.set_table("T", vec![
            ("g".into(), vec![Value::Str("A".into())]),
            ("t".into(), vec![Value::Str("1,5".into())]),
            ("x".into(), vec![Value::Num(1.0)]),
        ]);
        let q = query(&[("T", "g")], &["SUMX(T, T[t] + T[x])"], vec![]);
        let fast = ask(&m, &q, true);
        assert!(fast.contains("2.5"), "{fast}");
        assert_eq!(fast, ask(&m, &q, false));
    })
    .join()
    .unwrap();
}
