//! PBIR filters (`filterConfig`) and basic visual formatting <-> Binam Data JSON (Binam Data code).
//!
//! Only shapes present in the Acme fixtures are mapped: a `Categorical` filter on one column whose
//! condition is `In(values)` or `Not(In(values))` with string, integer (`5L`), decimal (`1.5D`) or
//! boolean literals. Everything else (TopN, RelativeDate, Advanced, measures, dates...) is kept verbatim
//! (`pbi.unmapped`) and re-exported untouched; nothing is invented.

use crate::diag::Diag;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') { t[1..t.len() - 1].replace("''", "'") } else { t.to_string() }
}
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn num_json(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 1e15 { json!(f as i64) } else { json!(f) }
}

/// PBIR literal text (`'x'`, `true`, `5L`, `1.5D`) -> JSON value.
pub fn lit_val(raw: &str) -> Option<Value> {
    let t = raw.trim();
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') {
        return Some(json!(unquote(t)));
    }
    match t {
        "true" => return Some(json!(true)),
        "false" => return Some(json!(false)),
        _ => {}
    }
    if let Some(n) = t.strip_suffix('L') {
        return n.parse::<i64>().ok().map(|n| json!(n));
    }
    if let Some(n) = t.strip_suffix('D') {
        return n.parse::<f64>().ok().filter(|f| f.is_finite()).map(num_json);
    }
    None
}

/// JSON value -> PBIR literal text.
pub fn lit_out(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(quote(s)),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(format!("{i}L"))
            } else {
                n.as_f64().filter(|f| f.is_finite()).map(|f| format!("{f}D"))
            }
        }
        _ => None,
    }
}

/// Equality that treats 8 and 8.0 alike.
pub fn veq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// 20 hex chars derived from a string (deterministic ids for generated filters).
pub fn hex_id(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    let h2 = h.rotate_left(23).wrapping_mul(0x9E3779B97F4A7C15);
    format!("{:010x}{:010x}", h & 0xff_ffff_ffff, (h2 >> 24) & 0xff_ffff_ffff)
}

// ------------------------------------------------------------------ filters

fn column_of(e: &Value, aliases: &HashMap<String, String>) -> Option<(String, String)> {
    let c = e.get("Column")?;
    let sr = c.get("Expression")?.get("SourceRef")?;
    let table = match (sr.get("Entity").and_then(Value::as_str), sr.get("Source").and_then(Value::as_str)) {
        (Some(e), _) => e.to_string(),
        (None, Some(s)) => aliases.get(s)?.clone(),
        _ => return None,
    };
    Some((table, c.get("Property")?.as_str()?.to_string()))
}

/// Raw PBIR filter -> Binam Data filter (without the `pbi` key), or `None` when the shape is not verified.
pub fn map_filter(f: &Value) -> Option<Value> {
    let kind = f.get("type")?.as_str()?;
    // tarjeta de filtrado avanzado todavia sin condiciones
    if kind == "Advanced" && f.get("filter").is_none() {
        let (table, column) = column_of(f.get("field")?, &HashMap::new())?;
        return Some(json!({"table":table,"column":column,"kind":"adv","values":[]}));
    }
    if kind != "Categorical" {
        return None;
    }
    let (table, column) = column_of(f.get("field")?, &HashMap::new())?;
    if f.get("filter").is_none() {
        return Some(json!({"table":table,"column":column,"kind":"basic","values":[]}));
    }
    let body = f.get("filter")?;
    if body.get("Version")?.as_i64()? != 2 {
        return None;
    }
    let mut aliases = HashMap::new();
    for s in body.get("From")?.as_array()? {
        aliases.insert(s.get("Name")?.as_str()?.to_string(), s.get("Entity")?.as_str()?.to_string());
    }
    let wh = body.get("Where")?.as_array()?;
    if wh.len() != 1 {
        return None;
    }
    let cond = wh[0].get("Condition")?;
    if cond.get("Comparison").is_some() || cond.get("Or").is_some() {
        let mut pending = vec![cond];
        let mut values = Vec::new();
        while let Some(node) = pending.pop() {
            if node.as_object()?.len() != 1 { return None; }
            if let Some(or) = node.get("Or") {
                pending.extend([or.get("Right")?, or.get("Left")?]);
            } else {
                let cmp = node.get("Comparison")?;
                let (t, c) = column_of(cmp.get("Left")?, &aliases)?;
                if cmp["ComparisonKind"] != 0 || t != table || c != column { return None; }
                values.push(lit_val(cmp["Right"]["Literal"]["Value"].as_str()?)?);
            }
        }
        return Some(json!({"table":table,"column":column,"kind":"basic","values":values}));
    }
    let (neg, inn) = match cond.get("Not") {
        Some(n) => (true, n.get("Expression")?.get("In")?),
        None => (false, cond.get("In")?),
    };
    if inn.get("Table").is_some() {
        return None;
    }
    let exprs = inn.get("Expressions")?.as_array()?;
    if exprs.len() != 1 || column_of(&exprs[0], &aliases)? != (table.clone(), column.clone()) {
        return None;
    }
    let mut vals = Vec::new();
    for row in inn.get("Values")?.as_array()? {
        let row = row.as_array()?;
        if row.len() != 1 {
            return None;
        }
        vals.push(lit_val(row[0].get("Literal")?.get("Value")?.as_str()?)?);
    }
    if vals.is_empty() {
        return None;
    }
    Some(if neg {
        json!({ "table": table, "column": column, "kind": "adv", "logic": "and", "conds": vals.iter().map(|v| json!({ "op": "ne", "value": v })).collect::<Vec<_>>() })
    } else {
        json!({ "table": table, "column": column, "kind": "basic", "values": vals })
    })
}

