//! Medidas, columnas calculadas y relaciones. Todo se valida antes de tocar el proyecto.

use super::tools::{arg, stopped, Fail, Outcome, Project};
use crate::limites::{vigilar, Presupuesto, COLUMN_TIMEOUT, DAX_MEMORY};
use crate::{ai, ai_proposals, ai_tools};
use dax_eval::Value;
use serde_json::{json, Value as Json};

/// `Tabla[Columna]`, `'Tabla con espacios'[Columna]`, `[Medida]` o `Medida`.
pub(crate) fn split_ref(text: &str) -> (Option<&str>, &str) {
    match text.trim().strip_suffix(']').and_then(|r| r.split_once('[')) {
        Some((table, name)) => {
            let table = table.trim().trim_matches('\'');
            ((!table.is_empty()).then_some(table), name)
        }
        None => (None, text.trim()),
    }
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().collect(), b.to_lowercase().chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut previous = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let next = (previous + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            previous = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

/// Los tres nombres visibles mas parecidos.
pub(crate) fn closest(wanted: &str, mut all: Vec<String>) -> Vec<String> {
    all.sort_by_key(|n| distance(wanted, n));
    all.truncate(3);
    all
}

pub(crate) fn name_of(args: &Json, key: &str) -> Result<String, Fail> {
    let fail = || Fail::new(format!("«{key}» no es un nombre válido."), "Usa un texto corto, sin corchetes, HTML ni URL.");
    let name = ai_proposals::clean(&json!(arg(args, key)?), 128).map_err(|_| fail())?;
    if name.contains(['[', ']']) {
        return Err(fail());
    }
    Ok(name)
}

impl Project {
    pub(crate) fn references(&self) -> Vec<String> {
        let private = ai::analyze(&self.app);
        let mut all: Vec<String> = self.app.model.tables.iter()
            .flat_map(|t| t.cols.iter().filter(|c| !private.column(&t.name, &c.0)).map(|c| format!("{}[{}]", t.name, c.0)))
            .collect();
        all.extend(self.app.model.measure_list().into_iter().filter(|m| !private.measure(&m.0)).map(|m| format!("[{}]", m.0)));
        all
    }

    pub(crate) fn table_name(&self, wanted: &str) -> Result<String, Fail> {
        let wanted = wanted.trim().trim_matches('\'');
        let private = ai::analyze(&self.app);
        let visible: Vec<String> = self.app.model.tables.iter().filter(|t| !private.hidden(&t.name)).map(|t| t.name.clone()).collect();
        visible.iter().find(|t| same(t, wanted)).cloned().ok_or_else(|| {
            Fail::new(format!("No existe la tabla {wanted}."), "Usa una de estas tablas.").options(closest(wanted, visible.clone()))
        })
    }

    /// Columna visible (no sensible) con su nombre real.
    pub(crate) fn column(&self, reference: &str) -> Result<(String, String), Fail> {
        let (table, name) = split_ref(reference);
        let private = ai::analyze(&self.app);
        let found = self.app.model.tables.iter()
            .filter(|t| table.is_some_and(|w| same(&t.name, w)))
            .find_map(|t| t.cols.iter().find(|c| same(&c.0, name)).map(|c| (t.name.clone(), c.0.clone())))
            .filter(|(t, c)| !private.column(t, c));
        found.ok_or_else(|| {
            Fail::new(format!("No existe la columna {reference}."), "Usa una de estas columnas.")
                .options(closest(reference, self.references()))
        })
    }

    /// Un fallo de DAX suele ser un nombre inventado: se dice cuál.
    pub(crate) fn unknown_reference(&self, dax: &str) -> Option<Fail> {
        let mut rest = dax;
        while let Some((_, after)) = rest.split_once('[') {
            let (name, tail) = after.split_once(']')?;
            rest = tail;
            // solo lo visible: un nombre oculto se responde igual que uno inventado
            let column = format!("[{}]", name.to_lowercase());
            let known = self.references().iter().any(|r| r.to_lowercase().ends_with(&column))
                || dax.to_lowercase().contains(&format!("\"{}\"", name.to_lowercase()));
            if !known {
                return Some(Fail::new(format!("No existe la medida ni la columna [{name}]."), "Llama a get_schema y usa un nombre de los que devuelve.")
                    .options(closest(name, self.references())));
            }
        }
        None
    }

    /// Valida una medida sin tocar el proyecto: (tabla, nombre guardado, DAX, valor de ejemplo).
    pub(crate) fn check_measure(&mut self, args: &Json, cancelled: &dyn Fn() -> bool) -> Result<(String, String, String, Json), Fail> {
        self.need_open()?;
        let table = self.table_name(arg(args, "table")?)?;
        let name = name_of(args, "name")?;
        let dax = arg(args, "dax")?.to_string();
        let replace = args["replace"].as_bool() == Some(true);
        let existing = self.app.model.measure_list().into_iter().find(|m| same(&m.0, &name)).map(|m| m.0);
        // el mismo mensaje si el nombre es visible u oculto; una medida oculta tampoco se reemplaza
        let taken = || Fail::new("Ese nombre ya está en uso.", "Usa otro nombre, o replace: true con una medida que veas en get_schema.");
        if existing.as_ref().is_some_and(|m| !replace || ai::analyze(&self.app).measure(m)) {
            return Err(taken());
        }
        if self.app.model.tables.iter().any(|t| t.name == table && t.cols.iter().any(|c| same(&c.0, &name))) {
            return Err(taken());
        }
        if dax.to_lowercase().contains(&format!("[{}]", name.to_lowercase())) {
            return Err(Fail::new("La medida se referencia a sí misma.", "Escribe la expresión sin usar su propio nombre."));
        }
        let sample = self.engine()?.sample_measure(&dax, &table, ai_tools::TURN_TIMEOUT, cancelled);
        let sample = match sample {
            Ok(value) => value,
            Err(message) => {
                return Err(self.unknown_reference(&dax).unwrap_or_else(|| Fail::new(message, "Corrige el DAX; comprueba los nombres con get_schema.")));
            }
        };
        Ok((table, existing.unwrap_or(name), dax, sample))
    }

    pub(crate) fn create_measure(&mut self, args: &Json, cancelled: &dyn Fn() -> bool) -> Outcome {
        let (table, stored, dax, sample) = self.check_measure(args, cancelled)?;
        self.app.model.set_measure(&stored, &table, &dax);
        if let Some(format) = args["format_string"].as_str().filter(|f| !f.is_empty() && f.len() <= 200) {
            self.app.set_meta_prop("measures", &stored, "fmt", Some(json!({"s": format})));
        }
        if let Some(text) = args["description"].as_str().filter(|f| !f.is_empty() && f.len() <= 500) {
            self.app.set_meta_prop("measures", &stored, "desc", Some(json!(text)));
        }
        self.changed();
        let mut out = json!({"medida": format!("[{stored}]"), "tabla": table});
        if !self.config.schema_only {
            out["valor_de_ejemplo"] = sample;
        }
        Ok(out)
    }

    pub(crate) fn check_new_column(&mut self, args: &Json) -> Result<(String, String, String), Fail> {
        self.need_open()?;
        let table = self.table_name(arg(args, "table")?)?;
        let name = name_of(args, "name")?;
        let dax = arg(args, "dax")?.to_string();
        let taken = self.app.model.tables.iter().any(|t| t.name == table && t.cols.iter().any(|c| same(&c.0, &name)))
            || self.app.model.measures.contains_key(&name.to_lowercase());
        if taken {
            return Err(Fail::new("Ese nombre ya está en uso.", "Usa otro nombre."));
        }
        let check = self.engine()?.check_column(&table, &dax);
        if let Err(e) = check {
            return Err(self.unknown_reference(&dax).unwrap_or_else(|| Fail::new(e, "Corrige el DAX; usa solo columnas visibles de get_schema.")));
        }
        Ok((table, name, dax))
    }

    pub(crate) fn create_column(&mut self, args: &Json, cancelled: &(dyn Fn() -> bool + Sync)) -> Outcome {
        let (table, name, dax) = self.check_new_column(args)?;
        let app = &mut self.app;
        let calculated = vigilar(Presupuesto::nuevo(DAX_MEMORY), Some(COLUMN_TIMEOUT), cancelled, || app.calc_column(&table, &name, &dax));
        match calculated {
            Ok(done) => done.map_err(|_| Fail::new("No se pudo calcular la columna.", "Corrige el DAX."))?,
            Err(motive) => {
                // the name is new (checked above): whatever got calculated is removed
                if let Some(t) = self.app.model.tables.iter_mut().find(|t| t.name == table) {
                    t.cols.retain(|c| c.0 != name);
                }
                self.app.model.invalidate();
                return Err(stopped(motive));
            }
        }
        self.app.remember_calc(json!({"kind": "column", "table": table, "name": name, "expr": dax}));
        self.changed();
        let t = self.app.model.tables.iter().find(|t| t.name == table).expect("recién usada");
        let values = t.col(&name).expect("recién creada");
        let kind = self.app.col_dtype(&table, &name, values);
        let mut out = json!({"columna": format!("{table}[{name}]"), "tipo": kind});
        if !self.config.schema_only {
            out["vacios"] = json!(values.iter().filter(|v| **v == Value::Blank).count());
        }
        Ok(out)
    }

    #[allow(clippy::type_complexity)]
    pub(crate) fn check_relationship(&mut self, args: &Json) -> Result<((String, String), (String, String), bool, bool), Fail> {
        self.need_open()?;
        let from = self.column(arg(args, "from")?)?;
        let to = self.column(arg(args, "to")?)?;
        let active = args["active"].as_bool() != Some(false);
        let both = args["both"].as_bool() == Some(true);
        if from.0 == to.0 {
            return Err(Fail::new("La relación debe unir dos tablas distintas.", "Elige columnas de dos tablas."));
        }
        if self.app.model.rels.iter().any(|r| (r.from.0 == from.0 && r.to.0 == to.0) || (r.from.0 == to.0 && r.to.0 == from.0)) && active {
            return Err(Fail::new("Esas tablas ya están relacionadas.", "Usa active: false para una relación inactiva."));
        }
        let keys = self.app.model.tables.iter().find(|t| t.name == to.0).and_then(|t| t.col(&to.1)).expect("validada");
        let distinct: std::collections::HashSet<_> = keys.iter().map(Value::key).collect();
        if distinct.len() != keys.len() {
            return Err(Fail::new(
                format!("{}[{}] tiene valores repetidos.", to.0, to.1),
                "«to» debe ser el lado «uno»: una columna sin repetidos. Quizá hay que invertir from y to.",
            ));
        }
        if active && self.app.closes_second_path(&from.0, &to.0) {
            return Err(Fail::new("Crearía dos caminos de filtro activos.", "Créala con active: false."));
        }
        Ok((from, to, active, both))
    }

    pub(crate) fn create_relationship(&mut self, args: &Json) -> Outcome {
        let (from, to, active, both) = self.check_relationship(args)?;
        let fail = |_: dax_eval::Unsupported| Fail::new("No se pudo crear la relación.", "Revisa las columnas.");
        self.app.model.add_relationship(from.clone(), to.clone()).map_err(fail)?;
        if let Some(r) = self.app.model.rels.last_mut() {
            r.active = active;
            r.both = both;
        }
        self.app.model.invalidate();
        self.changed();
        Ok(json!({"from": format!("{}[{}]", from.0, from.1), "to": format!("{}[{}]", to.0, to.1), "active": active, "both": both}))
    }
}
