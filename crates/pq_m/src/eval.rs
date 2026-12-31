use crate::parser::{parse, Expr, TyX};
use crate::ty::{self, Fld, Ty};
use crate::value::*;
use crate::{lib_binfmt, lib_conn, lib_cov, lib_data, lib_date, lib_extra, lib_fuzzy, lib_list, lib_measured, lib_misc, lib_more, lib_remote, lib_split, lib_table, lib_text, lib_type, lib_xml};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

enum Slot {
    Lazy(Expr),
    Busy,
    Done(R<Value>),
}

/// Lexical scope with lazily evaluated, mutually recursive bindings.
pub struct Env {
    vars: RefCell<HashMap<String, Slot>>,
    parent: Option<Rc<Env>>,
    /// pasos que solo se usan una vez: su valor se entrega al consumidor en vez de guardarlo (`single_use_tables`)
    once: RefCell<HashSet<String>>,
}

impl Env {
    pub(crate) fn root() -> Rc<Env> {
        Rc::new(Env { vars: RefCell::new(HashMap::new()), parent: None, once: Default::default() })
    }
    fn child(parent: &Rc<Env>) -> Rc<Env> {
        Rc::new(Env { vars: RefCell::new(HashMap::new()), parent: Some(parent.clone()), once: Default::default() })
    }
    fn bind(&self, name: &str, e: Expr) {
        self.vars.borrow_mut().insert(name.to_string(), Slot::Lazy(e));
    }
    fn set(&self, name: &str, v: Value) {
        self.vars.borrow_mut().insert(name.to_string(), Slot::Done(Ok(v)));
    }
}

fn lookup(env: &Rc<Env>, name: &str, skip_self: bool) -> R<Value> {
    let mut cur = Some(env.clone());
    let mut first = true;
    while let Some(e) = cur {
        if !(first && skip_self) {
            let taken = {
                let mut vars = e.vars.borrow_mut();
                match vars.get_mut(name) {
                    None => None,
                    Some(Slot::Done(r)) => return r.clone(),
                    // a binding's own initializer sees the enclosing scope's name (`[x = x + 1]`); only a real cycle is an error
                    Some(Slot::Busy) => {
                        let circular = || err("Expression.Error", format!("The name '{name}' is part of a circular reference."));
                        return match &e.parent {
                            Some(p) => lookup(p, name, false).or_else(|_| circular()),
                            None => circular(),
                        };
                    }
                    Some(s @ Slot::Lazy(_)) => match std::mem::replace(s, Slot::Busy) {
                        Slot::Lazy(x) => Some(x),
                        _ => unreachable!(),
                    },
                }
            };
            if let Some(x) = taken {
                let r = eval(&x, &e);
                if e.once.borrow().contains(name) {
                    e.vars.borrow_mut().remove(name);
                } else {
                    e.vars.borrow_mut().insert(name.to_string(), Slot::Done(r.clone()));
                }
                return r;
            }
        }
        first = false;
        cur = e.parent.clone();
    }
    builtin(name).ok_or_else(|| MError::new("Expression.Error", format!("The name '{name}' wasn't recognized.  Make sure it's spelled correctly.")))
}

fn builtin(name: &str) -> Option<Value> {
    if name.ends_with(".Type") {
        if let Some(t) = ty::prim(name) {
            return Some(Value::Type(Rc::new(t)));
        }
    }
    match name {
        "#nan" => return Some(Value::Num(f64::NAN)),
        "#infinity" => return Some(Value::Num(f64::INFINITY)),
        "#table" | "#date" => {}
        _ => {}
    }
    if lib_data::NAMES.contains(&name) {
        if ["TextEncoding.", "QuoteStyle.", "BinaryEncoding."].iter().any(|p| name.starts_with(p)) {
            return lib_data::call(name, &[]).and_then(|r| r.ok());
        }
        let n = name.to_string();
        return Some(Value::Func(Func::Builtin(name.to_string(), Rc::new(move |a| call_builtin(&n, a)))));
    }
    if lib_date::NAMES.contains(&name) {
        if name.starts_with("Day.") {
            return lib_date::call(name, &[]).and_then(|r| r.ok());
        }
        let n = name.to_string();
        return Some(Value::Func(Func::Builtin(name.to_string(), Rc::new(move |a| call_builtin(&n, a)))));
    }
    if lib_binfmt::NAMES.contains(&name) && !matches!(name, "BinaryFormat.Binary" | "BinaryFormat.Record" | "BinaryFormat.List" | "BinaryFormat.Text" | "BinaryFormat.Transform" | "BinaryFormat.Length" | "BinaryFormat.Choice" | "BinaryFormat.ByteOrder" | "BinaryFormat.Group") {
        return call_builtin(name, &[]).ok();
    }
    if matches!(name, "Occurrence.Optional" | "Occurrence.Required" | "Occurrence.Repeating" | "TextEncoding.Unicode" | "TextEncoding.BigEndianUnicode") {
        return call_builtin(name, &[]).ok();
    }
    const CONST_PREFIX: &[&str] = &["Order.", "JoinKind.", "GroupKind.", "RoundingMode.", "Occurrence.", "MissingField.", "RelativePosition.", "RankKind.", "ExtraValues.", "JoinAlgorithm.", "BinaryOccurrence.", "PercentileMode.", "Compression.", "ByteOrder.", "JoinSide.", "CsvStyle.", "Precision.", "TraceLevel.", "LimitClauseKind."];
    const CONST_NUM: &[&str] = &["Comparer.Ordinal", "Comparer.OrdinalIgnoreCase", "Number.E", "Number.PI", "Number.NaN", "Number.PositiveInfinity", "Number.NegativeInfinity", "Number.Epsilon"];
    let is_const = CONST_PREFIX.iter().any(|p| name.starts_with(p)) || CONST_NUM.contains(&name);
    if is_const && (lib_list::NAMES.contains(&name) || lib_text::NAMES.contains(&name) || lib_more::NAMES.contains(&name) || lib_extra::NAMES.contains(&name) || lib_cov::NAMES.contains(&name)) {
        return call_builtin(name, &[]).ok();
    }
    if let Some(c) = lib_measured::constant(name) {
        return Some(c);
    }
    if lib_measured::NAMES.contains(&name) || lib_cov::NAMES.contains(&name) || lib_fuzzy::NAMES.contains(&name) || lib_conn::NAMES.contains(&name) || lib_remote::NAMES.contains(&name) || crate::lib_script::NAMES.contains(&name) || lib_xml::NAMES.contains(&name) || lib_list::NAMES.contains(&name) || lib_text::NAMES.contains(&name) || lib_table::NAMES.contains(&name) || lib_more::NAMES.contains(&name) || lib_type::NAMES.contains(&name) || lib_extra::NAMES.contains(&name) || lib_misc::NAMES.contains(&name) || lib_binfmt::NAMES.contains(&name) || lib_split::NAMES.contains(&name) {
        let n = name.to_string();
        return Some(Value::Func(Func::Builtin(name.to_string(), Rc::new(move |a| call_builtin(&n, a)))));
    }
    None
}

