//! Lo que se cambia en Binam Data sobre un visual y debe sobrevivir a guardar como `.pbix` y reabrir: selección, estilo y sincronización de
//! segmentaciones, colores de datos, ejes, línea constante, medidor, orden y filas alternas.
//! Formas leídas de informes guardados por Power BI Desktop (`objects.general.filter`, `data.mode`, `axis`, `valueAxis`,
//! `y1AxisReferenceLine`, `dataPoint`, `syncGroup`). Lo que no tiene forma conocida se avisa (`OBC313`).

use crate::diag::Diag;
use crate::filters;
use serde_json::{Map, Value, json};

fn lit(text: String) -> Value {
    json!({ "expr": { "Literal": { "Value": text } } })
}

fn num(x: f64) -> Value {
    lit(format!("{}D", crate::report::jn(x)))
}

fn quoted(s: &str) -> Value {
    lit(format!("'{}'", s.replace('\'', "''")))
}

fn color(s: &str) -> Value {
    json!({ "solid": { "color": quoted(s) } })
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

/// `objects.<card>[sin selector].properties.<key> = value`.
fn set(objects: &mut Value, card: &str, key: &str, value: Value) {
    if !objects.is_object() {
        *objects = json!({});
    }
    let mut list = objects[card].as_array().cloned().unwrap_or_default();
    let at = list.iter().position(|e| card == "y1AxisReferenceLine" || e.get("selector").is_none()).unwrap_or_else(|| {
        list.push(if card == "y1AxisReferenceLine" { json!({ "properties": {}, "selector": { "id": "1" } }) } else { json!({ "properties": {} }) });
        list.len() - 1
    });
    if !list[at]["properties"].is_object() {
        list[at]["properties"] = json!({});
    }
    list[at]["properties"][key] = value;
    objects[card] = Value::Array(list);
}

fn is_axis_chart(t: &str) -> bool {
    matches!(t, "bar" | "stackbar" | "pctbar" | "column" | "stackcol" | "pctcol" | "line" | "area" | "stackarea" | "pctarea" | "combo" | "combostack" | "ribbon" | "waterfall" | "scatter")
}

fn is_sortable(t: &str) -> bool {
    is_axis_chart(t) || matches!(t, "pie" | "donut" | "treemap" | "funnel" | "table" | "matrix")
}

/// Campos del visual en el orden que usa `sort.col`: primero `groups`, luego `values`.
fn sort_items(fields: &Value) -> Vec<&Value> {
    ["groups", "values"].iter().flat_map(|w| fields[*w].as_array().into_iter().flatten()).collect()
}

fn field_of(item: &Value, home: &dyn Fn(&str) -> String) -> Option<Value> {
    let part = |kind: &str, t: &str, p: &str| json!({ kind: { "Expression": { "SourceRef": { "Entity": t } }, "Property": p } });
    if item["type"] == "measure" {
        let n = item["name"].as_str()?;
        return Some(part("Measure", &home(n), n));
    }
    let column = part("Column", item["table"].as_str()?, item["column"].as_str()?);
    if item["type"] == "agg" {
        let code = item["pbi"]["fn"].as_i64().or_else(|| crate::report::agg_code_of(item["agg"].as_str()?))?;
        return Some(json!({ "Aggregation": { "Expression": column, "Function": code } }));
    }
    Some(column)
}

/// `query.sortDefinition` del orden elegido en Binam Data (`visual.sort = {col, desc}`).
pub fn sort_definition(v: &Value, home: &dyn Fn(&str) -> String) -> Option<Value> {
    if !is_sortable(v["type"].as_str()?) {
        return None;
    }
    let col = v["sort"]["col"].as_u64()? as usize;
    let field = field_of(sort_items(&v["fields"]).get(col)?, home)?;
    Some(json!({ "sort": [{ "field": field, "direction": if v["sort"]["desc"] == true { "Descending" } else { "Ascending" } }], "isDefaultSort": false }))
}

/// Orden guardado por un campo de valores, o descendente, como `{col, desc}`. Las tablas y matrices ya leen `sortDefinition`.
pub fn import_sort(definition: &Value, otype: &str, fields: &Value) -> Option<Value> {
    if !is_sortable(otype) || matches!(otype, "table" | "matrix") || definition["isDefaultSort"] == true {
        return None;
    }
    let sort = &definition["sort"][0];
    let desc = sort["direction"] == "Descending";
    let groups = fields["groups"].as_array().map_or(0, Vec::len);
    let col = sort_items(fields).iter().position(|item| {
        let f = &sort["field"];
        if item["type"] == "measure" {
            f["Measure"]["Property"] == item["name"]
        } else if item["type"] == "agg" {
            f["Aggregation"]["Expression"]["Column"]["Property"] == item["column"]
        } else {
            f["Column"]["Property"] == item["column"] && f["Column"]["Expression"]["SourceRef"]["Entity"] == item["table"]
        }
    })?;
    (col >= groups || desc).then(|| json!({ "col": col, "desc": desc }))
}

/// Selección guardada en `objects.general.filter` de una segmentación.
pub fn import_selection(objects: &Value) -> Option<Vec<Value>> {
    objects["general"].as_array()?.iter().find_map(|g| filters::in_values(g["properties"]["filter"].get("filter")?))
}

fn export_selection(v: &Value, objects: &mut Value, lost: &mut Vec<String>) {
    let selected = v["selected"].as_array().cloned().unwrap_or_default();
    if !v["range"].is_null() {
        lost.push("la selección por intervalo, fecha relativa o jerarquía de la segmentación".into());
        return;
    }
    if selected.is_empty() {
        // una selección importada que se borró en Binam Data no debe volver
        if v["selected"].is_array() && import_selection(objects).is_some() {
            for g in objects["general"].as_array_mut().into_iter().flatten() {
                if let Some(p) = g["properties"].as_object_mut() {
                    p.remove("filter");
                }
            }
        }
        return;
    }
    if import_selection(objects).as_ref() == Some(&selected) {
        return;
    }
    let field = &v["fields"]["groups"][0];
    let impossible = selected.iter().any(|x| x.as_str().is_some_and(|s| s.starts_with('\0')));
    let filter = (!impossible)
        .then(|| filters::export_filters(&json!([{ "table": field["table"], "column": field["column"], "kind": "basic", "values": selected }]), &Value::Null, "slicer", &mut Vec::new()))
        .flatten()
        .map(|c| c["filters"][0]["filter"].clone())
        .filter(Value::is_object);
    match filter {
        Some(f) => set(objects, "general", "filter", json!({ "filter": f })),
        None => lost.push("la selección de la segmentación".into()),
    }
}

/// Nombre con el que un campo aparece en la leyenda o en los colores.
fn label_of(item: &Value) -> Option<&str> {
    item["alias"].as_str().or_else(|| item["name"].as_str())
}

/// `dataPoint` de cada color elegido por nombre: por medida (`selector.metadata`) o por valor de la serie o categoría (`scopeId`).
fn export_colors(v: &Value, home: &dyn Fn(&str) -> String, objects: &mut Value, lost: &mut Vec<String>) {
    let fields = &v["fields"];
    let by = fields["series"].get(0).or_else(|| fields["groups"].get(0));
    for (name, fill) in v["format"]["colors"]["byName"].as_object().into_iter().flatten() {
        let Some(fill) = fill.as_str() else { continue };
        let measure = fields["values"].as_array().into_iter().flatten().chain(fields["y2"].as_array().into_iter().flatten())
            .filter(|f| f["type"] == "measure")
            .find(|f| label_of(f) == Some(name.as_str()));
        let selector = if let Some(m) = measure.and_then(|m| m["name"].as_str()) {
            json!({ "metadata": format!("{}.{m}", home(m)) })
        } else if let Some((t, c)) = by.and_then(|f| Some((f["table"].as_str()?, f["column"].as_str()?))) {
            json!({ "data": [{ "scopeId": { "Comparison": { "ComparisonKind": 0,
                "Left": { "Column": { "Expression": { "SourceRef": { "Entity": t } }, "Property": c } },
                "Right": { "Literal": { "Value": format!("'{}'", name.replace('\'', "''")) } } } } }] })
        } else {
            lost.push(format!("el color de «{name}»"));
            continue;
        };
        if !objects.is_object() {
            *objects = json!({});
        }
        let mut list = objects["dataPoint"].as_array().cloned().unwrap_or_default();
        list.retain(|e| e["selector"] != selector);
        list.push(json!({ "properties": { "fill": color(fill) }, "selector": selector }));
        objects["dataPoint"] = Value::Array(list);
    }
}

/// Escribe en `objects` una opción de `format`; `false` si no tiene forma conocida.
fn export_key(otype: &str, section: &str, key: &str, x: &Value, objects: &mut Value) -> bool {
    let horizontal = matches!(otype, "bar" | "stackbar" | "pctbar");
    let axis = match section {
        "xAxis" if horizontal => "valueAxis",
        "yAxis" if horizontal => "categoryAxis",
        "xAxis" => "categoryAxis",
        "yAxis" => "valueAxis",
        "y2Axis" => "secondaryValueAxis",
        _ => "",
    };
    let units = |x: &Value| match x.as_str()? {
        "auto" => Some(0.0),
        "none" => Some(1.0),
        "k" => Some(1e3),
        "m" => Some(1e6),
        "b" => Some(1e9),
        _ => None,
    };
    let put = |objects: &mut Value, card: &str, prop: &str, value: Option<Value>| value.map(|w| set(objects, card, prop, w)).is_some();
    let flag = || x.as_bool().map(|b| lit(b.to_string()));
    let ink = || x.as_str().filter(|s| s.starts_with('#')).map(color);
    // una casilla vaciada («Inicio» sin valor) no es una pérdida
    if x.is_null() || x == "" {
        return true;
    }
    match (section, key) {
        (_, "start" | "end") if !axis.is_empty() && is_axis_chart(otype) => put(objects, axis, key, number(x).map(num)),
        (_, "units") if !axis.is_empty() && is_axis_chart(otype) => put(objects, axis, "labelDisplayUnits", units(x).map(num)),
        ("labels", "units") => put(objects, "labels", "labelDisplayUnits", units(x).map(num)),
        ("labels", "decimals") => x == "auto" || put(objects, "labels", "labelPrecision", number(x).map(|n| lit(format!("{}L", n as i64)))),
        ("gauge", "min" | "max" | "target") if otype == "gauge" => put(objects, "axis", key, number(x).map(num)),
        ("a_const", _) if is_axis_chart(otype) => {
            let card = "y1AxisReferenceLine";
            match key {
                "show" => put(objects, card, "show", flag()),
                "value" => put(objects, card, "value", number(x).map(num)),
                "color" => put(objects, card, "lineColor", ink()),
                "style" => put(objects, card, "style", x.as_str().map(quoted)),
                "width" => put(objects, card, "width", number(x).map(num)),
                "label" => put(objects, card, "dataLabelShow", flag()),
                _ => false,
            }
        }
        ("tbl", "stripe") if matches!(otype, "table" | "matrix") => {
            if x == true && objects["values"][0]["properties"]["backColorSecondary"].is_null() {
                set(objects, "values", "backColorSecondary", color("#F4F5F8"));
                true
            } else {
                x == true
            }
        }
        ("slicer", "single") if otype == "slicer" => put(objects, "selection", "singleSelect", flag()),
        ("slicer", "selectAll") if otype == "slicer" => put(objects, "selection", "selectAllCheckboxEnabled", flag()),
        // lo escribe `pagefmt::export_slicer_style`, que avisa de los estilos sin forma conocida
        ("slicer", "style") if otype == "slicer" => true,
        _ => false,
    }
}

/// Completa `objects` con lo que el visual cambia y avisa de lo que no tiene forma en el informe. `verified(sección, clave)` indica las
/// opciones que ya escribieron las tablas medidas de `filters`.
pub fn export(v: &Value, name: &str, home: &dyn Fn(&str) -> String, verified: &dyn Fn(&str, &str) -> bool, objects: &mut Value, diags: &mut Vec<Diag>) {
    let otype = v["type"].as_str().unwrap_or("");
    let mut lost = Vec::new();
    if otype == "slicer" {
        export_selection(v, objects, &mut lost);
    }
    let empty = Map::new();
    for (section, props) in v["format"].as_object().unwrap_or(&empty) {
        for (key, x) in props.as_object().into_iter().flatten() {
            if verified(section, key) || (section == "colors" && key == "byName") {
                continue;
            }
            if !export_key(otype, section, key, x, objects) && section != "numbers" {
                lost.push(format!("{section}.{key}"));
            }
        }
    }
    export_colors(v, home, objects, &mut lost);
    if v["sort"].is_object() && sort_definition(v, home).is_none() {
        lost.push("el orden elegido".into());
    }
    if !lost.is_empty() {
        lost.sort();
        lost.dedup();
        diags.push(Diag::warning("OBC313", format!("visual «{name}» ({otype}): no se guarda en este formato y se perderá al reabrir: {}. Guarda también como proyecto de Binam Data.", lost.join(", "))));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn run(v: &Value) -> (Value, Vec<Diag>) {
        let (mut objects, mut diags) = (json!({}), Vec::new());
        export(v, "v", &|_| "T".to_string(), &|_, _| false, &mut objects, &mut diags);
        (objects, diags)
    }

    #[test]
    fn la_seleccion_vuelve_de_objects() {
        let v = json!({ "type": "slicer", "fields": { "groups": [{ "table": "T", "column": "a" }] }, "format": {}, "selected": [2024] });
        let (objects, diags) = run(&v);
        assert!(diags.is_empty());
        assert_eq!(import_selection(&objects), Some(vec![json!(2024)]));
    }

    #[test]
    fn ejes_medidor_y_avisos() {
        let v = json!({ "type": "column", "fields": {}, "format": { "yAxis": { "start": 0, "end": 500000, "units": "k" }, "a_avg": { "show": true } } });
        let (objects, diags) = run(&v);
        assert_eq!(objects["valueAxis"][0]["properties"]["end"], num(500000.0));
        assert_eq!(objects["valueAxis"][0]["properties"]["labelDisplayUnits"], num(1000.0));
        assert_eq!(diags.len(), 1);
        let g = json!({ "type": "gauge", "fields": {}, "format": { "gauge": { "min": 1, "max": 9, "target": 5 } } });
        assert_eq!(run(&g).0["axis"][0]["properties"]["target"], num(5.0));
    }

    #[test]
    fn el_orden_por_valor_vuelve() {
        let v = json!({ "type": "column", "fields": { "groups": [{ "table": "T", "column": "a" }], "values": [{ "type": "measure", "name": "M" }] }, "sort": { "col": 1, "desc": false } });
        let mut d = sort_definition(&v, &|_| "T".to_string()).unwrap();
        d.as_object_mut().unwrap().remove("isDefaultSort");
        assert_eq!(import_sort(&d, "column", &v["fields"]), Some(v["sort"].clone()));
    }
}
