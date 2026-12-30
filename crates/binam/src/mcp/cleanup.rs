use super::tools::{arg, stopped, tool, Fail, Outcome, Project};
use crate::limites::{vigilar, Presupuesto, LOAD_MEMORY};
use crate::pq_cleanup::{self, Operation};
use serde_json::{json, Value as Json};
use std::time::Duration;

const LIST: &str = "list_queries";
const PREVIEW: &str = "preview_query";
const OPERATIONS: &[(&str, &str, &[&str])] = &[
    (
        "remove_duplicates",
        "Quita duplicados según las columnas indicadas o toda la fila.",
        &[],
    ),
    (
        "remove_empty",
        "Quita filas con null o texto vacío en la columna.",
        &["column"],
    ),
    (
        "fill_empty",
        "Rellena valores null hacia abajo o hacia arriba.",
        &["column", "direction"],
    ),
    (
        "change_type",
        "Cambia el tipo de una columna.",
        &["column", "data_type"],
    ),
    (
        "rename_column",
        "Cambia el nombre de una columna.",
        &["column", "new_name"],
    ),
    ("remove_columns", "Quita una o más columnas.", &["columns"]),
    (
        "trim_text",
        "Recorta espacios en los extremos del texto.",
        &["column"],
    ),
    (
        "clean_text",
        "Quita caracteres de control del texto.",
        &["column"],
    ),
    (
        "replace_values",
        "Reemplaza el valor completo de la celda.",
        &["column", "old_value", "new_value"],
    ),
    (
        "filter_rows",
        "Conserva las filas que cumplen la comparación indicada.",
        &["column", "operator", "value"],
    ),
    (
        "split_column",
        "Divide texto por delimitador CSV con nombres de salida explícitos.",
        &["column", "delimiter", "names"],
    ),
    (
        "undo_query_step",
        "Quita el último paso y vuelve al paso anterior.",
        &[],
    ),
];

pub(super) fn read_only(name: &str) -> bool {
    matches!(name, LIST | PREVIEW)
}

pub(super) fn edits(name: &str) -> bool {
    OPERATIONS.iter().any(|(op, _, _)| *op == name)
}

pub(super) fn definitions() -> Vec<Json> {
    let string = json!({"type": "string"});
    let strings = json!({"type": "array", "items": string, "uniqueItems": true});
    let scalar = json!({"type": ["string", "number", "boolean", "null"]});
    let mut tools = vec![
        tool(
            LIST,
            "Enumera las consultas y tablas cargadas que se pueden limpiar, con sus pasos de Binam Queries.",
            json!({}),
            &[],
            true,
            false,
        ),
        tool(
            PREVIEW,
            "Muestra filas y el perfil de cada columna sobre hasta 1000 filas.",
            json!({"query": string, "limit": {"type": "integer", "minimum": 0, "maximum": 20}}),
            &["query"],
            true,
            false,
        ),
    ];
    for &(name, description, fields) in OPERATIONS {
        let mut required = vec!["query"];
        required.extend_from_slice(fields);
        let mut properties = json!({"query": string});
        for &field in fields {
            properties[field] = match field {
                "columns" | "names" => strings.clone(),
                "direction" => json!({"enum": ["down", "up"]}),
                "data_type" => json!({"enum": pq_cleanup::TYPES}),
                "operator" => json!({"enum": pq_cleanup::COMPARISONS}),
                "value" | "old_value" | "new_value" => scalar.clone(),
                _ => string.clone(),
            };
        }
        if name == "remove_duplicates" {
            properties["columns"] = strings.clone();
        }
        tools.push(tool(name, description, properties, &required, false, true));
    }
    tools
}

fn invalid(error: impl Into<String>) -> Fail {
    Fail::new(
        error,
        "Revisa las consultas con list_queries y los argumentos de la herramienta.",
    )
}

impl Project {
    fn cleanup_name(&self, args: &Json) -> Result<String, Fail> {
        let name = arg(args, "query")?;
        pq_cleanup::names(&self.app)
            .into_iter()
            .find(|n| n == name)
            .ok_or_else(|| invalid("No existe la consulta indicada."))
    }

    pub(super) fn cleanup_permission(&self) -> Result<(), Fail> {
        self.need_open()?;
        if self.config.schema_only {
            return Err(invalid("El usuario solo permite ver el esquema."));
        }
        Ok(())
    }

    pub(super) fn query_edit(
        &mut self,
        name: &str,
        args: &Json,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Outcome {
        let change = self.query_change(name, args, cancelled)?;
        let result = change.apply(&mut self.app);
        self.changed();
        Ok(result)
    }

    pub(super) fn query_change(
        &self,
        name: &str,
        args: &Json,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<pq_cleanup::Change, Fail> {
        self.cleanup_permission()?;
        let query = self.cleanup_name(args)?;
        let mut params = args
            .as_object()
            .cloned()
            .ok_or_else(|| invalid("Envía un objeto de argumentos."))?;
        if params.contains_key("operation") {
            return Err(invalid(
                "La operación viene determinada por la herramienta invocada.",
            ));
        }
        params.remove("query");
        params.insert("operation".into(), json!(name));
        let op: Operation = serde_json::from_value(Json::Object(params))
            .map_err(|_| invalid("Argumentos de limpieza inválidos."))?;
        vigilar(
            Presupuesto::nuevo(LOAD_MEMORY),
            Some(Duration::from_secs(10)),
            cancelled,
            || pq_cleanup::prepare(&self.app, &query, &op, self.chat_sensitive),
        )
        .map_err(stopped)?
        .map_err(invalid)
    }

    pub(super) fn query_read(
        &self,
        name: &str,
        args: &Json,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Outcome {
        self.need_open()?;
        if name == LIST {
            let privacy = self.privacy();
            let queries: Vec<_> = pq_cleanup::names(&self.app)
                .into_iter()
                .filter(|name| !privacy.hidden(name))
                .map(|name| {
                    let steps = if privacy.keys.is_empty() {
                        pq_cleanup::steps(&pq_cleanup::query_m(&self.app, &name).unwrap_or_default())
                    } else {
                        vec![]
                    };
                    json!({"query": name, "steps": steps})
                })
                .collect();
            return Ok(json!({"queries": queries, "step_names_hidden": !privacy.keys.is_empty()}));
        }
        self.cleanup_permission()?;
        let query = self.cleanup_name(args)?;
        let limit = match args.get("limit") {
            Some(value) => value
                .as_u64()
                .filter(|n| *n <= 20)
                .ok_or_else(|| invalid("El límite debe estar entre 0 y 20."))?
                as usize,
            None => 10,
        };
        vigilar(
            Presupuesto::nuevo(LOAD_MEMORY),
            Some(Duration::from_secs(10)),
            cancelled,
            || pq_cleanup::preview(&self.app, &query, limit, self.chat_sensitive),
        )
        .map_err(stopped)?
        .map_err(invalid)
    }
}
