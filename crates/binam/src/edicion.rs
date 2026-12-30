//! «Cambiar nombre» y «Eliminar del modelo» de una columna, y deshacer la eliminación de tablas y columnas.

use super::*;

/// Lo que había antes de una eliminación. `after` es la huella del modelo justo después: solo se
/// restaura si el modelo no ha vuelto a cambiar.
pub(crate) struct Borrado {
    after: String,
    tables: Vec<(usize, dax_eval::Table)>,
    rels: Vec<dax_eval::Rel>,
    measures: std::collections::HashMap<String, (String, String)>,
    measure_names: std::collections::HashMap<String, String>,
    calc_groups: Vec<dax_eval::CalcGroup>,
    queries: Vec<(String, String)>,
    qmeta: std::collections::BTreeMap<String, Json>,
    meta: Json,
    calcs: Vec<Json>,
    load: std::collections::BTreeMap<String, Json>,
}

/// Renombra `Tabla[from]` y `'Tabla'[from]` en una expresión DAX; con `bare`, también `[from]` sin tabla.
pub fn rename_column_refs(expr: &str, table: &str, from: &str, to: &str, bare: bool) -> String {
    let c: Vec<char> = expr.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    let word = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '.';
    while i < c.len() {
        if c[i] == '"' {
            // cadena: se copia tal cual
            let mut j = i + 1;
            while j < c.len() {
                if c[j] == '"' {
                    if c.get(j + 1) == Some(&'"') { j += 2; continue; }
                    break;
                }
                j += 1;
            }
            out.extend(&c[i..=j.min(c.len() - 1)]);
            i = j + 1;
            continue;
        }
        if c[i] != '[' {
            out.push(c[i]);
            i += 1;
            continue;
        }
        let (mut name, mut j) = (String::new(), i + 1);
        while j < c.len() {
            if c[j] == ']' {
                if c.get(j + 1) == Some(&']') { name.push(']'); j += 2; continue; }
                break;
            }
            name.push(c[j]);
            j += 1;
        }
        let head = out.trim_end();
        let glued = head.len() == out.len();
        let qualifier = if let Some(h) = head.strip_suffix('\'') {
            let mut start = None;
            let mut rest = h;
            while let Some(p) = rest.rfind('\'') {
                if rest[..p].ends_with('\'') { rest = &rest[..p - 1]; continue; }
                start = Some(p);
                break;
            }
            start.map(|p| h[p + 1..].replace("''", "'"))
        } else {
            let w: String = head.chars().rev().take_while(|&ch| word(ch)).collect::<Vec<_>>().into_iter().rev().collect();
            let keyword = ["return", "in", "and", "or", "not"].iter().any(|k| w.eq_ignore_ascii_case(k));
            (!w.is_empty() && !keyword && (glued || w.to_lowercase() == table.to_lowercase())).then_some(w)
        };
        let hit = name.to_lowercase() == from.to_lowercase()
            && qualifier.map_or(bare, |q| q.to_lowercase() == table.to_lowercase());
        if hit {
            out.push_str(&format!("[{}]", to.replace(']', "]]")));
        } else {
            out.extend(&c[i..=j.min(c.len() - 1)]);
        }
        i = j + 1;
    }
    out
}

/// Campos del informe: todo objeto `{table, column}` que apunte a la columna.
fn walk_report(j: &mut Json, table: &str, from: &str, to: &str) {
    match j {
        Json::Object(m) => {
            let same = |v: Option<&Json>, n: &str| v.and_then(Json::as_str).is_some_and(|s| s.eq_ignore_ascii_case(n));
            if same(m.get("table"), table) && same(m.get("column"), from) {
                m.insert("column".into(), json!(to));
            }
            m.values_mut().for_each(|v| walk_report(v, table, from, to));
        }
        Json::Array(a) => a.iter_mut().for_each(|v| walk_report(v, table, from, to)),
        _ => {}
    }
}

