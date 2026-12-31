use dax_eval::{Model, Value};
use serde_json::Value as Json;
use std::collections::HashMap;

/// Milestone M10 corpora of the real engine on AdventureWorks (oracle/model_cases4.py, oracle/info_cases.py).
/// The MAX_BAD constants are ratchets: they may only go down.
const MAX_BAD_QUERIES: usize = 0;
/// INFO.*: functions whose column list differs from the engine, or whose compared columns/rows differ (see `verified`).
const MAX_BAD_INFO: usize = 0;

#[test]
fn rollupissubtotal_rejects_too_few_arguments() {
    // Desktop 2.158, adventureworks_queries4.json (oracle/model_cases4.py).
    let mut model = Model::from_case(&serde_json::json!({"tables": {}, "relationships": [], "measures": {}})).unwrap();
    let query = r#"EVALUATE SUMMARIZE(Sales, ROLLUPADDISSUBTOTAL(Product[Category], "isT", ROLLUPISSUBTOTAL(Product[Category])), "s", SUM(Sales[Extended Amount]))"#;
    let Err(error) = model.run_dax(query) else {
        panic!("Desktop rejects ROLLUPISSUBTOTAL with one argument");
    };
    assert_eq!(
        error.0,
        "#Too few arguments were passed to the ROLLUPISSUBTOTAL function. The minimum argument count for the function is 2."
    );
}

#[derive(Debug, Clone, PartialEq)]
enum C {
    Null,
    N(f64),
    S(String),
}

fn key(r: &[C]) -> Vec<String> {
    r.iter()
        .map(|c| match c {
            C::Null => "0".into(),
            C::N(n) => format!("1{:.6e}", if n.abs() < 1e-12 { 0.0 } else { *n }),
            C::S(s) => format!("2{s}"),
        })
        .collect()
}

fn same(a: &C, b: &C) -> bool {
    match (a, b) {
        (C::N(x), C::N(y)) => (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0) || (x.is_nan() && y.is_nan()) || x == y,
        _ => a == b,
    }
}

fn cell(v: &Value) -> C {
    match v {
        Value::Blank => C::Null,
        Value::Num(n) | Value::Currency(n) => C::N(*n),
        Value::Int(n) => C::N(*n as f64),
        Value::Str(s) => C::S(s.clone().to_string()),
        Value::Bool(b) => C::S(format!("b:{b}")),
        Value::Date(d) => C::S(dax_eval::iso(*d)),
    }
}

fn jcell(j: &Json) -> C {
    match j {
        Json::Null => C::Null,
        Json::Number(n) => C::N(n.as_f64().unwrap()),
        Json::String(s) if s == "Infinity" => C::N(f64::INFINITY),
        Json::String(s) if s == "-Infinity" => C::N(f64::NEG_INFINITY),
        Json::String(s) if s == "NaN" => C::N(f64::NAN),
        Json::String(s) => C::S(s.clone()),
        Json::Bool(b) => C::S(format!("b:{b}")),
        other => C::S(other.to_string()),
    }
}

fn model() -> Option<Model> {
    if !std::path::Path::new("/w/corpus/eval/adventureworks_sales.json").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return None;
    }
    let j: Json = serde_json::from_str(&std::fs::read_to_string("/w/corpus/eval/adventureworks_sales.json").unwrap()).unwrap();
    Model::from_case(&j)
}

fn sorted(mut v: Vec<Vec<C>>) -> Vec<Vec<C>> {
    v.sort_by_key(|r| key(r));
    v
}

fn rows_equal(a: &[Vec<C>], b: &[Vec<C>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)))
}