fn strip_pbi(v: &Value) -> Value {
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove("pbi");
    }
    v
}

fn deep_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| deep_eq(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| deep_eq(v, w))),
        _ => veq(a, b),
    }
}

fn same_filter(a: &Value, b: &Value) -> bool {
    deep_eq(&strip_pbi(a), &strip_pbi(b))
}

/// Result of reading a `filterConfig`.
#[derive(Debug, Default)]
pub struct Imported {
    /// Binam Data filters (each with `pbi: {i, name, raw}`).
    pub mapped: Vec<Value>,
    /// Raw filters that are not mapped: `{i, raw}`.
    pub unmapped: Vec<Value>,
    /// `filterConfig` minus `filters` (kept verbatim), if any.
    pub extra: Option<Value>,
    /// The config had a `filters` array.
    pub had_filters: bool,
}

pub fn import_filters(cfg: Option<&Value>) -> Imported {
    let mut out = Imported::default();
    let Some(cfg) = cfg.and_then(Value::as_object) else { return out };
    out.had_filters = cfg.get("filters").is_some();
    for (i, f) in cfg.get("filters").and_then(Value::as_array).into_iter().flatten().enumerate() {
        match map_filter(f) {
            Some(mut m) => {
                m["pbi"] = json!({ "i": i, "name": f.get("name").cloned().unwrap_or(Value::Null), "raw": f });
                out.mapped.push(m);
            }
            None => out.unmapped.push(json!({ "i": i, "raw": f })),
        }
    }
    let extra: Map<String, Value> = cfg.iter().filter(|(k, _)| *k != "filters").map(|(k, v)| (k.clone(), v.clone())).collect();
    if !extra.is_empty() {
        out.extra = Some(Value::Object(extra));
    }
    out
}

/// A single-column `In(values)` filter body (`{Version, From, Where}`, as inside a slicer `general.filter`) -> its literal values.
/// `Not(In)`, several columns/rows, measures and unknown literals are not mapped.
pub fn in_values(body: &Value) -> Option<Vec<Value>> {
    if body.get("Version")?.as_i64()? != 2 {
        return None;
    }
    let mut aliases = HashMap::new();
    for s in body.get("From")?.as_array()? {
        aliases.insert(s.get("Name")?.as_str()?.to_string(), s.get("Entity")?.as_str()?.to_string());
    }
    let wh = body.get("Where")?.as_array()?;
    if wh.len() != 1 {
        return None;
    }
    let inn = wh[0].get("Condition")?.get("In")?;
    let exprs = inn.get("Expressions")?.as_array()?;
    if inn.get("Table").is_some() || exprs.len() != 1 {
        return None;
    }
    column_of(&exprs[0], &aliases)?;
    let mut vals = Vec::new();
    for row in inn.get("Values")?.as_array()? {
        let row = row.as_array()?;
        if row.len() != 1 {
            return None;
        }
        vals.push(lit_val(row[0].get("Literal")?.get("Value")?.as_str()?)?);
    }
    if vals.is_empty() { None } else { Some(vals) }
}

