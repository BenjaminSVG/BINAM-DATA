//! Calculation groups: creation through /api/calcgroup, items evaluated with SELECTEDMEASURE / ISSELECTEDMEASURE / SELECTEDMEASURENAME,
//! precedence between groups, dynamic format strings and persistence. Expected values were measured in Power BI Desktop 2.159 (notes/17).
use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}
fn csv(app: &mut App, name: &str, text: &str) {
    let r = app.handle("POST", &format!("/api/import/csv?name={name}"), text.as_bytes());
    assert_eq!(r.status, 200);
}
fn dax(a: &mut App, q: &str) -> Value {
    let (st, r) = call(a, "POST", "/api/dax", json!({ "query": q }));
    assert_eq!(st, 200, "{q}: {r}");
    r["results"][0].clone()
}
fn scalar(a: &mut App, expr: &str) -> f64 {
    dax(a, &format!("EVALUATE ROW(\"x\", {expr})"))["rows"][0][0].as_f64().unwrap_or(f64::NAN)
}

/// Won = 7, Lost = 5 per the data below; measures [Won], [Lost], [Rate].
fn model() -> App {
    let mut a = App::new();
    csv(&mut a, "S", "cat;won;lost\nx;3;2\ny;4;3\n");
    for (n, e) in [("Won", "SUM(S[won])"), ("Lost", "SUM(S[lost])"), ("Rate", "DIVIDE([Won], [Won] + [Lost])")] {
        assert_eq!(call(&mut a, "POST", "/api/measures", json!({ "name": n, "home": "S", "expression": e })).0, 200);
    }
    a
}
fn group(a: &mut App, body: Value) -> (u16, Value) {
    call(a, "POST", "/api/calcgroup", body)
}
fn items() -> Value {
    json!([
        { "name": "Actual", "expr": "SELECTEDMEASURE()" },
        { "name": "Doble", "expr": "SELECTEDMEASURE() * 2" },
        { "name": "Nombrado", "expr": "IF(SELECTEDMEASURENAME() = \"Won\", SELECTEDMEASURE() * 10, IF(ISSELECTEDMEASURE([Lost], [Rate]), -SELECTEDMEASURE(), SELECTEDMEASURE()))" }
    ])
}

#[test]
fn create_group_items_and_selectedmeasure_family() {
    let mut a = model();
    let (st, m) = group(&mut a, json!({ "name": "Tiempo", "column": "Columna", "items": items() }));
    assert_eq!(st, 200, "{m}");
    // the model lists it (precedence 0 for the first group, items in order) and the table has one row per item + a hidden Ordinal
    assert_eq!(m["calcgroups"][0]["table"], "Tiempo");
    assert_eq!(m["calcgroups"][0]["precedence"], 0);
    assert_eq!(m["calcgroups"][0]["items"].as_array().unwrap().len(), 3);
    let t = m["tables"].as_array().unwrap().iter().find(|t| t["name"] == "Tiempo").unwrap();
    assert_eq!(t["rows"], 3);
    assert_eq!(t["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Columna", "Ordinal"]);
    assert_eq!(m["meta"]["cols"]["Tiempo[Ordinal]"]["hidden"], true);
    // each item through CALCULATE (Desktop: Won 7282 -> 14564 / 72820; Lost -> 14770 / -7385; Rate negated)
    assert_eq!(scalar(&mut a, "CALCULATE([Won], Tiempo[Columna] = \"Actual\")"), 7.0);
    assert_eq!(scalar(&mut a, "CALCULATE([Won], Tiempo[Columna] = \"Doble\")"), 14.0);
    assert_eq!(scalar(&mut a, "CALCULATE([Won], Tiempo[Columna] = \"Nombrado\")"), 70.0);
    assert_eq!(scalar(&mut a, "CALCULATE([Lost], Tiempo[Columna] = \"Nombrado\")"), -5.0);
    assert_eq!(scalar(&mut a, "CALCULATE([Rate], Tiempo[Columna] = \"Nombrado\")"), -(7.0 / 12.0));
    // two selected items = no item applies (Desktop returns the plain measure)
    assert_eq!(scalar(&mut a, "CALCULATE([Won], TREATAS({\"Doble\", \"Nombrado\"}, Tiempo[Columna]))"), 7.0);
    // outside an item the functions fail with the engine's messages
    for (f, msg) in [
        ("ISSELECTEDMEASURE([Won])", "There is no measure reference in the current context that can be used by ISSELECTEDMEASURE."),
        ("SELECTEDMEASURENAME()", "There is no measure reference in the current context that can be used by SELECTEDMEASURENAME."),
        ("SELECTEDMEASURE()", "There is no measure reference in the current context to be applied as SELECTEDMEASURE."),
        ("SELECTEDMEASUREFORMATSTRING()", "SELECTEDMEASUREFORMATSTRING misused. There is no measure reference in the current context."),
        ("ISSELECTEDMEASURE()", "Too few arguments were passed to the ISSELECTEDMEASURE function. The minimum argument count for the function is 1."),
    ] {
        let (st, r) = call(&mut a, "POST", "/api/dax", json!({ "query": format!("EVALUATE ROW(\"x\", {f})") }));
        let text = r.to_string();
        assert!(st != 200 || r["results"][0]["error"].is_string() || text.contains("error"), "{f}: {r}");
        assert!(text.contains(msg), "{f}: {text}");
    }
    // visual axis: the group column in rows evaluates every item, ordered by Ordinal
    let (_, q) = call(&mut a, "POST", "/api/query", json!({ "groups": [["Tiempo", "Columna"]], "measures": [{ "name": "Won" }, { "name": "Lost" }] }));
    assert_eq!(q["rows"], json!([["Actual", 7.0, 5.0], ["Doble", 14.0, 10.0], ["Nombrado", 70.0, -5.0]]));
}