pub fn call_builtin(name: &str, a: &[Value]) -> R<Value> {
    let stripped: Vec<Value>;
    let a = if name.starts_with("Value.") || name.starts_with("Type.") || a.iter().all(|v| !matches!(v, Value::Meta(..))) {
        a
    } else {
        stripped = a.iter().map(|v| v.strip().clone()).collect();
        &stripped
    };
    if let Some(p) = pending_arg(a) {
        return lazy_call(name, a, p);
    }
    let expanded;
    let a = if name == "Table.ExpandTableColumn" {
        expanded = expand_sql_cells(a)?;
        expanded.as_deref().unwrap_or(a)
    } else {
        a
    };
    let r = call_builtin0(name, a);
    // table functions keep the column types of their input where the column survives by name
    match (r, a.first().map(|v| v.strip())) {
        (Ok(Value::Table(o)), Some(Value::Table(i))) if name.starts_with("Table.") && !matches!(name, "Table.PromoteHeaders" | "Table.DemoteHeaders" | "Table.Transpose" | "Table.TransformColumns" | "Table.FromValue" | "Table.ReplaceKeys" | "Table.AddKey" | "Table.RenameColumns") => {
            let add_types = o.types.is_empty() && !i.types.is_empty();
            let add_keys = o.keys.is_empty() && !i.keys.is_empty() && !matches!(name, "Table.Group" | "Table.Join" | "Table.NestedJoin" | "Table.Pivot" | "Table.Unpivot" | "Table.UnpivotOtherColumns" | "Table.AddColumn" | "Table.TransformColumnTypes");
            if !add_types && !add_keys {
                return Ok(Value::Table(o));
            }
            let mut t = Rc::try_unwrap(o).unwrap_or_else(|o| (*o).clone());
            if add_types {
                t = t.with_types_from(i);
            }
            if add_keys {
                t.keys = i.keys.iter().filter(|k| k.cols.iter().all(|c| t.cols.contains(c))).cloned().collect();
            }
            Ok(Value::Table(Rc::new(t)))
        }
        (r, _) => r,
    }
}

fn pending_arg(a: &[Value]) -> Option<Rc<dyn PendingRows>> {
    a.iter().find_map(|v| match v.strip() {
        Value::Table(t) => t.pending.clone(),
        Value::List(l) => l.iter().find_map(|x| if let Value::Table(t) = x.strip() { t.pending.clone() } else { None }),
        _ => None,
    })
}

fn unpend(v: &Value) -> Value {
    match v.strip() {
        Value::Table(t) if t.pending.is_some() => {
            let mut c = (**t).clone();
            c.pending = None;
            Value::Table(Rc::new(c))
        }
        Value::List(l) if l.iter().any(|x| matches!(x.strip(), Value::Table(t) if t.pending.is_some())) => Value::list(l.iter().map(unpend).collect()),
        _ => v.clone(),
    }
}

/// Schema functions use the known columns. Table transformations defer their
/// input's row load or error until the result's rows are requested.
fn lazy_call(name: &str, a: &[Value], p: Rc<dyn PendingRows>) -> R<Value> {
    if name == "Value.NativeQuery" && p.can_load() {
        return call_builtin0(name, a);
    }
    let first_unknown = matches!(a.first().map(|v| v.strip()), Some(Value::Table(t)) if t.pending.is_some() && t.cols.is_empty());
    if name == "Table.ApproximateRowCount" {
        return err("DataSource.Error", "Table.ApproximateRowCount is not supported for this data source.");
    }
    let schema = matches!(name, "Table.ColumnNames" | "Table.ColumnCount" | "Table.HasColumns" | "Table.Schema" | "Table.ColumnsOfType" | "Table.Keys" | "Value.Is" | "Value.Type" | "Value.Metadata" | "Value.ReplaceMetadata" | "Value.RemoveMetadata" | "Value.As") || name.starts_with("Type.");
    if p.can_load() && matches!(name, "Value.Metadata" | "Value.ReplaceMetadata" | "Value.RemoveMetadata" | "Value.As") {
        return call_builtin0(name, a);
    }
    // row windows of an unread source keep its schema (running them on zero rows would fail)
    if matches!(name, "Table.Range" | "Table.RemoveRows" | "Table.Skip" | "Table.FirstN" | "Table.RemoveFirstN" | "Table.RemoveLastN" | "Table.Repeat" | "Table.AlternateRows") {
        if let Some(Value::Table(t)) = a.first().map(|v| v.strip()) {
            let mut c = (**t).clone();
            c.pending = Some(pending_call(name, a, p));
            return Ok(Value::Table(Rc::new(c)));
        }
    }
    let eager = matches!(name, "Table.Transpose" | "Table.PromoteHeaders" | "Table.Buffer" | "Table.LastN");
    let table_result = (name.starts_with("Table.") && !eager) || (p.can_load() && name == "Value.ReplaceType");
    if (first_unknown && name.starts_with("Table.")) || !(schema || table_result) {
        return read_call(name, a, &*p);
    }
    let plain: Vec<Value> = a.iter().map(unpend).collect();
    let r = call_builtin(name, &plain)?;
    match r {
        Value::Table(t) if !schema => {
            let mut t = (*t).clone();
            t.pending = Some(pending_call(name, a, p));
            Ok(Value::Table(Rc::new(t)))
        }
        o if schema => Ok(o),
        _ => read_call(name, a, &*p),
    }
}

fn read_call(name: &str, a: &[Value], p: &dyn PendingRows) -> R<Value> {
    if !p.can_load() {
        return p.load().map(Value::Table);
    }
    let args = a.iter().map(|v| match v.strip() {
        Value::List(l) if pending_arg(l).is_some() => l.iter().map(force).collect::<R<Vec<_>>>().map(Value::list),
        _ => force(v),
    }).collect::<R<Vec<_>>>()?;
    call_builtin(name, &args)
}

fn pending_call(name: &str, a: &[Value], p: Rc<dyn PendingRows>) -> Rc<dyn PendingRows> {
    if !p.can_load() {
        return p;
    }
    let name = name.to_owned();
    let args = a.to_vec();
    DeferredRows::new(move || read_call(&name, &args, &*p)?.as_table())
}

fn expand_sql_cells(a: &[Value]) -> R<Option<Vec<Value>>> {
    let (Some(Value::Table(t)), Some(Value::Text(name))) = (a.first(), a.get(1)) else {
        return Ok(None);
    };
    let Some(col) = t.cols.iter().position(|c| c == name) else {
        return Ok(None);
    };
    if !t.rows.iter().any(|row| crate::lib_sql::is_deferred_cell(&row[col])) {
        return Ok(None);
    }
    let mut t = (**t).clone();
    for row in &mut t.rows {
        row[col] = force(&crate::lib_sql::load_cell(row[col].clone())?)?;
    }
    let mut a = a.to_vec();
    a[0] = Value::Table(Rc::new(t));
    Ok(Some(a))
}

