//! Libros de Excel: el mismo M que genera la interfaz (`sheetHeader` en getdata.js, `navItems`/`loadM` en
//! formats.js y «Detectar tipo de datos» en pq.js).

use super::tools::{free_table, Fail};
use crate::App;
use serde_json::{json, Value as Json};
use std::path::Path;

fn m_text(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\"").replace("#(", "#(#)("))
}

/// Encabezado: textos o enteros distintos con al menos un texto; en la primera fila puede faltar uno.
fn header(row: &[Json], gaps: usize) -> bool {
    let cells: Vec<&Json> = row.iter().filter(|x| !x.is_null() && x.as_str().is_none_or(|s| !s.trim().is_empty())).collect();
    let text = |x: &Json| x.as_str().map_or_else(|| x.to_string(), |s| s.trim().to_lowercase());
    let distinct: std::collections::HashSet<String> = cells.iter().map(|x| text(x)).collect();
    !cells.is_empty()
        && row.len() - cells.len() <= gaps
        && (gaps == 0 || cells.len() > 1 || row.len() == 1)
        && cells.iter().any(|x| x.is_string())
        && cells.iter().all(|x| x.is_string() || x.as_f64().is_some_and(|n| n.fract() == 0.0))
        && distinct.len() == cells.len()
}

/// `(promover, filas a saltar)`: con un titulo encima, `skip` es la fila donde empieza la tabla.
fn sheet_header(rows: &[Vec<Json>]) -> (bool, usize) {
    let promote = rows.first().is_some_and(|r| header(r, 1));
    let skip = if promote {
        0
    } else {
        rows.iter().enumerate().position(|(i, r)| i > 0 && i + 1 < rows.len() && r.len() > 1 && header(r, 0)).unwrap_or(0)
    };
    (promote, skip)
}

fn slash_date(v: &str, us: bool) -> bool {
    let parts: Vec<&str> = v.split('/').collect();
    let [a, b, y] = parts[..] else { return false };
    let digits = |s: &str, max: usize| (!s.is_empty() && s.len() <= max && s.bytes().all(|c| c.is_ascii_digit())).then(|| s.parse::<u32>().ok()).flatten();
    let (Some(a), Some(b), Some(year)) = (digits(a, 2), digits(b, 2), digits(y, 4).filter(|_| y.len() == 4)) else { return false };
    let (day, month) = if us { (b, a) } else { (a, b) };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    day >= 1 && day <= last
}

/// `detectType` de pq.js.
fn detect_type(values: &[&Json], us: bool) -> Option<&'static str> {
    if values.is_empty() {
        return None;
    }
    if values.iter().all(|v| v.is_number()) {
        let whole = values.iter().all(|v| v.as_f64().is_some_and(|n| n.fract() == 0.0));
        return Some(if whole { "Int64.Type" } else { "type number" });
    }
    if values.iter().all(|v| v.is_boolean()) {
        return Some("type logical");
    }
    let texts: Vec<&str> = values.iter().filter_map(|v| v.as_str()).map(str::trim).collect();
    if texts.len() != values.len() {
        return None;
    }
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let whole = |s: &str| digits(s.strip_prefix('-').unwrap_or(s));
    let decimal = |s: &str| s.split_once('.').map_or_else(|| whole(s), |(a, b)| whole(a) && digits(b));
    // `9999-99-99` con lo que siga
    let iso = |s: &str| s.len() >= 10 && s.bytes().take(10).enumerate().all(|(i, c)| if i == 4 || i == 7 { c == b'-' } else { c.is_ascii_digit() });
    Some(if texts.iter().all(|s| whole(s) && s.len() < 16) {
        "Int64.Type"
    } else if texts.iter().all(|s| decimal(s)) {
        "type number"
    } else if texts.iter().all(|s| (iso(s) && matches!(&s[10..], "" | "T00:00:00")) || slash_date(s, us)) {
        "type date"
    } else if texts.iter().all(|s| iso(s) && s.len() >= 16 && s.as_bytes()[10] == b'T') {
        "type datetime"
    } else if texts.iter().all(|s| s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false")) {
        "type logical"
    } else {
        "type text"
    })
}

