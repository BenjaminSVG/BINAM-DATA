//! Functions whose behaviour was measured in Power BI Desktop 2.160 through the same engine's API (notes/44-medicion-dax-m.md, section B;
//! scripts in oracle/m5_m.ps1): messages and error reasons here are the literal ones the engine gave (in English).
//! - Function.ScalarVector, Value.Firewall, Value.Versions, Value.NativeQuery (value that is not a source), Value.Expression (expression records)
//! - Variable.Value / Variable.ValueOrDefault (empty environment), Graph.Nodes, Table.FilterWithDataTable, Parquet.Metadata
//! - RowExpression.From / Column, ItemExpression.From (expression ASTs as records)
//! - Action.*, ValueAction.*, TableAction.*, ListAction.ParallelExecute, WebAction.Request (action values: built, never run)
//! - SqlExpression.ToExpression (measured SQL forms and error records)

mod sql_expression;

use crate::eval::{apply, eval, Env};
use crate::parser::Expr;
use crate::ty::Ty;
use crate::value::*;
use std::rc::Rc;

pub const NAMES: &[&str] = &[
    "Function.ScalarVector", "Value.Firewall", "Value.Versions", "Value.NativeQuery", "Value.Expression", "Variable.Value", "Variable.ValueOrDefault", "Graph.Nodes", "Table.FilterWithDataTable", "Parquet.Metadata",
    "RowExpression.From", "RowExpression.Column", "ItemExpression.From", "Action.Return", "Action.Sequence", "Action.Try", "Action.View", "Action.ViewFunction", "Action.ViewError", "Action.WithErrorContext",
    "Action.DoNothing", "ValueAction.Replace", "ValueAction.NativeStatement", "ValueAction.BeginTransaction", "ValueAction.CommitTransaction", "TableAction.InsertRows", "TableAction.UpdateRows",
    "TableAction.DeleteRows", "TableAction.Tee", "ListAction.ParallelExecute", "WebAction.Request", "SqlExpression.ToExpression",
];

/// Names that are values and not functions (`Action.DoNothing`).
pub fn constant(name: &str) -> Option<Value> {
    (name == "Action.DoNothing").then(|| act(name))
}

pub fn call(name: &str, a: &[Value]) -> Option<R<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    if name == "Value.Expression" {
        // measured: an expression record can only be resolved once optimized; any other value keeps the older behaviour
        return match a.first().map(|v| v.strip()) {
            Some(Value::Record(r)) if r.iter().any(|(k, _)| k == "Kind") => Some(err("Expression.Error", "Value.Expression can only resolve optimized expressions, use: Value.Expression(Value.Optimize(...))")),
            _ => None,
        };
    }
    Some(run(name, a))
}

fn act(n: &str) -> Value {
    Value::Action(Rc::new(n.to_string()))
}

/// Message of a failed conversion: `We cannot convert the value 1 to type Text.` for scalars, `... a value of type List ...` for containers.
pub(crate) fn conv_msg(v: &Value, to: &str) -> String {
    let v = v.strip();
    match v {
        Value::Type(_) if matches!(to, "Function" | "Table") => format!("We cannot convert Type to {to} type."),
        Value::List(_) | Value::Record(_) | Value::Table(_) | Value::Func(_) | Value::Binary(_) | Value::Type(_) | Value::Action(_) => {
            let n = v.type_name();
            format!("We cannot convert a value of type {}{} to type {to}.", n[..1].to_uppercase(), &n[1..])
        }
        _ => format!("We cannot convert the value {} to type {to}.", v.show()),
    }
}

fn conv<T>(v: &Value, to: &str) -> R<T> {
    err("Expression.Error", conv_msg(v, to))
}

fn arity(a: &[Value], n: usize) -> R<()> {
    if a.len() == n {
        Ok(())
    } else {
        err("Expression.Error", format!("{} arguments were passed to a function which expects {n}.", a.len()))
    }
}

fn val(v: &Value) -> R<&Value> {
    match v.strip() {
        Value::Err(e) => Err((**e).clone()),
        o => Ok(o),
    }
}

fn text<'a>(v: &'a Value) -> R<&'a str> {
    match val(v)? {
        Value::Text(s) => Ok(s),
        o => conv(o, "Text"),
    }
}

fn with_detail(reason: &str, msg: &str, detail: &Value) -> MError {
    MError { reason: reason.into(), message: msg.into(), detail: detail.clone(), extra: None }
}

