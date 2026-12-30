//! Columnas que no salen hacia la IA. La marca es `meta.cols["T[C]"].sensitive`: `true` (puesta por el usuario) o
//! `"derived"` (guardada al exportar lo que aquí se dedujo). En caso de duda, la columna se trata como sensible.

use crate::App;
use std::collections::BTreeSet;

type Set = BTreeSet<String>;

/// Todo lo que no sale hacia la IA, calculado una sola vez por operación. Todo en minúsculas.
#[derive(Default)]
pub(crate) struct Sensitive {
    /// claves `tabla[columna]`
    pub(crate) keys: Set,
    /// tablas (y consultas) de linaje incierto: ni filas, ni recuentos, ni nombres
    hidden: Set,
    measures: Set,
    needles: Set,
    /// tablas con alguna columna sensible
    marked: Set,
}

impl Sensitive {
    pub(crate) fn column(&self, table: &str, column: &str) -> bool {
        self.hidden(table) || self.keys.contains(&format!("{table}[{column}]").to_lowercase())
    }

    pub(crate) fn hidden(&self, table: &str) -> bool {
        self.hidden.contains(&table.to_lowercase())
    }

    pub(crate) fn measure(&self, name: &str) -> bool {
        self.measures.contains(&name.to_lowercase())
    }

    /// Valores de lo marcado (en minúsculas, de 2 o más caracteres), para no repetirlos en textos libres.
    pub(crate) fn values(&self, app: &App) -> Set {
        let mut found = Set::new();
        for table in &app.model.tables {
            for (_, values) in table.cols.iter().filter(|c| self.column(&table.name, &c.0)) {
                found.extend(values.iter().filter_map(|v| match v {
                    dax_eval::Value::Str(s) => Some(s.trim().to_lowercase()),
                    dax_eval::Value::Int(n) => Some(n.to_string()),
                    dax_eval::Value::Num(n) | dax_eval::Value::Currency(n) => Some(n.to_string()),
                    _ => None,
                }).filter(|s| s.chars().count() >= 2));
            }
        }
        found
    }

    /// ¿Esta expresión DAX depende, nombrándolo o no, de algo sensible?
    pub(crate) fn uses(&self, source: &str) -> bool {
        if self.keys.is_empty() {
            return false;
        }
        let source = source.to_lowercase();
        self.needles.iter().any(|n| source.contains(n.as_str()))
            // CALENDARAUTO lee todas las fechas del modelo
            || source.contains("calendarauto")
            || self.hidden.iter().any(|t| mentions(&source, t))
            // TOCSV y TOJSON vuelcan filas enteras sin nombrar ninguna columna
            || (["tocsv", "tojson"].iter().any(|f| source.contains(f)) && self.marked.iter().any(|t| mentions(&source, t)))
    }
}

/// Power Query que cambia la forma de la tabla: no se puede seguir qué columna acaba dónde.
const RESHAPE: &[&str] = &[
    "table.transpose", "table.demoteheaders", "table.transformcolumnnames", "table.unpivot", "table.pivot",
    "table.tocolumns", "table.torows", "table.tolist", "table.torecords", "table.column(", "table.prefixcolumns",
    "table.group", "record.fieldvalues", "record.tolist", "record.totable", "json.fromvalue",
];

pub(crate) fn keys(app: &App) -> Set {
    analyze(app).keys
}

/// Se repite hasta que no cambie nada:
/// - una columna con el mismo nombre que una marcada (tabla renombrada, consulta duplicada, anexada o combinada),
/// - las columnas nuevas que una consulta crea a partir de ellas (renombrar, duplicar, combinar, expandir),
/// - las consultas que filtran, deduplican o unen por ellas, o hacen algo que no se puede seguir,
/// - las medidas, columnas y tablas calculadas que dependen de todo lo anterior.
pub(crate) fn for_chat(app: &App, allow_sensitive: bool) -> Sensitive {
    if allow_sensitive { Sensitive::default() } else { analyze(app) }
}

