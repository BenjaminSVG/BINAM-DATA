use binam::App;
use serde_json::{json, Value};

fn call(app: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = app.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}
fn total(a: &mut App, extra: Value) -> f64 {
    let mut b = json!({ "measures": [{ "name": "Ventas" }] });
    for (k, v) in extra.as_object().unwrap() {
        b[k] = v.clone();
    }
    call(a, "POST", "/api/query", b).1["rows"][0][0].as_f64().unwrap_or(f64::NAN)
}

#[test]
fn rls_roles_filter_dimension_and_propagate_to_facts() {
    let mut a = App::new();
    a.load_sample();
    let all = total(&mut a, json!({}));
    let es = total(&mut a, json!({ "filters": [{ "table": "Clientes", "column": "Pais", "values": ["España"] }] }));
    let fr = total(&mut a, json!({ "filters": [{ "table": "Clientes", "column": "Pais", "values": ["Chile"] }] }));
    assert!(es < all && fr < all, "sample must have several countries ({es}, {fr}, {all})");
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "Espana", "filters": { "Clientes": "[Pais] = \"España\"" } })).0, 200);
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "Chile", "filters": { "Clientes": "[Pais] = \"Chile\"" } })).0, 200);
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "Todo", "filters": { "Productos": "TRUE()" } })).0, 200);
    // Ver como: the fact table follows the dimension filter, and the grand total is the filtered one
    let v = total(&mut a, json!({ "as": ["Espana"] }));
    assert!((v - es).abs() < 1e-6 * es, "{v} vs {es}");
    // union of roles
    let u = total(&mut a, json!({ "as": ["Espana", "Chile"] }));
    assert!((u - (es + fr)).abs() < 1e-6 * u, "{u} vs {}", es + fr);
    // a role without a filter on Clientes does not restrict it; mixing it with a restricted role gives everything
    let m = total(&mut a, json!({ "as": ["Espana", "Todo"] }));
    assert!((m - all).abs() < 1e-6 * all);
    // the real model is untouched, and DAX queries also honour the role
    assert!((total(&mut a, json!({})) - all).abs() < 1e-6 * all);
    let (st, r) = call(&mut a, "POST", "/api/dax", json!({ "query": "EVALUATE ROW(\"n\", COUNTROWS(Clientes))", "as": ["Espana"] }));
    assert_eq!(st, 200);
    let (_, r_all) = call(&mut a, "POST", "/api/dax", json!({ "query": "EVALUATE ROW(\"n\", COUNTROWS(Clientes))" }));
    assert!(r["results"][0]["rows"][0][0].as_f64() < r_all["results"][0]["rows"][0][0].as_f64());
}

#[test]
fn rls_errors_are_reported() {
    let mut a = App::new();
    a.load_sample();
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "", "filters": {} })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "x", "filters": { "NoExiste": "TRUE()" } })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "x", "filters": { "Clientes": "(" } })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "x", "filters": { "Clientes": "[NoCol] = 1" } })).0, 400);
    assert_eq!(call(&mut a, "POST", "/api/query", json!({ "measures": [{ "name": "Ventas" }], "as": ["fantasma"] })).0, 400);
    assert_eq!(call(&mut a, "DELETE", "/api/roles?name=fantasma", Value::Null).0, 200);
}