fn preview(app: &App, m: &str, limit: usize) -> Result<Json, Fail> {
    // el error del motor puede citar el M: no se devuelve
    crate::pq_api::run(&crate::pq_api::Context::new(app), &json!({"m": m, "limit": limit}))
        .map_err(|_| Fail::new("No se pudo leer el libro de Excel.", "Comprueba que es un .xlsx válido y no está protegido."))
}

fn rows_of(table: &Json) -> Vec<Vec<Json>> {
    table["rows"].as_array().into_iter().flatten().filter_map(|r| r.as_array().cloned()).collect()
}

struct Item {
    name: String,
    kind: String,
    hidden: bool,
}

fn type_steps(app: &App, body: &mut Vec<(String, String)>) -> Result<(), Fail> {
    let table = preview(app, &compose(body), 1000)?;
    let culture = app.meta["culture"].as_str().unwrap_or("es-ES").to_string();
    let us = culture.eq_ignore_ascii_case("en-US");
    let rows = rows_of(&table);
    let (mut rest, mut dates, mut dotted) = (Vec::new(), Vec::new(), false);
    for (i, name) in table["columns"].as_array().into_iter().flatten().filter_map(Json::as_str).enumerate() {
        if !matches!(table["types"][i].as_str(), None | Some("any" | "text" | "type any" | "type text")) {
            continue;
        }
        let values: Vec<&Json> = rows.iter().filter_map(|r| r.get(i)).filter(|v| !v.is_null() && v.as_str() != Some("")).collect();
        let Some(kind) = detect_type(&values, us) else { continue };
        let has = |c: char| rows.iter().any(|r| r.get(i).and_then(Json::as_str).is_some_and(|s| s.contains(c)));
        let pair = format!("{{{}, {kind}}}", m_text(name));
        if kind == "type date" && has('/') {
            dates.push(pair);
        } else {
            dotted |= kind == "type number" && has('.');
            rest.push(pair);
        }
    }
    let mut step = |name: &str, list: &[String], culture: Option<&str>| {
        let previous = body.last().expect("hay pasos").0.clone();
        let culture = culture.map_or(String::new(), |c| format!(", {}", m_text(c)));
        body.push((format!("#\"{name}\""), format!("Table.TransformColumnTypes({previous}, {{{}}}{culture})", list.join(", "))));
    };
    if !rest.is_empty() {
        step("Tipo cambiado", &rest, dotted.then_some("en-US"));
    }
    if !dates.is_empty() {
        let name = if rest.is_empty() { "Tipo cambiado" } else { "Tipo cambiado con configuración regional" };
        step(name, &dates, Some(&culture));
    }
    Ok(())
}

fn compose(steps: &[(String, String)]) -> String {
    let body: Vec<String> = steps.iter().map(|(n, e)| format!("    {n} = {e}")).collect();
    format!("let\n{}\nin\n    {}", body.join(",\n"), steps.last().expect("hay pasos").0)
}