pub(crate) fn analyze(app: &App) -> Sensitive {
    let mut found = Sensitive::default();
    let mut names = Set::new();
    let column_key = |t: &str, c: &str| format!("{t}[{c}]").to_lowercase();
    let existing: Set = app.model.tables.iter().flat_map(|t| t.cols.iter().map(move |c| column_key(&t.name, &c.0))).collect();
    for (key, props) in app.meta["cols"].as_object().into_iter().flatten() {
        let mark = &props["sensitive"];
        let explicit = mark.as_bool() == Some(true);
        if !explicit && mark != "derived" {
            continue;
        }
        let key = key.to_lowercase();
        // una marca cuya columna ya no existe (renombrada) sigue valiendo por el nombre
        if explicit || !existing.contains(&key) {
            if let Some((_, column)) = key.strip_suffix(']').and_then(|k| k.split_once('[')) {
                names.insert(column.to_string());
            }
        }
        found.keys.insert(key);
    }
    if found.keys.is_empty() {
        return found;
    }
    let reference = |name: &str| format!("[{}]", name.replace(']', "]]").to_lowercase());
    let hide = |found: &mut Sensitive, name: String| {
        for table in app.model.tables.iter().filter(|t| t.name.to_lowercase() == name) {
            found.keys.extend(table.cols.iter().map(|c| column_key(&table.name, &c.0)));
        }
        found.hidden.insert(name);
    };
    loop {
        let size = |f: &Sensitive, names: &Set| (f.keys.len(), f.hidden.len(), f.measures.len(), f.needles.len(), names.len());
        let before = size(&found, &names);
        for table in &app.model.tables {
            for (column, _) in &table.cols {
                let lower = column.to_lowercase();
                let key = column_key(&table.name, column);
                if found.keys.contains(&key) || names.iter().any(|n| same_column(&lower, n)) {
                    found.keys.insert(key);
                    found.needles.insert(reference(column));
                    found.marked.insert(table.name.to_lowercase());
                }
            }
        }
        found.needles.extend(names.iter().map(|n| reference(n)));

        for (query, m) in &app.queries {
            let lower = query.to_lowercase();
            if scan_query(&lower, &m.to_lowercase(), &found.marked, &found.hidden, &mut names) {
                hide(&mut found, lower);
            }
        }

        for (key, (_, source)) in &app.model.measures {
            if found.uses(source) {
                found.measures.insert(key.to_lowercase());
                found.needles.insert(reference(app.model.measure_names.get(key).unwrap_or(key)));
            }
        }
        for calc in &app.calcs {
            let source = calc["expr"].as_str().unwrap_or("").to_lowercase();
            let name = calc["name"].as_str().unwrap_or("").to_lowercase();
            if calc["kind"] == "column" {
                if found.uses(&source) {
                    found.keys.insert(format!("{}[{name}]", calc["table"].as_str().unwrap_or("").to_lowercase()));
                }
            // una tabla calculada puede copiar filas enteras sin nombrar ninguna columna
            } else if found.uses(&source) || found.marked.iter().any(|t| mentions(&source, t)) {
                hide(&mut found, name);
            }
        }
        if before == size(&found, &names) {
            return found;
        }
    }
}

/// `dni`, y lo que Power Query genera al expandir o dividir: `otra.dni`, `dni.1`, `dni - copia`.
fn same_column(column: &str, name: &str) -> bool {
    column == name
        || column.strip_suffix(name).is_some_and(|p| p.ends_with('.'))
        || column.strip_prefix(name).is_some_and(|s| s.starts_with('.') || s.starts_with(" - "))
}

/// ¿Este texto libre (título, nombre de página) repite, como palabra entera, un valor marcado?
pub(crate) fn quotes(values: &Set, text: &str) -> bool {
    let text = text.to_lowercase();
    values.iter().any(|v| mentions(&text, v))
}

