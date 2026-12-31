//! `read_case` + `from_case_read` dan el mismo modelo que leer el documento entero, también con archivos raros o rotos.

use dax_eval::{read_case, Model};
use serde_json::{json, Value as Json};

fn check(text: &str) {
    let whole: Result<Json, _> = serde_json::from_str(text);
    match (whole, read_case(text.as_bytes())) {
        (Ok(doc), Ok((light, cells))) => {
            let (a, b) = (Model::from_case(&doc), Model::from_case_read(&light, cells));
            assert_eq!(a.map(|m| m.to_case().to_string()), b.map(|m| m.to_case().to_string()), "{text}");
            // fuera de las celdas, el documento no cambia
            let strip = |mut j: Json| {
                if let Some(tables) = j.get_mut("tables").and_then(Json::as_object_mut) {
                    for t in tables.values_mut() {
                        for c in t.get_mut("columns").and_then(Json::as_array_mut).into_iter().flatten() {
                            if let Some(c) = c.as_object_mut() {
                                c.remove("values");
                            }
                        }
                    }
                }
                j
            };
            assert_eq!(strip(doc), strip(light), "{text}");
        }
        (Err(a), Err(b)) => assert_eq!(a.to_string(), b.to_string(), "{text}"),
        (a, b) => panic!("{text}: {:?} / {:?}", a.is_ok(), b.map(|_| ())),
    }
}

fn case(columns: Json) -> String {
    json!({"tables": {"T": {"columns": columns}}, "relationships": [], "measures": {}, "values": [1], "report": {"values": [2], "tables": 3}}).to_string()
}

#[test]
fn every_kind_of_cell() {
    check(&case(json!([
        {"name": "a", "values": [null, true, -1, 9007199254740993u64, 18446744073709551615u64, 0.1, 1e300, "x", "x", {"date": "2024-02-29"}, {"date": "no"}, {"otra": 1}, [1, [2]]]},
        {"name": "b", "values": []},
        {"name": "c", "values": 0},
        {"name": "d", "values": "texto"},
        {"name": "e", "values": {"date": "2024-01-01"}},
        {"name": "f", "values": null},
        {"name": "g", "values": 1.5},
        {"name": "h", "values": false},
        {"name": "i"},
        7, "col", null, [ {"values": [1]} ]
    ])));
}

#[test]
fn odd_shapes_duplicated_keys_and_broken_files() {
    for text in [
        r#"{"tables":{"T":{"columns":[{"name":"a","values":[1],"values":0}]}},"relationships":[],"measures":{}}"#,
        r#"{"tables":{"T":{"columns":[{"name":"a","values":0,"values":[2]}]}},"relationships":[],"measures":{}}"#,
        r#"{"tables":{"T":{"columns":[{"name":"a","values":[1]}]},"T":{"columns":[{"name":"b","values":[2]}]}},"relationships":[],"measures":{}}"#,
        r#"{"tables":{"T":{"columns":[{"name":"a","values":[1]}]}},"tables":5,"relationships":[],"measures":{}}"#,
        r#"{"tables":{"T":5,"U":{"columns":{"values":[1]}},"V":[]},"relationships":[],"measures":{}}"#,
        r#"{"tables":[{"columns":[{"values":[1]}]}]}"#,
        r#"{"tables":{}}"#,
        r#"[1,2]"#,
        r#"7"#,
        r#""tables""#,
        "",
        "{",
        r#"{"tables":{"T":{"columns":[{"values":[1,"#,
        r#"{"tables":{}} sobra"#,
        r#"{"tables":{"T":{"columns":[{"values":[1e400]}]}}}"#,
        r#"{"tables":{"T":{"columns":[{"values":[NaN]}]}}}"#,
    ] {
        check(text);
    }
    // anidamiento hostil: se rechaza igual, sin agotar la pila
    for open in ["[", r#"{"a":"#] {
        check(&format!(r#"{{"tables":{{"T":{{"columns":[{{"values":[{}"#, open.repeat(100_000)));
        check(&open.repeat(100_000));
    }
}