#[test]
fn queries_match_engine() {
    let path = "/w/corpus/eval/adventureworks_queries4.json";
    let Some(mut m) = model() else { return };
    if !std::path::Path::new(path).exists() {
        eprintln!("skipped: run oracle/model_cases4.py");
        return;
    }
    let j: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = j["cases"].as_array().unwrap();
    let mut bad = vec![];
    for c in cases {
        let q = c["query"].as_str().unwrap();
        let got = m.run_dax(q);
        if c.get("error").is_some() {
            if got.is_ok() {
                bad.push(format!("{q}: engine rejects it, we accept"));
            }
            continue;
        }
        match got {
            Err(e) => bad.push(format!("{q}: {}", e.0)),
            Ok(rs) => {
                let r = &rs[0];
                let want_cols: Vec<&str> = c["columns"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
                let total = c["total"].as_u64().unwrap() as usize;
                let have = sorted(r.rows.iter().map(|x| x.iter().map(cell).collect()).collect());
                let want = sorted(c["rows"].as_array().unwrap().iter().map(|x| x.as_array().unwrap().iter().map(jcell).collect()).collect());
                if r.columns != want_cols {
                    bad.push(format!("{q}: columns {:?} vs engine {:?}", r.columns, want_cols));
                } else if r.rows.len() != total || (total <= 2000 && !rows_equal(&have, &want)) {
                    let first = have.iter().zip(&want).find(|(a, b)| !rows_equal(std::slice::from_ref(*a), std::slice::from_ref(*b))).map(|(a, b)| format!(" first diff {a:?} vs engine {b:?}")).unwrap_or_default();
                    bad.push(format!("{q}: {} rows, engine {total};{first}", r.rows.len()));
                }
            }
        }
    }
    eprintln!("queries4: {} / {} differ", bad.len(), cases.len());
    for b in bad.iter().take(if std::env::var("BINAM_VERBOSE").is_ok() { 400 } else { 60 }) {
        eprintln!("   {}", &b[..b.len().min(400)]);
    }
    assert!(bad.len() <= MAX_BAD_QUERIES, "queries4: {} > {MAX_BAD_QUERIES}", bad.len());
}

/// Columns compared per INFO function (everything else — ids, timestamps, lineage tags, storage details — is not modeled).
/// Entries are `(column, mode)`: `v` value, `n` only null / not null; names ending in `ID` that point at a table or column are
/// translated to names first (`TableID`, `FromTableID`, `FromColumnID`, `ToTableID`, `ToColumnID`, `CalculationGroupID`).
fn verified(f: &str) -> Option<&'static [(&'static str, char)]> {
    Some(match f {
        "INFO.ATTRIBUTEHIERARCHIES" => &[("ColumnID", 'v'), ("State", 'v')],
        "INFO.TABLES" => &[("Name", 'v'), ("ModelID", 'v'), ("IsHidden", 'v'), ("IsPrivate", 'v'), ("SystemFlags", 'v'), ("CalculationGroupID", 'n')],
        "INFO.COLUMNS" => &[("TableID", 'v'), ("ExplicitName", 'v'), ("ExplicitDataType", 'v'), ("IsHidden", 'v'), ("Type", 'v'), ("State", 'v'), ("SourceColumn", 'v'), ("Expression", 'v')],
        "INFO.MEASURES" => &[("TableID", 'v'), ("Name", 'v'), ("DataType", 'v'), ("Expression", 'v'), ("State", 'v'), ("IsHidden", 'v')],
        "INFO.RELATIONSHIPS" => &[("IsActive", 'v'), ("CrossFilteringBehavior", 'v'), ("FromTableID", 'v'), ("FromColumnID", 'v'), ("FromCardinality", 'v'), ("ToTableID", 'v'), ("ToColumnID", 'v'), ("ToCardinality", 'v')],
        "INFO.CALCULATIONGROUPS" => &[("TableID", 'v'), ("Precedence", 'v')],
        "INFO.CALCULATIONITEMS" => &[("Name", 'v'), ("Expression", 'v'), ("Ordinal", 'v'), ("State", 'v')],
        "INFO.HIERARCHIES" => &[("TableID", 'v'), ("Name", 'v'), ("Description", 'v'), ("IsHidden", 'v'), ("State", 'v'), ("DisplayFolder", 'v'), ("HideMembers", 'v'), ("LineageTag", 'v')],
        "INFO.LEVELS" => &[("HierarchyID", 'v'), ("Ordinal", 'v'), ("Name", 'v'), ("Description", 'v'), ("ColumnID", 'v'), ("LineageTag", 'v')],
        "INFO.PARTITIONS" => &[("TableID", 'v'), ("Name", 'v'), ("QueryDefinition", 'v'), ("State", 'v'), ("Type", 'v'), ("Mode", 'v'), ("DataView", 'v'), ("SystemFlags", 'v'), ("RangeGranularity", 'v')],
        "INFO.DATASOURCES" => &[("Name", 'v'), ("Type", 'v'), ("ConnectionString", 'v')],
        "INFO.EXPRESSIONS" => &[("Name", 'v'), ("Kind", 'v'), ("Expression", 'v')],
        "INFO.KPIS" => &[("MeasureID", 'v'), ("TargetExpression", 'v'), ("StatusExpression", 'v'), ("TrendExpression", 'v')],
        "INFO.ANNOTATIONS" => &[("ObjectID", 'v'), ("ObjectType", 'v'), ("Name", 'v'), ("Value", 'v')],
        "INFO.FUNCTIONS" => &[("FUNCTION_NAME", 'v'), ("DESCRIPTION", 'v'), ("PARAMETER_LIST", 'v'), ("RETURN_TYPE", 'v'), ("ORIGIN", 'v'), ("INTERFACE_NAME", 'v'), ("LIBRARY_NAME", 'v'), ("DLL_NAME", 'v'), ("HELP_FILE", 'v'), ("HELP_CONTEXT", 'v'), ("OBJECT", 'v'), ("CAPTION", 'v'), ("PARAMETERINFO", 'v'), ("DIRECTQUERY_PUSHABLE", 'v'), ("VISUAL_CALCULATIONS_INFO", 'v')],
        "INFO.VIEW.TABLES" => &[("Name", 'v'), ("StorageMode", 'v'), ("IsHidden", 'v'), ("CalculationGroupPrecedence", 'v')],
        "INFO.VIEW.COLUMNS" => &[("Name", 'v'), ("Table", 'v'), ("DataType", 'v'), ("IsHidden", 'v'), ("Type", 'v'), ("SourceColumn", 'v'), ("Expression", 'v')],
        "INFO.VIEW.MEASURES" => &[("Name", 'v'), ("Table", 'v'), ("DataType", 'v'), ("Expression", 'v'), ("State", 'v'), ("IsHidden", 'v')],
        "INFO.VIEW.RELATIONSHIPS" => &[("Relationship", 'v'), ("IsActive", 'v'), ("CrossFilteringBehavior", 'v'), ("FromTable", 'v'), ("FromColumn", 'v'), ("FromCardinality", 'v'), ("ToTable", 'v'), ("ToColumn", 'v'), ("ToCardinality", 'v')],
        _ => return None,
    })
}