fn run(name: &str, a: &[Value]) -> R<Value> {
    match name {
        "Function.ScalarVector" => scalar_vector(a),
        "Value.Firewall" => {
            arity(a, 1)?;
            let n = text(&a[0])?;
            // measured: a query error ("[Unable to combine data]"), not an error value: `try` does not catch it
            err("Formula.Firewall", format!("[Unable to combine data] '{n}' is not a valid partition name."))
        }
        "Value.Versions" => {
            arity(a, 1)?;
            Err(with_detail("Expression.Error", "The value does not support versioning.", val(&a[0])?))
        }
        "Value.NativeQuery" => match crate::lib_sql::native_query(a) {
            Err(e) if e.message.starts_with("Value.NativeQuery requires") => Err(with_detail("Expression.Error", "Native queries aren't supported by this value.", &a[0])),
            r => r,
        },
        "Variable.Value" | "Variable.ValueOrDefault" => {
            if name == "Variable.Value" {
                arity(a, 1)?;
            } else if a.is_empty() || a.len() > 2 {
                return err("Expression.Error", format!("{} arguments were passed to a function which expects 1.", a.len()));
            }
            let n = text(&a[0])?;
            // measured: the environment of Variable.* is empty (it sees neither the section, a `let`, nor the standard library)
            match a.get(1) {
                Some(d) if name == "Variable.ValueOrDefault" => Ok(d.clone()),
                _ if name == "Variable.ValueOrDefault" => Ok(Value::Null),
                _ => Err(with_detail("Expression.Error", &format!("The variable '{n}' could not be found."), &Value::Null)),
            }
        }
        "Table.FilterWithDataTable" => {
            arity(a, 2)?;
            match val(&a[0])? {
                Value::Table(_) => {}
                o => return conv(o, "Table"),
            }
            let n = text(&a[1])?;
            // measured: the second argument is a variable name, resolved like Variable.Value
            Err(with_detail("Expression.Error", &format!("The variable '{n}' could not be found."), &Value::Null))
        }
        "Graph.Nodes" => {
            arity(a, 1)?;
            let mut seen = vec![];
            let mut out = vec![];
            graph(val(&a[0])?, &mut seen, &mut out)?;
            Ok(Value::list(out))
        }
        "Parquet.Metadata" => crate::lib_parquet::meta::metadata(a),
        "SqlExpression.ToExpression" => sql_expression::to_expression(a),
        "RowExpression.Column" => {
            arity(a, 1)?;
            Ok(field_access(text(&a[0])?, row()))
        }
        "RowExpression.From" | "ItemExpression.From" => {
            arity(a, 1)?;
            match val(&a[0])? {
                Value::Func(crate::value::Func::Closure(d, env)) => {
                    if d.params.len() != 1 {
                        return Ok(invocation(constant_of(a[0].strip().clone()), vec![row()]));
                    }
                    ast(&d.body, &d.params[0].0, env)
                }
                Value::Func(_) => Ok(row()),
                o => conv(o, "Function"),
            }
        }
        _ => action(name, a),
    }
}

// ---------------------------------------------------------------- Function.ScalarVector

fn scalar_vector(a: &[Value]) -> R<Value> {
    arity(a, 2)?;
    let params = match val(&a[0])? {
        Value::Type(t) => match t.as_ref() {
            Ty::Fun { params, .. } => params.clone(),
            _ => return conv(&a[0], "Function"),
        },
        o => return conv(o, "Type"),
    };
    let vec_fn = match val(&a[1])? {
        Value::Func(f) => Value::Func(f.clone()),
        o => return conv(o, "Function"),
    };
    if let Value::Func(crate::value::Func::Closure(d, _)) = &vec_fn {
        if d.params.len() != 1 {
            return err("Expression.Error", "The vector function passed to Function.ScalarVector must have exactly one parameter.");
        }
    }
    let required = params.iter().filter(|p| !p.opt).count();
    let f = move |args: &[Value]| -> R<Value> {
        if args.len() < required || args.len() > params.len() {
            let expects = if required == params.len() { params.len().to_string() } else { format!("{} to {}", required, params.len()) };
            return err("Expression.Error", format!("{} arguments were passed to a function which expects {expects}.", args.len()));
        }
        // the vector function receives a one-row table whose columns are the parameters
        let row: Vec<Value> = (0..params.len()).map(|i| args.get(i).cloned().unwrap_or(Value::Null)).collect();
        let mut t = Table::new(params.iter().map(|p| p.name.clone()).collect(), vec![row]);
        t.types = params.iter().map(|p| p.ty.clone()).collect();
        match val(&apply(&vec_fn, &[Value::Table(Rc::new(t))])?)? {
            Value::List(l) => match l.first() {
                Some(v) => val(v).cloned(),
                None => Err(with_detail("Expression.Error", "There weren't enough elements in the enumeration to complete the operation.", &Value::list(vec![]))),
            },
            o => conv(o, "List"),
        }
    };
    Ok(Value::Func(crate::value::Func::Builtin("Function.ScalarVector".into(), Rc::new(f))))
}