#[test]
fn items_can_be_reordered_renamed_and_deleted() {
    let mut a = model();
    group(&mut a, json!({ "name": "G", "column": "C", "items": items() }));
    // reorder: Nombrado first; the sort column drives the visual axis
    let reordered = json!([items()[2].clone(), items()[0].clone(), items()[1].clone()]);
    let (st, _) = group(&mut a, json!({ "name": "G", "column": "C", "items": reordered, "replace": true }));
    assert_eq!(st, 200);
    let (_, q) = call(&mut a, "POST", "/api/query", json!({ "groups": [["G", "C"]], "measures": [{ "name": "Won" }] }));
    assert_eq!(q["rows"].as_array().unwrap().iter().map(|r| r[0].as_str().unwrap()).collect::<Vec<_>>(), ["Nombrado", "Actual", "Doble"]);
    // without replace a second create with the same name is refused; so is a clash with an ordinary table, a duplicate item or bad DAX
    assert_eq!(group(&mut a, json!({ "name": "G", "column": "C", "items": items() })).0, 400);
    assert_eq!(group(&mut a, json!({ "name": "S", "column": "C", "items": items() })).0, 400);
    assert_eq!(group(&mut a, json!({ "name": "H", "column": "C", "items": [{ "name": "a", "expr": "SELECTEDMEASURE()" }, { "name": "A", "expr": "SELECTEDMEASURE()" }] })).0, 400);
    assert_eq!(group(&mut a, json!({ "name": "H", "column": "C", "items": [{ "name": "a", "expr": "SELECTEDMEASURE( +" }] })).0, 400);
    assert_eq!(group(&mut a, json!({ "name": "H", "column": "C", "items": [{ "name": "a", "expr": "SELECTEDMEASURE()", "fmt": "IF(" }] })).0, 400);
    assert_eq!(group(&mut a, json!({ "name": "H", "column": "C", "items": [] })).0, 400);
    assert_eq!(group(&mut a, json!({ "name": "H", "column": "Ordinal", "items": items() })).0, 400);
    // rename the table and the column keeping the items (old = previous name)
    let (st, m) = group(&mut a, json!({ "name": "G2", "column": "C2", "old": "G", "items": items() }));
    assert_eq!(st, 200, "{m}");
    assert!(m["tables"].as_array().unwrap().iter().all(|t| t["name"] != "G"));
    assert_eq!(m["calcgroups"].as_array().unwrap().len(), 1);
    assert_eq!(scalar(&mut a, "CALCULATE([Won], G2[C2] = \"Doble\")"), 14.0);
    // delete: the group, its table and its metadata are gone, measures evaluate plainly again
    let (st, m) = call(&mut a, "DELETE", "/api/calcgroup?name=G2", Value::Null);
    assert_eq!(st, 200);
    assert_eq!(m["calcgroups"], json!([]));
    assert!(m["tables"].as_array().unwrap().iter().all(|t| t["name"] != "G2"));
    assert!(m["meta"]["cols"].get("G2[C2]").is_none());
    assert_eq!(call(&mut a, "DELETE", "/api/calcgroup?name=G2", Value::Null).0, 404);
}