/// id -> name maps from a result set (engine corpus or ours): tables from INFO.TABLES, columns from INFO.COLUMNS.
struct Ids {
    tables: HashMap<String, String>,
    columns: HashMap<String, String>,
    groups: HashMap<String, String>,
    measures: HashMap<String, String>,
    hierarchies: HashMap<String, String>,
}

fn id_key(c: &C) -> String {
    format!("{c:?}")
}

fn build_ids(get: &dyn Fn(&str) -> Option<(Vec<String>, Vec<Vec<C>>)>) -> Ids {
    let mut ids = Ids { tables: HashMap::new(), columns: HashMap::new(), groups: HashMap::new(), measures: HashMap::new(), hierarchies: HashMap::new() };
    let col = |cols: &[String], n: &str| cols.iter().position(|c| c == &format!("[{n}]")).unwrap();
    if let Some((c, rows)) = get("INFO.TABLES") {
        let (i, n) = (col(&c, "ID"), col(&c, "Name"));
        for r in &rows {
            ids.tables.insert(id_key(&r[i]), format!("{:?}", r[n]));
        }
        if let Some((gc, grows)) = get("INFO.CALCULATIONGROUPS") {
            let (gi, gt) = (col(&gc, "ID"), col(&gc, "TableID"));
            for r in &grows {
                ids.groups.insert(id_key(&r[gi]), ids.tables.get(&id_key(&r[gt])).cloned().unwrap_or_default());
            }
        }
    }
    if let Some((c, rows)) = get("INFO.COLUMNS") {
        let (i, t, n) = (col(&c, "ID"), col(&c, "TableID"), col(&c, "ExplicitName"));
        for r in &rows {
            ids.columns.insert(id_key(&r[i]), format!("{}.{:?}", ids.tables.get(&id_key(&r[t])).cloned().unwrap_or_default(), r[n]));
        }
    }
    if let Some((c, rows)) = get("INFO.MEASURES") {
        let (i, n) = (col(&c, "ID"), col(&c, "Name"));
        for r in &rows {
            ids.measures.insert(id_key(&r[i]), format!("{:?}", r[n]));
        }
    }
    if let Some((c, rows)) = get("INFO.HIERARCHIES") {
        let (i, t, n) = (col(&c, "ID"), col(&c, "TableID"), col(&c, "Name"));
        for r in &rows {
            ids.hierarchies.insert(id_key(&r[i]), format!("{}.{:?}", ids.tables.get(&id_key(&r[t])).cloned().unwrap_or_default(), r[n]));
        }
    }
    ids
}

