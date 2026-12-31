use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Object<'a>(&'static str, &'a str, &'a str, Option<&'a str>);

pub(super) fn relationship_name(rel: &Rel) -> String {
    guid_of(
        &serde_json::json!([rel.from, rel.to])
            .to_string()
            .to_lowercase(),
    )
}

impl Model {
    fn dependency_column(&self, table: &str, name: &str) -> Option<Object<'_>> {
        let table = self.table(table).ok()?;
        let (name, _) = table
            .cols
            .iter()
            .find(|(col, _)| col.eq_ignore_ascii_case(name))?;
        let expr = self
            .col_meta
            .get(&(table.name.to_lowercase(), name.to_lowercase()))
            .and_then(|m| m.expr.as_deref());
        Some(Object(
            if expr.is_some() {
                "CALC_COLUMN"
            } else {
                "COLUMN"
            },
            &table.name,
            name,
            expr,
        ))
    }

    fn dependency_measure(&self, table: Option<&str>, name: &str) -> Option<Object<'_>> {
        let (key, (home, expr)) = self.measures.get_key_value(&name.to_lowercase())?;
        if table.is_some_and(|table| !home.eq_ignore_ascii_case(table)) {
            return None;
        }
        Some(Object(
            "MEASURE",
            home,
            self.measure_names.get(key).unwrap_or(key),
            Some(expr),
        ))
    }

    fn expression_dependencies<'a>(
        &'a self,
        expr: &Expr,
        source: Object<'a>,
        vars: &mut Vec<String>,
        relationships: &[(&Rel, Object<'a>)],
        refs: &mut BTreeSet<Object<'a>>,
        functions_seen: &mut HashSet<String>,
    ) {
        let mut add_column = |column: Object<'a>| {
            let table = if source.0 == "CALC_COLUMN" {
                source.1
            } else {
                column.1
            };
            refs.insert(Object("TABLE", table, table, None));
            refs.insert(column);
        };
        match expr {
            Expr::Bracket(name) => {
                if let Some(column) = (source.0 == "CALC_COLUMN")
                    .then(|| self.dependency_column(source.1, name))
                    .flatten()
                {
                    add_column(column);
                } else if let Some(measure) = self.dependency_measure(None, name) {
                    refs.insert(measure);
                }
            }
            Expr::Column { table, col, .. } => {
                if vars.iter().any(|var| var.eq_ignore_ascii_case(table)) {
                    return;
                }
                if let Some(column) = self.dependency_column(table, col) {
                    add_column(column);
                } else if let Some(measure) = self.dependency_measure(Some(table), col) {
                    refs.insert(measure);
                }
            }
            Expr::Ident(name) => {
                if !vars.iter().any(|var| var.eq_ignore_ascii_case(name)) {
                    if let Ok(table) = self.table(name) {
                        refs.insert(Object("TABLE", &table.name, &table.name, None));
                    }
                }
            }
            Expr::Call { name, args } => {
                if name.eq_ignore_ascii_case("RELATED") {
                    if let [Expr::Column { table, .. }] = args.as_slice() {
                        let mut direct = relationships.iter().filter(|(rel, _)| {
                            rel.active
                                && rel.from.0.eq_ignore_ascii_case(source.1)
                                && rel.to.0.eq_ignore_ascii_case(table)
                        });
                        if let (Some((_, target)), None) = (direct.next(), direct.next()) {
                            refs.insert(*target);
                        }
                    }
                }
                for arg in args {
                    self.expression_dependencies(arg, source, vars, relationships, refs, functions_seen);
                }
                if let Some((params, body)) = self.udf(name) {
                    if functions_seen.insert(name.to_lowercase()) {
                        for default in params.iter().filter_map(|p| p.default.as_ref()) {
                            self.expression_dependencies(default, source, &mut Vec::new(), relationships, refs, functions_seen);
                        }
                        let mut parameters = params.into_iter().map(|p| p.name).collect();
                        self.expression_dependencies(&body, source, &mut parameters, relationships, refs, functions_seen);
                    }
                }
            }
            Expr::Table(args) | Expr::Tuple(args) => {
                for arg in args {
                    self.expression_dependencies(arg, source, vars, relationships, refs, functions_seen);
                }
            }
            Expr::Binary { l, r, .. } | Expr::In { l, r } => {
                self.expression_dependencies(l, source, vars, relationships, refs, functions_seen);
                self.expression_dependencies(r, source, vars, relationships, refs, functions_seen);
            }
            Expr::Unary { e, .. } => {
                self.expression_dependencies(e, source, vars, relationships, refs, functions_seen)
            }
            Expr::Var {
                vars: bindings,
                ret,
            } => {
                let outer = vars.len();
                for (name, value) in bindings {
                    self.expression_dependencies(value, source, vars, relationships, refs, functions_seen);
                    vars.push(name.clone());
                }
                self.expression_dependencies(ret, source, vars, relationships, refs, functions_seen);
                vars.truncate(outer);
            }
            Expr::Lambda { params, body } => {
                let outer = vars.len();
                for default in params.iter().filter_map(|parameter| parameter.default.as_ref()) {
                    self.expression_dependencies(default, source, vars, relationships, refs, functions_seen);
                }
                vars.extend(params.iter().map(|parameter| parameter.name.clone()));
                self.expression_dependencies(body, source, vars, relationships, refs, functions_seen);
                vars.truncate(outer);
            }
            Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) => {}
        }
    }

    pub(super) fn info_dependencies(&self, relationships: &[(usize, bool)]) -> Vec<Vec<Value>> {
        let mut rows = Vec::new();
        let text = |s: &str| Value::Str(s.to_owned().into());
        let mut add = |source: Object<'_>, target: Object<'_>| {
            rows.push(vec![
                Value::Blank,
                text(source.0),
                text(source.1),
                text(source.2),
                source.3.map_or(Value::Blank, text),
                text(target.0),
                text(target.1),
                text(target.2),
                target.3.map_or(Value::Blank, text),
                Value::Blank,
            ]);
        };
        let names: Vec<_> = relationships
            .iter()
            .map(|&(index, _)| relationship_name(&self.rels[index]))
            .collect();
        let relationships: Vec<_> = relationships
            .iter()
            .zip(&names)
            .map(|(&(index, _), name)| {
                let rel = &self.rels[index];
                (
                    rel,
                    Object(
                        if rel.active {
                            "ACTIVE_RELATIONSHIP"
                        } else {
                            "RELATIONSHIP"
                        },
                        &rel.from.0,
                        name,
                        None,
                    ),
                )
            })
            .collect();
        for (rel, source) in &relationships {
            let targets: BTreeSet<_> = [&rel.from, &rel.to]
                .into_iter()
                .filter_map(|(table, column)| self.dependency_column(table, column))
                .collect();
            for target in targets {
                add(*source, target);
            }
        }

        let mut add_expression = |source: Object<'_>| {
            let Some(expr) = source.3.and_then(|expr| parse(expr).ok()) else {
                return;
            };
            let mut refs = BTreeSet::new();
            self.expression_dependencies(&expr, source, &mut Vec::new(), &relationships, &mut refs, &mut HashSet::new());
            for target in refs {
                add(source, target);
            }
        };
        for (name, table, expression) in self.measure_list() {
            add_expression(Object("MEASURE", &table, &name, Some(&expression)));
        }
        for table in &self.tables {
            for (name, _) in &table.cols {
                if let Some(source @ Object("CALC_COLUMN", ..)) =
                    self.dependency_column(&table.name, name)
                {
                    add_expression(source);
                }
            }
        }
        for group in &self.calc_groups {
            for (name, expression) in &group.items {
                add_expression(Object(
                    "CALCULATION_ITEM",
                    &group.table,
                    name,
                    Some(expression),
                ));
            }
        }

        let partitions = self.info_meta["PARTITIONS"].as_array();
        for group in &self.calc_groups {
            let default_name = format!("Partition_{}", group.table);
            let names = match partitions {
                Some(parts) => parts
                    .iter()
                    .filter(|p| {
                        p["Type"].as_i64() == Some(7)
                            && p["TableID"]
                                .as_str()
                                .and_then(|s| s.strip_prefix("@t:"))
                                .is_some_and(|t| t.eq_ignore_ascii_case(&group.table))
                    })
                    .filter_map(|p| p["Name"].as_str())
                    .collect(),
                None => vec![default_name.as_str()],
            };
            for name in names {
                for (item, expression) in &group.items {
                    add(
                        Object("PARTITION", &group.table, name, None),
                        Object("CALCULATION_ITEM", &group.table, item, Some(expression)),
                    );
                }
            }
        }

        for hierarchy in self.info_meta["HIERARCHIES"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let (Some(table), Some(name)) = (
                hierarchy["TableID"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("@t:")),
                hierarchy["Name"].as_str(),
            ) else {
                continue;
            };
            let key = format!("@h:{table}|{name}");
            let targets: BTreeSet<_> = self.info_meta["LEVELS"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|l| {
                    l["HierarchyID"]
                        .as_str()
                        .is_some_and(|id| id.eq_ignore_ascii_case(&key))
                })
                .filter_map(|l| l["ColumnID"].as_str()?.strip_prefix("@c:")?.split_once('|'))
                .filter_map(|(table, column)| self.dependency_column(table, column))
                .collect();
            for target in targets {
                add(
                    Object("HIERARCHY", table, name, None),
                    Object("ATTRIBUTE_HIERARCHY", target.1, target.2, None),
                );
            }
        }

        let mut sort_columns: Vec<_> = self.sort_by.iter().collect();
        sort_columns.sort_unstable_by_key(|(source, _)| *source);
        for ((table, column), (sort_table, sort_column)) in sort_columns {
            if let (Some(source), Some(target)) = (
                self.dependency_column(table, column),
                self.dependency_column(sort_table, sort_column),
            ) {
                add(
                    Object("ATTRIBUTE_HIERARCHY", source.1, source.2, None),
                    Object("ATTRIBUTE_HIERARCHY", target.1, target.2, None),
                );
            }
        }
        rows
    }
}