/// DAX con la tabla `from` renombrada: `'from'` y `from` (referencia suelta o calificador). Cadenas, comentarios y `[...]` no se tocan.
pub fn rename_table_refs(expr: &str, from: &str, to: &str) -> String {
    let c: Vec<char> = expr.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    let word = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '.';
    let low = from.to_lowercase();
    let plain = !to.is_empty() && to.chars().all(|ch| ch.is_alphanumeric() || ch == '_') && !to.starts_with(|ch: char| ch.is_numeric());
    let quoted = format!("'{}'", to.replace('\'', "''"));
    while i < c.len() {
        let next = c.get(i + 1).copied();
        // tramo que se copia tal cual: cadena, [nombre] o comentario
        let end = match c[i] {
            '"' | '[' => {
                let close = if c[i] == '"' { '"' } else { ']' };
                let mut j = i + 1;
                while j < c.len() {
                    if c[j] == close {
                        if c.get(j + 1) == Some(&close) { j += 2; continue; }
                        break;
                    }
                    j += 1;
                }
                Some(j + 1)
            }
            '/' | '-' if next == Some(c[i]) => Some((i..c.len()).find(|&j| c[j] == '\n').unwrap_or(c.len())),
            '/' if next == Some('*') => Some((i + 2..c.len()).find(|&j| c[j] == '/' && c[j - 1] == '*').map_or(c.len(), |j| j + 1)),
            _ => None,
        };
        if let Some(end) = end {
            out.extend(&c[i..end.min(c.len())]);
            i = end;
        } else if c[i] == '\'' {
            let (mut name, mut j) = (String::new(), i + 1);
            while j < c.len() {
                if c[j] == '\'' {
                    if c.get(j + 1) == Some(&'\'') { name.push('\''); j += 2; continue; }
                    break;
                }
                name.push(c[j]);
                j += 1;
            }
            if name.to_lowercase() == low { out.push_str(&quoted) } else { out.extend(&c[i..(j + 1).min(c.len())]) }
            i = j + 1;
        } else if word(c[i]) {
            let j = (i..c.len()).find(|&j| !word(c[j])).unwrap_or(c.len());
            let w: String = c[i..j].iter().collect();
            let call = c[j..].iter().find(|ch| !ch.is_whitespace()) == Some(&'(');
            if w.to_lowercase() == low && !call { out.push_str(if plain { to } else { &quoted }) } else { out.push_str(&w) }
            i = j;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// M con las referencias a la consulta `from` renombradas. Si el texto define un paso o campo con ese nombre, no se toca.
pub fn rename_query_refs(m: &str, from: &str, to: &str) -> String {
    let c: Vec<char> = m.chars().collect();
    let word = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '.';
    let reserved = ["and", "as", "each", "else", "error", "false", "if", "in", "is", "let", "meta", "not", "null", "or", "otherwise", "section", "shared", "then", "true", "try", "type"];
    let plain = !to.is_empty() && to.chars().all(|ch| ch.is_alphanumeric() || ch == '_') && !to.starts_with(|ch: char| ch.is_numeric()) && !reserved.contains(&to);
    let new = if plain { to.to_string() } else { format!("#\"{}\"", to.replace('"', "\"\"")) };
    let quoted_end = |mut j: usize| {
        while j < c.len() {
            if c[j] == '"' {
                if c.get(j + 1) == Some(&'"') { j += 2; continue; }
                return j + 1;
            }
            j += 1;
        }
        c.len()
    };
    let (mut out, mut i, mut depth) = (String::new(), 0, 0i32);
    while i < c.len() {
        let next = c.get(i + 1).copied();
        let (end, name) = if c[i] == '#' && next == Some('"') {
            let j = quoted_end(i + 2);
            (j, Some(c[i + 2..j.saturating_sub(1).max(i + 2)].iter().collect::<String>().replace("\"\"", "\"")))
        } else if c[i] == '"' {
            (quoted_end(i + 1), None)
        } else if c[i] == '/' && next == Some('/') {
            ((i..c.len()).find(|&j| c[j] == '\n').unwrap_or(c.len()), None)
        } else if c[i] == '/' && next == Some('*') {
            ((i + 2..c.len()).find(|&j| c[j] == '/' && c[j - 1] == '*').map_or(c.len(), |j| j + 1), None)
        } else if word(c[i]) {
            let j = (i..c.len()).find(|&j| !word(c[j])).unwrap_or(c.len());
            (j, Some(c[i..j].iter().collect()))
        } else {
            depth += match c[i] { '[' => 1, ']' => -1, _ => 0 };
            (i + 1, None)
        };
        if name.as_deref() == Some(from) {
            let defines = c[end..].iter().find(|ch| !ch.is_whitespace()) == Some(&'=');
            if defines { return m.to_string(); }
            if depth == 0 { out.push_str(&new) } else { out.extend(&c[i..end]) }
        } else {
            out.extend(&c[i..end]);
        }
        i = end;
    }
    out
}

fn walk_strings(j: &mut Json, f: &dyn Fn(&str) -> String) {
    match j {
        Json::String(s) => *s = f(s),
        Json::Object(m) => m.values_mut().for_each(|v| walk_strings(v, f)),
        Json::Array(a) => a.iter_mut().for_each(|v| walk_strings(v, f)),
        _ => {}
    }
}

impl App {
    /// Nombres reales de la tabla y la columna, y si es calculada. Rechaza lo que Desktop no deja tocar.
    fn columna_editable(&self, table: &str, col: &str) -> Result<(String, String, bool), String> {
        let t = self.model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(table)).ok_or(format!("no existe la tabla {table}"))?;
        let c = t.cols.iter().find(|c| c.0.to_lowercase() == col.to_lowercase()).ok_or(format!("no existe la columna {table}[{col}]"))?.0.clone();
        let t = t.name.clone();
        if dq::is_table(&self.meta, &t) {
            return Err("No se pueden cambiar las columnas de una tabla DirectQuery.".into());
        }
        if self.is_calc("table", None, &t) || self.model.calc_groups.iter().any(|g| g.table.eq_ignore_ascii_case(&t)) {
            return Err("Las columnas de una tabla calculada se cambian en su definición.".into());
        }
        let calc = self.is_calc("column", Some(&t), &c);
        Ok((t, c, calc))
    }

    /// Guarda el M que la ventana ha preparado con el paso de Power Query (para que actualizar no deshaga el cambio).
    fn set_query_m(&mut self, table: &str, m: Option<&str>) {
        if let (Some(m), Some(q)) = (m, self.queries.iter_mut().find(|q| q.0.eq_ignore_ascii_case(table))) {
            q.1 = m.to_string();
        }
    }

    pub fn rename_column(&mut self, table: &str, from: &str, to: &str, m: Option<&str>) -> Result<(), String> {
        let to = to.trim();
        if to.is_empty() {
            return Err("el nombre no puede estar vacío".into());
        }
        let (t, old, calc) = self.columna_editable(table, from)?;
        if old == to {
            return Ok(());
        }
        let measures = self.model.measure_list();
        let clash = self.model.tables.iter().find(|x| x.name == t)
            .is_some_and(|x| x.cols.iter().any(|c| c.0 != old && c.0.to_lowercase() == to.to_lowercase()));
        if clash || measures.iter().any(|x| x.0.to_lowercase() == to.to_lowercase()) {
            return Err(format!("ya existe [{to}]"));
        }
        // la fecha automática lleva el nombre de la columna: se quita y se vuelve a crear
        let source = format!("{t}[{old}]");
        let autos: Vec<String> = self.meta["tables"].as_object().into_iter().flatten()
            .filter(|(_, v)| v["auto"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(&source)))
            .map(|(k, _)| k.clone())
            .collect();
        autos.iter().for_each(|a| self.remove_auto_date(a));

        let shadowed = measures.iter().any(|x| x.0.to_lowercase() == old.to_lowercase());
        let literal = format!("\"{}\"", old.to_lowercase());
        let fix = |expr: &str, own: bool| {
            let bare = own && !shadowed && !expr.to_lowercase().contains(&literal);
            rename_column_refs(expr, &t, &old, to, bare)
        };
        for (name, home, expr) in &measures {
            let new = fix(expr, home.eq_ignore_ascii_case(&t));
            if new != *expr {
                self.model.set_measure(name, home, &new);
            }
        }
        for c in self.calcs.iter_mut() {
            let own = c["kind"] == "column" && c["table"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&t));
            if let Some(e) = c["expr"].as_str() {
                c["expr"] = json!(fix(e, own));
            }
            if calc && own && c["name"].as_str().is_some_and(|x| x.to_lowercase() == old.to_lowercase()) {
                c["name"] = json!(to);
            }
        }
        for g in self.model.calc_groups.iter_mut() {
            g.items.iter_mut().for_each(|i| i.1 = fix(&i.1, false));
            g.fmts.values_mut().for_each(|v| *v = fix(v, false));
        }
        if let Some(table) = self.model.tables.iter_mut().find(|x| x.name == t) {
            table.cols.iter_mut().filter(|c| c.0 == old).for_each(|c| c.0 = to.to_string());
        }
        for r in self.model.rels.iter_mut() {
            for end in [&mut r.from, &mut r.to] {
                if end.0.eq_ignore_ascii_case(&t) && end.1.to_lowercase() == old.to_lowercase() {
                    end.1 = to.to_string();
                }
            }
        }

        // metadatos: claves «Tabla[Columna]», ordenar por, tabla de fechas, jerarquías y filtros de roles
        if let Some(cols) = self.meta.get_mut("cols").and_then(Json::as_object_mut) {
            let prefix = format!("{}[", t.to_lowercase());
            for (k, v) in cols.iter_mut() {
                if k.to_lowercase().starts_with(&prefix) && v["sortby"].as_str().is_some_and(|s| s.to_lowercase() == old.to_lowercase()) {
                    v["sortby"] = json!(to);
                }
            }
            if let Some(k) = cols.keys().find(|k| k.to_lowercase() == source.to_lowercase()).cloned() {
                if let Some(v) = cols.remove(&k) {
                    cols.insert(format!("{t}[{to}]"), v);
                }
            }
        }
        if let Some(ts) = self.meta.get_mut("tables").and_then(Json::as_object_mut) {
            for (k, v) in ts.iter_mut() {
                if k.eq_ignore_ascii_case(&t) && v["date"].as_str().is_some_and(|s| s.to_lowercase() == old.to_lowercase()) {
                    v["date"] = json!(to);
                }
            }
        }
        for h in self.meta.get_mut("hierarchies").and_then(Json::as_array_mut).into_iter().flatten() {
            if h["table"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&t)) {
                for level in h["levels"].as_array_mut().into_iter().flatten() {
                    if level.as_str().is_some_and(|s| s.to_lowercase() == old.to_lowercase()) {
                        *level = json!(to);
                    }
                }
            }
        }
        for role in self.meta.get_mut("roles").and_then(Json::as_array_mut).into_iter().flatten() {
            for (table, filter) in role.get_mut("filters").and_then(Json::as_object_mut).into_iter().flatten() {
                let own = table.eq_ignore_ascii_case(&t);
                walk_strings(filter, &|e| fix(e, own));
            }
        }
        walk_strings(&mut self.meta, &|e| rename_column_refs(e, &t, &old, to, false));
        walk_report(&mut self.report, &t, &old, to);
        self.set_query_m(&t, m);
        self.sync_sort();
        if !autos.is_empty() {
            self.auto_date(&t, to, None)?;
            let (before, after) = (format!("LocalDateTable_{t}_{old}"), format!("LocalDateTable_{t}_{to}"));
            walk_strings(&mut self.report, &|s| if s == before { after.clone() } else { s.to_string() });
        }
        self.model.invalidate();
        self.recalc_all();
        Ok(())
    }

    /// «Eliminar del modelo» sobre una columna: se van sus relaciones, niveles, fecha automática y definición.
    /// Lo que la usaba (medidas, visuales) queda con error, como en Desktop.
    pub fn delete_column(&mut self, table: &str, col: &str, m: Option<&str>) -> Result<(), String> {
        let (t, old, _) = self.columna_editable(table, col)?;
        let at = self.model.tables.iter().position(|x| x.name == t).ok_or("sin tabla")?;
        if self.model.tables[at].cols.len() < 2 {
            return Err("Es la única columna de la tabla: elimine la tabla.".into());
        }
        let source = format!("{t}[{old}]");
        let autos: Vec<String> = self.meta["tables"].as_object().into_iter().flatten()
            .filter(|(_, v)| v["auto"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(&source)))
            .map(|(k, _)| k.clone())
            .collect();
        let mut names = autos.clone();
        names.push(t.clone());
        let snap = self.foto(&names);
        autos.iter().for_each(|a| self.remove_auto_date(a));
        let at = self.model.tables.iter().position(|x| x.name == t).ok_or("sin tabla")?;
        self.model.tables[at].cols.retain(|c| c.0 != old);
        let same = |n: &str| n.to_lowercase() == old.to_lowercase();
        self.model.rels.retain(|r| ![&r.from, &r.to].iter().any(|e| e.0.eq_ignore_ascii_case(&t) && same(&e.1)));
        self.calcs.retain(|c| !(c["kind"] == "column" && c["table"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&t)) && c["name"].as_str().is_some_and(same)));
        if let Some(cols) = self.meta.get_mut("cols").and_then(Json::as_object_mut) {
            let prefix = format!("{}[", t.to_lowercase());
            for (k, v) in cols.iter_mut() {
                if k.to_lowercase().starts_with(&prefix) && v["sortby"].as_str().is_some_and(same) {
                    v.as_object_mut().map(|o| o.remove("sortby"));
                }
            }
            // las marcas de sensible se conservan: siguen ocultando por nombre
            cols.retain(|k, v| v["sensitive"] == true || k.to_lowercase() != source.to_lowercase());
        }
        if let Some(ts) = self.meta.get_mut("tables").and_then(Json::as_object_mut) {
            for (k, v) in ts.iter_mut() {
                if k.eq_ignore_ascii_case(&t) && v["date"].as_str().is_some_and(same) {
                    v.as_object_mut().map(|o| o.remove("date"));
                }
            }
        }
        if let Some(hs) = self.meta.get_mut("hierarchies").and_then(Json::as_array_mut) {
            for h in hs.iter_mut().filter(|h| h["table"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&t))) {
                if let Some(levels) = h["levels"].as_array_mut() {
                    levels.retain(|l| !l.as_str().is_some_and(same));
                }
            }
            hs.retain(|h| h["levels"].as_array().is_none_or(|l| !l.is_empty()));
        }
        self.set_query_m(&t, m);
        self.sync_sort();
        self.model.invalidate();
        self.recalc_all();
        self.apilar(snap);
        Ok(())
    }

    /// «Cambiar nombre» de una tabla: modelo, DAX, consulta M y sus referencias, metadatos e informe.
    pub fn rename_table(&mut self, from: &str, to: &str) -> Result<(), String> {
        let to = to.trim();
        if to.is_empty() || to.chars().any(|c| c.is_control()) {
            return Err("el nombre no puede estar vacío ni llevar caracteres de control".into());
        }
        let old = self.model.tables.iter().find(|t| t.name.eq_ignore_ascii_case(from)).ok_or(format!("no existe la tabla {from}"))?.name.clone();
        if old == to {
            return Ok(());
        }
        if dq::is_table(&self.meta, &old) || self.meta["tables"][&old]["auto"].is_string() {
            return Err("Esta tabla no admite cambiar el nombre (DirectQuery o fecha automática).".into());
        }
        let low = old.to_lowercase();
        let other = |n: &str| n.to_lowercase() != low && n.to_lowercase() == to.to_lowercase();
        if self.model.tables.iter().any(|t| other(&t.name)) || self.queries.iter().any(|q| other(&q.0)) {
            return Err(format!("ya existe la tabla {to}"));
        }
        let is = |n: &str| n.to_lowercase() == low;
        let dax = |e: &str| rename_table_refs(e, &old, to);
        for t in self.model.tables.iter_mut().filter(|t| is(&t.name)) {
            t.name = to.to_string();
        }
        for r in self.model.rels.iter_mut() {
            for end in [&mut r.from, &mut r.to] {
                if is(&end.0) {
                    end.0 = to.to_string();
                }
            }
        }
        for (name, home, expr) in self.model.measure_list() {
            let h = if is(&home) { to.to_string() } else { home.clone() };
            let e = dax(&expr);
            if h != home || e != expr {
                self.model.set_measure(&name, &h, &e);
            }
        }
        for g in self.model.calc_groups.iter_mut() {
            if is(&g.table) {
                g.table = to.to_string();
            }
            g.items.iter_mut().for_each(|i| i.1 = dax(&i.1));
            g.fmts.values_mut().for_each(|v| *v = dax(v));
        }
        for c in self.calcs.iter_mut() {
            if c["kind"] == "table" && c["name"].as_str().is_some_and(is) {
                c["name"] = json!(to);
            }
            if c["table"].as_str().is_some_and(is) {
                c["table"] = json!(to);
            }
            if let Some(e) = c["expr"].as_str() {
                c["expr"] = json!(dax(e));
            }
        }
        for q in self.queries.iter_mut() {
            if is(&q.0) {
                q.0 = to.to_string();
            } else {
                q.1 = rename_query_refs(&q.1, &old, to);
            }
        }
        if let Some(v) = self.qmeta.remove(&low) {
            self.qmeta.insert(to.to_lowercase(), v);
        }
        if let Some(k) = self.load.keys().find(|k| is(k)).cloned() {
            if let Some(v) = self.load.remove(&k) {
                self.load.insert(to.to_string(), v);
            }
        }
        // metadatos: claves por tabla y «Tabla[Columna]», jerarquías, filtros de roles y origen de las fechas automáticas
        let column_suffix = |key: &str| {
            key.match_indices('[').find(|(i, _)| is(&key[..*i])).map(|(i, _)| i)
        };
        let rekey = |o: &mut serde_json::Map<String, Json>, columns: bool| {
            let keys: Vec<_> = o.keys().filter_map(|k| {
                if columns {
                    column_suffix(k).filter(|&i| {
                        k.strip_suffix(']').is_some_and(|key| key.len() > i && self.model.tables.iter()
                            .find(|t| t.name == to)
                            .is_some_and(|t| t.col(&key[i + 1..]).is_some()))
                    }).map(|i| (k.clone(), format!("{to}{}", &k[i..])))
                } else if is(k) {
                    Some((k.clone(), to.to_string()))
                } else {
                    None
                }
            }).collect();
            for (k, new) in keys {
                if let Some(v) = o.remove(&k) {
                    o.insert(new, v);
                }
            }
        };
        for key in ["tables", "cols", "storage", "layout", "layouts"] {
            if let Some(o) = self.meta.get_mut(key).and_then(Json::as_object_mut) {
                rekey(o, key == "cols");
            }
        }
        for h in self.meta.get_mut("hierarchies").and_then(Json::as_array_mut).into_iter().flatten() {
            if h["table"].as_str().is_some_and(is) {
                h["table"] = json!(to);
            }
        }
        for v in self.meta.get_mut("tables").and_then(Json::as_object_mut).into_iter().flatten().map(|x| x.1) {
            if let Some(a) = v["auto"].as_str().and_then(|a| column_suffix(a).map(|i| format!("{to}{}", &a[i..]))) {
                v["auto"] = json!(a);
            }
        }
        for role in self.meta.get_mut("roles").and_then(Json::as_array_mut).into_iter().flatten() {
            if let Some(o) = role.get_mut("filters").and_then(Json::as_object_mut) {
                o.values_mut().for_each(|v| walk_strings(v, &dax));
                rekey(o, false);
            }
        }
        // informe: cualquier referencia {table} y las expresiones de los cálculos visuales
        fn walk(j: &mut Json, low: &str, to: &str, dax: &dyn Fn(&str) -> String) {
            match j {
                Json::Object(m) => {
                    for (k, v) in m.iter_mut() {
                        match v {
                            Json::String(s) if (k == "table" || k == "home") && s.to_lowercase() == low => *s = to.to_string(),
                            Json::String(s) if k == "expr" => *s = dax(s),
                            _ => walk(v, low, to, dax),
                        }
                    }
                }
                Json::Array(a) => a.iter_mut().for_each(|v| walk(v, low, to, dax)),
                _ => {}
            }
        }
        walk(&mut self.report, &low, to, &dax);
        self.sync_sort();
        self.model.invalidate();
        self.recalc_all();
        Ok(())
    }

    fn huella(&self) -> String {
        let tables: Vec<_> = self.model.tables.iter().map(|t| (&t.name, t.rows(), t.cols.iter().map(|c| &c.0).collect::<Vec<_>>())).collect();
        let rels: Vec<_> = self.model.rels.iter().map(|r| (&r.from, &r.to, r.active, r.both)).collect();
        json!([self.project_serial, tables, rels, self.model.measure_list(), self.queries, self.calcs, self.meta]).to_string()
    }

    /// Copia de lo que puede perder una eliminación; de las tablas, solo las nombradas (pueden ser grandes).
    pub(crate) fn foto(&self, tables: &[String]) -> Borrado {
        Borrado {
            after: String::new(),
            tables: self.model.tables.iter().enumerate()
                .filter(|(_, t)| tables.iter().any(|n| n.eq_ignore_ascii_case(&t.name)))
                .map(|(i, t)| (i, t.clone()))
                .collect(),
            rels: self.model.rels.clone(),
            measures: self.model.measures.clone(),
            measure_names: self.model.measure_names.clone(),
            calc_groups: self.model.calc_groups.clone(),
            queries: self.queries.clone(),
            qmeta: self.qmeta.clone(),
            meta: self.meta.clone(),
            calcs: self.calcs.clone(),
            load: self.load.clone(),
        }
    }

    pub(crate) fn apilar(&mut self, mut snap: Borrado) {
        snap.after = self.huella();
        if self.borrados.len() == 10 {
            self.borrados.remove(0);
        }
        self.borrados.push(snap);
    }

    /// Deshace la última eliminación de tabla o columna.
    pub fn restaurar_borrado(&mut self) -> Result<(), String> {
        let now = self.huella();
        if self.borrados.last().is_none_or(|b| b.after != now) {
            return Err("No se puede deshacer: el modelo ha cambiado desde la eliminación.".into());
        }
        let b = self.borrados.pop().ok_or("nada que deshacer")?;
        for (at, table) in b.tables {
            self.model.tables.retain(|t| t.name != table.name);
            let at = at.min(self.model.tables.len());
            self.model.tables.insert(at, table);
        }
        self.model.rels = b.rels;
        self.model.measures = b.measures;
        self.model.measure_names = b.measure_names;
        self.model.calc_groups = b.calc_groups;
        (self.queries, self.qmeta, self.meta, self.calcs, self.load) = (b.queries, b.qmeta, b.meta, b.calcs, b.load);
        self.sync_sort();
        self.model.invalidate();
        self.recalc_all();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{rename_column_refs as r, rename_query_refs as q, rename_table_refs as t};

    #[test]
    fn renombrar_tabla_en_dax_y_m() {
        assert_eq!(t("SUM(Ventas[x]) + COUNTROWS('ventas') + [Ventas] & \"Ventas\" -- Ventas", "Ventas", "Mis Ventas"), "SUM('Mis Ventas'[x]) + COUNTROWS('Mis Ventas') + [Ventas] & \"Ventas\" -- Ventas");
        assert_eq!(t("Year(Year[d])", "Year", "Anio"), "Year(Anio[d])");
        assert_eq!(q("let a = Ventas, b = #\"Ventas\", c = a[Ventas] & \"Ventas\" in c", "Ventas", "Mis Ventas"), "let a = #\"Mis Ventas\", b = #\"Mis Ventas\", c = a[Ventas] & \"Ventas\" in c");
        assert_eq!(q("let Ventas = 1 in Ventas", "Ventas", "V2"), "let Ventas = 1 in Ventas");
    }

    #[test]
    fn solo_cambia_la_columna_de_esa_tabla() {
        assert_eq!(r("SUM(Ventas[Total]) + SUM('Ventas'[total]) + SUM(Otra[Total]) + [Total]", "Ventas", "Total", "Neto", false), "SUM(Ventas[Neto]) + SUM('Ventas'[Neto]) + SUM(Otra[Total]) + [Total]");
        assert_eq!(r("[Total] * 2 & \"[Total]\"", "Ventas", "Total", "Neto", true), "[Neto] * 2 & \"[Total]\"");
        assert_eq!(r("VAR x = 1 RETURN [Total] + 'Mis Ventas'[Total]", "Ventas", "Total", "A]B", true), "VAR x = 1 RETURN [A]]B] + 'Mis Ventas'[Total]");
    }
}
