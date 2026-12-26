//! Resultados y errores literales medidos en Power BI Desktop 2.160 (M5, notes/44-medicion-dax-m.md seccion B; oracle/m5_m.ps1).
//! Los mensajes salen en ingles (el motor por API no usa la cultura del editor). No necesita el corpus.
use pq_m::{eval_str, MError, Value};

fn ok(src: &str) -> Value {
    eval_str(src).unwrap_or_else(|e| panic!("{src}: {e}"))
}

fn show(src: &str) -> String {
    ok(src).show()
}

fn fail(src: &str) -> MError {
    eval_str(src).err().unwrap_or_else(|| panic!("{src}: debia fallar"))
}

/// `reason | message` como el registro de error del motor.
fn err(src: &str) -> String {
    let e = fail(src);
    format!("{} | {}", e.reason, e.message)
}

fn t(src: &str) -> bool {
    ok(src) == Value::Bool(true)
}

#[test]
fn sql_to_expression_preserves_measured_errors() {
    for sql in ["", "1 + 2", "a = 1 and b = 'x'", "select a from t where a = ?"] {
        let e = fail(&format!(r#"SqlExpression.ToExpression("{sql}", [])"#));
        assert_eq!(e.reason, "Expression.Error");
        assert_eq!(e.message, format!("The command '{sql}' isn't supported."));
        assert_eq!(e.detail, Value::text(sql));
    }
    let missing = fail(r#"SqlExpression.ToExpression("select a from t where a = 1", [T = #table(type table [a = number], {{1}})])"#);
    assert_eq!(missing.message, "The field 't' of the record wasn't found.");
    assert_eq!(missing.detail, ok("[T = #table(type table [a = number], {{1}})]"));
    for (args, message) in [
        ("1, []", "We cannot convert the value 1 to type Text."),
        (r#""select 1", null"#, "We cannot convert the value null to type Record."),
        (r#""select a from t where a = 1", [t = 1]"#, "We cannot convert Type to Table type."),
        (r#""select a from t where a = 1", [t = type table [a = number]]"#, "We cannot convert Type to Table type."),
    ] {
        assert_eq!(err(&format!("SqlExpression.ToExpression({args})")), format!("Expression.Error | {message}"));
    }
}

#[test]
fn sql_to_expression_returns_measured_m_text() {
    let render = |sql: &str, environment: &str| {
        let value = ok(&format!(r#"SqlExpression.ToExpression("{sql}", {environment})"#));
        let Value::Text(m) = value else { panic!("expected M text") };
        m
    };
    let table = r#"[t = #table(type table [a = number], {{1},{2}})]"#;
    assert_eq!(
        render("select * from t", table).as_str(),
        r#"(environment) => Table.RenameColumns(Table.PrefixColumns(environment[t], "t"), {{"t.a", "a"}})"#
    );
    for (sql, environment, fragments) in [
        ("select 1", "[]", &["Table.FromRows({{}}, {})", "=> 1, Int64.Type)", "..1\"", ".1\""][..]),
        ("select 1 + 1", "[]", &["=> 1 + 1, Int64.Type)"]),
        ("SELECT 'x'", "[]", &[r#"=> "x", type text)"#]),
        ("select a from t where a = 1", table, &["Table.SelectRows(", "Value.NullableEquals(", "[t.a], 1)", r#"{"t.a", "a"}"#]),
        ("select a from t where a = 1", r#"[t = Table.Schema(#table({"a"}, {{1}}))]"#, &["Value.NullableEquals(a, 1)", r#"{"a", "a"}"#]),
        ("select a, b from t where a > 1 order by b", r#"[t = #table({"a","b"}, {{1,2}})]"#, &["[t.a] > 1", "Table.Sort(", "[t.b], Order.Ascending"]),
        ("select count(*) from t", table, &["Table.Group(", "Table.RowCount(", "..1\""]),
        ("select t.a from t inner join u on t.a = u.a", r#"[t = #table({"a"}, {{1}}), u = #table({"a"}, {{1}})]"#, &["Table.Join(", "JoinKind.Inner, null, {Value.NullableEquals}"]),
        ("select a as b from t", table, &[r#"{"t.a", "b"}"#, r#"{"b", "b"}"#]),
    ] {
        let m = render(sql, environment);
        assert!(m.starts_with("(environment) => Table.RenameColumns(let\r\n    t"), "{m}");
        assert!(m.contains("\r\nin\r\n    t"), "{m}");
        assert!(m.contains("Table.SelectColumns("), "{m}");
        for fragment in fragments {
            assert!(m.contains(fragment), "{sql}: expected {fragment} in {m}");
        }
    }
}

const SV: &str = "Function.ScalarVector(type function (x as number) as number, (t) => List.Transform(t[x], each _ + 1))";

#[test]
fn scalar_vector_semantica() {
    assert_eq!(ok(&format!("{SV}(1)")), Value::Num(2.0));
    assert_eq!(ok("Function.ScalarVector(type function (x as number, y as number) as number, (t) => List.Transform(List.Zip({t[x], t[y]}), each _{0} + _{1}))(1, 2)"), Value::Num(3.0));
    // devuelve el primer elemento y descarta el resto
    for body in ["{1, 2}", "{1, 2, 3}"] {
        assert_eq!(ok(&format!("Function.ScalarVector(type function (x as number) as number, (t) => {body})(5)")), Value::Num(1.0));
    }
    assert_eq!(ok("Function.ScalarVector(type function (x as number) as number, (t) => {Table.RowCount(t)})(9)"), Value::Num(1.0));
    assert_eq!(show("Function.ScalarVector(type function (x as number) as number, (t) => {Table.ColumnNames(t)})(9)"), "{\"x\"}");
    assert_eq!(show("Function.ScalarVector(type function (x as number, y as number) as number, (t) => {Table.ColumnNames(t)})(1, 2)"), "{\"x\", \"y\"}");
    assert_eq!(ok("Function.ScalarVector(type function (x as number) as number, (t) => {Table.Schema(t)[TypeName]{0}})(1)"), Value::text("Number.Type"));
    // no comprueba el tipo de retorno ni el del argumento
    assert_eq!(ok("Function.ScalarVector(type function (x as number) as text, (t) => {1})(1)"), Value::Num(1.0));
    assert_eq!(ok(&format!("{SV}(null)")), Value::Null);
    // el motor dice "We cannot apply operator + to types Text and Number."; el texto del operador es de eval.rs (no medido aqui): se fija el reason
    assert_eq!(fail(&format!("{SV}(\"a\")")).reason, "Expression.Error");
    // opcional y sin parametros
    assert_eq!(ok("Function.ScalarVector(type function (optional x as number) as number, (t) => {Table.RowCount(t)})()"), Value::Num(1.0));
    assert_eq!(ok("Function.ScalarVector(type function () as number, (t) => {1})()"), Value::Num(1.0));
    // el resultado es una funcion usable
    assert!(t(&format!("Value.Is({SV}, type function)")));
    assert!(!t(&format!("Value.Type({SV}) = type function (x as number) as number")));
    assert_eq!(show(&format!("List.Transform({{1,2,3}}, Function.ScalarVector(type function (x as number) as number, (t) => List.Transform(t[x], each _ * 2)))")), "{2, 4, 6}");
}

#[test]
fn scalar_vector_errores() {
    let v = |body: &str| format!("Function.ScalarVector(type function (x as number) as number, (t) => {body})(1)");
    assert_eq!(err(&v("{}")), "Expression.Error | There weren't enough elements in the enumeration to complete the operation.");
    assert_eq!(err(&v("null")), "Expression.Error | We cannot convert the value null to type List.");
    assert_eq!(err(&v("7")), "Expression.Error | We cannot convert the value 7 to type List.");
    assert_eq!(err(&v("t")), "Expression.Error | We cannot convert a value of type Table to type List.");
    assert_eq!(err(&v("Table.RowCount(t)")), "Expression.Error | We cannot convert the value 1 to type List.");
    assert_eq!(err(&v("error \"z\"")), "Expression.Error | z");
    assert_eq!(err(&format!("{SV}()")), "Expression.Error | 0 arguments were passed to a function which expects 1.");
    assert_eq!(err(&format!("{SV}(1, 2)")), "Expression.Error | 2 arguments were passed to a function which expects 1.");
    assert_eq!(err("Function.ScalarVector(type function (x as number) as number, () => {1})"), "Expression.Error | The vector function passed to Function.ScalarVector must have exactly one parameter.");
    assert_eq!(err("Function.ScalarVector(1, (t) => {1})"), "Expression.Error | We cannot convert the value 1 to type Type.");
    assert_eq!(err("Function.ScalarVector(type function (x as number) as number, 1)"), "Expression.Error | We cannot convert the value 1 to type Function.");
    assert_eq!(err("Function.ScalarVector(type number, (t) => {1})"), "Expression.Error | We cannot convert Type to Function type.");
}

#[test]
fn value_firewall_versions_native_query() {
    assert_eq!(err("Value.Firewall(1)"), "Expression.Error | We cannot convert the value 1 to type Text.");
    assert_eq!(err("Value.Firewall(null)"), "Expression.Error | We cannot convert the value null to type Text.");
    assert_eq!(err("Value.Firewall(true)"), "Expression.Error | We cannot convert the value true to type Text.");
    assert_eq!(err("Value.Firewall({})"), "Expression.Error | We cannot convert a value of type List to type Text.");
    assert_eq!(err("Value.Firewall()"), "Expression.Error | 0 arguments were passed to a function which expects 1.");
    // con texto es un error de consulta: `try` no lo captura
    for (arg, shown) in [("\"x\"", "x"), ("\"\"", ""), ("\"D\"", "D"), ("\"Section1!D\"", "Section1!D")] {
        let e = fail(&format!("Value.Firewall({arg})"));
        assert_eq!(e.message, format!("[Unable to combine data] '{shown}' is not a valid partition name."));
        let e = fail(&format!("try Value.Firewall({arg}) otherwise \"e\""));
        assert_eq!(e.message, format!("[Unable to combine data] '{shown}' is not a valid partition name."), "try no debe capturarlo");
    }
    for v in ["1", "#table({\"a\"}, {{1}})", "null"] {
        let e = fail(&format!("Value.Versions({v})"));
        assert_eq!((e.reason.as_str(), e.message.as_str()), ("Expression.Error", "The value does not support versioning."));
        assert_eq!(e.detail.show(), ok(v).show(), "el detalle es el valor");
    }
    assert_eq!(err("Value.Versions()"), "Expression.Error | 0 arguments were passed to a function which expects 1.");
    for call in ["Value.NativeQuery(1, \"x\")", "Value.NativeQuery(null, \"x\")", "Value.NativeQuery(#table({\"a\"}, {{1}}), \"x\")", "Value.NativeQuery(\"x\", \"y\")"] {
        assert_eq!(err(call), "Expression.Error | Native queries aren't supported by this value.", "{call}");
    }
}

#[test]
fn variable_value() {
    assert_eq!(ok("Variable.ValueOrDefault(\"zzz\", 5)"), Value::Num(5.0));
    assert_eq!(ok("Variable.ValueOrDefault(\"zzz\")"), Value::Null);
    let e = fail("Variable.Value(\"zzz\")");
    assert_eq!((e.reason.as_str(), e.message.as_str()), ("Expression.Error", "The variable 'zzz' could not be found."));
    assert_eq!(e.detail, Value::Null);
    // el entorno esta vacio: ni el let, ni la biblioteca estandar, ni la seccion
    assert_eq!(err("let x = 1 in Variable.Value(\"x\")"), "Expression.Error | The variable 'x' could not be found.");
    assert_eq!(ok("let x = 1 in Variable.ValueOrDefault(\"x\", 9)"), Value::Num(9.0));
    for n in ["Table.Buffer", "Number.From", "#table", "Q0", "Section1", "shared", ""] {
        assert_eq!(err(&format!("Variable.Value(\"{n}\")")), format!("Expression.Error | The variable '{n}' could not be found."));
        assert_eq!(ok(&format!("Variable.ValueOrDefault(\"{n}\", 3)")), Value::Num(3.0));
    }
    assert_eq!(err("Variable.Value(1)"), "Expression.Error | We cannot convert the value 1 to type Text.");
    assert_eq!(err("Variable.Value(null)"), "Expression.Error | We cannot convert the value null to type Text.");
    assert_eq!(err("Variable.ValueOrDefault(1, 2)"), "Expression.Error | We cannot convert the value 1 to type Text.");
}

#[test]
fn filter_with_data_table() {
    let tb = "#table({\"a\"},{{1}})";
    for v in ["x", "", "a", "a = 1"] {
        assert_eq!(err(&format!("Table.FilterWithDataTable({tb}, \"{v}\")")), format!("Expression.Error | The variable '{v}' could not be found."));
    }
    assert_eq!(err(&format!("Table.FilterWithDataTable({tb}, null)")), "Expression.Error | We cannot convert the value null to type Text.");
    assert_eq!(err(&format!("Table.FilterWithDataTable({tb}, 1)")), "Expression.Error | We cannot convert the value 1 to type Text.");
    assert_eq!(err(&format!("Table.FilterWithDataTable({tb}, {tb})")), "Expression.Error | We cannot convert a value of type Table to type Text.");
    assert_eq!(err(&format!("Table.FilterWithDataTable({tb}, {{}})")), "Expression.Error | We cannot convert a value of type List to type Text.");
    assert_eq!(err(&format!("Table.FilterWithDataTable({tb}, [])")), "Expression.Error | We cannot convert a value of type Record to type Text.");
    assert_eq!(err("Table.FilterWithDataTable(1, \"x\")"), "Expression.Error | We cannot convert the value 1 to type Table.");
    assert_eq!(err(&format!("Table.FilterWithDataTable({tb})")), "Expression.Error | 1 arguments were passed to a function which expects 2.");
}

#[test]
fn graph_nodes() {
    let n = |name: &str, to: &str, v: &str| format!("[Name=\"{name}\", To={to}, Value={v}]");
    assert_eq!(show(&format!("Graph.Nodes({})", n("a", "{}", "1"))), "{1}");
    let b = n("b", "{}", "2");
    let c = n("c", "{}", "3");
    assert_eq!(show(&format!("Graph.Nodes({})", n("a", &format!("{{{b}}}"), "1"))), "{1, 2}");
    assert_eq!(show(&format!("Graph.Nodes({})", n("a", &format!("{{{b}, {c}}}"), "1"))), "{1, 2, 3}");
    // ciclo a -> b -> a: cada Name una vez
    let cyc = format!("let a = [Name=\"a\", To={{b}}, Value=1], b = [Name=\"b\", To={{[Name=\"a\", To={{}}, Value=1]}}, Value=2] in Graph.Nodes(a)");
    assert_eq!(show(&cyc), "{1, 2}");
    assert_eq!(show(&format!("Graph.Nodes({})", n("a", "{}", "null"))), "{null}");
    assert_eq!(show("Graph.Nodes([Name=\"a\", To={}, Value=1, Extra=7])"), "{1}");
    assert_eq!(err("Graph.Nodes([])"), "Expression.Error | The field 'Name' of the record wasn't found.");
    assert_eq!(err("Graph.Nodes([Name=\"a\"])"), "Expression.Error | The field 'To' of the record wasn't found.");
    assert_eq!(err("Graph.Nodes([Name=\"a\", To={}])"), "Expression.Error | The field 'Value' of the record wasn't found.");
    assert_eq!(err(&format!("Graph.Nodes({})", n("a", "1", "1"))), "Expression.Error | We cannot convert the value 1 to type List.");
    assert_eq!(err(&format!("Graph.Nodes({})", n("a", "null", "1"))), "Expression.Error | We cannot convert the value null to type List.");
    assert_eq!(err(&format!("Graph.Nodes({})", n("a", "[]", "1"))), "Expression.Error | We cannot convert a value of type Record to type List.");
    assert_eq!(err(&format!("Graph.Nodes({})", n("a", "{\"b\"}", "1"))), "Expression.Error | We cannot convert the value \"b\" to type Record.");
    assert_eq!(err("Graph.Nodes([Name=1, To={}, Value=1])"), "Expression.Error | We cannot convert the value 1 to type Text.");
    for (v, m) in [("1", "the value 1"), ("null", "the value null"), ("\"x\"", "the value \"x\""), ("{}", "a value of type List"), ("#table({\"a\"},{})", "a value of type Table")] {
        assert_eq!(err(&format!("Graph.Nodes({v})")), format!("Expression.Error | We cannot convert {m} to type Record."));
    }
    assert_eq!(err("Graph.Nodes()"), "Expression.Error | 0 arguments were passed to a function which expects 1.");
    assert_eq!(err("Graph.Nodes(1, 2)"), "Expression.Error | 2 arguments were passed to a function which expects 1.");
}

/// Compara un AST sustituyendo los valores de funcion (no comparables) por null.
fn ast(src: &str) -> String {
    ok(&format!("let r = {src} in r")).show().replace("function", "null")
}

#[test]
fn row_expression() {
    let row = |s: &str| s.replace("ROW", "[Kind = \"Invocation\", Function = [Kind = \"Constant\", Value = null], Arguments = {}]");
    assert_eq!(ast("RowExpression.Column(\"a\")"), row("[Kind = \"FieldAccess\", MemberName = \"a\", Expression = ROW]"));
    assert_eq!(ast("RowExpression.Column(\"\")"), row("[Kind = \"FieldAccess\", MemberName = \"\", Expression = ROW]"));
    assert_eq!(ast("RowExpression.From(each [a] = 1)"), row("[Kind = \"Binary\", Operator = \"Equals\", Left = [Kind = \"FieldAccess\", MemberName = \"a\", Expression = ROW], Right = [Kind = \"Constant\", Value = 1]]"));
    assert_eq!(show("Record.FieldNames(RowExpression.From(each [a] = 1))"), "{\"Kind\", \"Operator\", \"Left\", \"Right\"}");
    assert_eq!(show("Record.FieldNames(RowExpression.Column(\"a\"))"), "{\"Kind\", \"MemberName\", \"Expression\"}");
    assert_eq!(show("Record.FieldNames(RowExpression.From(each 5))"), "{\"Kind\", \"Value\"}");
    assert_eq!(ast("RowExpression.From(each 5)"), "[Kind = \"Constant\", Value = 5]");
    assert_eq!(ast("RowExpression.From(each \"t\")"), "[Kind = \"Constant\", Value = \"t\"]");
    let kind = |src: &str, path: &str| ok(&format!("{src}{path}")).show();
    let and = "RowExpression.From(each [a] > 5 and [b] = \"x\")";
    assert_eq!(kind(and, "[Operator]"), "\"And\"");
    assert_eq!(kind(and, "[Left][Operator]"), "\"GreaterThan\"");
    assert_eq!(kind(and, "[Right][Operator]"), "\"Equals\"");
    for (e, op) in [("[a] + 1", "Add"), ("[a] <> 1 or [b] >= 2", "Or"), ("[a] & \"x\"", "Concatenate"), ("[a] <> 1", "NotEquals"), ("[a] >= 2", "GreaterThanOrEquals")] {
        assert_eq!(kind(&format!("RowExpression.From(each {e})"), "[Operator]"), format!("\"{op}\""), "{e}");
    }
    assert_eq!(kind("RowExpression.From(each [a] <> 1 or [b] >= 2)", "[Right][Operator]"), "\"GreaterThanOrEquals\"");
    assert_eq!(kind("RowExpression.From(each -[a])", "[Operator]"), "\"Negative\"");
    assert_eq!(kind("RowExpression.From(each not [a])", "[Operator]"), "\"Not\"");
    assert_eq!(show("Record.FieldNames(RowExpression.From(each not [a]))"), "{\"Kind\", \"Operator\", \"Expression\"}");
    let iff = "RowExpression.From(each if [a] then 1 else 2)";
    assert_eq!(show(&format!("Record.FieldNames({iff})")), "{\"Kind\", \"Condition\", \"TrueCase\", \"FalseCase\"}");
    assert_eq!(kind(iff, "[TrueCase]"), "[Kind = \"Constant\", Value = 1]");
    assert_eq!(kind(iff, "[FalseCase][Value]"), "2");
    let call = "RowExpression.From(each Text.Upper([a]))";
    assert_eq!(kind(call, "[Kind]"), "\"Invocation\"");
    assert_eq!(kind(call, "[Function][Kind]"), "\"Constant\"");
    assert!(t(&format!("Value.Is({call}[Function][Value], type function)")));
    assert_eq!(kind(call, "[Arguments]{0}[MemberName]"), "\"a\"");
    assert_eq!(show(&format!("Record.FieldNames({call})")), "{\"Kind\", \"Function\", \"Arguments\"}");
    let is = "RowExpression.From(each [a] is number)";
    assert_eq!(kind(is, "[Arguments]{1}[Kind]"), "\"Constant\"");
    assert!(t(&format!("Value.Is({is}[Arguments]{{1}}[Value], type type)")));
    assert_eq!(kind("RowExpression.From(each [a] = null)", "[Right]"), "[Kind = \"Constant\", Value = null]");
    assert_eq!(kind("RowExpression.From(each [a] = {1})", "[Right][Value]"), "{1}");
    // la referencia a la fila
    assert_eq!(kind("RowExpression.From(each _)", "[Kind]"), "\"Invocation\"");
    assert_eq!(kind("RowExpression.From(each _[a])", "[Kind]"), "\"FieldAccess\"");
    assert_eq!(kind("RowExpression.From(each [a][b])", "[Expression][MemberName]"), "\"a\"");
    assert_eq!(kind("RowExpression.From((r) => r[a])", "[Expression][Kind]"), "\"Invocation\"");
    assert_eq!(ast("RowExpression.From(each _)"), row("ROW"));
    // sin rechazar funciones de dos parametros
    assert_eq!(kind("RowExpression.From((x, y) => 1)", "[Kind]"), "\"Invocation\"");
    // es un registro, no una funcion; igualdad estructural; metadatos vacios
    assert!(t("Value.Is(RowExpression.Column(\"a\"), type record)"));
    assert!(!t("Value.Is(RowExpression.Column(\"a\"), type function)"));
    assert!(t("Value.Is(RowExpression.Column(\"a\"), type any)"));
    assert!(t("RowExpression.Column(\"a\") = RowExpression.Column(\"a\")"));
    assert_eq!(show("Value.Metadata(RowExpression.Column(\"a\"))"), "[]");
    assert_eq!(err("RowExpression.Column(1)"), "Expression.Error | We cannot convert the value 1 to type Text.");
    assert_eq!(err("RowExpression.From(1)"), "Expression.Error | We cannot convert the value 1 to type Function.");
    assert_eq!(err("ItemExpression.From(1)"), "Expression.Error | We cannot convert the value 1 to type Function.");
}

#[test]
fn item_expression() {
    let k = |src: &str, path: &str| ok(&format!("{src}{path}")).show();
    assert_eq!(k("ItemExpression.From(each _ <> null)", "[Operator]"), "\"NotEquals\"");
    assert_eq!(k("ItemExpression.From(each _ > 5)", "[Operator]"), "\"GreaterThan\"");
    assert_eq!(k("ItemExpression.From(each _ + 1)", "[Operator]"), "\"Add\"");
    assert_eq!(k("ItemExpression.From(each _ + 1)", "[Left][Kind]"), "\"Invocation\"");
    assert_eq!(k("ItemExpression.From(each _ + 1)", "[Right]"), "[Kind = \"Constant\", Value = 1]");
    assert_eq!(k("ItemExpression.From(each _)", "[Kind]"), "\"Invocation\"");
    assert_eq!(k("ItemExpression.From(each 5)", ""), "[Kind = \"Constant\", Value = 5]");
    assert_eq!(k("ItemExpression.From(each [a])", "[MemberName]"), "\"a\"");
    assert!(t("Value.Is(ItemExpression.From(each _ <> null), type record)"));
}

#[test]
fn value_expression_falla() {
    let m = "Expression.Error | Value.Expression can only resolve optimized expressions, use: Value.Expression(Value.Optimize(...))";
    assert_eq!(err("Value.Expression(RowExpression.From(each [a] = 1))"), m);
    assert_eq!(err("Value.Expression(ItemExpression.From(each _))"), m);
    assert_eq!(err("Value.Expression(RowExpression.Column(\"a\"))"), m);
    assert!(t("Value.Optimize(RowExpression.Column(\"a\")) = RowExpression.Column(\"a\")"));
}

#[test]
fn acciones_tipo_e_igualdad() {
    for x in [
        "Action.Return(1)",
        "Action.Sequence({})",
        "Action.Sequence({Action.Return(1)})",
        "Action.Try(Action.Return(1))",
        "Action.View(Action.Return(1), [])",
        "Action.View(Action.Return(1), [Foo=1])",
        "Action.WithErrorContext(Action.Return(1), \"c\")",
        "Action.DoNothing",
        "TableAction.Tee(#table({\"a\"}, {}), {})",
        "ListAction.ParallelExecute({})",
        "ListAction.ParallelExecute({Action.Return(1)})",
    ] {
        assert!(t(&format!("Value.Is({x}, type action)")), "{x}");
        assert!(!t(&format!("Value.Is({x}, type function)")), "{x}");
        assert!(!t(&format!("Value.Is({x}, type record)")), "{x}");
        assert!(!t(&format!("Value.Is({x}, type table)")), "{x}");
        assert!(!t(&format!("Value.Is({x}, type list)")), "{x}");
        assert!(t(&format!("Value.Is({x}, type any)")), "{x}");
    }
    assert!(t("Value.Type(Action.Return(1)) = type action"));
    assert!(!t("Value.Type(Action.Return(1)) = type any"));
    // igualdad siempre false, tambien consigo misma y con Value.Equals
    assert!(!t("Action.Return(1) = Action.Return(1)"));
    assert!(!t("Action.Return(1) = Action.Return(2)"));
    assert!(!t("Value.Equals(Action.Return(1), Action.Return(1))"));
    assert!(!t("let a = Action.Return(1) in a = a"));
    // `try` devuelve la accion sin evaluarla
    assert!(t("Value.Is(try Action.Try(Action.Return(1)) otherwise \"e\", type action)"));
}

#[test]
fn acciones_errores() {
    let tb = "#table({\"a\"},{{1}})";
    assert_eq!(err("Action.Return()"), "Expression.Error | 0 arguments were passed to a function which expects 1.");
    assert_eq!(err("Action.Sequence(1)"), "Expression.Error | We cannot convert the value 1 to type List.");
    assert_eq!(err("Action.Try(1)"), "Expression.Error | We cannot convert the value 1 to type Action.");
    assert_eq!(err("Action.WithErrorContext(Action.Return(1), 1)"), "Expression.Error | We cannot convert the value 1 to type Text.");
    assert_eq!(err("Action.WithErrorContext(1, \"c\")"), "Expression.Error | We cannot convert the value 1 to type Action.");
    // ViewFunction devuelve la funcion y ViewError el registro
    assert!(t("Value.Is(Action.ViewFunction(each _), type function)"));
    assert!(!t("Value.Is(Action.ViewFunction(each _), type action)"));
    assert_eq!(err("Action.ViewFunction(1)"), "Expression.Error | We cannot convert the value 1 to type Function.");
    assert_eq!(show("Action.ViewError([Reason=\"x\"])"), "[Reason = \"x\"]");
    assert!(!t("Value.Is(Action.ViewError([Reason=\"x\"]), type action)"));
    assert_eq!(err("Action.ViewError(1)"), "Expression.Error | We cannot convert the value 1 to type Record.");
    // se lanzan al construir
    let e = fail("ValueAction.Replace(1, 2)");
    assert_eq!((e.reason.as_str(), e.message.as_str(), e.detail.show().as_str()), ("Expression.Error", "The value is not updatable.", "1"));
    assert_eq!(err("ValueAction.NativeStatement(1, \"s\")"), "Expression.Error | Native statements aren't supported by this value.");
    for f in ["BeginTransaction", "CommitTransaction"] {
        assert_eq!(err(&format!("ValueAction.{f}({{1}})")), "Expression.Error | We cannot convert a value of type List to type Record.");
        assert_eq!(err(&format!("ValueAction.{f}(1)")), "Expression.Error | We cannot convert the value 1 to type Record.");
    }
    assert_eq!(err(&format!("TableAction.DeleteRows({tb})")), "Expression.Error | The value is not updatable.");
    assert_eq!(fail(&format!("TableAction.DeleteRows({tb})")).detail.show(), ok(tb).show());
    assert_eq!(err(&format!("TableAction.UpdateRows({tb}, {{{{\"a\", each 3}}}})")), "Expression.Error | The value is not updatable.");
    assert_eq!(err("TableAction.DeleteRows(1)"), "Expression.Error | We cannot convert the value 1 to type Table.");
    assert_eq!(err(&format!("TableAction.InsertRows({tb}, {{[a=2]}})")), "Expression.Error | We cannot convert a value of type List to type Table.");
    // sin red: se rechaza antes de conectar y `try` no lo captura
    let w = "Expression.Error | We haven't been given permission to perform actions against this Web source.".replace("Expression.Error", "Permission.Required");
    assert_eq!(err("WebAction.Request(\"GET\", \"http://localhost\")"), w);
    assert_eq!(err("WebAction.Request(\"X\", \"http://localhost\")"), w);
    assert_eq!(err("try WebAction.Request(\"GET\", \"http://localhost\") otherwise 1"), w);
    assert_eq!(err("WebAction.Request(1, \"http://localhost\")"), "Expression.Error | We cannot convert the value 1 to type Text.");
}

#[test]
fn accion_no_serializable() {
    // Json.FromValue y Text.From no aceptan un valor de accion
    assert!(eval_str("Json.FromValue(Action.Return(1))").is_err());
}

fn fx(p: &str) -> String {
    format!("{}/../../oracle/formats_fixtures/{p}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn parquet_metadata_colorder() {
    pq_m::allow_files(true);
    let src = |path: &str| format!("Parquet.Metadata(File.Contents(\"{}\"))", fx(path));
    let m = src("colorder.parquet");
    assert_eq!(show(&format!("Record.FieldNames({m})")), "{\"Version\", \"Schema\", \"NumRows\", \"RowGroups\", \"KeyValueMetadata\", \"CreatedBy\", \"ColumnOrders\"}");
    assert_eq!(ok(&format!("{m}[Version]")), Value::Num(2.0));
    assert_eq!(ok(&format!("{m}[NumRows]")), Value::Num(3.0));
    assert_eq!(ok(&format!("{m}[CreatedBy]")), Value::text("parquet-cpp-arrow version 26.0.1"));
    assert_eq!(show(&format!("{m}[ColumnOrders]")), "{[ColumnOrder = \"TYPE_ORDER\"], [ColumnOrder = \"TYPE_ORDER\"]}");
    assert_eq!(show(&format!("Record.FieldNames({m}[KeyValueMetadata])")), "{\"ARROW:schema\"}");
    assert_eq!(show(&format!("Table.ColumnNames({m}[Schema])")), "{\"Type\", \"TypeLength\", \"RepetitionType\", \"Name\", \"NumChildren\", \"ConvertedType\", \"Scale\", \"Precision\", \"FieldId\", \"LogicalType\"}");
    assert_eq!(show(&format!("Table.ToRows(Table.SelectColumns({m}[Schema], {{\"Type\", \"RepetitionType\", \"Name\", \"NumChildren\", \"ConvertedType\", \"LogicalType\"}}))")),
        "{{null, \"REQUIRED\", \"schema\", 2, null, null}, {\"INT64\", \"OPTIONAL\", \"a\", null, null, null}, {\"BYTE_ARRAY\", \"OPTIONAL\", \"b\", null, \"UTF8\", [LogicalType = \"STRING\"]}}");
    assert_eq!(show(&format!("Table.ColumnNames({m}[RowGroups])")), "{\"Columns\", \"TotalByteSize\", \"NumRows\", \"SortingColumns\", \"FileOffset\", \"TotalCompressedSize\", \"Ordinal\"}");
    let g = format!("{m}[RowGroups]{{0}}");
    assert_eq!(show(&format!("{{{g}[TotalByteSize], {g}[NumRows], {g}[FileOffset], {g}[TotalCompressedSize]}}")), "{179, 3, 4, 184}");
    assert_eq!(show(&format!("Table.ColumnNames({g}[Columns])")), "{\"FilePath\", \"FileOffset\", \"MetaData\", \"OffsetIndexOffset\", \"OffsetIndexLength\", \"ColumnIndexOffset\", \"ColumnIndexLength\"}");
    let c = format!("{g}[Columns]{{0}}[MetaData]");
    assert_eq!(show(&format!("Record.FieldNames({c})")), "{\"Type\", \"Encodings\", \"PathInSchema\", \"Codec\", \"NumValues\", \"TotalUncompressedSize\", \"TotalCompressedSize\", \"KeyValueMetadata\", \"DataPageOffset\", \"IndexPageOffset\", \"DictionaryPageOffset\", \"Statistics\", \"EncodingStats\", \"BloomFilterOffset\", \"BloomFilterLength\"}");
    assert_eq!(show(&format!("{c}[Encodings]")), "{\"PLAIN\", \"RLE\", \"RLE_DICTIONARY\"}");
    assert_eq!(show(&format!("{{{c}[Codec], {c}[NumValues], {c}[TotalUncompressedSize], {c}[TotalCompressedSize], {c}[DataPageOffset], {c}[DictionaryPageOffset], {c}[Statistics][NullCount]}}")), "{\"BROTLI\", 3, 111, 109, 36, 4, 0}");
    assert_eq!(show(&format!("Record.FieldNames({c}[Statistics])")), "{\"Max\", \"Min\", \"NullCount\", \"DistinctCount\", \"MaxValue\", \"MinValue\"}");
    assert_eq!(show(&format!("Table.ToRows({c}[EncodingStats])")), "{{\"DICTIONARY_PAGE\", \"PLAIN\", 1}, {\"DATA_PAGE\", \"RLE_DICTIONARY\", 1}}");
    assert_eq!(show(&format!("Table.ColumnNames({c}[EncodingStats])")), "{\"PageType\", \"Encoding\", \"Count\"}");
    // archivo vacio: 0 filas, SNAPPY, sin estadisticas y un grupo de filas de 0 filas
    let e = src("empty.parquet");
    assert_eq!(ok(&format!("{e}[NumRows]")), Value::Num(0.0));
    assert_eq!(ok(&format!("Table.RowCount({e}[RowGroups])")), Value::Num(1.0));
    assert_eq!(ok(&format!("{e}[RowGroups]{{0}}[NumRows]")), Value::Num(0.0));
    assert_eq!(ok(&format!("{e}[RowGroups]{{0}}[Columns]{{0}}[MetaData][Codec]")), Value::text("SNAPPY"));
    assert_eq!(ok(&format!("{e}[RowGroups]{{0}}[Columns]{{0}}[MetaData][Statistics]")), Value::Null);
}

#[test]
fn parquet_metadata_errores() {
    let p = "This does not appear to be a valid Parquet file.";
    let b = |s: &str| format!("Parquet.Metadata(Binary.FromText(\"{s}\", BinaryEncoding.Base64))");
    // "PAR1PAR1" y "PAR1xxxxPAR1"
    assert_eq!(err(&b("UEFSMVBBUjE=")), format!("DataFormat.Error | {p}"));
    assert_eq!(err(&b("UEFSMXh4eHhQQVIx")), format!("DataFormat.Error | {p}"));
    // sin la marca PAR1
    let e = fail(&b("aGVsbG8gd29ybGQgdGhpcyBpcyBub3QgcGFycXVldA=="));
    assert_eq!((e.reason.as_str(), e.message.as_str()), ("DataSource.Error", p));
    // "PAR1" solo y vacio: el motor aborta la consulta
    assert_eq!(err(&b("UEFSMQ==")), "Expression.Error | We're sorry, an error occurred during evaluation.");
    assert_eq!(err("Parquet.Metadata(#binary({}))"), "Expression.Error | We're sorry, an error occurred during evaluation.");
    assert_eq!(err("Parquet.Metadata(null)"), "Expression.Error | We cannot convert the value null to type Binary.");
    assert_eq!(err("Parquet.Metadata(1)"), "Expression.Error | We cannot convert the value 1 to type Binary.");
    assert_eq!(err("Parquet.Metadata(\"x\")"), "Expression.Error | We cannot convert the value \"x\" to type Binary.");
    assert_eq!(err("Parquet.Metadata()"), "Expression.Error | 0 arguments were passed to a function which expects 1.");
    assert_eq!(err("Parquet.Metadata(#binary({1}), 1)"), "Expression.Error | 2 arguments were passed to a function which expects 1.");
}