fn project(f: &str, cols: &[String], rows: &[Vec<C>], ids: &Ids) -> Vec<Vec<C>> {
    let spec = verified(f).unwrap();
    let pos: Vec<usize> = spec.iter().map(|(n, _)| cols.iter().position(|c| c == &format!("[{n}]")).unwrap_or_else(|| panic!("{f}: no column {n}"))).collect();
    rows.iter()
        .map(|r| {
            let obj_type = cols.iter().position(|c| c == "[ObjectType]").map(|p| &r[p]);
            spec.iter()
                .zip(&pos)
                .map(|((n, mode), &p)| {
                    let v = &r[p];
                    if *mode == 'n' {
                        return C::S(format!("{}", matches!(v, C::Null)));
                    }
                    match *n {
                        "TableID" | "FromTableID" | "ToTableID" => C::S(ids.tables.get(&id_key(v)).cloned().unwrap_or_else(|| "?".into())),
                        "MeasureID" => C::S(ids.measures.get(&id_key(v)).cloned().unwrap_or_else(|| "?".into())),
                        "HierarchyID" => C::S(ids.hierarchies.get(&id_key(v)).cloned().unwrap_or_else(|| "?".into())),
                        // annotations point at a model (1), table (3), column (4) or measure (8) according to ObjectType
                        "ObjectID" => match obj_type {
                            Some(C::N(t)) if *t == 3.0 => C::S(ids.tables.get(&id_key(v)).cloned().unwrap_or_else(|| "?".into())),
                            Some(C::N(t)) if *t == 4.0 => C::S(ids.columns.get(&id_key(v)).cloned().unwrap_or_else(|| "?".into())),
                            Some(C::N(t)) if *t == 8.0 => C::S(ids.measures.get(&id_key(v)).cloned().unwrap_or_else(|| "?".into())),
                            _ => v.clone(),
                        },
                        "ColumnID" | "FromColumnID" | "ToColumnID" => C::S(ids.columns.get(&id_key(v)).cloned().unwrap_or_else(|| "?".into())),
                        _ => v.clone(),
                    }
                })
                .collect()
        })
        .collect()
}

#[test]
fn info_functions_match_engine() {
    let path = "/w/corpus/eval/adventureworks_info.json";
    let Some(mut m) = model() else { return };
    if !std::path::Path::new(path).exists() {
        eprintln!("skipped: run oracle/info_cases.py");
        return;
    }
    let j: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let fns = j["functions"].as_object().unwrap();
    let engine = |f: &str| -> Option<(Vec<String>, Vec<Vec<C>>)> {
        let v = fns.get(f)?;
        if v.get("error").is_some() {
            return None;
        }
        Some((v["columns"].as_array()?.iter().map(|c| c.as_str().unwrap().to_string()).collect(), v["rows"].as_array()?.iter().map(|r| r.as_array().unwrap().iter().map(jcell).collect()).collect()))
    };
    let mut ours: HashMap<String, (Vec<String>, Vec<Vec<C>>)> = HashMap::new();
    let mut bad = vec![];
    for (f, v) in fns {
        let got = m.run_dax(&format!("EVALUATE {f}()"));
        if v.get("error").is_some() {
            if got.is_ok() {
                bad.push(format!("{f}: engine rejects it, we accept"));
            }
            continue;
        }
        match got {
            Err(e) => bad.push(format!("{f}: {}", e.0)),
            Ok(rs) => {
                ours.insert(f.clone(), (rs[0].columns.clone(), rs[0].rows.iter().map(|r| r.iter().map(cell).collect()).collect()));
            }
        }
    }
    let (eng_ids, our_ids) = (build_ids(&|f| engine(f)), build_ids(&|f| ours.get(f).cloned()));
    let (mut exact_cols, mut exact_rows, mut verified_n) = (0, 0, 0);
    for (f, (cols, rows)) in &ours {
        let (ecols, mut erows) = engine(f).unwrap();
        // the function descriptions are Microsoft's text: Binam Data does not ship them (clean-room), so column DESCRIPTION is not compared
        if f == "INFO.FUNCTIONS" {
            let d = ecols.iter().position(|c| c == "Description").unwrap_or(1);
            erows.iter_mut().for_each(|r| r[d] = C::Null);
        }
        if *cols != ecols {
            bad.push(format!("{f}: columns differ: {cols:?} vs engine {ecols:?}"));
            continue;
        }
        exact_cols += 1;
        if verified(f).is_some() {
            verified_n += 1;
            let (a, b) = (sorted(project(f, cols, rows, &our_ids)), sorted(project(f, &ecols, &erows, &eng_ids)));
            if !rows_equal(&a, &b) {
                let first = a.iter().zip(&b).find(|(x, y)| !rows_equal(std::slice::from_ref(*x), std::slice::from_ref(*y))).map(|(x, y)| format!(" first diff {x:?} vs engine {y:?}")).unwrap_or_default();
                bad.push(format!("{f}: {} rows (engine {}) differ in the compared columns;{first}", rows.len(), erows.len()));
            }
        } else if rows.len() == erows.len() {
            exact_rows += 1;
        }
    }
    eprintln!("INFO.*: {exact_cols}/{} with the engine's exact columns; {verified_n} with compared values; {exact_rows} others with the same row count; {} problems", fns.len() - 5, bad.len());
    for b in &bad {
        eprintln!("   {}", &b[..b.len().min(500)]);
    }
    let with_rows = fns.values().filter(|r| r["total"].as_u64().unwrap_or(0) > 0).count();
    let errors = fns.values().filter(|r| r.get("error").is_some()).count();
    let ours_with_rows = ours.values().filter(|(_, rows)| !rows.is_empty()).count();
    eprintln!(
        "INFO.* rows / empty / errors: Desktop {with_rows} / {} / {errors}; Binam Data {ours_with_rows} / {} / {}",
        fns.len() - with_rows - errors, ours.len() - ours_with_rows, fns.len() - ours.len()
    );
    assert!(bad.len() <= MAX_BAD_INFO, "INFO: {} > {MAX_BAD_INFO}", bad.len());
}