#[test]
fn rls_simulated_user_and_bidirectional_security_filter() {
    let mut a = App::new();
    a.load_sample();
    let n = |a: &mut App, extra: Value| -> f64 {
        let mut b = json!({ "query": "EVALUATE ROW(\"n\", COUNTROWS(Clientes))" });
        for (k, v) in extra.as_object().unwrap() {
            b[k] = v.clone();
        }
        call(a, "POST", "/api/dax", b).1["results"][0]["rows"][0][0].as_f64().unwrap_or(f64::NAN)
    };
    let all_clients = n(&mut a, json!({}));
    // USERPRINCIPALNAME defaults to the local user and can be fixed per request ("Otro usuario")
    let upn = |a: &mut App, extra: Value| -> String {
        let mut b = json!({ "query": "EVALUATE ROW(\"u\", USERPRINCIPALNAME(), \"n\", USERNAME())" });
        for (k, v) in extra.as_object().unwrap() {
            b[k] = v.clone();
        }
        let r = call(a, "POST", "/api/dax", b).1;
        format!("{}|{}", r["results"][0]["rows"][0][0].as_str().unwrap_or("?"), r["results"][0]["rows"][0][1].as_str().unwrap_or("?"))
    };
    assert_eq!(upn(&mut a, json!({})), "binam@localhost|binam@localhost");
    assert_eq!(upn(&mut a, json!({ "user": "ana@contoso.com" })), "ana@contoso.com|ana@contoso.com");
    assert_eq!(upn(&mut a, json!({})), "binam@localhost|binam@localhost", "the simulated user must not leak into later requests");
    // a role filter that depends on the user
    let f = "[Pais] = IF(USERPRINCIPALNAME() = \"chile@example.test\", \"Chile\", \"España\")";
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "PorUsuario", "filters": { "Clientes": f } })).0, 200);
    let chile = n(&mut a, json!({ "as": ["PorUsuario"], "user": "chile@example.test" }));
    let espana = n(&mut a, json!({ "as": ["PorUsuario"], "user": "otro@example.test" }));
    assert!(chile > 0.0 && espana > 0.0 && chile < all_clients && espana < all_clients && chile != espana, "{chile} {espana} {all_clients}");
    // a user without role still reports the simulated name in measures
    assert_eq!(call(&mut a, "POST", "/api/dax", json!({ "query": "EVALUATE ROW(\"u\", USERPRINCIPALNAME())", "user": "x@y.z" })).1["results"][0]["rows"][0][0], "x@y.z");

    // "Aplicar filtro de seguridad en ambas direcciones": a restriction on the many side reaches the one side only with meta.rels[..].sec
    let (_, m) = call(&mut a, "GET", "/api/model", Value::Null);
    let rels = if m["relationships"].is_array() { m["relationships"].clone() } else { call(&mut a, "GET", "/api/project", Value::Null).1["relationships"].clone() };
    let i = rels.as_array().unwrap().iter().position(|r| r["from"][0] == "Ventas" && r["to"][0] == "Clientes").expect("Ventas->Clientes");
    let r = &rels[i];
    assert_eq!(call(&mut a, "PUT", "/api/relationships", json!({ "i": i, "from": r["from"], "to": r["to"], "active": true, "both": true })).0, 200);
    let f2 = "[ClienteID] <= 5";
    let (st, body) = call(&mut a, "POST", "/api/roles", json!({ "name": "SoloVentasChile", "filters": { "Ventas": f2 } }));
    assert_eq!(st, 200, "{body}");
    let sin = n(&mut a, json!({ "as": ["SoloVentasChile"] }));
    assert_eq!(sin, all_clients, "bidirectional without the security flag must not filter the one side");
    let key = format!("{}[{}]>{}[{}]", r["from"][0].as_str().unwrap(), r["from"][1].as_str().unwrap(), r["to"][0].as_str().unwrap(), r["to"][1].as_str().unwrap());
    let mut meta = call(&mut a, "GET", "/api/project", Value::Null).1["meta"].clone();
    meta["rels"] = json!({ key: { "sec": true } });
    assert_eq!(call(&mut a, "PUT", "/api/meta", meta).0, 200);
    let con = n(&mut a, json!({ "as": ["SoloVentasChile"] }));
    assert!(con > 0.0 && con < all_clients, "with the flag the one side follows: {con} of {all_clients}");
}