#[test]
fn precedence_nests_the_higher_group_outside() {
    let mut a = model();
    group(&mut a, json!({ "name": "A", "column": "ca", "items": [{ "name": "Doble", "expr": "SELECTEDMEASURE() * 2" }, { "name": "Nombrado", "expr": "IF(SELECTEDMEASURENAME() = \"Won\", SELECTEDMEASURE() * 10, SELECTEDMEASURE())" }] }));
    let (_, m) = group(&mut a, json!({ "name": "B", "column": "cb", "items": [{ "name": "Mas", "expr": "SELECTEDMEASURE() + 1" }] }));
    // Desktop: the first group has precedence 0 and the next one 1; the model lists the highest first
    assert_eq!(m["calcgroups"].as_array().unwrap().iter().map(|g| g["table"].as_str().unwrap()).collect::<Vec<_>>(), ["B", "A"]);
    assert_eq!(m["calcgroups"][0]["precedence"], 1);
    // B (precedence 1) is outside: Mas(Doble(m)) = 2m + 1 (measured 14565 for 7282)
    assert_eq!(scalar(&mut a, "CALCULATE([Won], A[ca] = \"Doble\", B[cb] = \"Mas\")"), 15.0);
    assert_eq!(scalar(&mut a, "CALCULATE([Won], B[cb] = \"Mas\")"), 8.0);
    assert_eq!(scalar(&mut a, "CALCULATE([Won], A[ca] = \"Nombrado\", B[cb] = \"Mas\")"), 71.0);
    assert_eq!(scalar(&mut a, "CALCULATE([Lost], A[ca] = \"Nombrado\", B[cb] = \"Mas\")"), 6.0);
    // raise A to 5: now A is outside, Doble(Mas(m)) = (m + 1) * 2 (measured 14566) and SELECTEDMEASURENAME still names the real measure
    let ai = json!([{ "name": "Doble", "expr": "SELECTEDMEASURE() * 2" }, { "name": "Nombrado", "expr": "IF(SELECTEDMEASURENAME() = \"Won\", SELECTEDMEASURE() * 10, SELECTEDMEASURE())" }]);
    let (st, m) = group(&mut a, json!({ "name": "A", "column": "ca", "items": ai, "replace": true, "precedence": 5 }));
    assert_eq!(st, 200);
    assert_eq!(m["calcgroups"][0]["table"], "A");
    assert_eq!(scalar(&mut a, "CALCULATE([Won], A[ca] = \"Doble\", B[cb] = \"Mas\")"), 16.0);
    assert_eq!(scalar(&mut a, "CALCULATE([Won], A[ca] = \"Nombrado\", B[cb] = \"Mas\")"), 80.0);
    // both columns on the axis of a visual: every combination, measured per item pair
    let (_, q) = call(&mut a, "POST", "/api/query", json!({ "groups": [["A", "ca"], ["B", "cb"]], "measures": [{ "name": "Won" }] }));
    assert_eq!(q["rows"], json!([["Doble", "Mas", 16.0], ["Nombrado", "Mas", 80.0]]));
}