/// `In(values)` filter body on `table[column]` (the shape `in_values` reads), or `None` when a value has no PBIR literal.
pub fn in_body(table: &str, column: &str, vals: &[Value]) -> Option<Value> {
    let mut rows = Vec::new();
    for v in vals {
        rows.push(json!([{ "Literal": { "Value": lit_out(v)? } }]));
    }
    if rows.is_empty() {
        return None;
    }
    let alias: String = table.chars().next().map(|c| c.to_lowercase().collect()).unwrap_or_else(|| "t".into());
    let col = json!({ "Column": { "Expression": { "SourceRef": { "Source": alias } }, "Property": column } });
    Some(json!({
        "Version": 2,
        "From": [{ "Name": alias, "Entity": table, "Type": 0 }],
        "Where": [{ "Condition": { "In": { "Expressions": [col], "Values": rows } } }],
    }))
}

/// New PBIR filter from an Binam Data filter (basic, `ne` conditions joined by AND, or `eq` joined by OR).
fn gen_filter(of: &Value, n: usize) -> Option<Value> {
    let (table, column) = (of.get("table")?.as_str()?, of.get("column")?.as_str()?);
    if of["kind"] == "adv" && of["conds"].as_array().is_none_or(Vec::is_empty) {
        return Some(json!({
            "name": hex_id(&format!("{table}.{column}.{n}")),
            "field": { "Column": { "Expression": { "SourceRef": { "Entity": table } }, "Property": column } },
            "type": "Advanced",
            "howCreated": "User",
        }));
    }
    let (vals, neg) = match of.get("kind").and_then(Value::as_str).unwrap_or("basic") {
        "basic" => (of.get("values")?.as_array()?.clone(), false),
        "adv" => {
            let conds = of.get("conds")?.as_array()?;
            let logic = of.get("logic").and_then(Value::as_str).unwrap_or("and");
            let op = conds.first()?.get("op")?.as_str()?;
            if !conds.iter().all(|c| c.get("op").and_then(Value::as_str) == Some(op)) {
                return None;
            }
            let vals: Vec<Value> = conds.iter().filter_map(|c| c.get("value").cloned()).collect();
            if vals.len() != conds.len() {
                return None;
            }
            match (op, logic) {
                ("ne", "and") => (vals, true),
                ("eq", "or") => (vals, false),
                ("eq", _) if vals.len() == 1 => (vals, false),
                _ => return None,
            }
        }
        _ => return None,
    };
    let col = |src: Value| json!({ "Column": { "Expression": { "SourceRef": src }, "Property": column } });
    let mut filter = json!({
        "name": hex_id(&format!("{table}.{column}.{n}")),
        "field": col(json!({ "Entity": table })),
        "type": "Categorical",
    });
    if vals.is_empty() {
        filter["howCreated"] = json!("User");
        return Some(filter);
    }
    let mut rows = Vec::new();
    for v in &vals {
        rows.push(json!([{ "Literal": { "Value": lit_out(v)? } }]));
    }
    let inn = json!({ "In": { "Expressions": [col(json!({ "Source": "t" }))], "Values": rows } });
    let cond = if neg { json!({ "Not": { "Expression": inn } }) } else { inn };
    filter["filter"] = json!({ "Version": 2, "From": [{ "Name": "t", "Entity": table, "Type": 0 }], "Where": [{ "Condition": cond }] });
    filter["howCreated"] = json!("User");
    Some(filter)
}

/// Binam Data filters + kept raw ones -> PBIR `filterConfig` (None when there is nothing to write).
pub fn export_filters(list: &Value, pbi: &Value, at: &str, diags: &mut Vec<Diag>) -> Option<Value> {
    let mut items: Vec<(i64, Value)> = Vec::new();
    let mut fresh = 1_000_000i64;
    for (n, of) in list.as_array().into_iter().flatten().enumerate() {
        let raw = of["pbi"]["raw"].clone();
        let kept = !raw.is_null() && map_filter(&raw).is_some_and(|m| same_filter(&m, of));
        let idx = of["pbi"]["i"].as_i64();
        if kept {
            items.push((idx.unwrap_or(fresh), raw));
        } else if let Some(mut g) = gen_filter(of, n) {
            if let (Some(name), Some(o)) = (of["pbi"]["name"].as_str(), g.as_object_mut()) {
                o.insert("name".into(), json!(name)); // an edited filter keeps its identity
            }
            items.push((idx.unwrap_or(fresh), g));
        } else {
            let desc = format!("{}[{}] ({})", of["table"].as_str().unwrap_or("?"), of["column"].as_str().unwrap_or("?"), of["kind"].as_str().unwrap_or("basic"));
            diags.push(Diag::warning("OBC305", format!("filter {desc} has no verified PBIR form; not exported")).at(at));
            continue;
        }
        fresh += 1;
    }
    for u in pbi["unmapped"].as_array().into_iter().flatten() {
        items.push((u["i"].as_i64().unwrap_or(fresh), u["raw"].clone()));
        fresh += 1;
    }
    items.sort_by_key(|i| i.0);
    let mut cfg = pbi["filterConfigExtra"].as_object().cloned().unwrap_or_default();
    if items.is_empty() && cfg.is_empty() && pbi["hadFilters"] != true {
        return None;
    }
    let mut out = Map::new();
    if !items.is_empty() || pbi["hadFilters"] == true {
        out.insert("filters".into(), Value::Array(items.into_iter().map(|i| i.1).collect()));
    }
    out.append(&mut cfg);
    Some(Value::Object(out))
}

