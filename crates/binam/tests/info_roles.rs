use binam::App;
use serde_json::{json, Value};

fn info(app: &mut App, name: &str) -> Value {
    let request = json!({"query": format!("EVALUATE INFO.{name}()")});
    let response = app.handle("POST", "/api/dax", request.to_string().as_bytes());
    assert_eq!(
        response.status,
        200,
        "{name}: {}",
        String::from_utf8_lossy(&response.body)
    );
    serde_json::from_slice::<Value>(&response.body).unwrap()["results"][0].clone()
}

#[test]
fn info_reads_project_role_metadata() {
    let mut app = App::new();
    app.open_project(&json!({
        "tables": {"Sales": {"columns": [{"name": "Amount", "values": [1]}]}},
        "relationships": [], "measures": {},
        "meta": {"roles": [{
            "name": "Readers", "filters": {"Sales": "[Amount] > 0"},
            "tmsl": {
                "description": "Test role", "modelPermission": "read",
                "tablePermissions": [{"table": "Sales", "filterExpression": "FALSE()",
                    "extra": {"columnPermissions": {"json": [{"name": "Amount", "metadataPermission": "none"}]}}}],
                "extra": {"members": {"json": [{"memberName": "reader@example.test", "memberId": "external-id",
                    "identityProvider": "AzureAD", "memberType": "user"}]}}
            }
        }, {"name": "Empty", "filters": {}}]}
    })).unwrap();
    let roles = info(&mut app, "ROLES");
    let tables = info(&mut app, "TABLEPERMISSIONS");
    let columns = info(&mut app, "COLUMNPERMISSIONS");
    let members = info(&mut app, "ROLEMEMBERSHIPS");
    assert_eq!(
        roles["columns"],
        json!([
            "[ID]",
            "[ModelID]",
            "[Name]",
            "[Description]",
            "[ModelPermission]",
            "[ModifiedTime]"
        ])
    );
    assert_eq!(
        tables["columns"],
        json!([
            "[ID]",
            "[RoleID]",
            "[TableID]",
            "[FilterExpression]",
            "[ModifiedTime]",
            "[State]",
            "[ErrorMessage]",
            "[MetadataPermission]"
        ])
    );
    assert_eq!(
        columns["columns"],
        json!([
            "[ID]",
            "[TablePermissionID]",
            "[ColumnID]",
            "[ModifiedTime]",
            "[MetadataPermission]"
        ])
    );
    assert_eq!(
        members["columns"],
        json!([
            "[ID]",
            "[RoleID]",
            "[MemberName]",
            "[MemberID]",
            "[IdentityProvider]",
            "[MemberType]",
            "[ModifiedTime]"
        ])
    );
    assert_eq!(roles["total"], 2);
    for result in [&tables, &columns, &members] {
        assert_eq!(result["total"], 1);
    }
    assert_eq!(roles["rows"][0][1], info(&mut app, "MODEL")["rows"][0][0]);
    assert_eq!(roles["rows"][0][2], "Readers");
    assert_eq!(roles["rows"][0][3], "Test role");
    assert_eq!(roles["rows"][0][4].as_f64(), Some(2.0));
    assert_eq!(tables["rows"][0][1], roles["rows"][0][0]);
    assert_eq!(tables["rows"][0][2], info(&mut app, "TABLES")["rows"][0][0]);
    assert_eq!(tables["rows"][0][3], "[Amount] > 0");
    assert_eq!(columns["rows"][0][1], tables["rows"][0][0]);
    assert_eq!(
        columns["rows"][0][2],
        info(&mut app, "COLUMNS")["rows"][1][0]
    );
    assert_eq!(columns["rows"][0][4].as_f64(), Some(1.0));
    assert_eq!(members["rows"][0][1], roles["rows"][0][0]);
    assert_eq!(members["rows"][0][2], "reader@example.test");
    assert_eq!(members["rows"][0][3], "external-id");
    assert_eq!(members["rows"][0][4], "AzureAD");
    assert_eq!(members["rows"][0][5].as_f64(), Some(2.0));

    let response = app.handle("POST", "/api/roles", br#"{"name":"Readers","filters":{}}"#);
    assert_eq!(response.status, 200);
    let tables = info(&mut app, "TABLEPERMISSIONS");
    assert_eq!(tables["total"], 1);
    assert!(tables["rows"][0][3].is_null());
    let columns = info(&mut app, "COLUMNPERMISSIONS");
    assert_eq!(columns["total"], 1);
    assert_eq!(columns["rows"][0][1], tables["rows"][0][0]);
    assert_eq!(info(&mut app, "ROLEMEMBERSHIPS")["total"], 1);

    assert_eq!(
        app.handle("DELETE", "/api/roles?name=Readers", b"").status,
        200
    );
    assert_eq!(info(&mut app, "ROLES")["total"], 1);
    for name in ["TABLEPERMISSIONS", "COLUMNPERMISSIONS", "ROLEMEMBERSHIPS"] {
        assert_eq!(info(&mut app, name)["total"], 0);
    }
}

#[test]
fn info_reads_roles_from_native_pbix() {
    let Some(path) = std::env::var_os("BINAM_INFO_ROLES_PBIX") else {
        return;
    };
    let mut app = App::new();
    app.local = true;
    let imported = app.import_pbix(path.to_str().unwrap()).unwrap();
    assert_eq!(imported["ok"], true, "{imported}");
    for (name, expected) in [
        ("ROLES", 1),
        ("TABLEPERMISSIONS", 1),
        ("COLUMNPERMISSIONS", 1),
        ("ROLEMEMBERSHIPS", 1),
    ] {
        let result = info(&mut app, name);
        assert_eq!(result["total"], expected, "{name}: {result}");
    }
}
