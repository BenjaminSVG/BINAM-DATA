use super::{arity, conv, text, val, with_detail};
use crate::value::{err, Table, Value, R};
use std::sync::atomic::{AtomicU64, Ordering};

// The SQL forms measured in oracle/m5_m_exprs{,2}.txt.
pub(super) fn to_expression(args: &[Value]) -> R<Value> {
    arity(args, 2)?;
    let sql = text(&args[0])?;
    let environment = val(&args[1])?;
    let Value::Record(fields) = environment else {
        return conv(environment, "Record");
    };
    let tokens: Vec<_> = sql.split_whitespace().collect();
    let Some((select, query)) = tokens.split_first() else {
        return unsupported(sql);
    };
    if !select.eq_ignore_ascii_case("select") {
        return unsupported(sql);
    }

    let mut m = Expression::new();
    match query {
        [n] if n.parse::<i64>().is_ok() => m.constant(n, "Int64.Type"),
        [a, "+", b] if a.parse::<i64>().is_ok() && b.parse::<i64>().is_ok() => {
            m.constant(&format!("{a} + {b}"), "Int64.Type")
        }
        [s] if s.len() >= 2
            && s.starts_with('\'')
            && s.ends_with('\'')
            && !s[1..s.len() - 1].contains('\'') =>
        {
            m.constant(&quote(&s[1..s.len() - 1]), "type text")
        }
        ["*", "from", source] if identifier(source) => {
            let table = lookup(environment, fields, source)?;
            let columns: Vec<_> = table
                .cols
                .iter()
                .map(|c| rename(&format!("{source}.{c}"), c))
                .collect();
            return Ok(Value::text(format!(
                "(environment) => Table.RenameColumns({}, {{{}}})",
                prefix(source),
                columns.join(", ")
            )));
        }
        ["count(*)", "from", source] if identifier(source) => {
            lookup(environment, fields, source)?;
            let table = m.step(prefix(source));
            let row = m.next();
            return m.anonymous(|name| {
                format!(
                    "Table.Group({table}, {{}}, {{{{{name}, ({row}) => Table.RowCount({row})}}}})"
                )
            });
        }
        [column, "from", source] if identifier(column) && identifier(source) => {
            lookup(environment, fields, source)?;
            let table = m.step(prefix(source));
            m.project(&table, &[(format!("{source}.{column}"), column)])
        }
        [column, "as", alias, "from", source]
            if [column, alias, source].into_iter().all(|s| identifier(s)) =>
        {
            lookup(environment, fields, source)?;
            let table = m.step(prefix(source));
            let alias_pair = rename(&format!("{source}.{column}"), alias);
            let table = m.step(format!("Table.RenameColumns({table}, {{{alias_pair}}})"));
            m.project(&table, &[(alias.to_string(), alias)])
        }
        [column, "from", source, "where", field, "=", number]
            if [column, source, field].into_iter().all(|s| identifier(s))
                && number.parse::<i64>().is_ok() =>
        {
            let table = lookup(environment, fields, source)?;
            let resolved = |c: &str| {
                if table.cols.contains(&c.to_string()) {
                    format!("{source}.{c}")
                } else {
                    c.into()
                }
            };
            let input = m.step(prefix(source));
            let row = m.next();
            let field_name = resolved(field);
            let operand = if field_name == *field {
                field_name
            } else {
                format!("{row}[{field_name}]")
            };
            let selected = m.step(format!(
                "Table.SelectRows({input}, ({row}) => Value.NullableEquals({operand}, {number}))"
            ));
            m.project(&selected, &[(resolved(column), column)])
        }
        [first, second, "from", source, "where", field, ">", number, "order", "by", sort]
            if first.ends_with(',')
                && [*second, *source, *field, *sort, first.trim_end_matches(',')]
                    .into_iter()
                    .all(identifier)
                && number.parse::<i64>().is_ok() =>
        {
            lookup(environment, fields, source)?;
            let table = m.step(prefix(source));
            let row = m.next();
            let table = m.step(format!(
                "Table.SelectRows({table}, ({row}) => {row}[{source}.{field}] > {number})"
            ));
            let row = m.next();
            let table = m.step(format!(
                "Table.Sort({table}, {{{{({row}) => {row}[{source}.{sort}], Order.Ascending}}}})"
            ));
            let first = first.trim_end_matches(',');
            m.project(
                &table,
                &[
                    (format!("{source}.{first}"), first),
                    (format!("{source}.{second}"), second),
                ],
            )
        }
        [column, "from", left, "inner", "join", right, "on", a, "=", b]
            if identifier(left) && identifier(right) =>
        {
            let Some(output) = qualified(column, left) else {
                return unsupported(sql);
            };
            if qualified(a, left).is_none() || qualified(b, right).is_none() {
                return unsupported(sql);
            }
            lookup(environment, fields, left)?;
            lookup(environment, fields, right)?;
            let l = m.next();
            let r = m.next();
            let join = m.next();
            let table = m.step(format!(
                "let\r\n        {l} = {},\r\n        {r} = {},\r\n        {join} = Table.Join({l}, {{{}}}, {r}, {{{}}}, JoinKind.Inner, null, {{Value.NullableEquals}})\r\n    in\r\n        {join}",
                prefix(left), prefix(right), quote(a), quote(b),
            ));
            m.project(&table, &[(column.to_string(), output)])
        }
        _ => unsupported(sql),
    }
}

