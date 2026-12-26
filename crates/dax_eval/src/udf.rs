use super::*;
use dax_parser::Parameter;

const TABLE_ARG: &str = "#UDF_TABLE";
const SCALAR_ARG: &str = "#UDF_SCALAR";

#[derive(Clone, Default)]
pub(crate) struct QueryBindings {
    pub(crate) visible: HashMap<String, usize>,
    pub(crate) values: Vec<(String, QueryValue)>,
}

#[derive(Clone)]
pub(crate) enum QueryValue {
    Scalar(Value),
    Table(Rc<tables::Tbl>),
}

impl QueryBindings {
    fn visible_to(&self, function: &str) -> impl Iterator<Item = &(String, QueryValue)> {
        self.values.iter().take(self.visible.get(&function.to_lowercase()).copied().unwrap_or(0))
    }
}

thread_local! {
    static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SEQUENCE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn fresh_name() -> String {
    SEQUENCE.with(|sequence| {
        let n = sequence.get();
        sequence.set(n.wrapping_add(1));
        format!("#udf_{n}")
    })
}

fn with_depth<T>(run: impl FnOnce() -> R<T>) -> R<T> {
    let depth = DEPTH.get();
    if depth >= 64 {
        return dax_err("Se alcanzó el límite de llamadas anidadas de funciones DAX");
    }
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            DEPTH.set(self.0);
        }
    }
    DEPTH.set(depth + 1);
    let _restore = Restore(depth);
    run()
}