/// `'Tabla'` o `Tabla` como palabra suelta; ambos ya en minúsculas.
fn mentions(source: &str, table: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    source.contains(&format!("'{}'", table.replace('\'', "''")))
        || source
            .match_indices(table)
            .any(|(at, found)| !word(source[..at].chars().next_back()) && !word(source[at + found.len()..].chars().next()))
}

/// Funciones de tabla cuyo efecto sobre las columnas se sabe seguir. Cualquier otra oculta la tabla.
const KNOWN: &[&str] = &[
    "addcolumn", "renamecolumns", "duplicatecolumn", "combinecolumns", "splitcolumn", "nestedjoin", "addjoincolumn", "join",
    "expandtablecolumn", "expandrecordcolumn", "aggregatetablecolumn", "transformcolumntypes", "transformcolumns", "removecolumns",
    "selectcolumns", "reordercolumns", "sort", "selectrows", "distinct", "removerowswitherrors", "selectrowswitherrors",
    "removematchingrows", "firstn", "lastn", "skip", "removefirstn", "removelastn", "range", "addindexcolumn", "buffer",
    "combine", "filldown", "fillup", "promoteheaders",
];

fn word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// `_` suelto es la fila entera.
fn whole_row(body: &str) -> bool {
    body.match_indices('_')
        .any(|(at, _)| !word(body[..at].chars().next_back()) && !word(body[at + 1..].chars().next()) && !body[at + 1..].trim_start().starts_with('['))
}

/// Solo textos, llaves y comas: un nombre de columna que se puede leer sin evaluar nada.
fn only_literals(source: &str) -> bool {
    let mut quoted = false;
    source.chars().all(|c| {
        if c == '"' {
            quoted = !quoted;
            return true;
        }
        quoted || c.is_whitespace() || matches!(c, '{' | '}' | ',')
    })
}

/// ¿Llama a una función de tabla desconocida o a una función propia?
fn unknown_call(m: &str) -> bool {
    let (mut quoted, mut outside) = (false, String::with_capacity(m.len()));
    for (i, c) in m.char_indices() {
        if c == '"' {
            // `#"paso"(` es una llamada a un paso o función del usuario
            if quoted && m[i + 1..].trim_start().starts_with('(') {
                return true;
            }
            quoted = !quoted;
        } else if !quoted {
            outside.push(c);
        }
    }
    outside.match_indices('(').any(|(at, _)| {
        let head = outside[..at].trim_end();
        let start = head.rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).map_or(0, |i| i + head[i..].chars().next().map_or(1, char::len_utf8));
        let name = &head[start..];
        if name.is_empty() || head[..start].ends_with('#') {
            return false;
        }
        match name.split_once('.') {
            Some(("table", function)) => !KNOWN.contains(&function),
            Some(_) => false,
            None => !["each", "if", "then", "else", "and", "or", "not", "let", "in", "meta", "try", "otherwise", "is", "as"].contains(&name),
        }
    })
}