// ---------------------------------------------------------------- Graph.Nodes

fn field(r: &[(String, Value)], k: &str) -> R<Value> {
    match r.iter().find(|(n, _)| n == k) {
        Some((_, v)) => val(v).cloned(),
        None => Err(with_detail("Expression.Error", &format!("The field '{k}' of the record wasn't found."), &Value::text(k))),
    }
}

/// Values of every node reachable through `To`, root first, depth first, each `Name` once (cycles end there).
fn graph(node: &Value, seen: &mut Vec<String>, out: &mut Vec<Value>) -> R<()> {
    let Value::Record(r) = node else { return conv(node, "Record") };
    let n = field(r, "Name")?;
    let to = field(r, "To")?;
    let v = field(r, "Value")?;
    let Value::Text(n) = n else { return conv(&n, "Text") };
    let Value::List(kids) = to else { return conv(&to, "List") };
    if seen.contains(&n) {
        return Ok(());
    }
    seen.push(n);
    out.push(v);
    for k in kids.iter() {
        graph(val(k)?, seen, out)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- RowExpression / ItemExpression

fn rec(f: Vec<(&str, Value)>) -> Value {
    Value::record(f.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn constant_of(v: Value) -> Value {
    rec(vec![("Kind", Value::text("Constant")), ("Value", v)])
}

fn invocation(f: Value, args: Vec<Value>) -> Value {
    rec(vec![("Kind", Value::text("Invocation")), ("Function", f), ("Arguments", Value::list(args))])
}

fn field_access(n: &str, e: Value) -> Value {
    rec(vec![("Kind", Value::text("FieldAccess")), ("MemberName", Value::text(n)), ("Expression", e)])
}

/// The row (or item) the expression is evaluated on: an invocation of a constant function without arguments.
fn row() -> Value {
    invocation(constant_of(Value::Func(crate::value::Func::Builtin("RowExpression.Row".into(), Rc::new(|_| Ok(Value::Null))))), vec![])
}

fn ast(e: &Expr, p: &str, env: &Rc<Env>) -> R<Value> {
    let sub = |x: &Expr| ast(x, p, env);
    Ok(match e {
        Expr::Implicit => row(),
        Expr::Id(n) if n == p => row(),
        Expr::ImplicitField(n, _) => field_access(n, row()),
        Expr::Field(x, n, _) => field_access(n, sub(x)?),
        Expr::Bin(op, l, r) => {
            let o = match *op {
                "=" => "Equals",
                "<>" => "NotEquals",
                ">" => "GreaterThan",
                ">=" => "GreaterThanOrEquals",
                "<" => "LessThan",
                "<=" => "LessThanOrEquals",
                "+" => "Add",
                "-" => "Subtract",
                "*" => "Multiply",
                "/" => "Divide",
                "&" => "Concatenate",
                "and" => "And",
                "or" => "Or",
                _ => return err("Expression.Error", format!("The operator '{op}' cannot be converted to an expression.")),
            };
            rec(vec![("Kind", Value::text("Binary")), ("Operator", Value::text(o)), ("Left", sub(l)?), ("Right", sub(r)?)])
        }
        Expr::Un(op, x) => {
            let o = match *op {
                "-" => "Negative",
                "+" => "Positive",
                _ => "Not",
            };
            rec(vec![("Kind", Value::text("Unary")), ("Operator", Value::text(o)), ("Expression", sub(x)?)])
        }
        Expr::If(c, t, f) => rec(vec![("Kind", Value::text("If")), ("Condition", sub(c)?), ("TrueCase", sub(t)?), ("FalseCase", sub(f)?)]),
        Expr::Call(f, args) => {
            let fv = constant_of(eval(f, env)?);
            invocation(fv, args.iter().map(sub).collect::<R<Vec<_>>>()?)
        }
        Expr::Is(x, t) => {
            let tv = eval(&Expr::Type(t.clone()), env)?;
            let isf = eval(&Expr::Id("Value.Is".into()), env)?;
            invocation(constant_of(isf), vec![sub(x)?, constant_of(tv)])
        }
        // literals, lists, records and anything else without a reference to the row: a constant
        other => constant_of(eval(other, env)?),
    })
}

// ---------------------------------------------------------------- actions

fn action(name: &str, a: &[Value]) -> R<Value> {
    let is_action = |v: &Value| matches!(v.strip(), Value::Action(_));
    let need_action = |v: &Value| -> R<()> {
        if is_action(val(v)?) {
            Ok(())
        } else {
            conv(v, "Action")
        }
    };
    let need_table = |v: &Value| -> R<()> {
        match val(v)? {
            Value::Table(_) => Ok(()),
            o => conv(o, "Table"),
        }
    };
    let need = |v: &Value, to: &str| -> R<()> {
        let ok = match (val(v)?, to) {
            (Value::List(_), "List") | (Value::Record(_), "Record") | (Value::Func(_), "Function") | (Value::Table(_), "Table") => true,
            _ => false,
        };
        if ok {
            Ok(())
        } else {
            conv(v, to)
        }
    };
    match name {
        "Action.Return" => {
            arity(a, 1)?;
            Ok(act(name))
        }
        "Action.Sequence" => {
            arity(a, 1)?;
            need(&a[0], "List")?;
            Ok(act(name))
        }
        "Action.Try" => {
            arity(a, 1)?;
            need_action(&a[0])?;
            Ok(act(name))
        }
        "Action.View" => {
            arity(a, 2)?;
            need_action(&a[0])?;
            need(&a[1], "Record")?;
            Ok(act(name))
        }
        // measured: a function and a record, not actions
        "Action.ViewFunction" => {
            arity(a, 1)?;
            need(&a[0], "Function")?;
            Ok(a[0].strip().clone())
        }
        "Action.ViewError" => {
            arity(a, 1)?;
            need(&a[0], "Record")?;
            Ok(a[0].strip().clone())
        }
        "Action.WithErrorContext" => {
            arity(a, 2)?;
            need_action(&a[0])?;
            text(&a[1])?;
            Ok(act(name))
        }
        "ValueAction.Replace" => {
            arity(a, 2)?;
            Err(with_detail("Expression.Error", "The value is not updatable.", val(&a[0])?))
        }
        "ValueAction.NativeStatement" => {
            arity(a, 2)?;
            Err(with_detail("Expression.Error", "Native statements aren't supported by this value.", val(&a[0])?))
        }
        "ValueAction.BeginTransaction" | "ValueAction.CommitTransaction" => {
            arity(a, 1)?;
            need(&a[0], "Record")?;
            Ok(act(name))
        }
        "TableAction.DeleteRows" | "TableAction.UpdateRows" => {
            arity(a, if name == "TableAction.DeleteRows" { 1 } else { 2 })?;
            need_table(&a[0])?;
            Err(with_detail("Expression.Error", "The value is not updatable.", val(&a[0])?))
        }
        "TableAction.InsertRows" => {
            arity(a, 2)?;
            need_table(&a[0])?;
            need_table(&a[1])?;
            Err(with_detail("Expression.Error", "The value is not updatable.", val(&a[0])?))
        }
        "TableAction.Tee" => {
            arity(a, 2)?;
            need_table(&a[0])?;
            need(&a[1], "List")?;
            Ok(act(name))
        }
        "ListAction.ParallelExecute" => {
            arity(a, 1)?;
            need(&a[0], "List")?;
            Ok(act(name))
        }
        "WebAction.Request" => {
            if a.len() < 2 {
                return err("Expression.Error", format!("{} arguments were passed to a function which expects 2.", a.len()));
            }
            text(&a[0])?;
            text(&a[1])?;
            // measured without network: the engine refuses before connecting, and `try` does not catch it (Permission.Required)
            err("Permission.Required", "We haven't been given permission to perform actions against this Web source.")
        }
        _ => err("Expression.Error", format!("{name} is not implemented")),
    }
}