fn call_builtin0(name: &str, a: &[Value]) -> R<Value> {
    crate::source_guard::check(name, a)?;
    lib_measured::call(name, a).or_else(|| lib_cov::call(name, a)).or_else(|| lib_fuzzy::call(name, a)).or_else(|| lib_conn::call(name, a)).or_else(|| lib_remote::call(name, a)).or_else(|| crate::lib_script::call(name, a)).or_else(|| lib_xml::call(name, a)).or_else(|| lib_type::call(name, a)).or_else(|| lib_split::call(name, a)).or_else(|| lib_extra::call(name, a)).or_else(|| lib_misc::call(name, a)).or_else(|| lib_binfmt::call(name, a)).or_else(|| lib_more::call(name, a)).or_else(|| lib_list::call(name, a)).or_else(|| lib_data::call(name, a)).or_else(|| lib_date::call(name, a)).or_else(|| lib_text::call(name, a)).or_else(|| lib_table::call(name, a)).unwrap_or_else(|| err("Expression.Error", format!("{name} is not implemented")))
}

pub fn apply(f: &Value, args: &[Value]) -> R<Value> {
    match f {
        Value::Func(Func::Format(f)) => lib_binfmt::run_format(f, args),
        Value::Func(Func::Builtin(_, b)) => {
            if let Some(Value::Err(e)) = args.iter().find(|v| matches!(v, Value::Err(_))) {
                return Err((**e).clone());
            }
            b(args)
        }
        Value::Func(Func::Closure(d, env)) => {
            let required = d.params.iter().filter(|p| !p.1).count();
            if args.len() < required || args.len() > d.params.len() {
                return err("Expression.Error", "Invalid number of arguments.");
            }
            let scope = Env::child(env);
            for (i, (n, _)) in d.params.iter().enumerate() {
                let v = args.get(i).cloned().unwrap_or(Value::Null);
                if let (Some(Some(tx)), Some(_)) = (d.ptys.get(i), args.get(i)) {
                    let t = eval_ty(tx, env)?;
                    if !ty::value_is(&v, &t) {
                        return err("Expression.Error", format!("We cannot convert the value {} to type {}.", v.show(), t.show()));
                    }
                }
                scope.set(n, v);
            }
            let r = eval(&d.body, &scope)?;
            if let Some(tx) = &d.ret {
                let t = eval_ty(tx, env)?;
                if !ty::value_is(&r, &t) {
                    return err("Expression.Error", format!("We cannot convert the value {} to type {}.", r.show(), t.show()));
                }
            }
            Ok(r)
        }
        v => err("Expression.Error", format!("We cannot call a value of type {}.", v.type_name())),
    }
}

/// Funciones que pueden trabajar sobre la tabla recibida sin copiarla, si nadie más la tiene.
const OWNING: [&str; 2] = ["Table.PromoteHeaders", "Table.TransformColumnTypes"];

/// Pasos de un `let` cuya única referencia es ser la tabla de entrada de una función de `OWNING`.
fn single_use_tables(binds: &[(String, Expr)], body: &Expr) -> HashSet<String> {
    let mut once = HashSet::new();
    for (name, x) in binds {
        let Expr::Call(f, args) = x else { continue };
        let (Expr::Id(f), Some(Expr::Id(prev))) = (f.as_ref(), args.first()) else { continue };
        if !OWNING.contains(&f.as_str()) || prev == name || binds.iter().filter(|b| &b.0 == prev).count() != 1 {
            continue;
        }
        if binds.iter().map(|b| uses(&b.1, prev)).sum::<usize>() + uses(body, prev) == 1 {
            once.insert(prev.clone());
        }
    }
    once
}

/// Veces que `name` aparece en la expresión (contando de más ante nombres repetidos en ámbitos interiores).
fn uses(e: &Expr, name: &str) -> usize {
    let u = |x: &Expr| uses(x, name);
    let many = |x: &[Expr]| x.iter().map(u).sum::<usize>();
    let named = |x: &[(String, Expr)]| x.iter().map(|f| u(&f.1)).sum::<usize>();
    match e {
        Expr::Id(n) | Expr::Incl(n) => usize::from(n == name),
        Expr::Null | Expr::Bool(_) | Expr::Num(_) | Expr::Str(_) | Expr::Implicit | Expr::ImplicitField(..) => 0,
        Expr::List(x) => many(x),
        Expr::Record(x) => named(x),
        Expr::Let(x, b) => named(x) + u(b),
        Expr::Fn(d) => u(&d.body) + d.ptys.iter().flatten().chain(&d.ret).map(|t| ty_uses(t, name)).sum::<usize>(),
        Expr::Call(f, a) => u(f) + many(a),
        Expr::Field(x, ..) | Expr::Un(_, x) | Expr::Error(x) => u(x),
        Expr::Range(a, b) | Expr::Index(a, b, _) | Expr::Bin(_, a, b) | Expr::Meta(a, b) => u(a) + u(b),
        Expr::If(a, b, c) => u(a) + u(b) + u(c),
        Expr::Try(a, b) => u(a) + b.as_deref().map_or(0, u),
        Expr::Type(t) => ty_uses(t, name),
        Expr::Is(x, t) | Expr::As(x, t) => u(x) + ty_uses(t, name),
    }
}

fn ty_uses(t: &TyX, name: &str) -> usize {
    let fields = |f: &[(String, TyX, bool)]| f.iter().map(|x| ty_uses(&x.1, name)).sum::<usize>();
    match t {
        TyX::Name(n) => usize::from(n == name),
        TyX::Nullable(x) | TyX::List(x) | TyX::TableOf(x) => ty_uses(x, name),
        TyX::Rec(f, _) | TyX::Table(f) => fields(f),
        TyX::Func(f, r) => fields(f) + r.as_deref().map_or(0, |r| ty_uses(r, name)),
        TyX::Expr(e) => uses(e, name),
    }
}

/// `apply`, pero `Table.PromoteHeaders` y `Table.TransformColumnTypes` reutilizan la tabla cuando son su único dueño.
fn apply_owned(f: &Value, mut a: Vec<Value>) -> R<Value> {
    let Value::Func(Func::Builtin(name, _)) = f else { return apply(f, &a) };
    let sole = matches!(a.first(), Some(Value::Table(t)) if Rc::strong_count(t) == 1 && t.pending.is_none());
    let plain = !a.iter().any(|v| matches!(v, Value::Meta(..) | Value::Err(_))) && pending_arg(&a).is_none();
    if !OWNING.contains(&name.as_str()) || !sole || !plain {
        return apply(f, &a);
    }
    crate::source_guard::check(name, &a)?;
    let Value::Table(t) = std::mem::replace(&mut a[0], Value::Null) else { unreachable!() };
    let t = Rc::try_unwrap(t).unwrap_or_else(|t| (*t).clone());
    if name == "Table.PromoteHeaders" {
        Ok(lib_table::promote_headers(t, a.get(1)))
    } else {
        lib_type::transform_types(t, &a)
    }
}

