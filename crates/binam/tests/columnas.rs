use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn app() -> App {
    let mut a = App::new();
    a.open_project(&json!({
        "tables": {
            "V": { "columns": [{"name": "Id", "values": [1, 2]}, {"name": "Total", "values": [10, 20]}] },
            "C": { "columns": [{"name": "Id", "values": [1, 2]}, {"name": "Zona", "values": ["N", "S"]}] }
        },
        "relationships": [{"from": ["V", "Id"], "to": ["C", "Id"]}],
        "measures": {"Suma": {"home": "V", "expression": "SUM(V[Total]) + SUMX(V, [Total])"}},
        "meta": {"cols": {"V[Total]": {"desc": "neto"}}, "roles": [{"name": "r", "filters": {"V": "[Total] > 0"}}]},
        "queries": [{"name": "V", "m": "viejo"}],
        "report": {"pages": [{"id": "p", "name": "P", "visuals": [{"id": "v", "type": "table", "x": 0, "y": 0, "w": 4, "h": 4,
            "fields": {"values": [{"type": "column", "table": "V", "column": "Total"}]}}]}]}
    })).unwrap();
    a
}

#[test]
fn renombrar_columna_actualiza_referencias() {
    let mut a = app();
    let (st, m) = call(&mut a, "POST", "/api/columns/rename", json!({"table": "V", "from": "Total", "to": "Neto", "m": "nuevo"}));
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["measures"][0]["expression"], "SUM(V[Neto]) + SUMX(V, [Neto])");
    assert_eq!(m["meta"]["cols"]["V[Neto]"]["desc"], "neto");
    assert_eq!(m["meta"]["roles"][0]["filters"]["V"], "[Neto] > 0");
    assert_eq!(m["queries"][0]["m"], "nuevo");
    let (_, r) = call(&mut a, "GET", "/api/report", Value::Null);
    assert_eq!(r["pages"][0]["visuals"][0]["fields"]["values"][0]["column"], "Neto");
    let (st, _) = call(&mut a, "POST", "/api/columns/rename", json!({"table": "V", "from": "Neto", "to": "id"}));
    assert_eq!(st, 400, "nombre repetido");
}

#[test]
fn eliminar_columna_y_tabla_se_pueden_deshacer() {
    let mut a = app();
    let (st, m) = call(&mut a, "POST", "/api/columns/delete", json!({"table": "V", "column": "Id"}));
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["relationships"].as_array().unwrap().len(), 0);
    let (st, m) = call(&mut a, "DELETE", "/api/table?name=V", Value::Null);
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["measures"].as_array().unwrap().len(), 0);
    let (st, m) = call(&mut a, "POST", "/api/undo_delete", Value::Null);
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["measures"][0]["name"], "Suma");
    assert_eq!(m["queries"][0]["name"], "V");
    let (st, m) = call(&mut a, "POST", "/api/undo_delete", Value::Null);
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["relationships"].as_array().unwrap().len(), 1);
    assert_eq!(m["tables"].as_array().unwrap().iter().find(|t| t["name"] == "V").unwrap()["columns"][0]["name"], "Id");
    assert_eq!(call(&mut a, "POST", "/api/undo_delete", Value::Null).0, 400);
}

#[test]
fn no_se_deshace_si_el_modelo_cambio() {
    let mut a = app();
    assert_eq!(call(&mut a, "DELETE", "/api/table?name=C", Value::Null).0, 200);
    assert_eq!(call(&mut a, "POST", "/api/measures", json!({"name": "n", "home": "V", "expression": "1"})).0, 200);
    assert_eq!(call(&mut a, "POST", "/api/undo_delete", Value::Null).0, 400);
}