#[test]
fn pbix_round_trip_keeps_roles_and_ols_and_refuses_members() {
    let mut a = App::new();
    a.local = true;
    a.load_sample();
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "Paraguay", "filters": { "Clientes": "[Pais] = \"Paraguay\"" } })).0, 200);
    a.meta["roles"][0]["tmsl"] = json!({ "name": "Paraguay", "modelPermission": "read",
        "extra": { "members": { "json": [{ "memberName": "ana@contoso.com", "identityProvider": "AzureAD", "memberType": "user" }] } },
        "tablePermissions": [{ "table": "Clientes", "extra": { "columnPermissions": { "json": [{ "name": "Pais", "metadataPermission": "none" }] } } }] });
    // editar el rol no debe perder miembros ni permisos de objeto
    assert_eq!(call(&mut a, "POST", "/api/roles", json!({ "name": "Paraguay", "filters": { "Clientes": "[Pais] = \"Chile\"" } })).0, 200);
    let path = std::env::temp_dir().join(format!("binam_r103_{}.pbix", std::process::id()));
    let (st, r) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": path.to_string_lossy() }));
    // Desktop no abre un archivo con miembros en un rol (R109): no se guarda y se avisa
    assert_eq!(st, 422, "{r}");
    assert!(r.to_string().contains("miembros de roles") && !path.exists(), "{r}");
    a.meta["roles"][0]["tmsl"].as_object_mut().unwrap().remove("extra");
    let (st, r) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": path.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    let mut b = App::new();
    b.local = true;
    b.import_pbix(&path.to_string_lossy()).unwrap();
    let _ = std::fs::remove_file(&path);
    let role = &b.meta["roles"][0];
    assert_eq!(role["filters"]["Clientes"], "[Pais] = \"Chile\"", "{role}");
    assert_eq!(role["tmsl"]["tablePermissions"][0]["extra"]["columnPermissions"]["json"][0]["metadataPermission"], "none", "{role}");
    // un modelo con objetos que no se pueden escribir no se guarda
    b.meta["lost"] = json!(["perspectivas"]);
    for (url, ext) in [("/api/export_pbix", "pbix"), ("/api/export_pbit", "pbit")] {
        let p = std::env::temp_dir().join(format!("binam_r103_lost_{}.{ext}", std::process::id()));
        let (st, r) = call(&mut b, "POST", url, json!({ "path": p.to_string_lossy() }));
        assert_eq!(st, 422, "{r}");
        assert!(r.to_string().contains("perspectivas") && !p.exists(), "{r}");
    }
}

#[test]
fn pbix_round_trip_keeps_kpi_and_dynamic_format() {
    let mut a = App::new();
    a.local = true;
    a.load_sample();
    a.meta["measures"]["Ventas"]["extra"] = json!({
        "kpi": { "json": { "targetExpression": "1000", "targetFormatString": "#,0", "statusGraphic": "Traffic Light - Single", "statusExpression": "IF([Ventas] > 1000, 1, -1)" } },
        "formatStringDefinition": { "json": { "expression": "\"#,0.00\"" } } });
    let path = std::env::temp_dir().join(format!("binam_r113_{}.pbix", std::process::id()));
    let (st, r) = call(&mut a, "POST", "/api/export_pbix", json!({ "path": path.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    if let Ok(copy) = std::env::var("BINAM_R113_VARIANT") {
        std::fs::copy(&path, copy).unwrap();
    }
    let bytes = std::fs::read(&path).unwrap();
    let abf = pbi_formats::datamodel::xpress9::unpack(&pbi_formats::pbix_write::datamodel_of_pbix(&bytes).unwrap()).unwrap();
    let info = pbi_formats::datamodel::model_read::read_info(&pbi_formats::datamodel::abf::Abf::parse(&abf).unwrap()).unwrap();
    assert_eq!(info.measure_extras.len(), 2, "{:?}", info.measure_extras);
    let mut b = App::new();
    b.local = true;
    b.import_pbix(&path.to_string_lossy()).unwrap();
    let _ = std::fs::remove_file(&path);
    let extra = b.meta["measures"]["Ventas"]["extra"].to_string();
    assert!(extra.contains("Traffic Light - Single") && extra.contains("#,0.00"), "{extra}");
}