/// Materialize at the point where rows are needed.
pub(crate) fn force(v: &Value) -> R<Value> {
    let Value::Table(t) = v.strip() else { return Ok(v.clone()) };
    let Some(pending) = &t.pending else { return Ok(v.clone()) };
    let table = Value::Table(pending.load()?);
    Ok(match v {
        Value::Meta(_, fields) => Value::Meta(Rc::new(table), fields.clone()),
        _ => table,
    })
}

pub fn eval_str(src: &str) -> R<Value> {
    check_cancel()?;
    let e = parse(src).map_err(|m| MError::new("DataFormat.Error", m))?;
    let result = eval(&e, &Env::root()).and_then(|v| force(&v));
    check_cancel()?;
    result
}

/// Evaluate `src` with the given variables in scope (Expression.Evaluate).
pub fn eval_with(src: &str, vars: Vec<(String, Value)>) -> R<Value> {
    let root = Env::root();
    for (k, v) in vars {
        root.set(&k, v);
    }
    let e = parse(src).map_err(|m| MError::new("DataFormat.Error", m))?;
    let v = eval(&e, &root)?;
    force(&v)
}
/// With `step`, a top-level `let` is evaluated up to that step. Also returns the step names of the `let`.
/// Time limit per evaluation in seconds (0 = unlimited). Default 60, or `BINAM_M_TIMEOUT_SECS`.
static TIMEOUT_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

pub fn set_timeout_secs(secs: u64) {
    TIMEOUT_SECS.store(secs, std::sync::atomic::Ordering::Relaxed);
}

pub fn timeout_secs() -> u64 {
    let v = TIMEOUT_SECS.load(std::sync::atomic::Ordering::Relaxed);
    if v != u64::MAX {
        return v;
    }
    std::env::var("BINAM_M_TIMEOUT_SECS").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(60)
}

thread_local! {
    /// (deadline, limit in seconds, ticks, expired) of the evaluation running on this thread.
    static DEADLINE: std::cell::Cell<Option<(std::time::Instant, u64, u32, bool)>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn timeout_err<T>(secs: u64) -> R<T> {
    err("Evaluation.Timeout", format!("La consulta M superó el límite de tiempo de {secs} s y se canceló (configurable con BINAM_M_TIMEOUT_SECS; 0 = sin límite)."))
}

/// Time left of the evaluation running on this thread (None = no limit); used by blocking sources (ODBC) to bound their own waits.
pub(crate) fn time_left() -> Option<std::time::Duration> {
    DEADLINE.with(|d| d.get().map(|(at, ..)| at.saturating_duration_since(std::time::Instant::now())))
}

/// Cooperative cancellation: called from the evaluator hot path; checks the clock every 1024 calls
/// and, once expired, keeps failing so that `try ... otherwise` cannot swallow the timeout.
pub(crate) fn check_deadline() -> R<()> {
    check_cancel()?;
    DEADLINE.with(|d| {
        let Some((at, secs, ticks, expired)) = d.get() else { return Ok(()) };
        let ticks = ticks.wrapping_add(1);
        let expired = expired || (ticks % 1024 == 0 && std::time::Instant::now() >= at);
        d.set(Some((at, secs, ticks, expired)));
        if expired { timeout_err(secs) } else { Ok(()) }
    })
}

pub(crate) fn check_cancel() -> R<()> {
    if crate::net_policy::cancelled() {
        return err("Evaluation.Cancelled", "La consulta M se canceló.");
    }
    Ok(())
}

/// Vigila una llamada bloqueante sin mover sus datos ni su resultado de hilo.
pub(crate) fn interruptible<T>(
    time_left: Option<std::time::Duration>,
    interrupt: impl Fn() + Send,
    run: impl FnOnce() -> R<T>,
) -> R<T> {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::time::{Duration, Instant};

    check_cancel()?;
    let cancel = crate::net_policy::current_cancel();
    if time_left.is_none() && cancel.is_none() {
        return run();
    }
    let deadline = time_left.and_then(|left| Instant::now().checked_add(left));
    std::thread::scope(|scope| {
        let (done, wait) = channel::<()>();
        let watcher = scope.spawn(move || {
            let interval = Duration::from_millis(100);
            let mut fired = false;
            loop {
                let wait_for = if fired {
                    interval
                } else {
                    deadline.map_or(interval, |at| interval.min(at.saturating_duration_since(Instant::now())))
                };
                match wait.recv_timeout(wait_for) {
                    Err(RecvTimeoutError::Timeout) => {
                        if fired
                            || cancel.as_ref().is_some_and(crate::OutboundCancel::cancelled)
                            || deadline.is_some_and(|at| Instant::now() >= at)
                        {
                            fired = true;
                            interrupt();
                        }
                    }
                    _ => return fired,
                }
            }
        });
        let result = run();
        drop(done);
        let interrupted = watcher.join().unwrap_or(false);
        check_cancel()?;
        if interrupted {
            return timeout_err(timeout_secs());
        }
        result
    })
}

#[test]
fn interruptible_retries_after_the_first_signal_is_ignored() {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    let (signal, wait) = channel();
    let result = interruptible(
        Some(Duration::ZERO),
        move || { let _ = signal.send(()); },
        || {
            wait.recv_timeout(Duration::from_secs(2)).expect("first interrupt");
            wait.recv_timeout(Duration::from_secs(2)).expect("retried interrupt");
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err().reason, "Evaluation.Timeout");
}

/// Evaluate `src` with other named queries in scope (a query refers to another by its name).
/// With `step`, a top-level `let` is evaluated up to that step. Also returns the step names of the `let`.
/// Cancelled with `Evaluation.Timeout` after `timeout_secs()`.
pub fn eval_queries(src: &str, queries: &[(String, String)], step: Option<&str>) -> R<(Value, Vec<String>)> {
    with_limits(|| eval_queries_inner(src, queries, step))
}

/// Límite de tiempo de la evaluación de este hilo, para que lo respeten los hilos que la ayudan.
#[derive(Clone, Copy)]
pub(crate) struct Deadline(Option<(std::time::Instant, u64, u32, bool)>);

pub(crate) fn current_deadline() -> Deadline {
    Deadline(DEADLINE.with(|d| d.get()))
}

pub(crate) fn set_deadline(d: Deadline) {
    DEADLINE.with(|slot| slot.set(d.0));
}

/// Ejecuta una evaluación con el tiempo máximo, la cancelación y la red de seguridad de todas las consultas.
pub(crate) fn with_limits<T>(run: impl FnOnce() -> R<T>) -> R<T> {
    let secs = timeout_secs();
    let prev = DEADLINE.with(|d| d.replace(if secs == 0 { None } else { Some((std::time::Instant::now() + std::time::Duration::from_secs(secs), secs, 0, false)) }));
    // a bug triggered by a hostile file must become an error of that query, not take the whole application down
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        check_cancel()?;
        run()
    }))
        .unwrap_or_else(|_| err("Internal.Error", "The query hit an internal error while reading its data (malformed or hostile input?)."));
    let expired = DEADLINE.with(|d| d.replace(prev)).is_some_and(|x| x.3);
    check_cancel()?;
    if expired && r.is_ok() {
        return timeout_err(secs);
    }
    r
}