/// Recorre una consulta M (en minúsculas): añade a `names` las columnas que crea a partir de las sensibles
/// y devuelve `true` si hay que ocultar toda su tabla. Ante la duda, `true`.
fn scan_query(own: &str, m: &str, tables: &Set, hidden: &Set, names: &mut Set) -> bool {
    let refers = |t: &str| m.contains(&format!("#\"{t}\"")) || mentions(m, t);
    if hidden.iter().any(|h| h != own && refers(h)) {
        return true;
    }
    let field = |text: &str, names: &Set| names.iter().any(|n| text.contains(&format!("[{n}]")) || text.contains(&format!("[#\"{n}\"]")));
    let touches = |text: &str, names: &Set| field(text, names) || names.iter().any(|n| text.contains(&format!("\"{}\"", n.replace('"', "\"\""))));
    let from_marked = tables.iter().any(|t| refers(t));
    if !from_marked && !touches(m, names) {
        return false;
    }
    if RESHAPE.iter().any(|f| m.contains(f)) || unknown_call(m) || (from_marked && m.contains("table.promoteheaders")) {
        return true;
    }
    let mut all = false;
    for args in calls(m, "table.renamecolumns") {
        let pairs = args.get(1).copied().unwrap_or("");
        let lists = literals(pairs);
        if lists.is_empty() || !only_literals(pairs) {
            all = true; // los pares vienen de una variable
        }
        for pair in lists.chunks_exact(2) {
            if names.iter().any(|n| same_column(&pair[0], n)) {
                names.insert(pair[1].clone());
            }
        }
    }
    // el destino de una copia: si no se puede leer, se oculta todo
    let target = |arg: Option<&&str>, names: &mut Set, all: &mut bool| match arg {
        Some(a) if only_literals(a) && !literals(a).is_empty() => names.extend(literals(a)),
        _ => *all = true,
    };
    for args in calls(m, "table.duplicatecolumn") {
        if args.get(1).is_none_or(|a| !only_literals(a) || touches(a, names)) {
            target(args.get(2), names, &mut all);
        }
    }
    for args in calls(m, "table.addcolumn") {
        let depends = args.get(2).is_none_or(|body| touches(body, names) || whole_row(body) || (from_marked && body.contains("#\"")));
        if depends {
            target(args.get(1), names, &mut all);
        }
    }
    for args in calls(m, "table.combinecolumns") {
        if args.get(1).is_none_or(|a| !only_literals(a) || touches(a, names)) {
            target(args.get(3), names, &mut all);
        }
    }
    for args in calls(m, "table.splitcolumn") {
        // sin lista de nombres salen `dni.1`, `dni.2`, que ya cubre `same_column`
        let automatic = args.get(3).is_none_or(|a| a.trim().parse::<u32>().is_ok());
        if args.get(1).is_none_or(|a| !only_literals(a) || touches(a, names)) && !automatic {
            target(args.get(3), names, &mut all);
        }
    }
    for function in ["table.nestedjoin", "table.addjoincolumn"] {
        for args in calls(m, function) {
            // unir por una clave sensible revela qué filas la comparten
            if [1, 3].iter().any(|&i| args.get(i).is_none_or(|a| !only_literals(a) || touches(a, names))) {
                all = true;
            }
            if from_marked {
                target(args.get(4), names, &mut all);
            }
        }
    }
    for args in calls(m, "table.join") {
        if [1, 3].iter().any(|&i| args.get(i).is_none_or(|a| !only_literals(a) || touches(a, names))) {
            all = true;
        }
    }
    for function in ["table.selectrows", "table.removematchingrows"] {
        for args in calls(m, function) {
            let opaque = args.get(1).is_none_or(|p| !p.trim_start().starts_with("each") || touches(p, names) || whole_row(p) || p.contains("#\""));
            all |= opaque;
        }
    }
    for function in ["table.distinct", "table.selectrowswitherrors", "table.removerowswitherrors"] {
        for args in calls(m, function) {
            // sin lista de columnas compara la fila entera
            all |= args.get(1).is_none_or(|a| !only_literals(a) || touches(a, names));
        }
    }
    let sorted_by_it = calls(m, "table.sort").iter().any(|args| args.get(1).is_none_or(|a| touches(a, names)));
    for function in ["table.firstn", "table.lastn", "table.skip", "table.removefirstn", "table.removelastn", "table.range"] {
        for args in calls(m, function) {
            all |= sorted_by_it || args.iter().skip(1).any(|a| touches(a, names) || whole_row(a));
        }
    }
    for args in calls(m, "table.transformcolumns") {
        all |= args.iter().skip(1).any(|a| field(a, names) || a.contains("#\""));
    }
    for function in ["table.expandtablecolumn", "table.expandrecordcolumn", "table.aggregatetablecolumn"] {
        for args in calls(m, function) {
            if args.len() < 3 || !args[2..].iter().take(2).all(|a| only_literals(a)) {
                all = true;
                continue;
            }
            let nested = touches(args[1], names);
            let source = literals(args[2]);
            let target = args.get(3).map(|a| literals(a)).unwrap_or_else(|| source.clone());
            if source.len() != target.len() {
                if nested || touches(args[2], names) {
                    names.extend(literals(&args[2..].join(",")));
                }
                continue;
            }
            for (from, to) in source.iter().zip(target) {
                if names.iter().any(|n| same_column(from, n)) {
                    names.insert(to);
                }
            }
        }
    }
    all
}