#[test]
fn dynamic_format_string_per_item_and_nesting() {
    let mut a = model();
    call(&mut a, "PUT", "/api/meta", json!({ "measures": { "Won": { "fmt": { "s": "#,0" } } } }));
    let it = json!([
        { "name": "Actual", "expr": "SELECTEDMEASURE()" },
        { "name": "Pct", "expr": "SELECTEDMEASURE()", "fmt": "IF(ISSELECTEDMEASURE([Won]), \"0.0%\", SELECTEDMEASUREFORMATSTRING())" },
        { "name": "Hereda", "expr": "SELECTEDMEASURE()", "fmt": "SELECTEDMEASUREFORMATSTRING() & \" u\"" }
    ]);
    let (st, m) = group(&mut a, json!({ "name": "F", "column": "c", "items": it }));
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["calcgroups"][0]["items"][1]["fmt"], "IF(ISSELECTEDMEASURE([Won]), \"0.0%\", SELECTEDMEASUREFORMATSTRING())");
    assert!(m["calcgroups"][0]["items"][0]["fmt"].is_null());
    // the visual answer carries the per-row, per-measure dynamic format (null = the measure's own)
    let (_, q) = call(&mut a, "POST", "/api/query", json!({ "groups": [["F", "c"]], "measures": [{ "name": "Won" }, { "name": "Lost" }] }));
    assert_eq!(q["rows"].as_array().unwrap().len(), 3);
    assert_eq!(q["fmts"], json!([[null, null], ["0.0%", null], ["#,0 u", " u"]]));
    // without any dynamic item no `fmts` is sent
    let (_, q2) = call(&mut a, "POST", "/api/query", json!({ "groups": [["S", "cat"]], "measures": [{ "name": "Won" }] }));
    assert!(q2.get("fmts").is_none());
    // INFO.* shows the definition like Desktop (ObjectType 47, State 1) and links the item to it
    let r = dax(&mut a, "EVALUATE SELECTCOLUMNS(INFO.CALCULATIONITEMS(), \"n\", [Name], \"f\", [FormatStringDefinitionID], \"o\", [Ordinal])");
    assert_eq!(r["rows"][0][1], Value::Null);
    assert!(r["rows"][1][1].as_f64().unwrap() > 0.0);
    let r = dax(&mut a, "EVALUATE SELECTCOLUMNS(INFO.FORMATSTRINGDEFINITIONS(), \"t\", [ObjectType], \"e\", [Expression], \"s\", [State])");
    assert_eq!(r["rows"].as_array().unwrap().len(), 2);
    assert_eq!(r["rows"][0][0].as_f64(), Some(47.0));
    assert_eq!(r["rows"][0][2].as_f64(), Some(1.0));
    // nesting: the outer group's format expression sees the inner group's format through SELECTEDMEASUREFORMATSTRING()
    group(&mut a, json!({ "name": "G", "column": "d", "items": [{ "name": "Euro", "expr": "SELECTEDMEASURE()", "fmt": "\"\" & SELECTEDMEASUREFORMATSTRING() & \" EUR\"" }] }));
    let (_, q) = call(&mut a, "POST", "/api/query", json!({ "groups": [["F", "c"], ["G", "d"]], "measures": [{ "name": "Won" }] }));
    assert_eq!(q["fmts"], json!([["#,0 EUR"], ["0.0% EUR"], ["#,0 u EUR"]]));
}

#[test]
fn groups_survive_project_roundtrip_with_formats() {
    let mut a = model();
    group(&mut a, json!({ "name": "P", "column": "c", "precedence": 7, "items": [{ "name": "Uno", "expr": "SELECTEDMEASURE()" }, { "name": "Dos", "expr": "SELECTEDMEASURE() * 2", "fmt": "\"0.00\"" }] }));
    let (_, prj) = call(&mut a, "GET", "/api/project", Value::Null);
    assert_eq!(prj["calc_groups"]["P"]["prec"], 7);
    assert_eq!(prj["calc_groups"]["P"]["items"]["Dos"]["fmt"], "\"0.00\"");
    assert_eq!(prj["calc_groups"]["P"]["items"]["Dos"]["ord"], 1);
    let mut b = App::new();
    assert_eq!(call(&mut b, "POST", "/api/project", prj).0, 200);
    let (_, m) = call(&mut b, "GET", "/api/model", Value::Null);
    assert_eq!(m["calcgroups"][0]["items"][1], json!({ "name": "Dos", "expr": "SELECTEDMEASURE() * 2", "fmt": "\"0.00\"" }));
    assert_eq!(scalar(&mut b, "CALCULATE([Won], P[c] = \"Dos\")"), 14.0);
    let (_, q) = call(&mut b, "POST", "/api/query", json!({ "groups": [["P", "c"]], "measures": [{ "name": "Won" }] }));
    assert_eq!(q["fmts"], json!([[null], ["0.00"]]));
}