#[derive(Clone, Copy)]
enum Kind<'a> {
    Any,
    Table,
    Scalar(&'a str),
    Reference(&'a str),
}

pub(crate) fn validate_signature(params: &[Parameter]) -> R<()> {
    for parameter in params {
        signature(parameter)?;
    }
    Ok(())
}

fn signature(parameter: &Parameter) -> R<(Kind<'_>, bool)> {
    let mut hints = parameter.hints.iter().map(String::as_str).peekable();
    let kind = match hints.peek().copied() {
        Some("ANYVAL") => {
            hints.next();
            Kind::Any
        }
        Some("TABLE") => {
            hints.next();
            Kind::Table
        }
        Some("SCALAR") => {
            hints.next();
            Kind::Scalar("")
        }
        Some(reference @ ("ANYREF" | "COLUMNREF" | "MEASUREREF" | "TABLEREF" | "CALENDARREF")) => {
            hints.next();
            Kind::Reference(reference)
        }
        _ => Kind::Any,
    };
    let kind = match (kind, hints.peek().copied()) {
        (
            Kind::Any | Kind::Scalar(_),
            Some(
                subtype @ ("VARIANT" | "NUMERIC" | "INT64" | "DECIMAL" | "DOUBLE" | "STRING"
                | "DATETIME" | "BOOLEAN"),
            ),
        ) => {
            hints.next();
            Kind::Scalar(subtype)
        }
        _ => kind,
    };
    let lazy = match (kind, hints.next()) {
        (_, Some("EXPR")) | (Kind::Reference(_), None) => true,
        (Kind::Reference(_), _) => {
            return dax_err(&format!(
                "El parámetro «{}» requiere el modo EXPR",
                parameter.name
            ))
        }
        (_, Some("VAL") | None) => false,
        _ => {
            return dax_err(&format!(
                "Tipo o modo de parámetro desconocido para «{}»",
                parameter.name
            ))
        }
    };
    if hints.next().is_some() {
        return dax_err(&format!(
            "Firma de parámetro inválida para «{}»",
            parameter.name
        ));
    }
    Ok((kind, lazy))
}

fn supplied(argument: Option<&Expr>) -> Option<&Expr> {
    argument.filter(|expr| !matches!(expr, Expr::Ident(name) if name.is_empty()))
}

pub(crate) const MAX_EXPANSION_NODES: usize = 65_536;

pub(crate) fn children(expr: &Expr) -> impl Iterator<Item = &Expr> {
    let (args, left, right, vars, params) = match expr {
        Expr::Call { args, .. } | Expr::Table(args) | Expr::Tuple(args) =>
            (args.as_slice(), None, None, &[][..], &[][..]),
        Expr::Unary { e, .. } => (&[][..], Some(e.as_ref()), None, &[][..], &[][..]),
        Expr::Binary { l, r, .. } | Expr::In { l, r } =>
            (&[][..], Some(l.as_ref()), Some(r.as_ref()), &[][..], &[][..]),
        Expr::Var { vars, ret } => (&[][..], Some(ret.as_ref()), None, vars.as_slice(), &[][..]),
        Expr::Lambda { params, body } =>
            (&[][..], Some(body.as_ref()), None, &[][..], params.as_slice()),
        _ => (&[][..], None, None, &[][..], &[][..]),
    };
    args.iter().chain(left).chain(right)
        .chain(vars.iter().map(|(_, value)| value))
        .chain(params.iter().filter_map(|p| p.default.as_ref()))
}

fn charge(expr: &Expr, remaining: &mut usize) -> R<()> {
    let Some(next) = remaining.checked_sub(1) else {
        return dax_err("Se alcanzó el límite de expansión de funciones DAX");
    };
    *remaining = next;
    for child in children(expr) {
        charge(child, remaining)?;
    }
    Ok(())
}

// Sustituye los parámetros y renombra los VAR para que no capturen los nombres del argumento.
fn substitute(expr: &mut Expr, bindings: &HashMap<String, Rc<Expr>>, remaining: &mut usize) -> R<()> {
    match expr {
        Expr::Ident(name) => {
            if let Some(replacement) = bindings.get(&name.to_lowercase()) {
                charge(replacement, remaining)?;
                *expr = replacement.as_ref().clone();
            }
        }
        Expr::Column { table, .. } => {
            if let Some(Expr::Ident(replacement)) = bindings.get(&table.to_lowercase()).map(Rc::as_ref) {
                *table = replacement.clone();
            }
        }
        Expr::Call { args, .. } | Expr::Table(args) | Expr::Tuple(args) => {
            for arg in args {
                substitute(arg, bindings, remaining)?;
            }
        }
        Expr::Unary { e, .. } => substitute(e, bindings, remaining)?,
        Expr::Binary { l, r, .. } | Expr::In { l, r } => {
            substitute(l, bindings, remaining)?;
            substitute(r, bindings, remaining)?;
        }
        Expr::Var { vars, ret } => {
            let mut local = bindings.clone();
            for (name, value) in vars {
                substitute(value, &local, remaining)?;
                let renamed = fresh_name();
                local.insert(name.to_lowercase(), Rc::new(Expr::Ident(renamed.clone())));
                *name = renamed;
            }
            substitute(ret, &local, remaining)?;
        }
        _ => {}
    }
    Ok(())
}

fn expand(expr: &mut Expr, bindings: &HashMap<String, Rc<Expr>>) -> R<()> {
    let mut remaining = MAX_EXPANSION_NODES;
    charge(expr, &mut remaining)?;
    substitute(expr, bindings, &mut remaining)
}

fn cast(value: Value, subtype: &str, name: &str) -> R<Value> {
    if value == Value::Blank || matches!(subtype, "" | "VARIANT") {
        return Ok(value);
    }
    let target = match subtype {
        "INT64" => "INTEGER",
        "DECIMAL" | "DOUBLE" | "NUMERIC" => "DOUBLE",
        hint => hint,
    };
    let result = scalar::call("CONVERT", &[value, Value::Str(target.into())]);
    match result {
        Some(Ok(Value::Num(n))) if subtype == "DECIMAL" && n.is_finite() => {
            Ok(Value::Num((n * 10_000.0).round() / 10_000.0))
        }
        Some(Ok(Value::Num(n)))
            if !n.is_finite()
                || (subtype == "INT64"
                    && !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0)
                        .contains(&n)) =>
        {
            dax_err(&format!(
                "El parámetro «{name}» está fuera del intervalo de {subtype}"
            ))
        }
        Some(Ok(value)) => Ok(value),
        _ => dax_err(&format!(
            "El argumento de «{name}» no se puede convertir a {subtype}"
        )),
    }
}