/// Without engine metadata (any Binam Data project): one default partition per table, Binam Data user hierarchies become HIERARCHIES/LEVELS,
/// everything else (data sources, expressions, KPIs, annotations) is empty; FUNCTIONS is the engine's static list.
#[test]
fn info_defaults_without_engine_metadata() {
    let j = serde_json::json!({
        "tables": { "T": { "columns": [ { "name": "A", "dtype": "string", "values": ["x"] }, { "name": "B", "dtype": "string", "values": ["y"] } ] } },
        "relationships": [], "measures": {}, "calc_groups": {},
        "meta": { "hierarchies": [ { "table": "T", "name": "H", "levels": ["A", "B"] } ] }
    });
    let mut m = Model::from_case(&j).unwrap();
    let n = |m: &mut Model, f: &str| m.run_dax(&format!("EVALUATE {f}()")).unwrap()[0].rows.len();
    assert_eq!((n(&mut m, "INFO.PARTITIONS"), n(&mut m, "INFO.HIERARCHIES"), n(&mut m, "INFO.LEVELS")), (1, 1, 2));
    assert_eq!((n(&mut m, "INFO.DATASOURCES"), n(&mut m, "INFO.EXPRESSIONS"), n(&mut m, "INFO.KPIS"), n(&mut m, "INFO.ANNOTATIONS")), (0, 0, 0, 0));
    assert_eq!(n(&mut m, "INFO.FUNCTIONS"), 472);
    let r = m.run_dax("EVALUATE SELECTCOLUMNS(INFO.LEVELS(), \"h\", [HierarchyID], \"n\", [Name], \"c\", [ColumnID])").unwrap();
    assert!(r[0].rows.iter().all(|x| x.iter().all(|v| *v != Value::Blank)));
}

fn info_oracle() -> Option<Json> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/eval/adventureworks_info.json");
    let text = std::fs::read_to_string(path).ok()?;
    Some(serde_json::from_str::<Json>(&text).unwrap()["functions"].clone())
}

