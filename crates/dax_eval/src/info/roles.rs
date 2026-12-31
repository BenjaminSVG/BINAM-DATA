use super::*;

pub(super) fn rows(
    f: &str,
    roles: &Json,
    table_id: impl Fn(&str) -> Value,
    column_id: impl Fn(&str, &str) -> Value,
    make_row: impl Fn(Vec<(&str, Value)>) -> Vec<Value>,
) -> Vec<Vec<Value>> {
    let mut rows = Vec::new();
    // Role objects share one sequence so foreign keys agree across all four rowsets.
    let mut id = 1_000_000_000;
    let mut next_id = || {
        id += 1;
        Value::Num(id as f64)
    };
    for role in roles.as_array().into_iter().flatten() {
        let Some(name) = role["name"].as_str() else {
            continue;
        };
        let role_id = next_id();
        let schema = &role["tmsl"];
        let model_permission = match schema["modelPermission"].as_str() {
            Some("none") => 1,
            Some("readRefresh") => 3,
            Some("refresh") => 4,
            Some("administrator") => 5,
            _ => 2,
        };
        if f == "INFO.ROLES" {
            rows.push(make_row(vec![
                ("ID", role_id.clone()),
                ("ModelID", Value::Num(1.0)),
                ("Name", Value::Str(name.to_owned().into())),
                ("Description", cell(&schema["description"])),
                ("ModelPermission", Value::Num(model_permission as f64)),
            ]));
        }

        let (schema_tables, members) = (
            &schema["tablePermissions"],
            &schema["extra"]["members"]["json"],
        );
        let filters: Vec<_> = role["filters"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(table, expr)| {
                expr.as_str()
                    .filter(|e| !e.trim().is_empty())
                    .map(|e| (table.as_str(), e))
            })
            .collect();
        let mut permissions = Vec::new();
        for permission in schema_tables.as_array().into_iter().flatten() {
            let Some(table) = permission["table"].as_str() else {
                continue;
            };
            let filter = filters
                .iter()
                .find(|(t, _)| t.eq_ignore_ascii_case(table))
                .map(|(_, e)| *e);
            let extra = &permission["extra"];
            if filter.is_some()
                || extra.as_object().is_some_and(|e| !e.is_empty())
                || permission["annotations"]
                    .as_array()
                    .is_some_and(|a| !a.is_empty())
            {
                permissions.push((table, filter, extra));
            }
        }
        for (table, filter) in filters {
            if !permissions
                .iter()
                .any(|(t, _, _)| t.eq_ignore_ascii_case(table))
            {
                permissions.push((table, Some(filter), &Json::Null));
            }
        }
        for (table, filter, extra) in permissions {
            let permission_id = next_id();
            if f == "INFO.TABLEPERMISSIONS" {
                rows.push(make_row(vec![
                    ("ID", permission_id.clone()),
                    ("RoleID", role_id.clone()),
                    ("TableID", table_id(table)),
                    (
                        "FilterExpression",
                        filter.map_or(Value::Blank, |e| Value::Str(e.to_owned().into())),
                    ),
                    ("State", Value::Num(1.0)),
                    (
                        "MetadataPermission",
                        metadata_permission(
                            extra["metadataPermission"]["text"]
                                .as_str()
                                .or_else(|| extra["metadataPermission"]["json"].as_str()),
                        ),
                    ),
                ]));
            }
            for column in extra["columnPermissions"]["json"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let Some(name) = column["name"].as_str() else {
                    continue;
                };
                let id = next_id();
                if f == "INFO.COLUMNPERMISSIONS" {
                    rows.push(make_row(vec![
                        ("ID", id),
                        ("TablePermissionID", permission_id.clone()),
                        ("ColumnID", column_id(table, name)),
                        (
                            "MetadataPermission",
                            metadata_permission(column["metadataPermission"].as_str()),
                        ),
                    ]));
                }
            }
        }
        for member in members.as_array().into_iter().flatten() {
            let id = next_id();
            if f == "INFO.ROLEMEMBERSHIPS" {
                let member_type = match member["memberType"].as_str() {
                    Some("user") => 2,
                    Some("group") => 3,
                    _ => 1,
                };
                rows.push(make_row(vec![
                    ("ID", id),
                    ("RoleID", role_id.clone()),
                    ("MemberName", cell(&member["memberName"])),
                    ("MemberID", cell(&member["memberId"])),
                    ("IdentityProvider", cell(&member["identityProvider"])),
                    ("MemberType", Value::Num(member_type as f64)),
                ]));
            }
        }
    }
    rows
}

fn metadata_permission(permission: Option<&str>) -> Value {
    Value::Num(match permission {
        Some("none") => 1.0,
        Some("read") => 2.0,
        _ => 0.0,
    })
}