/// Argumentos (texto) de cada llamada a `function`.
fn calls<'a>(m: &'a str, function: &str) -> Vec<Vec<&'a str>> {
    let mut found = Vec::new();
    for (at, _) in m.match_indices(function) {
        let Some(body) = m[at + function.len()..].trim_start().strip_prefix('(') else { continue };
        let (mut depth, mut quoted, mut start, mut args) = (0u32, false, 0, Vec::new());
        for (i, c) in body.char_indices() {
            match c {
                '"' => quoted = !quoted,
                _ if quoted => {}
                '(' | '{' | '[' => depth += 1,
                ')' | '}' | ']' if depth > 0 => depth -= 1,
                ')' => {
                    args.push(&body[start..i]);
                    break;
                }
                ',' if depth == 0 => {
                    args.push(&body[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        found.push(args);
    }
    found
}

/// Textos entre comillas, con `""` como comilla.
fn literals(source: &str) -> Vec<String> {
    let (mut found, mut chars) = (Vec::new(), source.chars().peekable());
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut text = String::new();
        while let Some(c) = chars.next() {
            if c == '"' && chars.next_if_eq(&'"').is_none() {
                break;
            }
            text.push(c);
        }
        found.push(text);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(tables: &[(&str, &[&str])]) -> App {
        let mut app = App::new();
        for (name, cols) in tables {
            app.model.set_table(name, cols.iter().map(|c| (c.to_string(), vec![dax_eval::Value::Str("x".into())])).collect());
        }
        app.meta["cols"] = json!({"Clientes[DNI]": {"sensitive": true}});
        app
    }

    #[test]
    fn the_mark_reaches_calculated_copies() {
        let mut app = app(&[("Clientes", &["DNI", "Zona"]), ("Ventas", &["Copia", "Otra", "Volcado", "Libre"]), ("Espejo", &["Zona"])]);
        app.model.set_measure("Uno", "Clientes", "MAX(Clientes[DNI])");
        app.calcs = vec![
            json!({"kind": "column", "table": "Ventas", "name": "Otra", "expr": "Ventas[Copia]"}),
            json!({"kind": "column", "table": "Ventas", "name": "Copia", "expr": "[Uno]"}),
            json!({"kind": "column", "table": "Ventas", "name": "Volcado", "expr": "TOCSV(Clientes)"}),
            json!({"kind": "table", "name": "Espejo", "expr": "DISTINCT(Clientes)"}),
        ];
        for (table, column) in [("Clientes", "DNI"), ("Ventas", "Copia"), ("Ventas", "Otra"), ("Ventas", "Volcado"), ("Espejo", "Zona")] {
            assert!(analyze(&app).column(table, column), "{table}[{column}]");
        }
        assert!(!analyze(&app).column("Ventas", "Libre") && !analyze(&app).column("Clientes", "Zona"));
    }

    #[test]
    fn the_mark_follows_renames_and_derived_queries() {
        // Clientes se renombró a Personas: la marca quedó huérfana
        let mut app = app(&[("Personas", &["DNI", "Zona"]), ("Anexo", &["Documento", "Zona", "Ficha - Copia"]), ("Cruce", &["Clientes.Id2", "Zona"]), ("Girada", &["Column1"])]);
        let q = |n: &str, m: &str| (n.to_string(), m.to_string());
        app.queries = vec![
            q("Anexo", r#"let A = Table.RenameColumns(Personas, {{"DNI", "Documento"}, {"Zona", "Zona"}}), B = Table.DuplicateColumn(A, "Documento", "Ficha - Copia") in B"#),
            q("Cruce", r#"let A = Table.NestedJoin(Otra, {"Zona"}, Personas, {"Zona"}, "P"), B = Table.ExpandTableColumn(A, "P", {"DNI"}, {"Clientes.Id2"}) in B"#),
            q("Girada", "Table.Transpose(Personas)"),
        ];
        for (table, column) in [("Personas", "DNI"), ("Anexo", "Documento"), ("Anexo", "Ficha - Copia"), ("Cruce", "Clientes.Id2"), ("Girada", "Column1")] {
            assert!(analyze(&app).column(table, column), "{table}[{column}]");
        }
        assert!(!analyze(&app).column("Cruce", "Zona") && !analyze(&app).column("Personas", "Zona"));
    }

    #[test]
    fn uncertain_or_filtering_queries_hide_the_whole_table() {
        for m in [
            r#"Table.AddColumn(Clientes, NombreSalida, each [DNI])"#,
            r#"Table.SelectRows(Origen, each [DNI] = "x")"#,
            r#"Table.Distinct(Origen, {"DNI"})"#,
            r#"Table.Join(Origen, {"DNI"}, Otra, {"Id"})"#,
            r#"Table.FirstN(Table.Sort(Origen, {"DNI"}), 3)"#,
            r#"Table.ReplaceValue(Clientes, each [Zona], each [DNI], Replacer.ReplaceValue, {"Zona"})"#,
            r#"MiFuncion(Clientes)"#,
            r#"Table.PromoteHeaders(Clientes)"#,
        ] {
            let mut app = app(&[("Clientes", &["DNI"]), ("Salida", &["Id"])]);
            app.queries = vec![("Salida".into(), m.into()), ("Despues".into(), "Table.Buffer(Salida)".into())];
            let found = analyze(&app);
            assert!(found.hidden("Salida") && found.hidden("Despues"), "{m}");
        }
        let mut app = app(&[("Clientes", &["DNI", "Zona"])]);
        app.queries = vec![("Zonas".into(), r#"Table.SelectRows(Table.SelectColumns(Clientes, {"Zona"}), each [Zona] <> null)"#.into())];
        assert!(!analyze(&app).hidden("Zonas"));
    }

    #[test]
    fn free_text_does_not_repeat_marked_values() {
        let mut app = app(&[("Clientes", &["Zona"])]);
        app.model.set_table("Clientes", vec![("DNI".into(), vec![dax_eval::Value::Str("12345678Z".into())]), ("Zona".into(), vec![dax_eval::Value::Str("Norte".into())])]);
        let values = analyze(&app).values(&app);
        assert!(quotes(&values, "Ficha de 12345678z"));
        assert!(!quotes(&values, "Ventas Norte") && !quotes(&values, "Lote 912345678Z"));
    }

    #[test]
    fn measures_are_sensitive_transitively_and_implicitly() {
        let mut app = app(&[("Clientes", &["DNI", "Zona"])]);
        app.model.set_measure("Uno", "Clientes", "MAX(Clientes[DNI])");
        app.model.set_measure("Dos", "Clientes", "[Uno] & \"\"");
        app.model.set_measure("Libre", "Clientes", "COUNTROWS(Clientes)");
        app.calcs = vec![json!({"kind": "table", "name": "Calendario", "expr": "CALENDARAUTO()"})];
        let found = analyze(&app);
        assert!(found.measure("uno") && found.measure("Dos") && !found.measure("Libre") && found.hidden("Calendario"));
    }
}