fn eval_queries_inner(src: &str, queries: &[(String, String)], step: Option<&str>) -> R<(Value, Vec<String>)> {
    let root = Env::root();
    for (name, text) in queries {
        match parse(text) {
            Ok(e) => root.bind(name, e),
            Err(m) => root.bind(name, Expr::Error(Box::new(Expr::Str(format!("Query '{name}' has a syntax error: {m}"))))),
        }
    }
    let mut e = parse(src).map_err(|m| MError::new("DataFormat.Error", m))?;
    let mut steps = vec![];
    if let Expr::Let(binds, body) = &mut e {
        steps = binds.iter().map(|b| b.0.clone()).collect();
        if let Some(s) = step {
            if !steps.iter().any(|x| x == s) {
                return err("Expression.Error", format!("The step '{s}' does not exist."));
            }
            **body = Expr::Id(s.to_string());
        }
    }
    let v = eval(&e, &root)?;
    Ok((force(&v)?, steps))
}

fn record_env(fields: &[(String, Expr)], env: &Rc<Env>) -> Rc<Env> {
    let scope = Env::child(env);
    for (k, e) in fields {
        scope.bind(k, e.clone());
    }
    scope
}

pub fn eval_ty(t: &TyX, env: &Rc<Env>) -> R<Ty> {
    let fields = |f: &[(String, TyX, bool)]| -> R<Vec<Fld>> { f.iter().map(|(n, t, o)| Ok(Fld { name: n.clone(), ty: eval_ty(t, env)?, opt: *o })).collect() };
    Ok(match t {
        TyX::Name(n) => match ty::prim(n) {
            Some(t) => t,
            None => match lookup(env, n, false)?.strip() {
                Value::Type(t) => (**t).clone(),
                v => return err("Expression.Error", format!("We cannot convert the value {} to type Type.", v.show())),
            },
        },
        TyX::Nullable(x) => ty::nullable(eval_ty(x, env)?),
        TyX::List(x) => Ty::ListOf(Rc::new(eval_ty(x, env)?)),
        TyX::Rec(f, open) => Ty::Rec { fields: fields(f)?, open: *open },
        TyX::Table(f) => Ty::Tab { fields: fields(f)?, keys: vec![] },
        TyX::TableOf(r) => match eval_ty(r, env)? {
            Ty::Rec { fields, .. } => Ty::Tab { fields, keys: vec![] },
            Ty::P("record") => Ty::P("table"),
            o => return err("Expression.Error", format!("We cannot convert the value {} to type Record.", o.show())),
        },
        TyX::Func(ps, ret) => Ty::Fun { params: fields(ps)?, ret: Rc::new(ret.as_ref().map_or(Ok(ty::any()), |r| eval_ty(r, env))?) },
        TyX::Expr(e) => match eval(e, env)?.strip() {
            Value::Type(t) => (**t).clone(),
            v => return err("Expression.Error", format!("We cannot convert the value {} to type Type.", v.show())),
        },
    })
}

/// The function type `Value.Type` reports (declared parameter and return types, `any` otherwise).
pub fn func_type(f: &Func) -> Ty {
    match f {
        Func::Closure(d, env) => {
            let params = d.params.iter().enumerate().map(|(i, (n, o))| Fld { name: n.clone(), ty: d.ptys.get(i).and_then(|t| t.as_ref()).and_then(|t| eval_ty(t, env).ok()).unwrap_or_else(ty::any), opt: *o }).collect();
            Ty::Fun { params, ret: Rc::new(d.ret.as_ref().and_then(|t| eval_ty(t, env).ok()).unwrap_or_else(ty::any)) }
        }
        Func::Builtin(..) => Ty::Fun { params: vec![], ret: Rc::new(ty::any()) },
        Func::Format(_) => Ty::Fun { params: vec![Fld { name: "binary".into(), ty: Ty::P("binary"), opt: false }], ret: Rc::new(ty::any()) },
    }
}

fn field_of(v: &Value, name: &str, opt: bool) -> R<Value> {
    let v = v.strip();
    match v {
        Value::Record(r) => match r.iter().find(|(k, _)| k == name) {
            Some((_, Value::Err(e))) => Err((**e).clone()),
            Some((_, x)) => Ok(x.clone()),
            None if opt => Ok(Value::Null),
            None => Err(MError { reason: "Expression.Error".into(), message: format!("The field '{name}' of the record wasn't found."), detail: v.clone(), extra: None }),
        },
        Value::Table(t) if t.pending.is_some() => field_of(&force(v)?, name, opt),
        Value::Table(t) => match t.cols.iter().position(|c| c == name) {
            Some(i) => Ok(Value::list(t.rows.iter().map(|r| r[i].clone()).collect())),
            None if opt => Ok(Value::Null),
            None => err("Expression.Error", format!("The column '{name}' of the table wasn't found.")),
        },
        Value::Null if opt => Ok(Value::Null),
        _ => err("Expression.Error", format!("We cannot access a field of a value of type {}.", v.type_name())),
    }
}

fn dsecs(v: &Value) -> Option<i64> {
    Some(match v {
        Value::Date(d) => *d * lib_date::TDAY,
        Value::DateTime(s) | Value::DateTimeZone(s, _) => *s,
        Value::Time(t) => lib_date::ticks(*t),
        _ => return None,
    })
}