fn identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn qualified<'a>(s: &'a str, table: &str) -> Option<&'a str> {
    let (source, column) = s.split_once('.')?;
    (source == table && identifier(column)).then_some(column)
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace("#(", "#(#)(").replace('"', "\"\""))
}

fn rename(from: &str, to: &str) -> String {
    format!("{{{}, {}}}", quote(from), quote(to))
}

fn prefix(source: &str) -> String {
    format!(
        "Table.PrefixColumns(environment[{source}], {})",
        quote(source)
    )
}

fn lookup<'a>(environment: &Value, fields: &'a [(String, Value)], source: &str) -> R<&'a Table> {
    let (_, value) = fields
        .iter()
        .find(|(name, _)| name == source)
        .ok_or_else(|| {
            with_detail(
                "Expression.Error",
                &format!("The field '{source}' of the record wasn't found."),
                environment,
            )
        })?;
    match val(value)? {
        Value::Table(table) => Ok(table),
        _ => err("Expression.Error", "We cannot convert Type to Table type."),
    }
}

fn unsupported(sql: &str) -> R<Value> {
    Err(with_detail(
        "Expression.Error",
        &format!("The command '{sql}' isn't supported."),
        &Value::text(sql),
    ))
}

struct Expression {
    counter: u64,
    steps: Vec<String>,
}

impl Expression {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            counter: NEXT.fetch_add(16, Ordering::Relaxed),
            steps: Vec::new(),
        }
    }

    fn next(&mut self) -> String {
        let name = format!("t{}", self.counter);
        self.counter += 1;
        name
    }

    fn step(&mut self, expr: String) -> String {
        let name = self.next();
        self.steps.push(format!("    {name} = {expr}"));
        name
    }

    fn constant(&mut self, literal: &str, ty: &str) -> R<Value> {
        let table = self.step("Table.FromRows({{}}, {})".into());
        let row = self.next();
        self.anonymous(|name| {
            format!("Table.AddColumn({table}, {name}, ({row}) => {literal}, {ty})")
        })
    }

    fn anonymous(&mut self, operation: impl FnOnce(&str) -> String) -> R<Value> {
        let guid =
            crate::lib_misc::call("Text.NewGuid", &[]).expect("Text.NewGuid is registered")?;
        let Value::Text(guid) = guid else {
            return err("Expression.Error", "Text.NewGuid must return text.");
        };
        let guid = guid.replace('-', "");
        let column = format!("{guid}..1");
        let table = self.step(operation(&quote(&column)));
        self.project(&table, &[(column, &format!("{guid}.1"))])
    }

    fn project(&mut self, table: &str, columns: &[(String, &str)]) -> R<Value> {
        let names = columns
            .iter()
            .map(|(column, _)| quote(column))
            .collect::<Vec<_>>()
            .join(", ");
        let aliases = columns
            .iter()
            .map(|(column, alias)| rename(column, alias))
            .collect::<Vec<_>>()
            .join(", ");
        let last = self.step(format!("Table.SelectColumns({table}, {{{names}}})"));
        let steps = self.steps.join(",\r\n");
        Ok(Value::text(format!("(environment) => Table.RenameColumns(let\r\n{steps}\r\nin\r\n    {last}, {{{aliases}}})")))
    }
}
