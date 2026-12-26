use pq_m::{
    allow_files, build_select, recognize_partition, run_directquery as run, with_network_policy,
    Aggregate, CompareOp, DqRequest, DqSource, Limits, NetworkPolicy, Pred, SqlParam,
};
use std::net::TcpListener;

const SIMPLE: &str = r#"Sql.Database("localhost", "db"){[Schema="dbo", Item="Orders"]}[Data]"#;

fn source(columns: &[&str]) -> DqSource {
    recognize_partition(SIMPLE)
        .unwrap()
        .with_model_columns(columns.iter().copied())
        .unwrap()
}

#[test]
fn navigation_and_column_steps_preserve_physical_names() {
    let source = recognize_partition(
        r#"
        let
            Source = Sql.Database("127.0.0.1,14330", "db", [AuthenticationKind="Windows"]),
            dbo_Orders = Source{[Item="Orders", Schema="dbo"]}[Data],
            #"Removed columns" = Table.RemoveColumns(dbo_Orders, {"Secret"}),
            Pick = Table.SelectColumns(#"Removed columns", {"Id", "Amount"}),
            Rename = Table.RenameColumns(Pick, {{"Id", "Ordinal"}, {"Amount", "Sales"}})
        in
            Rename
    "#,
    )
    .unwrap();
    assert!(source.integrated());
    assert_eq!(source.origin().unwrap(), "tds://127.0.0.1:14330");
    assert_eq!(source.database(), "db");
    for unknown in ["Secret", "Id", "Amount", "Other"] {
        assert!(source.clone().with_model_columns([unknown]).is_err());
    }
    let source = source.with_model_columns(["Ordinal", "Sales"]).unwrap();
    let request = DqRequest {
        columns: vec!["Ordinal".into()],
        predicates: vec![Pred::Compare {
            column: "Sales".into(),
            op: CompareOp::Ge,
            value: SqlParam::Int(42),
        }],
        ..Default::default()
    };
    assert_eq!(
        build_select(&source, &request).unwrap(),
        (
            "SELECT TOP (1000001) [Id] AS [Ordinal] FROM [dbo].[Orders] WHERE [Amount] >= @p1"
                .into(),
            vec![SqlParam::Int(42)],
        )
    );
}

#[test]
fn unsupported_partition_ast_is_rejected() {
    for m in [
        r#"Sql.Database("localhost", "db", [Query="SELECT 1"]){[Schema="dbo",Item="Orders"]}[Data]"#,
        r#"Sql.Database("localhost", "db", [Query=null]){[Schema="dbo",Item="Orders"]}[Data]"#,
        r#"Value.NativeQuery(Sql.Database("localhost","db"), "SELECT 1")"#,
        r#"Web.Contents("https://example.invalid")"#,
        r#"Sql.Database("localhost", "db")"#,
        r#"let Sql.Database = Web.Contents in Sql.Database("localhost", "db"){[Schema="dbo",Item="Orders"]}[Data]"#,
        r#"let A=B, B=A in A"#,
        r#"let A=Table.SelectColumns(A, {"Id"}) in A"#,
        r#"Sql.Database("localhost", "db"){[Schema="dbo",Schema="Orders"]}[Data]"#,
        r#"Sql.Database("localhost", "db"){[Schema="dbo",Item="Orders"]}?[Data]"#,
    ] {
        assert_eq!(recognize_partition(m).unwrap_err().reason, "DQ010", "{m}");
    }
    for expression in [
        format!("Table.SelectRows({SIMPLE}, each [Id] > 5)"),
        format!("Table.SelectColumns({SIMPLE}, {{Text.From(5)}})"),
        format!("Table.RemoveColumns({SIMPLE}, 42)"),
        format!("Table.SelectColumns(Table.RemoveColumns({SIMPLE}, {{\"Id\"}}), {{\"Id\"}})"),
        format!("Table.RenameColumns(Table.SelectColumns({SIMPLE}, {{\"A\", \"B\"}}), {{\"A\", \"B\"}})"),
    ] {
        assert_eq!(recognize_partition(&expression).unwrap_err().reason, "DQ010", "{expression}");
    }
}

fn m_string(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

#[test]
fn identifiers_round_trip_through_one_bracketed_token() {
    let mut state = 17_u32;
    let alphabet = [']', '[', '"', '\'', ';', '-', '/', '*', ' ', '表', '🧪'];
    for n in 0..256 {
        let mut name = String::from("col]");
        for _ in 0..(n % 48) {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            name.push(alphabet[(state >> 16) as usize % alphabet.len()]);
        }
        let literal = m_string(&name);
        let m = format!(
            "Sql.Database(\"localhost\", \"db\"){{[Schema={literal},Item={literal}]}}[Data]"
        );
        let source = recognize_partition(&m)
            .unwrap()
            .with_model_columns([name.as_str()])
            .unwrap();
        let request = DqRequest {
            columns: vec![name.clone()],
            ..Default::default()
        };
        let (sql, params) = build_select(&source, &request).unwrap();
        let token = format!("[{}]", name.replace(']', "]]"));
        assert_eq!(
            sql,
            format!("SELECT TOP (1000001) {token} FROM {token}.{token}")
        );
        let mut rest = sql.as_str();
        for prefix in ["SELECT TOP (1000001) ", " FROM ", "."] {
            let token_and_rest = rest
                .strip_prefix(prefix)
                .unwrap()
                .strip_prefix('[')
                .unwrap();
            let mut decoded = String::new();
            let mut chars = token_and_rest.char_indices().peekable();
            while let Some((offset, ch)) = chars.next() {
                if ch == ']' {
                    if chars.next_if(|(_, next)| *next == ']').is_none() {
                        rest = &token_and_rest[offset + 1..];
                        break;
                    }
                }
                decoded.push(ch);
            }
            assert_eq!(decoded, name);
        }
        assert_eq!(rest, "");
        assert!(params.is_empty());
    }
    for bad in [
        "",
        "NUL\0",
        "LF\n",
        "CR\r",
        "sep\u{2028}",
        &"x".repeat(129),
        &"🧪".repeat(65),
    ] {
        assert!(recognize_partition(SIMPLE)
            .unwrap()
            .with_model_columns([bad])
            .is_err());
        let literal = m_string(bad);
        let m = format!(
            "Sql.Database(\"localhost\", \"db\"){{[Schema={literal},Item=\"Orders\"]}}[Data]"
        );
        assert!(recognize_partition(&m).is_err());
    }
}

#[test]
fn catalog_and_projection_enforce_the_column_limit() {
    let columns = (0..1024)
        .map(|i| format!("{}_{i}", "x".repeat(120)))
        .collect::<Vec<_>>();
    let source = recognize_partition(SIMPLE)
        .unwrap()
        .with_model_columns(columns.iter().map(String::as_str))
        .unwrap();
    let mut request = DqRequest {
        columns,
        ..Default::default()
    };
    assert!(build_select(&source, &request).unwrap().0.len() > 64 * 1024);
    request.columns.push("OutsideCatalog".into());
    assert!(build_select(&source, &request).is_err());
    request.columns = vec!["OutsideCatalog".into()];
    assert!(build_select(&source, &request).is_err());
}

#[test]
fn params_are_separate_and_in_stable_order() {
    let source = source(&["Key", "Value"]);
    for n in 0..256 {
        let text = format!("p{n}: ‘test’ [x]; -- 🧪");
        let date = SqlParam::Date(n);
        let request = DqRequest {
            columns: vec!["Key".into()],
            predicates: vec![
                Pred::In {
                    column: "Key".into(),
                    values: vec![SqlParam::Text(text.clone()), SqlParam::Null],
                    negated: true,
                },
                Pred::Between {
                    column: "Value".into(),
                    low: date.clone(),
                    high: SqlParam::Date(999),
                    negated: false,
                },
                Pred::IsNull {
                    column: "Value".into(),
                    negated: false,
                },
            ],
            ..Default::default()
        };
        let (sql, params) = build_select(&source, &request).unwrap();
        assert_eq!(sql, "SELECT TOP (1000001) [Key] FROM [dbo].[Orders] WHERE ([Key] NOT IN (@p1) AND [Key] IS NOT NULL) AND [Value] BETWEEN @p2 AND @p3 AND [Value] IS NULL");
        assert_eq!(params, [SqlParam::Text(text), date, SqlParam::Date(999)]);
    }
}

#[test]
fn group_sql_validates_model_names_and_uses_internal_aliases() {
    let source = source(&["Key", "Value"]);
    let request = DqRequest {
        columns: vec!["Key".into()],
        group_by: vec!["Key".into()],
        aggregates: vec![
            Aggregate::Average("Value".into()),
            Aggregate::DistinctCount("Value".into()),
            Aggregate::CountRows,
        ],
        ..Default::default()
    };
    assert_eq!(build_select(&source, &request).unwrap().0,
        "SELECT TOP (1000001) [Key], AVG(CAST([Value] AS float)) AS [__binam_agg1], COUNT_BIG(DISTINCT [Value]) + MAX(CASE WHEN [Value] IS NULL THEN 1 ELSE 0 END) AS [__binam_agg2], COUNT_BIG(*) AS [__binam_agg3] FROM [dbo].[Orders] GROUP BY [Key]");
    let mut invalid = request.clone();
    invalid
        .aggregates
        .push(Aggregate::Sum("OutsideCatalog".into()));
    assert!(build_select(&source, &invalid).is_err());
    let invalid = DqRequest {
        predicates: vec![Pred::In {
            column: "Key".into(),
            values: vec![SqlParam::Int(1); 1001],
            negated: false,
        }],
        ..Default::default()
    };
    assert!(build_select(&source, &invalid).is_err());
}

#[test]
fn run_requires_network_origin_and_credentials_before_opening_a_socket() {
    if std::env::var_os("BINAM_NO_NETWORK").as_deref() == Some("1".as_ref()) {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "run_requires_network_origin_and_credentials_before_opening_a_socket",
            ])
            .env_remove("BINAM_NO_NETWORK")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let m = format!(
        r#"Sql.Database("{}", "db"){{[Schema="dbo",Item="T"]}}[Data]"#,
        listener.local_addr().unwrap()
    );
    let source = recognize_partition(&m)
        .unwrap()
        .with_model_columns(["Id"])
        .unwrap();
    let request = DqRequest {
        columns: vec!["Id".into()],
        ..Default::default()
    };
    let limits = Limits::directquery();
    let mut policy = NetworkPolicy::default();
    allow_files(true);
    assert_eq!(
        with_network_policy(&policy, || run(&source, &request, &limits))
            .unwrap_err()
            .reason,
        "DQ050"
    );
    policy.allow = true;
    assert_eq!(
        with_network_policy(&policy, || run(&source, &request, &limits))
            .unwrap_err()
            .reason,
        "DQ051"
    );
    policy
        .approve_sql_origin(&source.origin().unwrap(), false)
        .unwrap();
    assert_eq!(
        with_network_policy(&policy, || run(&source, &request, &limits))
            .unwrap_err()
            .reason,
        "DQ051"
    );
    policy
        .approve_sql_origin(&source.origin().unwrap(), true)
        .unwrap();
    assert_eq!(
        with_network_policy(&policy, || run(&source, &request, &limits))
            .unwrap_err()
            .reason,
        "DQ052"
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