/// +, - and * on dates, times and durations.
fn date_arith(op: &str, a: &Value, b: &Value) -> Option<R<Value>> {
    use Value::*;
    let rebuild = |like: &Value, s: i64| -> Value {
        match like {
            Date(_) => Date(s.div_euclid(lib_date::TDAY)),
            DateTime(_) => DateTime(s),
            DateTimeZone(_, z) => DateTimeZone(s, *z),
            _ => Time(s.rem_euclid(lib_date::TDAY) as f64 / 1e7),
        }
    };
    match (op, a, b) {
        ("+", Duration(x), Duration(y)) => Some(Ok(Duration(x + y))),
        ("-", Duration(x), Duration(y)) => Some(Ok(Duration(x - y))),
        ("*", Duration(x), Num(y)) | ("*", Num(y), Duration(x)) => Some(Ok(Duration(x * y))),
        ("/", Duration(x), Num(y)) => Some(Ok(Duration(x / y))),
        ("/", Duration(x), Duration(y)) => Some(Ok(Num(x / y))),
        ("+", d, Duration(x)) | ("+", Duration(x), d) if dsecs(d).is_some() => Some(Ok(rebuild(d, dsecs(d)? + lib_date::ticks(*x)))),
        ("-", d, Duration(x)) if dsecs(d).is_some() => Some(Ok(rebuild(d, dsecs(d)? - lib_date::ticks(*x)))),
        ("-", x, y) if std::mem::discriminant(x) == std::mem::discriminant(y) && dsecs(x).is_some() => {
            let (p, q) = match (x, y) {
                (DateTimeZone(s, z), DateTimeZone(t, w)) => (s - *z as i64 * 600_000_000, t - *w as i64 * 600_000_000),
                _ => (dsecs(x)?, dsecs(y)?),
            };
            Some(Ok(Duration((p - q) as f64 / 1e7)))
        }
        _ => None,
    }
}

fn arith(op: &str, a: &Value, b: &Value) -> R<Value> {
    use Value::*;
    if matches!(a, Null) || matches!(b, Null) {
        return Ok(Null);
    }
    match (op, a, b) {
        ("+", Num(x), Num(y)) => Ok(Num(x + y)),
        ("-", Num(x), Num(y)) => Ok(Num(x - y)),
        ("*", Num(x), Num(y)) => Ok(Num(x * y)),
        ("/", Num(x), Num(y)) => Ok(Num(x / y)),
        ("&", Text(x), Text(y)) => Ok(Text(format!("{x}{y}"))),
        ("&", List(x), List(y)) => Ok(Value::list(x.iter().chain(y.iter()).cloned().collect())),
        ("&", Record(x), Record(y)) => {
            let mut v: Vec<(String, Value)> = x.as_ref().clone();
            for (k, val) in y.iter() {
                match v.iter_mut().find(|(n, _)| n == k) {
                    Some(slot) => slot.1 = val.clone(),
                    None => v.push((k.clone(), val.clone())),
                }
            }
            Ok(Value::record(v))
        }
        ("&", Table(x), Table(y)) => {
            let mut t = match lib_table::append(x, y)? {
                Value::Table(t) => (*t).clone(),
                o => return Ok(o),
            };
            t.pending = match x.pending.clone().or_else(|| y.pending.clone()) {
                Some(p) if p.can_load() => {
                    let (x, y) = (Value::Table(x.clone()), Value::Table(y.clone()));
                    Some(DeferredRows::new(move || {
                        let x = force(&x)?.as_table()?;
                        let y = force(&y)?.as_table()?;
                        lib_table::append(&x, &y)?.as_table()
                    }))
                }
                p => p,
            };
            Ok(Value::Table(Rc::new(t)))
        }
        _ if date_arith(op, a, b).is_some() => date_arith(op, a, b).unwrap(),
        _ => err("Expression.Error", format!("Operator {op} cannot be applied to operands of type {} and {}.", a.type_name(), b.type_name())),
    }
}

pub fn eval(e: &Expr, env: &Rc<Env>) -> R<Value> {
    eval_inner(e, env).and_then(crate::lib_sql::load_cell)
}