#[test]
fn info_dependencies_match_adventureworks() {
    let (Some(mut model), Some(oracle)) = (model(), info_oracle()) else { return };
    for function in ["INFO.CALCDEPENDENCY", "INFO.DEPENDENCIES"] {
        let oracle_rows = oracle[function]["rows"].as_array().unwrap();
        let output = model.run_dax(&format!("EVALUATE {function}()")).unwrap().remove(0);
        // The fixture omits SortByColumn. Relationship and database names are model identifiers.
        let normalize = |mut row: Vec<C>| {
            if matches!(&row[1], C::S(kind) if kind.ends_with("RELATIONSHIP")) {
                row[2] = C::Null;
                row[3] = C::Null;
            }
            if matches!(&row[5], C::S(kind) if kind.ends_with("RELATIONSHIP")) {
                row[7] = C::Null;
            }
            row[0] = C::Null;
            row
        };
        let expected = sorted(oracle_rows.iter()
            .filter(|row| row[1] != "ATTRIBUTE_HIERARCHY")
            .map(|row| normalize(row.as_array().unwrap().iter().map(jcell).collect())).collect());
        let actual = sorted(output.rows.iter().map(|row| normalize(row.iter().map(cell).collect())).collect());
        assert_eq!(actual, expected, "{function}");
    }

    let rels = model.run_dax(r#"EVALUATE SELECTCOLUMNS(INFO.RELATIONSHIPS(), "Name", [Name])"#).unwrap();
    let deps = model.run_dax(r#"EVALUATE SELECTCOLUMNS(FILTER(INFO.DEPENDENCIES(), [OBJECT_TYPE] = "ACTIVE_RELATIONSHIP" || [OBJECT_TYPE] = "RELATIONSHIP"), "Name", [OBJECT])"#).unwrap();
    assert!(deps[0].rows.iter().all(|row| rels[0].rows.contains(row)));

    for row in oracle["INFO.DEPENDENCIES"]["rows"].as_array().unwrap().iter().filter(|row| row[1] == "ATTRIBUTE_HIERARCHY") {
        let table = row[2].as_str().unwrap();
        let column = row[3].as_str().unwrap();
        let sort_column = row[7].as_str().unwrap();
        model.sort_by.insert((table.to_lowercase(), column.to_lowercase()), (table.to_owned(), sort_column.to_owned()));
    }
    let result = model.run_dax("EVALUATE INFO.DEPENDENCIES()").unwrap();
    assert_eq!(result[0].rows.len(), oracle["INFO.DEPENDENCIES"]["total"].as_u64().unwrap() as usize);
}

#[test]
fn info_cultures_match_explicit_model_culture() {
    let Some(oracle) = info_oracle() else { return };
    let model = Model::from_case(&serde_json::json!({
        "tables": {}, "relationships": [], "measures": {}, "meta": { "culture": "en-US" }
    })).unwrap();
    let mut model = Model::from_case(&model.to_case()).unwrap();
    let actual = model.run_dax(r#"EVALUATE SELECTCOLUMNS(INFO.CULTURES(), "ModelID", [ModelID], "Name", [Name])"#).unwrap();
    let expected: Vec<Vec<_>> = oracle["INFO.CULTURES"]["rows"].as_array().unwrap().iter().map(|row| vec![jcell(&row[1]), jcell(&row[2])]).collect();
    assert_eq!(actual[0].rows.iter().map(|row| row.iter().map(cell).collect()).collect::<Vec<Vec<_>>>(), expected);
    let same = model.run_dax(r#"EVALUATE SELECTCOLUMNS(INFO.MODEL(), "Culture", [Culture])"#).unwrap();
    assert_eq!(same[0].rows, vec![vec![Value::Str("en-US".into())]]);
}

#[test]
fn info_format_string_definition_matches_calculation_item() {
    let (Some(mut model), Some(oracle)) = (model(), info_oracle()) else { return };
    // The old AdventureWorks export predates the fmt field. Supply the measured expression as model input.
    let group = model.calc_groups.iter_mut().find(|group| group.table == "Time Intelligence").unwrap();
    group.fmts.insert("YoY %".into(), r#""0%;-0%;0%""#.into());
    let actual = model.run_dax("EVALUATE INFO.FORMATSTRINGDEFINITIONS()").unwrap().remove(0);
    let want = &oracle["INFO.FORMATSTRINGDEFINITIONS"]["rows"][0];
    assert_eq!(actual.rows.len(), 1);
    for column in [2, 3, 5, 6] {
        assert_eq!(cell(&actual.rows[0][column]), jcell(&want[column]));
    }
    let items = model.run_dax(r#"EVALUATE SELECTCOLUMNS(FILTER(INFO.CALCULATIONITEMS(), [Name] = "YoY %"), "ID", [ID], "FormatID", [FormatStringDefinitionID])"#).unwrap();
    assert_eq!(items[0].rows, vec![vec![actual.rows[0][1].clone(), actual.rows[0][0].clone()]]);
}