// ------------------------------------------------------------------ basic formatting

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum K {
    Str,
    Bool,
    Num,
    Color,
    /// Legend position: only `'Top'` <-> `top` occurs in the fixtures; any other position is not mapped.
    Pos,
}

/// `(Binam Data section, Binam Data key, PBIR section, PBIR property, type)` of `visualContainerObjects`; every row occurs in the Acme fixtures.
pub const FMT: &[(&str, &str, &str, &str, K)] = &[
    ("title", "text", "title", "text", K::Str),
    ("title", "show", "title", "show", K::Bool),
    ("title", "color", "title", "fontColor", K::Color),
    ("title", "bold", "title", "bold", K::Bool),
    ("title", "size", "title", "fontSize", K::Num),
    ("background", "show", "background", "show", K::Bool),
    ("background", "color", "background", "color", K::Color),
    ("background", "transparency", "background", "transparency", K::Num),
    ("border", "show", "border", "show", K::Bool),
    ("border", "color", "border", "color", K::Color),
    ("border", "radius", "border", "radius", K::Num),
    ("shadow", "show", "dropShadow", "show", K::Bool),
];

/// Same for the visual's own `objects` (legend and data labels of the chart types listed in [`OBJ_TYPES`]; `legend`/`labels` of
/// the fixtures' chart visuals carry exactly `show`/`position`/`show`). Font family and axes do not occur in the fixtures: not mapped.
pub const OBJ_FMT: &[(&str, &str, &str, &str, K)] = &[
    ("legend", "show", "legend", "show", K::Bool),
    ("legend", "position", "legend", "position", K::Pos),
    ("labels", "show", "labels", "show", K::Bool),
];

/// Binam Data chart types whose `legend`/`labels` sections are those of the PBIR cartesian/pie/treemap... charts of the fixtures.
pub const OBJ_TYPES: &[&str] = &["bar", "column", "stackbar", "stackcol", "pctbar", "pctcol", "line", "area", "combo", "waterfall", "funnel", "pie", "donut", "treemap", "scatter"];

type FormatRow = (&'static str, &'static str, &'static str, &'static str, K);