fn eval_inner(e: &Expr, env: &Rc<Env>) -> R<Value> {
    check_deadline()?;
    Ok(match e {
        Expr::Null => Value::Null,
        Expr::Bool(b) => Value::Bool(*b),
        Expr::Num(n) => Value::Num(*n),
        Expr::Str(s) => Value::Text(s.clone()),
        Expr::Id(n) | Expr::Incl(n) => match lookup(env, n, false)? {
            Value::Err(e) => return Err((*e).clone()),
            v => v,
        },
        Expr::Implicit => match lookup(env, "_", false)? {
            Value::Err(e) => return Err((*e).clone()),
            v => v,
        },
        Expr::List(items) => {
            let mut out = vec![];
            for i in items {
                match i {
                    Expr::Range(a, b) => match (eval(a, env)?, eval(b, env)?) {
                        (Value::Text(p), Value::Text(q)) if p.chars().count() == 1 && q.chars().count() == 1 => {
                            let (lo, hi) = (p.chars().next().unwrap() as u32, q.chars().next().unwrap() as u32);
                            out.extend((lo..=hi).filter_map(char::from_u32).map(|c| Value::text(c.to_string())));
                        }
                        (lo, hi) => {
                            let (lo, hi) = (lo.as_num()? as i64, hi.as_num()? as i64);
                            let n = (hi as i128 - lo as i128 + 1).max(0) as u128;
                            lib_data::cap_items(n.saturating_add(out.len() as u128))?;
                            out.extend((lo..=hi).map(|x| Value::Num(x as f64)));
                        }
                    },
                    x => out.push(eval(x, env).unwrap_or_else(|e| Value::Err(Rc::new(e)))),
                }
            }
            Value::list(out)
        }
        Expr::Range(..) => return err("Expression.Error", "Range is only valid inside a list."),
        Expr::Record(fields) => {
            let scope = record_env(fields, env);
            let mut out = vec![];
            for (k, fe) in fields {
                let r = if matches!(fe, Expr::Id(n) if n == k) { lookup(env, k, false) } else { lookup(&scope, k, false) };
                out.push((k.clone(), r.unwrap_or_else(|e| Value::Err(Rc::new(e)))));
            }
            Value::record(out)
        }
        Expr::Let(binds, body) => {
            let scope = Env::child(env);
            for (k, x) in binds {
                scope.bind(k, x.clone());
            }
            *scope.once.borrow_mut() = single_use_tables(binds, body);
            eval(body, &scope)?
        }
        Expr::Fn(d) => Value::Func(Func::Closure(d.clone(), env.clone())),
        Expr::Call(f, args) => {
            // #table / #date and friends are written as calls on special identifiers
            if let Expr::Id(n) = f.as_ref() {
                if let Some(r) = special_call(n, args, env) {
                    return r;
                }
            }
            let fv = eval(f, env)?.unmeta();
            let mut a = vec![];
            for x in args {
                a.push(eval(x, env).unwrap_or_else(|e| Value::Err(Rc::new(e))));
            }
            apply_owned(&fv, a)?
        }
        Expr::Field(t, n, opt) => field_of(&eval(t, env)?, n, *opt)?,
        Expr::ImplicitField(n, opt) => field_of(&lookup(env, "_", false)?, n, *opt)?,
        Expr::Index(t, i, opt) => {
            let (tv, iv) = (eval(t, env)?, eval(i, env)?.unmeta());
            let tv = force(&tv)?.unmeta();
            if let (Value::Record(key), Value::Table(t)) = (&iv, &tv) {
                // table{[k = v, ...]}: the single row whose columns equal the key fields
                let cols: Vec<Option<usize>> = key.iter().map(|(k, _)| t.cols.iter().position(|c| c == k)).collect();
                if let Some(i) = cols.iter().position(|c| c.is_none()) {
                    return err("Expression.Error", format!("The field '{}' of the record wasn't found.", key[i].0));
                }
                let hits: Vec<&Vec<Value>> = t.rows.iter().filter(|r| key.iter().zip(&cols).all(|((_, kv), c)| &r[c.unwrap()] == kv.strip())).collect();
                return match hits.as_slice() {
                    [r] => Ok(Value::record(t.cols.iter().cloned().zip(r.iter().cloned()).collect())),
                    [] if *opt => Ok(Value::Null),
                    [] => err("Expression.Error", "The key didn't match any rows in the table."),
                    _ => err("Expression.Error", "The key matched more than one row in the table."),
                };
            }
            let idx = iv.as_num()?;
            if idx < 0.0 {
                return err("Expression.Error", "The index cannot be negative.");
            }
            let idx = idx as usize;
            match &tv {
                Value::List(l) => match l.get(idx) {
                    Some(Value::Err(e)) => return Err((**e).clone()),
                    Some(x) => x.clone(),
                    None if *opt => Value::Null,
                    None => return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation."),
                },
                Value::Table(t) => match t.rows.get(idx) {
                    Some(r) => Value::record(t.cols.iter().cloned().zip(r.iter().cloned()).collect()),
                    None if *opt => Value::Null,
                    None => return err("Expression.Error", "There weren't enough elements in the enumeration to complete the operation."),
                },
                Value::Null if *opt => Value::Null,
                v => return err("Expression.Error", format!("We cannot apply indexing to a value of type {}.", v.type_name())),
            }
        }
        Expr::Un(op, x) => {
            let v = eval(x, env)?.unmeta();
            match (*op, &v) {
                (_, Value::Null) => Value::Null,
                ("-", Value::Num(n)) => Value::Num(-n),
                ("+", Value::Num(_)) => v,
                ("not", Value::Bool(b)) => Value::Bool(!b),
                _ => return err("Expression.Error", format!("Operator {op} cannot be applied to type {}.", v.type_name())),
            }
        }
        Expr::Bin(op, a, b) => match *op {
            "and" | "or" => {
                let and = *op == "and";
                let l = eval(a, env)?.unmeta();
                match l {
                    Value::Bool(x) if x != and => Value::Bool(x),
                    Value::Bool(_) => match eval(b, env)?.unmeta() {
                        v @ (Value::Bool(_) | Value::Null) => v,
                        v => return err("Expression.Error", format!("Operator {op} cannot be applied to type {}.", v.type_name())),
                    },
                    Value::Null => match eval(b, env)?.unmeta() {
                        Value::Bool(y) if y != and => Value::Bool(y),
                        Value::Bool(_) | Value::Null => Value::Null,
                        v => return err("Expression.Error", format!("Operator {op} cannot be applied to type {}.", v.type_name())),
                    },
                    v => return err("Expression.Error", format!("Operator {op} cannot be applied to type {}.", v.type_name())),
                }
            }
            "??" => match eval(a, env)?.unmeta() {
                Value::Null => eval(b, env)?,
                v => v,
            },
            "=" | "<>" => {
                let (x, y) = (eval(a, env)?, eval(b, env)?);
                let (x, y) = (force(&x)?, force(&y)?);
                Value::Bool((x == y) == (*op == "="))
            }
            "<" | ">" | "<=" | ">=" => {
                let (x, y) = (eval(a, env)?.unmeta(), eval(b, env)?.unmeta());
                if matches!(x, Value::Null) || matches!(y, Value::Null) {
                    Value::Null
                } else {
                    if std::mem::discriminant(&x) != std::mem::discriminant(&y) {
                        return err("Expression.Error", format!("Operator {op} cannot be applied to operands of type {} and {}.", x.type_name(), y.type_name()));
                    }
                    let o = compare(&x, &y);
                    Value::Bool(match *op {
                        "<" => o.is_lt(),
                        ">" => o.is_gt(),
                        "<=" => o.is_le(),
                        _ => o.is_ge(),
                    })
                }
            }
            _ => arith(op, &eval(a, env)?.unmeta(), &eval(b, env)?.unmeta())?,
        },
        Expr::If(c, a, b) => match eval(c, env)?.unmeta() {
            Value::Bool(true) => eval(a, env)?,
            Value::Bool(false) => eval(b, env)?,
            v => return err("Expression.Error", format!("We cannot convert the value {} to type Logical.", v.show())),
        },
        Expr::Try(x, otherwise) => match eval(x, env) {
            Ok(v) if otherwise.is_some() => v,
            Ok(v) => Value::record(vec![("HasError".into(), Value::Bool(false)), ("Value".into(), v)]),
            Err(er) if lib_remote::untrappable(&er.reason) || er.reason == "Formula.Firewall" => return Err(er),
            Err(er) => match otherwise {
                Some(o) => eval(o, env)?,
                None => Value::record(vec![
                    ("HasError".into(), Value::Bool(true)),
                    ("Error".into(), error_record(&er)),
                ]),
            },
        },
        Expr::Error(x) => {
            let v = eval(x, env)?.unmeta();
            return match v.clone() {
                Value::Text(m) => Err(MError::new("Expression.Error", m)),
                Value::Record(rv) => Err(MError {
                    extra: {
                        let g = |n: &str| rv.iter().find(|(k, _)| k == n).map(|x| x.1.clone());
                        match (g("Message.Format"), g("Message.Parameters"), g("ErrorCode")) {
                            (None, None, None) => Some(Rc::new((Value::Null, Value::Null, Value::Null))),
                            (f, p, c) => Some(Rc::new((f.unwrap_or(Value::Null), p.unwrap_or(Value::Null), c.unwrap_or(Value::Null)))),
                        }
                    },
                    reason: field_of(&v, "Reason", true)?.as_text().map(str::to_string).unwrap_or_default(),
                    message: field_of(&v, "Message", true)?.as_text().map(str::to_string).unwrap_or_default(),
                    detail: field_of(&v, "Detail", true)?,
                }),
                other => err("Expression.Error", format!("We cannot convert the value {} to type Text.", other.show())),
            };
        }
        Expr::Type(t) => Value::Type(Rc::new(eval_ty(t, env)?)),
        Expr::Is(x, t) => Value::Bool(ty::value_is(&eval(x, env)?, &eval_ty(t, env)?)),
        Expr::As(x, t) => {
            let v = eval(x, env)?;
            let t = eval_ty(t, env)?;
            if !ty::value_is(&v, &t) {
                return err("Expression.Error", format!("We cannot convert the value {} to type {}.", v.show(), t.show()));
            }
            v
        }
        Expr::Meta(x, m) => {
            let v = eval(x, env)?.unmeta();
            let old = match eval(x, env)? {
                Value::Meta(_, o) => o.as_ref().clone(),
                _ => vec![],
            };
            match eval(m, env)?.unmeta() {
                Value::Record(r) => {
                    let mut merged = old;
                    for (k, val) in r.iter() {
                        match merged.iter_mut().find(|(n, _)| n == k) {
                            Some(slot) => slot.1 = val.clone(),
                            None => merged.push((k.clone(), val.clone())),
                        }
                    }
                    Value::Meta(Rc::new(v), Rc::new(merged))
                }
                o => return err("Expression.Error", format!("We cannot convert the value {} to type Record.", o.show())),
            }
        }
    })
}