/// Importa las hojas pedidas (o todas las visibles) como consultas de Power Query.
pub(crate) fn load(app: &mut App, path: &Path, wanted: Option<&[String]>, warnings: &mut Vec<String>) -> Result<(), Fail> {
    let source = format!("Excel.Workbook(File.Contents({}), [DelayTypes=true, ReadNumericDates=true])", m_text(&path.to_string_lossy()));
    let nav = preview(app, &format!("Table.RemoveColumns({source}, {{\"Data\",\"Table\"}}, MissingField.Ignore)"), 500)?;
    let columns: Vec<&str> = nav["columns"].as_array().into_iter().flatten().filter_map(Json::as_str).collect();
    let at = |row: &[Json], name: &str| columns.iter().position(|c| *c == name).and_then(|i| row.get(i).cloned()).unwrap_or(Json::Null);
    let items: Vec<Item> = rows_of(&nav).iter()
        .map(|r| {
            let name = at(r, "Item").as_str().or(at(r, "Name").as_str()).unwrap_or("").to_string();
            let kind = at(r, "Kind").as_str().unwrap_or("Sheet").to_string();
            Item { name, kind, hidden: at(r, "Hidden").as_bool() == Some(true) }
        })
        .collect();
    let chosen: Vec<&Item> = match wanted {
        Some(names) => names.iter()
            .map(|n| {
                items.iter().find(|i| i.name.to_lowercase() == n.to_lowercase()).ok_or_else(|| {
                    Fail::new(format!("No existe la hoja o tabla «{n}»."), "Usa una de estas.")
                        .options(items.iter().map(|i| i.name.clone()).collect())
                })
            })
            .collect::<Result<_, _>>()?,
        None => {
            let sheets: Vec<&Item> = items.iter().filter(|i| i.kind == "Sheet" && !i.hidden).collect();
            if sheets.is_empty() { items.iter().collect() } else { sheets }
        }
    };
    if chosen.is_empty() {
        return Err(Fail::new("El libro no tiene hojas con datos.", "Elige otro archivo."));
    }
    let mut added = Vec::new();
    for item in chosen {
        let navigation = format!("Origen{{[Item={},Kind={}]}}[Data]", m_text(&item.name), m_text(&item.kind));
        let mut steps = vec![("Origen".to_string(), source.clone())];
        let (mut promote, mut skip, mut detect) = (item.kind != "Table", 0, true);
        if promote {
            let first = preview(app, &compose(&[steps[0].clone(), ("Navegación".into(), navigation.clone())]), 20)?;
            (promote, skip) = sheet_header(&rows_of(&first));
            detect = promote;
            if skip > 0 {
                (promote, detect) = (true, true);
                warnings.push(format!("«{}»: hay un título encima; la tabla empieza en la fila {}.", item.name, skip + 1));
            }
        }
        let navigation = if skip > 0 { format!("Table.Skip({navigation}, {skip})") } else { navigation };
        steps.push(("Navegación".into(), navigation));
        if promote {
            steps.push(("#\"Encabezados promovidos\"".into(), "Table.PromoteHeaders(Navegación, [PromoteAllScalars=true])".into()));
        }
        if detect {
            type_steps(app, &mut steps)?;
        }
        let name = free_table(app, &item.name);
        let m = compose(&steps);
        if let Err(_e) = app.load_query(&name, &m) {
            warnings.push(format!("«{name}»: no se pudo cargar (¿hoja vacía?)."));
            continue;
        }
        app.queries.push((name.clone(), m));
        added.push(json!(name));
    }
    if added.is_empty() {
        return Err(Fail::new("No se cargó ninguna hoja.", "Indica en sheets una hoja con datos."));
    }
    app.detect_excel_relationships(&added);
    app.recalc().map_err(|_| Fail::new("No se pudieron recalcular los cálculos.", "Revisa los cálculos del proyecto."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_header_and_type_rules_as_the_interface() {
        let rows = |j: Json| rows_of(&json!({"rows": j}));
        assert_eq!(sheet_header(&rows(json!([["a", "b"], [1, 2]]))), (true, 0));
        assert_eq!(sheet_header(&rows(json!([["a", null, "c"], [1, 2, 3]]))), (true, 0));
        assert_eq!(sheet_header(&rows(json!([["Informe", null, null], [null, null, null], ["Mes", "Total", 2025], [1, 2, 3]]))), (false, 2));
        assert_eq!(sheet_header(&rows(json!([[1, 2], [3, 4]]))), (false, 0));
        let kind = |v: Json| detect_type(&v.as_array().unwrap().iter().collect::<Vec<_>>(), false);
        assert_eq!(kind(json!([1, 2])), Some("Int64.Type"));
        assert_eq!(kind(json!([1.5, 2])), Some("type number"));
        assert_eq!(kind(json!(["31/01/2025"])), Some("type date"));
        assert_eq!(kind(json!(["2025-01-31T10:30:00"])), Some("type datetime"));
        assert_eq!(kind(json!(["31/02/2025"])), Some("type text"));
        assert_eq!(kind(json!([1, "a"])), None);
        assert_eq!(m_text("C:\\a#(b)\"c"), "\"C:\\a#(#)(b)\"\"c\"");
    }
}