impl Model {
    pub(crate) fn check_udf_cycles(&self, name: &str, params: &[Parameter], body: &Expr) -> R<()> {
        struct Graph<'a> {
            model: &'a Model,
            active: HashSet<(bool, String)>,
            visited: HashSet<(bool, String)>,
        }
        impl Graph<'_> {
            fn visit<'a>(&mut self, key: (bool, String), roots: impl IntoIterator<Item = &'a Expr>) -> R<()> {
                if self.visited.contains(&key) {
                    return Ok(());
                }
                if self.active.contains(&key) {
                    return dax_err(&format!("Dependencia recursiva de función DAX: {}", key.1));
                }
                if self.active.len() >= 64 {
                    return dax_err("Se alcanzó el límite de dependencias de funciones DAX");
                }
                self.active.insert(key.clone());
                for root in roots {
                    self.walk(root)?;
                }
                self.active.remove(&key);
                self.visited.insert(key);
                Ok(())
            }

            fn walk(&mut self, expr: &Expr) -> R<()> {
                match expr {
                    Expr::Call { name, .. } => {
                        if let Some((params, body)) = self.model.udf(name) {
                            self.visit((true, name.to_lowercase()),
                                std::iter::once(&body).chain(params.iter().filter_map(|p| p.default.as_ref())))?;
                        }
                    }
                    Expr::Bracket(name) | Expr::Column { col: name, .. } => {
                        let key = name.to_lowercase();
                        if let Some((home, source)) = self.model.measures.get(&key) {
                            if matches!(expr, Expr::Column { table, .. }
                                if (!home.is_empty() && !home.eq_ignore_ascii_case(table))
                                    || self.model.table(table).ok().and_then(|t| t.col(name)).is_some())
                            {
                                return Ok(());
                            }
                            let parsed = self.model.parsed(source)?;
                            self.visit((false, key), [parsed.as_ref()])?;
                        }
                    }
                    _ => {}
                }
                for child in children(expr) {
                    self.walk(child)?;
                }
                Ok(())
            }
        }
        Graph { model: self, active: HashSet::new(), visited: HashSet::new() }
            .visit((true, name.to_lowercase()),
                std::iter::once(body).chain(params.iter().filter_map(|p| p.default.as_ref())))
    }

    pub(crate) fn udf_returns_table(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &Ctx,
        depth: usize,
        remaining: &mut usize,
    ) -> bool {
        if depth >= 32 || *remaining == 0 {
            return false;
        }
        let Some((params, mut body)) = self.udf(name) else {
            return false;
        };
        if self.check_udf_cycles(name, &params, &body).is_err() {
            return false;
        }
        let bindings = params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                Some((
                    p.name.to_lowercase(),
                    Rc::new(supplied(args.get(i)).or(p.default.as_ref())?.clone()),
                ))
            })
            .collect();
        if charge(&body, remaining).and_then(|()| substitute(&mut body, &bindings, remaining)).is_err() {
            *remaining = 0;
            return false;
        }
        let mut inner = ctx.clone();
        if let Some(query) = &ctx.query_bindings {
            for (name, value) in query.visible_to(name) {
                match value {
                    QueryValue::Table(table) => { inner.tvars.insert(name.clone(), Rc::clone(table)); }
                    QueryValue::Scalar(_) => { inner.tvars.remove(name); }
                }
            }
        }
        self.is_table_expr_at_depth(&body, &inner, depth + 1, remaining)
    }

    pub(crate) fn udf_scalar_arg(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &Ctx,
        home: &str,
        vars: &HashMap<String, Value>,
    ) -> Option<R<Value>> {
        if name != SCALAR_ARG {
            return None;
        }
        let [expr, Expr::Str(subtype), Expr::Str(parameter)] = args else {
            return Some(dax_err("Firma de parámetro escalar inválida"));
        };
        Some(self.read_udf_scalar(expr, subtype, parameter, ctx, home, vars))
    }

    fn read_udf_scalar(
        &self,
        expr: &Expr,
        subtype: &str,
        parameter: &str,
        ctx: &Ctx,
        home: &str,
        vars: &HashMap<String, Value>,
    ) -> R<Value> {
        if self.is_table_expr(expr, ctx) {
            return dax_err(&format!("El parámetro «{parameter}» requiere un escalar"));
        }
        cast(self.eval(expr, ctx, home, vars)?, subtype, parameter)
    }

    pub(crate) fn is_udf_table_arg(name: &str) -> bool {
        name == TABLE_ARG
    }

    pub(crate) fn call_udf<T>(
        &self,
        name: &str,
        (params, mut body): (Vec<Parameter>, Expr),
        args: &[Expr],
        ctx: &Ctx,
        home: &str,
        vars: &HashMap<String, Value>,
        evaluate: impl FnOnce(&Expr, &Ctx, &str, &HashMap<String, Value>) -> R<T>,
    ) -> R<T> {
        with_depth(|| {
            self.check_udf_cycles(name, &params, &body)?;
            if args.len() > params.len() {
                return dax_err(&format!(
                    "La función «{name}» admite hasta {} argumentos",
                    params.len()
                ));
            }
            let mut inner = ctx.clone();
            inner.tvars.clear();
            inner.touch();
            let mut locals = HashMap::new();
            if let Some(query) = &ctx.query_bindings {
                for (name, value) in query.visible_to(name) {
                    match value {
                        QueryValue::Scalar(value) => {
                            inner.tvars.remove(name);
                            locals.insert(name.clone(), value.clone());
                        }
                        QueryValue::Table(table) => {
                            locals.remove(name);
                            inner.tvars.insert(name.clone(), Rc::clone(table));
                        }
                    }
                }
            }
            let default_ctx = inner.clone();
            let default_vars = locals.clone();
            let mut aliases = HashMap::new();
            for (name, value) in vars {
                let renamed = fresh_name();
                locals.insert(renamed.clone(), value.clone());
                aliases.insert(name.clone(), Rc::new(Expr::Ident(renamed)));
            }
            for (name, value) in &ctx.tvars {
                let renamed = fresh_name();
                inner.tvars.insert(renamed.clone(), Rc::clone(value));
                aliases.insert(name.clone(), Rc::new(Expr::Ident(renamed)));
            }
            let mut bindings = HashMap::new();
            for (index, parameter) in params.iter().enumerate() {
                let explicit = supplied(args.get(index));
                let Some(expr) = explicit.or(parameter.default.as_ref()) else {
                    return dax_err(&format!(
                        "Falta el argumento «{}» de la función «{name}»",
                        parameter.name
                    ));
                };
                let (kind, lazy) = signature(parameter)?;
                let (arg_ctx, arg_vars) = if explicit.is_some() {
                    (ctx, vars)
                } else {
                    (&default_ctx, &default_vars)
                };
                let replacement = if lazy {
                    let mut deferred = expr.clone();
                    if explicit.is_some() {
                        expand(&mut deferred, &aliases)?;
                    }
                    match kind {
                        Kind::Scalar(subtype) => Expr::Call {
                            name: SCALAR_ARG.into(),
                            args: vec![
                                deferred,
                                Expr::Str(subtype.into()),
                                Expr::Str(parameter.name.clone()),
                            ],
                        },
                        Kind::Table if matches!(&deferred, Expr::Ident(name) if self.table(name).is_ok()) => deferred,
                        Kind::Table => Expr::Call {
                            name: TABLE_ARG.into(),
                            args: vec![deferred],
                        },
                        Kind::Reference(reference) => {
                            self.check_udf_reference(expr, home, reference, &parameter.name)?;
                            deferred
                        }
                        Kind::Any => deferred,
                    }
                } else {
                    let slot = fresh_name();
                    match kind {
                        Kind::Table => {
                            inner.tvars.insert(
                                slot.clone(),
                                Rc::new(self.table_expr(expr, arg_ctx, home, arg_vars)?),
                            );
                        }
                        Kind::Any if self.is_table_expr(expr, arg_ctx) => {
                            inner.tvars.insert(
                                slot.clone(),
                                Rc::new(self.table_expr(expr, arg_ctx, home, arg_vars)?),
                            );
                        }
                        Kind::Scalar(subtype) => {
                            locals.insert(
                                slot.clone(),
                                self.read_udf_scalar(
                                    expr,
                                    subtype,
                                    &parameter.name,
                                    arg_ctx,
                                    home,
                                    arg_vars,
                                )?,
                            );
                        }
                        _ => {
                            locals.insert(slot.clone(), self.eval(expr, arg_ctx, home, arg_vars)?);
                        }
                    }
                    Expr::Ident(slot)
                };
                bindings.insert(parameter.name.to_lowercase(), Rc::new(replacement));
            }
            expand(&mut body, &bindings)?;
            evaluate(&body, &inner, home, &locals)
        })
    }

    fn check_udf_reference(&self, expr: &Expr, home: &str, kind: &str, name: &str) -> R<()> {
        let measure = match expr {
            Expr::Bracket(member) | Expr::Column { col: member, .. } => {
                self.measures.contains_key(&member.to_lowercase())
            }
            _ => false,
        };
        let column = !measure
            && self
                .resolve_col(expr, home)
                .ok()
                .is_some_and(|(table, col)| {
                    self.table(&table).ok().and_then(|t| t.col(&col)).is_some()
                });
        let table = matches!(expr, Expr::Ident(table) if self.table(table).is_ok());
        let valid = match kind {
            "ANYREF" => column || measure || table,
            "COLUMNREF" => column,
            "MEASUREREF" => measure,
            "TABLEREF" => table,
            "CALENDARREF" => {
                return unsupported("Las referencias a calendarios DAX aún no están disponibles")
            }
            _ => false,
        };
        if valid {
            Ok(())
        } else {
            dax_err(&format!(
                "El parámetro «{name}» requiere una referencia {kind}"
            ))
        }
    }
}