fn measured_rows(otype: &str) -> &'static [FormatRow] {
    match otype {
        "bar" | "stackbar" | "pctbar" => &[
            ("bars", "gap", "categoryAxis", "innerPadding", K::Num),
            ("xAxis", "show", "valueAxis", "show", K::Bool),
            ("yAxis", "show", "categoryAxis", "show", K::Bool),
            ("xAxis", "showTitle", "valueAxis", "showAxisTitle", K::Bool),
            ("yAxis", "showTitle", "categoryAxis", "showAxisTitle", K::Bool),
        ],
        "column" | "stackcol" | "pctcol" | "combo" | "combostack" | "ribbon" | "waterfall" | "scatter" => &[
            ("bars", "gap", "categoryAxis", "innerPadding", K::Num),
            ("xAxis", "show", "categoryAxis", "show", K::Bool),
            ("yAxis", "show", "valueAxis", "show", K::Bool),
            ("xAxis", "showTitle", "categoryAxis", "showAxisTitle", K::Bool),
            ("yAxis", "showTitle", "valueAxis", "showAxisTitle", K::Bool),
        ],
        "line" | "area" | "stackarea" | "pctarea" => &[
            ("xAxis", "show", "categoryAxis", "show", K::Bool),
            ("yAxis", "show", "valueAxis", "show", K::Bool),
            ("xAxis", "showTitle", "categoryAxis", "showAxisTitle", K::Bool),
            ("yAxis", "showTitle", "valueAxis", "showAxisTitle", K::Bool),
        ],
        "matrix" => &[
            ("matrixgrid", "rowPadding", "grid", "rowPadding", K::Num),
            ("matrixgrid", "gridHorizontal", "grid", "gridHorizontal", K::Bool),
            ("matrixgrid", "gridHorizontalColor", "grid", "gridHorizontalColor", K::Color),
            ("matrixgrid", "gridHorizontalWeight", "grid", "gridHorizontalWeight", K::Num),
            ("matrixgrid", "gridVertical", "grid", "gridVertical", K::Bool),
            ("matrixgrid", "gridVerticalColor", "grid", "gridVerticalColor", K::Color),
            ("matrixgrid", "gridVerticalWeight", "grid", "gridVerticalWeight", K::Num),
            ("tbl", "colSub", "subTotals", "columnSubtotals", K::Bool),
            ("tbl", "rowSub", "subTotals", "rowSubtotals", K::Bool),
            ("tbl", "headerBg", "columnHeaders", "backColor", K::Color),
            ("tbl", "headerColor", "columnHeaders", "fontColor", K::Color),
        ],
        "cardVisual" => &[
            ("cardlayout", "cellPadding", "layout", "cellPadding", K::Num),
            ("cardlayout", "maxTiles", "layout", "maxTiles", K::Num),
        ],
        "funnel" => &[("catlabels", "show", "categoryAxis", "show", K::Bool)],
        "slicer" => &[("slhdr", "show", "header", "show", K::Bool), ("slhdr", "text", "header", "text", K::Str)],
        "decomp" => &[("tree", "max", "tree", "effectiveBarsPerLevel", K::Num)],
        _ => &[],
    }
}

/// `true` si `section.key` del formato de Binam Data se escribe con una fila medida (o su fallo ya se avisa).
pub fn has_row(otype: &str, section: &str, key: &str) -> bool {
    let objects: &[(&str, &str, &str, &str, K)] = if OBJ_TYPES.contains(&otype) { OBJ_FMT } else { &[] };
    FMT.iter().chain(objects).chain(measured_rows(otype)).any(|r| r.0 == section && r.1 == key)
}

fn type_ok(k: K, v: &Value) -> bool {
    matches!((k, v), (K::Str | K::Color | K::Pos, Value::String(_)) | (K::Bool, Value::Bool(_)) | (K::Num, Value::Number(_)))
}

fn read_prop(props: &Value, key: &str, k: K) -> Option<Value> {
    let p = props.get(key)?;
    let raw = match k {
        K::Color => p.get("solid")?.get("color")?.get("expr")?.get("Literal")?.get("Value")?,
        _ => p.get("expr")?.get("Literal")?.get("Value")?,
    }
    .as_str()?;
    let v = lit_val(raw).filter(|v| type_ok(k, v))?;
    if k == K::Pos {
        return (v == json!("Top")).then(|| json!("top"));
    }
    Some(v)
}

fn write_prop(k: K, v: &Value) -> Option<Value> {
    if !type_ok(k, v) {
        return None;
    }
    let v = if k == K::Pos {
        if *v != json!("top") {
            return None;
        }
        json!("Top")
    } else {
        v.clone()
    };
    let e = json!({ "expr": { "Literal": { "Value": lit_out(&v)? } } });
    Some(if k == K::Color { json!({ "solid": { "color": e } }) } else { e })
}

fn props_of<'a>(container: &'a Value, section: &str) -> Option<&'a Value> {
    let e = container.get(section)?.as_array()?.first()?;
    if e.get("selector").is_some() {
        return None;
    }
    e.get("properties")
}

fn import_rows(rows: &[(&str, &str, &str, &str, K)], src: &Value, format: &mut Map<String, Value>) {
    for (osec, okey, psec, prop, k) in rows {
        if let Some(v) = props_of(src, psec).and_then(|p| read_prop(p, prop, *k)) {
            let s = format.entry((*osec).to_string()).or_insert_with(|| json!({}));
            s[*okey] = v;
        }
    }
}