/// The record `try` reports for an error (and `Error.Record` builds).
pub fn error_record(er: &MError) -> Value {
    let (f, p, c) = match &er.extra {
        Some(x) => (x.0.clone(), x.1.clone(), x.2.clone()),
        None => (Value::text(er.message.clone()), Value::Null, Value::Null),
    };
    Value::record(vec![
        ("Reason".into(), Value::text(er.reason.clone())),
        ("Message".into(), Value::text(er.message.clone())),
        ("Detail".into(), er.detail.clone()),
        ("Message.Format".into(), f),
        ("Message.Parameters".into(), p),
        ("ErrorCode".into(), c),
    ])
}

/// `#table(columns, rows)` is a keyword-call in M.
fn special_call(name: &str, args: &[Expr], env: &Rc<Env>) -> Option<R<Value>> {
    if name == "#table" && !args.is_empty() {
        return Some(table_ctor(args, env));
    }
    if name == "#binary" {
        return Some((|| {
            let v = eval(args.first().ok_or_else(|| MError::new("Expression.Error", "#binary needs an argument."))?, env)?;
            Ok(Value::Binary(Rc::new(match v {
                Value::Text(s) => s.into_bytes(),
                Value::List(l) => l.iter().map(|x| x.as_num().map(|n| n as u8)).collect::<R<Vec<u8>>>()?,
                o => return err("Expression.Error", format!("We cannot convert a value of type {} to type Binary.", o.type_name())),
            })))
        })());
    }
    if !matches!(name, "#date" | "#datetime" | "#time" | "#duration" | "#datetimezone") {
        return None;
    }
    Some((|| {
        let v: Vec<f64> = args.iter().map(|x| eval(x, env).and_then(|v| v.as_num())).collect::<R<_>>()?;
        let g = |i: usize| v.get(i).copied().unwrap_or(0.0);
        match name {
            "#date" if v.len() == 3 => lib_date::make_date(v[0], v[1], v[2]),
            "#datetime" if v.len() == 6 => {
                let Value::Date(d) = lib_date::make_date(v[0], v[1], v[2])? else { unreachable!() };
                Ok(Value::DateTime(lib_date::mk(d, lib_date::make_time(v[3], v[4], v[5])?)))
            }
            "#datetimezone" if v.len() == 8 => {
                let Value::Date(d) = lib_date::make_date(v[0], v[1], v[2])? else { unreachable!() };
                Ok(Value::DateTimeZone(lib_date::mk(d, lib_date::make_time(v[3], v[4], v[5])?), (g(6) * 60.0 + g(7)) as i32))
            }
            "#time" if v.len() == 3 => Ok(Value::Time(lib_date::make_time(v[0], v[1], v[2])?)),
            "#duration" if v.len() == 4 => Ok(Value::Duration(g(0) * 86400.0 + g(1) * 3600.0 + g(2) * 60.0 + g(3))),
            _ => err("Expression.Error", format!("Invalid arguments for {name}.")),
        }
    })())
}

fn table_ctor(args: &[Expr], env: &Rc<Env>) -> R<Value> {
    let (c, r) = (eval(&args[0], env)?.unmeta(), eval(args.get(1).unwrap_or(&Expr::List(vec![])), env)?);
    let (cols, types): (Vec<String>, Vec<Ty>) = match &c {
        Value::Type(t) => match ty::tab_fields(t) {
            Some((f, _)) => (f.iter().map(|x| x.name.clone()).collect(), f.iter().map(|x| x.ty.clone()).collect()),
            None => (vec![], vec![]),
        },
        Value::List(l) => (l.iter().map(|x| x.as_text().map(str::to_string)).collect::<R<_>>()?, vec![]),
        Value::Num(n) => ((1..=*n as usize).map(|i| format!("Column{i}")).collect(), vec![]),
        Value::Null => (vec![], vec![]),
        _ => return err("Expression.Error", "#table needs a list of column names."),
    };
    let mut rows = vec![];
    for row in r.as_list()?.iter() {
        let cells = row.as_list()?;
        if cells.len() != cols.len() {
            return err("Expression.Error", "There were more elements in the row than columns.");
        }
        rows.push(cells.as_ref().clone());
    }
    let keys = match &c {
        Value::Type(t) => ty::tab_fields(t).map(|x| x.1.to_vec()).unwrap_or_default(),
        _ => vec![],
    };
    Ok(Value::Table(Rc::new(Table { cols, rows, types, keys, pending: None })))
}

#[cfg(test)]
mod reuse_tests {
    use super::*;

    fn show(m: &str) -> String {
        eval_str(m).unwrap().show()
    }

    const SOURCE: &str = r##"Source = #table({"a","b"}, {{"x","y"},{"1","2"},{"3","4"}})"##;

    #[test]
    fn reused_tables_give_the_same_result_as_copied_ones() {
        let once = show(&format!(r#"let {SOURCE}, H = Table.PromoteHeaders(Source), T = Table.TransformColumnTypes(H, {{{{"x", Int64.Type}}}}) in T"#));
        // `Source` y `H` se usan dos veces: se copian, y siguen intactas
        let twice = show(&format!(r#"let {SOURCE}, H = Table.PromoteHeaders(Source), T = Table.TransformColumnTypes(H, {{{{"x", Int64.Type}}}}), K = H, S = Source in [T = T, K = K, S = S]"#));
        assert!(twice.contains(&once), "{twice} / {once}");
        assert!(twice.contains("\"3\""), "H conserva el texto original: {twice}");
    }

    #[test]
    fn steps_used_inside_functions_are_kept() {
        let v = show(&format!(r#"let {SOURCE}, H = Table.PromoteHeaders(Source), N = List.Transform({{1,2}}, each Table.RowCount(Source)) in [H = Table.RowCount(H), N = N]"#));
        assert_eq!(v, show("[H = 2, N = {3, 3}]"));
    }

    #[test]
    fn only_the_sole_input_of_a_table_step_is_handed_over() {
        let Expr::Let(binds, body) = parse("let A = 1, B = Table.PromoteHeaders(A), C = Table.PromoteHeaders(B), D = B in C").unwrap() else { panic!() };
        assert_eq!(single_use_tables(&binds, &body), HashSet::from(["A".to_string()]));
    }
}
