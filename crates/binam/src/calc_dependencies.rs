use crate::{Json, Model};
use dax_parser::{parse, Expr};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Default)]
struct References {
    tables: HashSet<String>,
    columns: HashSet<(String, String)>,
    unqualified: HashSet<String>,
    functions_seen: HashSet<String>,
}

impl References {
    fn collect(&mut self, expr: &Expr, vars: &mut Vec<String>, functions: &HashMap<String, Expr>) {
        match expr {
            Expr::Ident(name) if !vars.iter().any(|v| v.eq_ignore_ascii_case(name)) => {
                self.tables.insert(name.to_lowercase());
            }
            Expr::Column { table, col, .. } if !vars.iter().any(|v| v.eq_ignore_ascii_case(table)) => {
                self.columns
                    .insert((table.to_lowercase(), col.to_lowercase()));
            }
            Expr::Bracket(name) => {
                self.unqualified.insert(name.to_lowercase());
            }
            Expr::Call { name, args } => {
                for arg in args {
                    self.collect(arg, vars, functions);
                }
                let key = name.to_lowercase();
                if let Some(definition) = functions.get(&key) {
                    if self.functions_seen.insert(key) {
                        self.collect(definition, &mut Vec::new(), functions);
                    }
                }
            }
            Expr::Table(args) | Expr::Tuple(args) => {
                for arg in args {
                    self.collect(arg, vars, functions);
                }
            }
            Expr::Unary { e, .. } => self.collect(e, vars, functions),
            Expr::Binary { l, r, .. } | Expr::In { l, r } => {
                self.collect(l, vars, functions);
                self.collect(r, vars, functions);
            }
            Expr::Var {
                vars: bindings,
                ret,
            } => {
                let outer = vars.len();
                for (name, value) in bindings {
                    self.collect(value, vars, functions);
                    vars.push(name.clone());
                }
                self.collect(ret, vars, functions);
                vars.truncate(outer);
            }
            Expr::Lambda { params, body } => {
                let outer = vars.len();
                for default in params.iter().filter_map(|parameter| parameter.default.as_ref()) {
                    self.collect(default, vars, functions);
                }
                vars.extend(params.iter().map(|parameter| parameter.name.clone()));
                self.collect(body, vars, functions);
                vars.truncate(outer);
            }
            Expr::Ident(_) | Expr::Column { .. } | Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) => {}
        }
    }
}

struct Definitions {
    tables: HashMap<String, usize>,
    columns: HashMap<(String, String), usize>,
    measures: HashMap<String, (String, String)>,
    functions: HashMap<String, Expr>,
    data_columns: HashSet<(String, String)>,
}

impl Definitions {
    fn dependencies(
        &self,
        expr: &Expr,
        home: &str,
        measures_seen: &mut HashSet<String>,
        deps: &mut BTreeSet<usize>,
    ) {
        let mut refs = References::default();
        refs.collect(expr, &mut Vec::new(), &self.functions);
        for name in refs.unqualified {
            let local = (home.to_string(), name.clone());
            if self.measures.contains_key(&name) {
                self.measure_dependencies(&name, measures_seen, deps);
            } else if self.columns.contains_key(&local) {
                refs.columns.insert(local);
            }
            for table in &refs.tables {
                if table != home {
                    let column = (table.clone(), name.clone());
                    if let Some(&index) = self.columns.get(&column) {
                        deps.insert(index);
                    }
                }
            }
        }
        for (table, col) in refs.columns {
            if let Some(&index) = self.tables.get(&table) {
                deps.insert(index);
            }
            let column = (table.clone(), col.clone());
            if let Some(&index) = self.columns.get(&column) {
                deps.insert(index);
            } else if !self.data_columns.contains(&column)
                && self
                    .measures
                    .get(&col)
                    .is_some_and(|(t, _)| t.is_empty() || *t == table)
            {
                self.measure_dependencies(&col, measures_seen, deps);
            }
        }
        deps.extend(
            refs.tables
                .iter()
                .filter_map(|table| self.tables.get(table)),
        );
        if let Expr::Ident(table) = expr {
            let table = table.to_lowercase();
            deps.extend(
                self.columns
                    .iter()
                    .filter(|((t, _), _)| *t == table)
                    .map(|(_, index)| index),
            );
        }
    }

    fn measure_dependencies(
        &self,
        name: &str,
        seen: &mut HashSet<String>,
        deps: &mut BTreeSet<usize>,
    ) {
        if seen.insert(name.to_string()) {
            let (home, source) = &self.measures[name];
            if let Ok(expr) = parse(source) {
                self.dependencies(&expr, home, seen, deps);
            }
        }
    }
}

pub(super) fn dependencies(model: &Model, calcs: &[Json]) -> Vec<BTreeSet<usize>> {
    if calcs.is_empty() {
        return Vec::new();
    }
    // Refresh may already have replaced the physical schema. Resolve calculated
    // objects from their definitions, even when their values are still absent.
    let mut definitions = Definitions {
        tables: HashMap::new(),
        columns: HashMap::new(),
        functions: model.info_meta["USERDEFINEDFUNCTIONS"].as_array().into_iter().flatten().filter_map(|row| {
            let name = row["Name"].as_str()?.to_lowercase();
            let expr = parse(row["Expression"].as_str()?).ok()?;
            matches!(expr, Expr::Lambda { .. }).then_some((name, expr))
        }).collect(),
        measures: model
            .measure_list()
            .into_iter()
            .map(|(name, home, expr)| (name.to_lowercase(), (home.to_lowercase(), expr)))
            .collect(),
        data_columns: model
            .tables
            .iter()
            .flat_map(|table| {
                table
                    .cols
                    .iter()
                    .map(|(col, _)| (table.name.to_lowercase(), col.to_lowercase()))
            })
            .collect(),
    };
    for (index, calc) in calcs.iter().enumerate() {
        let name = calc["name"].as_str().unwrap_or("").to_lowercase();
        if calc["kind"] == "table" {
            definitions.tables.insert(name, index);
        } else {
            let table = calc["table"].as_str().unwrap_or("").to_lowercase();
            definitions.columns.insert((table, name), index);
        }
    }
    calcs
        .iter()
        .map(|calc| {
            let home = calc["table"].as_str().unwrap_or("").to_lowercase();
            let mut deps = BTreeSet::new();
            if calc["kind"] != "table" {
                deps.extend(definitions.tables.get(&home));
            }
            if let Ok(expr) = parse(calc["expr"].as_str().unwrap_or("")) {
                definitions.dependencies(&expr, &home, &mut HashSet::new(), &mut deps);
            }
            deps
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn orden_de_calculos_incluye_referencias_indirectas_de_funciones() {
        let mut model = Model::empty();
        model.info_meta = json!({"USERDEFINEDFUNCTIONS": [
            {"Name": "F", "Expression": "(t = SUM(T[Base])) => G() + t"},
            {"Name": "G", "Expression": "() => SUM(T[Otra])"}
        ]});
        let calcs = [
            json!({"kind": "column", "table": "T", "name": "Resultado", "expr": "F()"}),
            json!({"kind": "column", "table": "T", "name": "Base", "expr": "1"}),
            json!({"kind": "column", "table": "T", "name": "Otra", "expr": "2"}),
        ];
        assert_eq!(dependencies(&model, &calcs)[0], BTreeSet::from([1, 2]));
    }
}