/// Writes values into `dst`; returns the Binam Data `section.key`s that have no verified PBIR form (not written).
fn export_rows(rows: &[(&str, &str, &str, &str, K)], format: &Value, dst: &mut Value) -> Vec<String> {
    let mut skipped = Vec::new();
    for (osec, okey, psec, prop, k) in rows {
        let Some(v) = format.get(*osec).and_then(|s| s.get(*okey)) else { continue };
        if props_of(dst, psec).and_then(|p| read_prop(p, prop, *k)).is_some_and(|c| veq(&c, v)) {
            continue;
        }
        let Some(w) = write_prop(*k, v) else {
            skipped.push(format!("{osec}.{okey}"));
            continue;
        };
        if !dst.is_object() {
            *dst = json!({});
        }
        if dst[*psec].as_array().is_none_or(|a| a.is_empty()) {
            dst[*psec] = json!([{ "properties": {} }]);
        }
        if let Some(p) = dst[*psec].get_mut(0).and_then(|e| e.get_mut("properties")).and_then(Value::as_object_mut) {
            p.insert((*prop).to_string(), w);
        }
    }
    skipped
}

/// Basic formatting (title, background, border, shadow) from `visualContainerObjects` into the Binam Data `format`.
pub fn import_format(container: &Value, format: &mut Map<String, Value>) {
    import_rows(FMT, container, format);
}

/// Legend and data labels of a chart's `objects` into the Binam Data `format` (only for [`OBJ_TYPES`]).
pub fn import_objects(objects: &Value, otype: &str, format: &mut Map<String, Value>) {
    if OBJ_TYPES.contains(&otype) {
        import_rows(OBJ_FMT, objects, format);
    }
    import_rows(measured_rows(otype), objects, format);
}

/// Writes the Binam Data `format` values into `container` (a `visualContainerObjects` object); values equal to what
/// the container already holds are left as they were (keeps the original literal spelling). Returns what could not be written.
pub fn export_format(format: &Value, container: &mut Value) -> Vec<String> {
    export_rows(FMT, format, container)
}

/// Same for the visual's `objects` (only for [`OBJ_TYPES`]).
pub fn export_objects(format: &Value, otype: &str, objects: &mut Value) -> Vec<String> {
    let mut skipped = export_rows(measured_rows(otype), format, objects);
    if OBJ_TYPES.contains(&otype) {
        skipped.extend(export_rows(OBJ_FMT, format, objects));
    }
    skipped
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn literals_round_trip() {
        for s in ["'a''b'", "true", "5L", "1.5D"] {
            assert_eq!(lit_out(&lit_val(s).unwrap()).unwrap(), s);
        }
        assert!(lit_val("datetime'2025-01-01T00:00:00'").is_none());
    }

    #[test]
    fn legacy_year_filters() {
        let eq = |v: &str| json!({"Comparison":{"ComparisonKind":0,"Left":{"Column":{"Expression":{"SourceRef":{"Source":"d"}},"Property":"Year"}},"Right":{"Literal":{"Value":v}}}});
        let mut f = json!({"type":"Categorical","field":{"Column":{"Expression":{"SourceRef":{"Entity":"Date"}},"Property":"Year"}}});
        assert_eq!(map_filter(&f).unwrap()["values"], json!([]));
        f["filter"] = json!({"Version":2,"From":[{"Name":"d","Entity":"Date"}],"Where":[{"Condition":eq("'2014'")}]});
        assert_eq!(map_filter(&f).unwrap()["values"], json!(["2014"]));
        f["filter"]["Where"][0]["Condition"] = json!({"Or":{"Left":eq("'2013'"),"Right":eq("'2014'")}});
        assert_eq!(map_filter(&f).unwrap()["values"], json!(["2013","2014"]));
        f["filter"]["Where"][0]["Condition"]["Or"]["Right"]["Comparison"]["ComparisonKind"] = json!(1);
        assert!(map_filter(&f).is_none());
    }

    #[test]
    fn generated_empty_filter_has_no_predicate() {
        let filter = json!({ "table": "Orders", "column": "Status", "kind": "basic", "values": [] });
        let generated = gen_filter(&filter, 0).unwrap();
        assert_eq!(generated["type"], "Categorical");
        assert!(generated.get("filter").is_none());
        assert_eq!(map_filter(&generated).unwrap(), filter);
    }

    #[test]
    fn generated_filter_maps_back() {
        let of = json!({ "table": "Orders", "column": "Status", "kind": "adv", "logic": "and", "conds": [{ "op": "ne", "value": "Cancelled" }] });
        let g = gen_filter(&of, 0).unwrap();
        assert!(same_filter(&map_filter(&g).unwrap(), &of));
        let b = json!({ "table": "Orders", "column": "Qty", "kind": "basic", "values": [1, 2.5] });
        assert!(same_filter(&map_filter(&gen_filter(&b, 1).unwrap()).unwrap(), &b));
    }
}
