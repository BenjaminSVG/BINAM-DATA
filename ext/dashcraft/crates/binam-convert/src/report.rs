//! PBIR report <-> Binam Data report JSON (phases 4 and 5).
//!
//! Only mappings verified against the `reference/examples/acme-outfitters` fixtures are applied
//! (see [`SPECS`]). Whatever has no Binam Data counterpart becomes a visible diagnostic (`OBC2xx`);
//! nothing is invented. What is kept for re-export lives under the `pbi` key of the page/visual
//! (Binam Data's editor ignores it).

use crate::diag::Diag;
use crate::error::{ConvError, Res};
use crate::safefs::Guard;
use pbi_model::names_eq;
use pbi_model::semantic::Model as SemanticModel;
use pbi_model::{FieldExpr, PropValue, PropertyVariation, Visual};
use pbi_pbir::{MemoryFileSource, read_pbir, to_report_ast};
use serde_json::{Map, Value, json};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// Canvas: 1 px = 1/64 column horizontally, 1/32 row vertically (see `web/charts.js`).
pub const PX_X: f64 = 64.0;
pub const PX_Y: f64 = 32.0;

/// `(role, well for a Column, well for a Measure)`; `""` = not allowed.
type Role = (&'static str, &'static str, &'static str);
/// `(PBIR visualType, Binam Data type, roles)`.
pub type Spec = (&'static str, &'static str, &'static [Role]);

const TIP: Role = ("Tooltips", "", "tooltips");
const CAT_Y: &[Role] = &[("Category", "groups", ""), ("Y", "", "values"), TIP];
const CAT_Y_SERIES: &[Role] = &[("Category", "groups", ""), ("Y", "", "values"), ("Series", "series", ""), ("Rows", "smallmult", ""), TIP];
const LINE: &[Role] = &[("Category", "groups", ""), ("Y", "", "values"), ("Y2", "", "y2"), ("Series", "series", ""), ("Rows", "smallmult", ""), TIP];
// «Detalles» (Series): rol sin medir en Desktop
const PIE: &[Role] = &[("Category", "groups", ""), ("Y", "", "values"), ("Series", "series", ""), TIP];

/// Verified visual type / role mapping.
pub const SPECS: &[Spec] = &[
    ("clusteredBarChart", "bar", CAT_Y_SERIES),
    ("clusteredColumnChart", "column", CAT_Y_SERIES),
    ("barChart", "stackbar", CAT_Y_SERIES),
    ("columnChart", "stackcol", CAT_Y_SERIES),
    ("hundredPercentStackedBarChart", "pctbar", CAT_Y_SERIES),
    ("hundredPercentStackedColumnChart", "pctcol", CAT_Y_SERIES),
    ("lineChart", "line", LINE),
    ("areaChart", "area", LINE),
    ("stackedAreaChart", "stackarea", CAT_Y_SERIES),
    ("hundredPercentStackedAreaChart", "pctarea", CAT_Y_SERIES),
    ("lineClusteredColumnComboChart", "combo", &[("Category", "groups", ""), ("Y", "", "values"), ("Y2", "", "y2"), ("Series", "series", ""), ("Rows", "smallmult", ""), TIP]),
    ("lineStackedColumnComboChart", "combostack", &[("Category", "groups", ""), ("Y", "", "values"), ("Y2", "", "y2"), ("Series", "series", ""), ("Rows", "smallmult", ""), TIP]),
    ("ribbonChart", "ribbon", CAT_Y_SERIES),
    ("waterfallChart", "waterfall", &[("Category", "groups", ""), ("Y", "", "values"), ("Breakdown", "breakdown", ""), TIP]),
    ("funnel", "funnel", CAT_Y),
    ("pieChart", "pie", PIE),
    ("donutChart", "donut", PIE),
    ("treemap", "treemap", &[("Group", "groups", ""), ("Values", "", "values"), ("Details", "series", ""), TIP]),
    ("scatterChart", "scatter", &[("Category", "groups", ""), ("Series", "series", ""), ("X", "", "x"), ("Y", "", "y"), ("Size", "", "size"), ("Play", "play", ""), TIP]),
    ("gauge", "gauge", &[("Y", "", "values"), ("TargetValue", "", "target"), ("MinValue", "", "minimum"), ("MaxValue", "", "maximum"), TIP]),
    ("card", "card", &[("Values", "", "values")]),
    ("multiRowCard", "multicard", &[("Values", "groups", "values")]),
    ("kpi", "kpi", &[("Indicator", "", "values"), ("TrendLine", "groups", ""), ("Goal", "", "target")]),
    // Label (etiqueta de resaltado) y Tooltips: solo en las segmentaciones nuevas; nombres sin medir
    ("slicer", "slicer", &[("Values", "groups", ""), ("Label", "", "label"), TIP]),
    ("tableEx", "table", &[("Values", "groups", "values")]),
    ("pivotTable", "matrix", &[("Rows", "groups", ""), ("Columns", "series", ""), ("Values", "", "values")]),
    ("map", "map", &[("Category", "groups", ""), ("Size", "", "values"), ("Series", "series", ""), ("Latitude", "", "lat"), ("Longitude", "", "lon"), TIP]),
    // roles sin medir en Desktop: los justos para que sus campos no se pierdan
    ("azureMap", "azuremap", &[("Category", "groups", ""), ("Size", "", "values"), ("Series", "series", ""), ("Latitude", "", "lat"), ("Longitude", "", "lon"), TIP, ("PathID", "pathId", ""), ("PointOrder", "pointOrder", "pointOrder")]),
    ("ganttChart", "gantt", &[("Task", "groups", ""), ("StartDate", "startDate", ""), ("EndDate", "endDate", ""), ("Progress", "", "values"), ("Category", "category", ""), ("Columns", "columns", ""), TIP]),
    ("scorecard", "goals", &[]),
    ("rdlVisual", "paginated", &[("parameterValues", "groups", "values")]),
    // salvo Location y Size, nombres sin medir
    ("esriVisual", "arcgis", &[("Location", "groups", ""), ("Size", "", "values"), ("Latitude", "", "lat"), ("Longitude", "", "lon"), ("Color", "color", "color"), ("Time", "time", ""), TIP, ("JoinField", "join", ""), ("FindSimilar", "similar", "similar")]),
    ("PowerApps_PBI_CV_C29F1DCC_81F5_4973_94AD_0517D44CC06A", "powerapps", &[("table", "groups", "values")]),
    ("FlowVisual_C29F1DCC_81F5_4973_94AD_0517D44CC06A", "automate", &[("table", "groups", "values")]),
    // visualType medidos en Desktop 2.160 (notes/40 §4); roles sin medir: se reutilizan los de visuales similares.
    ("filledMap", "filledmap", &[("Category", "groups", ""), ("Series", "series", ""), ("Latitude", "", "lat"), ("Longitude", "", "lon"), TIP]),           // roles sin medir
    ("shapeMap", "shapemap", &[("Category", "groups", ""), ("Series", "series", ""), ("Value", "", "values"), TIP]),
    ("keyDriversVisual", "keyinf", &[("Target", "", "values"), ("ExplainBy", "groups", ""), ("Details", "expandBy", "")]),
    ("decompositionTreeVisual", "decomp", &[("Analyze", "", "values"), ("ExplainBy", "groups", ""), TIP]),
    ("aiNarratives", "smart", &[]),
    // visuales de script medidos en Desktop 2.160 (notes/47): un único rol Values; el script vive en objects.script (ver `script_of`).
    ("pythonVisual", "pyvis", &[("Values", "values", "values")]),
    ("scriptVisual", "rvis", &[("Values", "values", "values")]),
    // elementos que la web dibuja desde el formato crudo guardado en `pbi.objects` (elements.js, ribbon3.js): sin campos de datos
    ("shape", "shape", &[]),
    ("image", "image", &[]),
    ("actionButton", "button", &[]),
    ("pageNavigator", "navigator", &[]),
    // «qa» (Preguntas y respuestas) no existe como visual en 2.160: sin equivalente.
];

const CARD_VISUAL: &[Role] = &[("Data", "", "values"), ("Rows", "groups", ""), TIP, ("TrendVisualCategory", "trend", "")];

/// `objects` de un visual que la web ya aplica desde `pbi.objects` (notas 50, fila 5; tarea B de fidelidad).
const APPLIED_OBJECTS: &[&str] = &[
    "categoryAxis", "valueAxis", "secondaryValueAxis", "labels", "legend", "dataPoint", "lineStyles", "columnHeaders", "values", "columnFormatting",
    "data", "selection", "items", "text", "value", "label", "accentBar", "shape", "outline", "fill", "rotation", "icon", "general", "title",
];

/// Tamaño por defecto (px) de un visual de script nuevo (medido en Desktop 2.160, notes/47).
const SCRIPT_SIZE: f64 = 280.0;

fn is_script_type(t: &str) -> bool {
    t == "pyvis" || t == "rvis"
}

/// Texto de un literal de cadena PBIR entre comillas simples (`'it''s'` -> `it's`); `None` si no tiene esa forma.
pub fn script_unquote(lit: &str) -> Option<String> {
    let inner = lit.strip_prefix('\'')?.strip_suffix('\'')?;
    Some(inner.replace("''", "'"))
}

/// Inverso de [`script_unquote`]. Los saltos CRLF se normalizan a LF (Desktop guarda solo LF, notes/47); el resto del texto no cambia.
pub fn script_quote(text: &str) -> String {
    format!("'{}'", text.replace("\r\n", "\n").replace('\'', "''"))
}

/// `(script, provider)` de `objects.script[0].properties` si `source` es un literal bien formado.
fn script_of(objects: &Value) -> Option<(String, Option<String>)> {
    let props = &objects["script"][0]["properties"];
    let text = script_unquote(props["source"]["expr"]["Literal"]["Value"].as_str()?)?;
    let provider = props["provider"]["expr"]["Literal"]["Value"].as_str().and_then(script_unquote);
    Some((text, provider))
}

/// `visualType` de Desktop que se abren como un tipo de Binam Data ya existente (`pbi.visualType` conserva el original y se reescribe al exportar).
/// En PBIR `barChart`/`columnChart` son las barras/columnas APILADAS (las agrupadas son `clustered*`); `advancedSlicerVisual` es una segmentación
/// de botones/lista (la web la pinta como mosaicos, `charts.js` `pbiFormat`).
pub const ALIASES: &[(&str, &str)] = &[("table", "table"), ("bookmarkNavigator", "navigator"), ("stackedBarChart", "stackbar"), ("stackedColumnChart", "stackcol"), ("advancedSlicerVisual", "slicer"), ("listSlicer", "slicer"), ("textSlicer", "slicer")];

const LEGACY_TYPES: &[(&str, &str)] = &[
    ("listSlicerVisual", "slicer"),
    ("goalVisual", "goals"),
    ("paginatedReportVisual", "paginated"),
    ("powerAppsVisual", "powerapps"),
    ("powerAutomateVisual", "automate"),
];

fn canonical_role<'a>(otype: &str, role: &'a str) -> Option<&'a str> {
    match (otype, role) {
        ("keyinf" | "decomp", "Explain") => Some("ExplainBy"),
        ("keyinf", "ExpandBy") => Some("Details"),
        ("arcgis", "JoinLayer") => Some("JoinField"),
        ("card" | "multicard", "TrendAxis") => Some("TrendVisualCategory"),
        ("shapemap", "Color") => Some("Value"),
        ("powerapps" | "automate", "Values") => Some("table"),
        _ if legacy_wells(otype, role).is_some() => None,
        _ => Some(role),
    }
}

fn legacy_wells(otype: &str, role: &str) -> Option<Role> {
    Some(match (otype, role) {
        ("goals", "Goal") => ("Goal", "groups", ""),
        ("goals", "Value") => ("Value", "", "values"),
        ("goals", "Target") => ("Target", "", "target"),
        ("smart", "Category") => ("Category", "groups", ""),
        ("smart", "Values") => ("Values", "", "values"),
        _ => return None,
    })
}

pub fn spec_for_pbir(vt: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.0 == vt).or_else(|| ALIASES.iter().chain(LEGACY_TYPES).find(|a| a.0 == vt).and_then(|a| spec_for_binam(a.1)))
}
/// Tipos sin campos de datos (conservan su formato crudo de importación en `pbi`).
fn is_fieldless_type(t: &str) -> bool {
    matches!(t, "shape" | "image" | "button" | "navigator" | "smart" | "goals")
}
pub(crate) fn agg_code_of(a: &str) -> Option<i64> {
    use pbi_model::AggregationFunction as A;
    Some(match a {
        "SUM" => A::Sum,
        "AVERAGE" => A::Avg,
        "DISTINCTCOUNT" => A::DistinctCount,
        "MIN" => A::Min,
        "MAX" => A::Max,
        "COUNT" | "COUNTA" => A::CountNonNull,
        "MEDIAN" => A::Median,
        "STDEV" | "STDEV.S" => A::StdDev,
        "VAR" | "VAR.S" => A::Var,
        _ => return None,
    }
    .code())
}
/// Gantt de Desktop 2.161 (medido): las fechas van como Min(inicio) y Max(fin); con la columna suelta
/// no dibuja barras, la trata como subtarea.
fn gantt_date_agg(otype: &str, well: &str) -> Option<pbi_model::AggregationFunction> {
    match (otype, well) {
        ("gantt", "startDate") => Some(pbi_model::AggregationFunction::Min),
        ("gantt", "endDate") => Some(pbi_model::AggregationFunction::Max),
        _ => None,
    }
}
fn aggregation_code(f: &pbi_model::AggregationFunction) -> Option<&'static str> {
    use pbi_model::AggregationFunction as A;
    Some(match f {
        A::Sum => "SUM",
        A::Avg => "AVERAGE",
        A::DistinctCount => "DISTINCTCOUNT",
        A::Min => "MIN",
        A::Max => "MAX",
        A::CountNonNull => "COUNTA",
        A::Median => "MEDIAN",
        A::StdDev => "STDEV",
        A::Var => "VAR",
        A::Unknown(_) => return None,
    })
}
pub fn spec_for_binam(t: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.1 == t)
}

use crate::filters::{self, export_filters, export_format, export_objects, import_filters, import_format, import_objects};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn textbox_html(objects: &Value) -> String {
    let mut out = String::new();
    let paras = objects
        .get("general")
        .and_then(|g| g.get(0))
        .and_then(|g| g.get("properties"))
        .and_then(|p| p.get("paragraphs"))
        .and_then(Value::as_array);
    for p in paras.into_iter().flatten() {
        out.push_str("<p>");
        for r in p.get("textRuns").and_then(Value::as_array).into_iter().flatten() {
            if let Some(t) = r.get("value").and_then(Value::as_str) {
                out.push_str(&esc(t));
            }
        }
        out.push_str("</p>");
    }
    out
}

/// Raw `visual.json` parts that have no Binam Data counterpart, kept under `pbi` for re-export, plus the visual's filters.
fn keep_raw(raw: Option<&Value>, pbi: &mut Map<String, Value>, dropped: &[String]) -> filters::Imported {
    let Some(raw) = raw else { return filters::Imported::default() };
    let imp = import_filters(raw.get("filterConfig"));
    store_filters(pbi, &imp);
    let rest = |v: &Value, skip: &[&str]| -> Map<String, Value> { v.as_object().map(|o| o.iter().filter(|(k, _)| !skip.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default() };
    let top = rest(raw, &["$schema", "name", "position", "visual", "filterConfig"]);
    if !top.is_empty() {
        pbi.insert("vtop".into(), Value::Object(top));
    }
    if let Some(vis) = raw.get("visual") {
        // a present-but-empty map still records that the key set was read (drillFilterOtherVisuals is absent on text boxes)
        pbi.insert("vextra".into(), Value::Object(rest(vis, &["visualType", "query", "objects", "visualContainerObjects"])));
        if let Some(q) = vis.get("query") {
            let qe = rest(q, &["queryState"]);
            if !qe.is_empty() {
                pbi.insert("qextra".into(), Value::Object(qe));
            }
        }
        let mut dp = Vec::new();
        for d in dropped {
            let Some((role, qref)) = d.split_once(':') else { continue };
            let found = vis["query"]["queryState"][role]["projections"].as_array().into_iter().flatten().find(|p| p["queryRef"].as_str() == Some(qref));
            if let Some(p) = found {
                dp.push(json!({ "role": role, "proj": p }));
            }
        }
        if !dp.is_empty() {
            pbi.insert("droppedProj".into(), json!(dp));
        }
    }
    imp
}

/// Literal actions shared by PBIR and Layout (via singleVisual.vcObjects).
const VISUAL_LINKS: &[(&str, &str, Option<&str>)] = &[
    ("Back", "back", None),
    ("Bookmark", "bookmark", Some("bookmark")),
    ("PageNavigation", "page", Some("navigationSection")),
    ("Drillthrough", "drillthrough", Some("drillthroughSection")),
    ("Qna", "qna", None),
    ("ApplyAllSlicers", "applyall", None),
    ("ClearAllSlicers", "clear", None),
    ("WebUrl", "url", Some("webUrl")),
];

fn link_literal<'a>(props: &'a Value, key: &str) -> Option<&'a str> {
    props[key]["expr"]["Literal"]["Value"].as_str()
}

fn import_visual_link(container: &Value) -> Option<Value> {
    let props = &container["visualLink"][0]["properties"];
    let original = script_unquote(link_literal(props, "type")?)?;
    let (_, kind, target_key) = VISUAL_LINKS.iter().find(|(ext, _, _)| ext.eq_ignore_ascii_case(&original))?;
    let target = target_key.and_then(|key| link_literal(props, key)).and_then(script_unquote);
    let enabled = link_literal(props, "show").or_else(|| link_literal(props, "enabled")) != Some("false");
    let tooltip = link_literal(props, "tooltip").or_else(|| link_literal(props, "tooltipPlaceholderText")).and_then(script_unquote);
    let mut action = json!({ "type": kind, "enabled": enabled, "target": target.unwrap_or_default() });
    if let Some(tooltip) = tooltip {
        action["tooltip"] = json!(tooltip);
    }
    Some(action)
}

fn export_visual_link(action: &Value, container: &mut Value) {
    let Some(kind) = action["type"].as_str() else { return };
    let original = import_visual_link(container);
    if original.as_ref() == Some(action) {
        return;
    }
    let literal = |value: &str| json!({ "expr": { "Literal": { "Value": value } } });
    if kind == "none" {
        if container["visualLink"][0]["properties"].is_object() {
            container["visualLink"][0]["properties"]["show"] = literal("false");
        }
        return;
    }
    let Some((external, _, target_key)) = VISUAL_LINKS.iter().find(|(_, internal, _)| *internal == kind) else { return };
    if !container["visualLink"][0]["properties"].is_object() {
        container["visualLink"] = json!([{ "properties": {} }]);
    }
    let props = &mut container["visualLink"][0]["properties"];
    let same_kind = original.as_ref().is_some_and(|old| old["type"] == kind);
    let enabled = action["enabled"] != false;
    if !same_kind || original.as_ref().is_some_and(|old| old["enabled"] != enabled) {
        props["show"] = literal(if enabled { "true" } else { "false" });
    }
    if !same_kind {
        props["type"] = literal(&script_quote(external));
    }
    if let Some(key) = target_key.filter(|_| !same_kind || original.as_ref().is_some_and(|old| old["target"] != action["target"])) {
        if let Some(target) = action["target"].as_str().filter(|t| !t.is_empty()) {
            props[key] = literal(&script_quote(target));
        } else if let Some(props) = props.as_object_mut() {
            props.remove(key);
        }
    }
    if let Some(tip) = action["tooltip"].as_str() {
        let key = if props.get("tooltip").is_some() { "tooltip" } else { "tooltipPlaceholderText" };
        props[key] = literal(&script_quote(tip));
    }
}

/// Filters that are not mapped, the rest of the `filterConfig` and whether it had a list, under `pbi`.
fn store_filters(pbi: &mut Map<String, Value>, imp: &filters::Imported) {
    if !imp.unmapped.is_empty() {
        pbi.insert("unmapped".into(), json!(imp.unmapped));
    }
    if let Some(e) = &imp.extra {
        pbi.insert("filterConfigExtra".into(), e.clone());
    }
    if imp.had_filters {
        pbi.insert("hadFilters".into(), json!(true));
    }
}

/// Resolución de `FieldExpr::HierarchyLevel` contra el modelo semántico: el campo PBIR solo nombra
/// tabla/jerarquía/nivel (y la variación de la columna cuando es fecha automática); la tabla que aloja
/// la jerarquía y la columna de cada nivel salen del modelo (`hierarchies` y `variations` del TMSL).
struct HierIndex<'a> {
    model: &'a SemanticModel,
    /// (tabla, columna) -> (tabla de la jerarquía, nombre de la jerarquía), por `extra["variations"]` de la columna.
    variations: std::collections::HashMap<(String, String), (String, String)>,
}

impl<'a> HierIndex<'a> {
    fn new(model: &'a SemanticModel) -> Self {
        let mut variations = std::collections::HashMap::new();
        for t in &model.tables {
            for c in &t.columns {
                let Some(items) = c.extra.get("variations").and_then(|v| match v {
                    PropValue::Json(Value::Array(a)) => Some(a),
                    _ => None,
                }) else {
                    continue;
                };
                for it in items.iter().filter(|i| i["isDefault"] != false) {
                    if let (Some(ht), Some(hn)) = (it["hierarchyTable"].as_str(), it["hierarchy"].as_str()) {
                        variations.insert((t.name.clone(), c.name.clone()), (ht.to_string(), hn.to_string()));
                    }
                }
            }
        }
        Self { model, variations }
    }

    /// Chip Binam Data `{table, column, hier, lv, hs}` de un nivel de jerarquía, o `None` si el modelo no lo resuelve.
    /// `hs` = firma de niveles que `web/hier.js` compara (`levels.join("|")` de `meta.hierarchies`).
    fn level_chip(&self, entity: &str, hierarchy: &str, level: &str, variation: Option<&PropertyVariation>) -> Option<Value> {
        let (ht, hn) = match variation {
            Some(v) => self.variations.get(&(entity.to_string(), v.property.clone()))?.clone(),
            None => (entity.to_string(), hierarchy.to_string()),
        };
        let t = self.model.tables.iter().find(|t| names_eq(&t.name, &ht))?;
        let h = t.hierarchy(&hn)?;
        let lv = h.levels.iter().position(|l| names_eq(&l.name, level))?;
        let col = h.levels[lv].column.clone();
        if col.is_empty() {
            return None;
        }
        let hs = h.levels.iter().map(|l| l.column.as_str()).collect::<Vec<_>>().join("|");
        Some(json!({ "table": t.name, "column": col, "hier": h.name, "lv": lv, "hs": hs }))
    }
}

/// Imagen de un visual `image`: `objects.general[].properties.imageUrl.expr` -> `ResourcePackageItem`
/// (archivo de `StaticResources/RegisteredResources`, como el fondo de página de `pagefmt.rs`) o un
/// literal URL/data:. Devuelve `(src, fit, transparency, alt)`; `src` es data URI (tope [`MAX_IMAGE_BYTES`]).
const MAX_IMAGE_BYTES: usize = 4 << 20;
/// Tope del total de imagenes que viajan en `pbi.resources`.
const MAX_RESOURCES_BYTES: usize = 24 << 20;
fn image_src(objects: &Value, files: &MemoryFileSource) -> Option<(String, Option<String>, Option<f64>, Option<String>)> {
    let props = objects.get("general")?.as_array()?.iter().find_map(|g| g.get("properties"))?;
    let expr = &props["imageUrl"]["expr"];
    let item = expr["ResourcePackageItem"]["ItemName"].as_str().unwrap_or("");
    let src = if !item.is_empty() && !item.contains(['/', '\\']) {
        let bytes = files.files.get(&format!("StaticResources/RegisteredResources/{item}"))?;
        if bytes.len() > MAX_IMAGE_BYTES {
            return None;
        }
        let mime = crate::pagefmt::mime_of(item)?;
        format!("data:image/{mime};base64,{}", crate::pagefmt::b64_encode(bytes))
    } else {
        let raw = expr["Literal"]["Value"].as_str()?;
        let lit = script_unquote(raw).unwrap_or_else(|| raw.to_string());
        // solo data:image acotado (la web rechaza http/https y no los usa); sin tope un literal enorme inflaria el informe
        if !lit.starts_with("data:image/") || lit.len() > MAX_IMAGE_BYTES * 2 {
            return None;
        }
        lit
    };
    let lit_str = |k: &str| props[k]["expr"]["Literal"]["Value"].as_str().and_then(|s| script_unquote(s).or_else(|| Some(s.to_string())));
    // Desktop guarda el ajuste en `objects.imageScaling.imageScalingType`; medido en muestra A, «Fit» estira la imagen al marco (la barra lateral de 189x742 px llena el alto con una imagen de otra proporcion)
    let scaling_obj = objects.get("imageScaling").and_then(Value::as_array).and_then(|a| a.iter().find_map(|g| g["properties"]["imageScalingType"]["expr"]["Literal"]["Value"].as_str())).and_then(script_unquote);
    let fit = match scaling_obj.as_deref() {
        Some("Fit") => Some("fill".to_string()),
        Some("Fill") => Some("cover".to_string()),
        Some("Normal") => Some("none".to_string()),
        _ => match lit_str("imageScaling").as_deref() {
            Some("Fit") => Some("contain".to_string()),
            Some("Fill") => Some("fill".to_string()),
            Some("None") => Some("none".to_string()),
            _ => None,
        },
    };
    let transparency = props["transparency"]["expr"]["Literal"]["Value"].as_str().and_then(|s| s.trim_end_matches(['D', 'L']).parse::<f64>().ok());
    let alt = lit_str("altText");
    Some((src, fit, transparency, alt))
}

fn visual_json(v: &Visual, page: &str, raw: Option<&Value>, hier: Option<&HierIndex>, diags: &mut Vec<Diag>) -> Result<Value, Value> {
    let at = format!("{page}/{}", v.name);
    let pos = &v.position;
    let mut pbi = Map::new();
    pbi.insert("name".into(), json!(v.name));
    pbi.insert("visualType".into(), json!(v.visual_type));
    pbi.insert("z".into(), json!(pos.z));
    if let Some(t) = pos.tab_order {
        pbi.insert("tabOrder".into(), json!(t));
    }
    if v.is_hidden {
        pbi.insert("hidden".into(), json!(true));
    }
    if let Some(g) = &v.parent_group_name {
        pbi.insert("parentGroupName".into(), json!(g));
    }
    let skip = |why: String, diags: &mut Vec<Diag>| -> Value {
        diags.push(Diag::warning("OBC201", format!("visual {} ({}) not imported: {why}", v.name, v.visual_type)).at(&at));
        json!({ "name": v.name, "x": pos.x, "y": pos.y, "z": pos.z, "w": pos.width, "h": pos.height, "raw": raw.cloned().unwrap_or(Value::Null) })
    };
    let (otype, roles): (String, &[Role]) = if v.visual_type == "cardVisual" {
        // `Rows` (categoria de las tarjetas multiples): una fila de tarjetas por valor de la columna (muestra A: citas del dia)
        let n = v.projections.iter().filter(|p| p.role == "Data").count();
        let rows = v.projections.iter().any(|p| p.role == "Rows");
        (if n <= 1 && !rows { "card" } else { "multicard" }.to_string(), CARD_VISUAL)
    } else if let Some(s) = spec_for_pbir(&v.visual_type) {
        let mut t = s.1.to_string();
        // `scriptVisual` con proveedor Python (sin medir) se abre como Python; al exportar se conserva su visualType
        if t == "rvis" && script_of(&v.objects).and_then(|x| x.1).as_deref() == Some("Python") {
            t = "pyvis".into();
        }
        (t, s.2)
    } else {
        return Err(skip("visual type has no verified Binam Data equivalent".into(), diags));
    };
    if v.visual_type == "cardVisual" {
        diags.push(Diag::info("OBC202", format!("visual {}: cardVisual imported as {otype} with measures only (best effort; its value, label and accent bar formatting is kept and applied)", v.name)).at(&at));
    }
    let mut fields: Map<String, Value> = Map::new();
    let mut dropped = Vec::new();
    let (vcalcs, vc_hide, sparks, native) = visual_calcs(raw);
    for p in &v.projections {
        if native.contains(&p.query_ref) {
            continue; // visual calculations and sparklines travel in `vcalcs`/`sparks`, not as fields
        }
        let role = canonical_role(&otype, &p.role).and_then(|role| roles.iter().find(|r| r.0 == role).copied());
        let Some(role) = role.or_else(|| legacy_wells(&otype, &p.role)) else {
            diags.push(Diag::warning("OBC203", format!("visual {}: field role {} has no Binam Data well; field dropped", v.name, p.role)).at(&at));
            dropped.push(format!("{}:{}", p.role, p.query_ref));
            continue;
        };
        let (well, item) = match &p.field {
            FieldExpr::Column { entity, property } => (role.1, json!({ "table": entity, "column": property })),
            FieldExpr::Measure { property, .. } => (role.2, json!({ "type": "measure", "name": property })),
            FieldExpr::Aggregation { expr, function } if !role.2.is_empty() && matches!(**expr, FieldExpr::Column { .. }) && aggregation_code(function).is_some() => {
                let FieldExpr::Column { entity, property } = &**expr else { unreachable!() };
                let mut it = json!({ "type": "agg", "agg": aggregation_code(function), "table": entity, "column": property });
                it["pbi"] = json!({ "fn": function.code(), "queryRef": p.query_ref, "nativeQueryRef": p.native_query_ref });
                (role.2, it)
            }
            FieldExpr::HierarchyLevel { entity, hierarchy, level, variation } => {
                let Some(hier) = hier else {
                    diags.push(Diag::warning("OBC204", format!("visual {}: hierarchy level in {} is not verified for import; field dropped", v.name, p.role)).at(&at));
                    dropped.push(format!("{}:{}", p.role, p.query_ref));
                    continue;
                };
                match hier.level_chip(entity, hierarchy, level, variation.as_ref()) {
                    Some(mut item) => {
                        // la proyección PBIR original viaja en el chip: la expresión HierarchyLevel no se
                        // puede reconstruir desde {table, column, hier, lv} y al exportar se escribe verbatim
                        if let Some(pr) = raw.and_then(|r| {
                            r["visual"]["query"]["queryState"][&p.role]["projections"].as_array()?.iter()
                                .find(|x| x["queryRef"].as_str() == Some(p.query_ref.as_str()))
                                .cloned()
                        }) {
                            item.as_object_mut().expect("chip").entry("pbi".to_string()).or_insert_with(|| json!({}))["proj"] = pr;
                        }
                        (role.1, item)
                    }
                    None => {
                        diags.push(Diag::warning("OBC204", format!("visual {}: hierarchy level {}.{}.{} in {} does not resolve in the model; field dropped", v.name, entity, variation.as_ref().map_or(hierarchy.as_str(), |v| v.property.as_str()), level, p.role)).at(&at));
                        dropped.push(format!("{}:{}", p.role, p.query_ref));
                        continue;
                    }
                }
            }
            FieldExpr::Aggregation { expr, function } if matches!(**expr, FieldExpr::Column { .. }) && gantt_date_agg(&otype, role.1).is_some_and(|a| a.code() == function.code()) => {
                let FieldExpr::Column { entity, property } = &**expr else { unreachable!() };
                (role.1, json!({ "table": entity, "column": property }))
            }
            other => {
                let kind = match other {
                    FieldExpr::Aggregation { .. } => "aggregation",
                    _ => "expression",
                };
                diags.push(Diag::warning("OBC204", format!("visual {}: {kind} in {} is not verified for import; field dropped", v.name, p.role)).at(&at));
                dropped.push(format!("{}:{}", p.role, p.query_ref));
                continue;
            }
        };
        if well.is_empty() {
            diags.push(Diag::warning("OBC205", format!("visual {}: {} cannot go in role {} of {otype}; field dropped", v.name, p.query_ref, p.role)).at(&at));
            dropped.push(format!("{}:{}", p.role, p.query_ref));
            continue;
        }
        let mut item = item;
        if let Some(d) = &p.display_name {
            item["alias"] = json!(d);
        }
        if let Some(a) = p.active {
            item["pbi"]["active"] = json!(a);
        }
        fields.entry(well.to_string()).or_insert_with(|| json!([])).as_array_mut().map(|a| a.push(item));
    }
    if !dropped.is_empty() {
        pbi.insert("dropped".into(), json!(dropped));
    }
    let mut format = Map::new();
    if !v.container_objects.is_null() {
        pbi.insert("container".into(), v.container_objects.clone());
        import_format(&v.container_objects, &mut format);
    }
    if !v.objects.is_null() {
        pbi.insert("objects".into(), v.objects.clone());
        import_objects(&v.objects, if v.visual_type == "cardVisual" { "cardVisual" } else { &otype }, &mut format);
        if otype == "slicer" && crate::fidelity::import_selection(&v.objects).is_none() && v.objects.get("general").and_then(|g| g.get(0)).and_then(|g| g.get("properties")).and_then(|p| p.get("filter")).is_some() {
            diags.push(Diag::info("OBC206", format!("visual {}: slicer selection is kept for re-export but not applied in Binam Data", v.name)).at(&at));
        }
        if otype == "slicer" {
            if let Some(st) = crate::pagefmt::slicer_style(&v.objects) {
                let mut sl = format.get("slicer").and_then(Value::as_object).cloned().unwrap_or_default();
                sl.insert("style".into(), json!(st));
                format.insert("slicer".into(), Value::Object(sl));
            }
        }
        if !is_script_type(&otype) {
            // la web lee estos objetos del formato guardado en `pbi.objects` (charts.js `pbiFormat`/`color`, viz.js, elements.js): ejes, etiquetas, leyenda,
            // colores de datos, líneas, tablas, tarjetas, segmentaciones, formas y botones. Solo se avisa de lo que sigue sin aplicarse.
            let pending: Vec<&str> = v.objects.as_object().into_iter().flatten().map(|(k, _)| k.as_str()).filter(|k| !APPLIED_OBJECTS.contains(k) && !(v.visual_type == "scatterChart" && *k == "categoryLabels")).collect();
            if !pending.is_empty() {
                diags.push(Diag::info("OBC207", format!("visual {}: formatting objects {} are kept for re-export but not applied in Binam Data (the rest, such as axes, data colors, fonts and sizes, is applied)", v.name, pending.join(", "))).at(&at));
            }
        }
    }
    let script = if is_script_type(&otype) { script_of(&v.objects).map(|x| x.0) } else { None };
    let imp = keep_raw(raw, &mut pbi, &dropped);
    if !imp.unmapped.is_empty() {
        diags.push(Diag::info("OBC208", format!("visual {}: {} visual filter(s) kept for re-export but not applied (shape not verified)", v.name, imp.unmapped.len())).at(&at));
    }
    let mut out = json!({
        "id": v.name, "type": otype,
        "x": pos.x / PX_X, "y": pos.y / PX_Y, "w": pos.width / PX_X, "h": pos.height / PX_Y,
        "fields": fields, "format": format, "filters": imp.mapped, "interactions": {},
        "pbi": pbi,
    });
    if let Some(action) = import_visual_link(&out["pbi"]["container"]) {
        out["action"] = action;
    }
    if out["pbi"]["visualType"] == "bookmarkNavigator" {
        out["nav"] = json!({ "kind": "bookmarks" });
    }
    if let Some(t) = script {
        out["script"] = json!(t); // nunca se ejecuta al importar (notes/45)
    }
    if out["type"] == "slicer" {
        if let Some(selected) = crate::fidelity::import_selection(&v.objects) {
            out["selected"] = json!(selected);
        }
    }
    if let Some(group) = out["pbi"]["vextra"]["syncGroup"]["groupName"].as_str().map(String::from) {
        out["syncGroup"] = json!(group);
    }
    if v.is_hidden {
        out["hidden"] = json!(true);
    }
    let definition = raw.map_or(Value::Null, |r| r["visual"]["query"]["sortDefinition"].clone());
    if let Some(sort) = crate::fidelity::import_sort(&definition, out["type"].as_str().unwrap_or(""), &out["fields"]) {
        out["sort"] = sort;
    }
    if !vcalcs.is_empty() {
        out["vcalcs"] = json!(vcalcs);
    }
    if !vc_hide.is_empty() {
        out["vcalcHide"] = json!(vc_hide);
    }
    if !sparks.is_empty() {
        out["sparks"] = json!(sparks);
    }
    Ok(out)
}

/// Visual calculations (`NativeVisualCalculation`) and sparklines (`SparklineData`) of a raw visual.json, measured in Desktop 2.159 (notes/25):
/// returns the calculations `[{label, expr}]`, the hidden ones, the sparklines `[{y: {type: measure, name}, x: {table, column}, apply}]` and the
/// `queryRef`s taken over (the rest of the sparklines, e.g. over a column, stay as raw projections for the round trip).
fn visual_calcs(raw: Option<&Value>) -> (Vec<Value>, Vec<String>, Vec<Value>, std::collections::HashSet<String>) {
    let (mut calcs, mut hide, mut sparks, mut taken) = (vec![], vec![], vec![], std::collections::HashSet::new());
    let roles = raw.and_then(|r| r["visual"]["query"]["queryState"].as_object());
    for (_, role) in roles.into_iter().flatten() {
        for p in role["projections"].as_array().into_iter().flatten() {
            let (f, qref) = (&p["field"], p["queryRef"].as_str().unwrap_or(""));
            if let (Some(e), Some(n)) = (f["NativeVisualCalculation"]["Expression"].as_str(), f["NativeVisualCalculation"]["Name"].as_str()) {
                calcs.push(json!({ "label": n, "expr": e }));
                if p["hidden"].as_bool() == Some(true) {
                    hide.push(n.to_string());
                }
                taken.insert(qref.to_string());
            } else if let Some(sp) = f.get("SparklineData") {
                let m = &sp["Measure"]["Measure"];
                let g = sp["Groupings"].as_array().filter(|g| g.len() == 1).map(|g| &g[0]["Column"]);
                if let (Some(name), Some(g)) = (m["Property"].as_str(), g) {
                    if let (Some(t), Some(c)) = (g["Expression"]["SourceRef"]["Entity"].as_str(), g["Property"].as_str()) {
                        sparks.push(json!({ "y": { "type": "measure", "name": name }, "x": { "table": t, "column": c }, "apply": sp["ApplyCalculationGroupTo"].as_str().unwrap_or("Sparkline") }));
                        taken.insert(qref.to_string());
                    }
                }
            }
        }
    }
    (calcs, hide, sparks, taken)
}

/// Pages and visuals of one PBIR report folder.
pub fn import_report_dir(dir: &Path, g: &mut Guard, diags: &mut Vec<Diag>, model: Option<&SemanticModel>) -> Res<Value> {
    let mut files = MemoryFileSource::new();
    for f in g.walk(dir)? {
        let rel = f.strip_prefix(dir).map_err(|_| ConvError::io("path outside report"))?;
        let rel = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        // StaticResources son necesarios: los visuales `image` los resuelven a data URI
        if rel.starts_with("StaticResources/") || custom_resource_path(&rel) || rel.ends_with(".json") || rel.ends_with(".pbir") || rel == ".platform" {
            files.insert(rel, g.read(&f)?);
        }
    }
    import_report_files(files, &dir.display().to_string(), diags, model)
}

/// PBIR files held in memory (paths relative to the `.Report` folder) -> Binam Data report JSON.
/// Shared by PBIP folders and by the legacy `Report/Layout` of a `.pbit` (converted to PBIR files first).
/// `model`: semantic model of the project, to resolve hierarchy levels of visuals (auto date/time variations).
/// Las coordenadas de un visual dentro de un grupo son relativas al origen del grupo (medido en muestra A: tarjeta «Prescription» en (0, 14) dentro del grupo en (1101, 665)).
/// Se suma el origen del grupo (y el de sus grupos padre) y se guarda en `pbi.groupOffset` (px) para restarlo al exportar.
fn apply_group_offsets(visuals: &mut [Value], skipped: &[Value]) {
    let groups: std::collections::HashMap<&str, (f64, f64, Option<&str>)> = skipped
        .iter()
        .filter(|s| s["raw"]["visualGroup"].is_object())
        .filter_map(|s| Some((s["name"].as_str()?, (s["x"].as_f64()?, s["y"].as_f64()?, s["raw"]["parentGroupName"].as_str()))))
        .collect();
    for v in visuals.iter_mut() {
        let (mut dx, mut dy, mut cur) = (0.0, 0.0, v["pbi"]["parentGroupName"].as_str());
        for _ in 0..8 {
            let Some((gx, gy, parent)) = cur.and_then(|g| groups.get(g).copied()) else { break };
            dx += gx;
            dy += gy;
            cur = parent;
        }
        if dx != 0.0 || dy != 0.0 {
            v["x"] = json!(v["x"].as_f64().unwrap_or(0.0) + dx / PX_X);
            v["y"] = json!(v["y"].as_f64().unwrap_or(0.0) + dy / PX_Y);
            v["pbi"]["groupOffset"] = json!([dx, dy]);
        }
    }
}

pub fn import_report_files(files: MemoryFileSource, label: &str, diags: &mut Vec<Diag>, model: Option<&SemanticModel>) -> Res<Value> {
    let pbir = read_pbir(&files).map_err(|e| ConvError::syntax(format!("{label}: {e}")))?;
    let (rep, ds) = to_report_ast(&pbir);
    diags.extend(ds.iter().map(Diag::from_dc));
    // PBIR lets the page folder differ from the `name` in its page.json; the AST only knows the name.
    let mut raw_pages: std::collections::HashMap<String, Value> = Default::default();
    let mut page_names: std::collections::HashMap<&str, String> = Default::default();
    for (p, b) in &files.files {
        if let Some(folder) = p.strip_prefix("definition/pages/").and_then(|s| s.strip_suffix("/page.json")) {
            if let Ok(v) = serde_json::from_slice::<Value>(b) {
                if let Some(n) = v.get("name").and_then(Value::as_str) {
                    page_names.insert(folder, n.to_string());
                    raw_pages.insert(n.to_string(), v);
                }
            }
        }
    }
    // Legacy reports reuse visual names across pages.
    let mut raws: std::collections::HashMap<String, std::collections::HashMap<String, Value>> = Default::default();
    for (p, b) in &files.files {
        if p.ends_with("/visual.json") {
            if let Ok(v) = serde_json::from_slice::<Value>(b) {
                if let Some(n) = v.get("name").and_then(Value::as_str) {
                    if let Some(page) = p.strip_prefix("definition/pages/").and_then(|s| s.split_once('/')) {
                        raws.entry(page_names.get(page.0).cloned().unwrap_or_else(|| page.0.to_string())).or_default().insert(n.to_string(), v);
                    }
                }
            }
        }
    }
    let raw_json = |path: &str| files.files.get(path).and_then(|b| serde_json::from_slice::<Value>(b).ok());
    let raw_report = raw_json("definition/report.json");
    let mut custom_types = std::collections::HashSet::new();
    if let Some(report) = &raw_report {
        custom_types.extend(report["publicCustomVisuals"].as_array().into_iter().flatten().filter_map(Value::as_str));
        custom_types.extend(report["resourcePackages"].as_array().into_iter().flatten()
            .filter(|p| matches!(p["type"].as_str(), Some("CustomVisual" | "OrganizationalStoreCustomVisual")))
            .filter_map(|p| p["name"].as_str()));
    }
    custom_types.extend(files.files.keys().filter(|p| custom_resource_path(p))
        .filter_map(|p| p.split('/').nth(1)));
    let hier_index = model.map(HierIndex::new);
    let hier = hier_index.as_ref();
    let mut pages = Vec::new();
    for pg in &rep.pages {
        let mut visuals = Vec::new();
        let mut skipped = Vec::new();
        for v in &pg.visuals {
            if custom_types.contains(v.visual_type.as_str()) && custom_guid(&v.visual_type) && spec_for_pbir(&v.visual_type).is_none() {
                let p = &v.position;
                visuals.push(json!({
                    "id": v.name, "type": format!("custom:{}", v.visual_type),
                    "x": p.x / PX_X, "y": p.y / PX_Y, "w": p.width / PX_X, "h": p.height / PX_Y,
                    "fields": {}, "format": { "title": { "text": v.visual_type } },
                    "pbi": { "name": v.name, "visualType": v.visual_type, "z": p.z,
                        "tabOrder": p.tab_order, "parentGroupName": v.parent_group_name,
                        "customContainer": raws.get(pg.name.as_str()).and_then(|page| page.get(&v.name)) }
                }));
                continue;
            }
            if v.visual_type == "textbox" {
                let at = format!("{}/{}", pg.name, v.name);
                let p = &v.position;
                let mut pbi = json!({ "name": v.name, "visualType": "textbox", "z": p.z, "objects": v.objects });
                if let Some(g) = &v.parent_group_name {
                    pbi["parentGroupName"] = json!(g);
                }
                if let Some(t) = p.tab_order {
                    pbi["tabOrder"] = json!(t);
                }
                if !v.container_objects.is_null() {
                    pbi["container"] = v.container_objects.clone();
                }
                let _ = &at;
                let mut extra = Map::new();
                let imp = keep_raw(raws.get(pg.name.as_str()).and_then(|page| page.get(&v.name)), &mut extra, &[]);
                for (k, x) in extra {
                    pbi[k.as_str()] = x;
                }
                let mut format = json!({ "title": { "show": false }, "background": { "show": false }, "border": { "show": false } });
                if let Some(f) = format.as_object_mut() {
                    import_format(&v.container_objects, f);
                }
                visuals.push(json!({
                    "id": v.name, "type": "textbox", "x": p.x / PX_X, "y": p.y / PX_Y, "w": p.width / PX_X, "h": p.height / PX_Y,
                    "html": textbox_html(&v.objects), "fields": {},
                    "format": format,
                    "filters": imp.mapped, "interactions": {}, "pbi": pbi,
                }));
                continue;
            }
            match visual_json(v, &pg.name, raws.get(pg.name.as_str()).and_then(|page| page.get(&v.name)), hier, diags) {
                Ok(j) => visuals.push(j),
                Err(s) => skipped.push(s),
            }
        }
        apply_group_offsets(&mut visuals, &skipped);
        // visuales `image`: el recurso de StaticResources se resuelve a `src` (data URI) para que la web lo dibuje (elements.js)
        for vj in visuals.iter_mut() {
            if vj["type"] == "image" {
                if let Some((src, fit, transp, alt)) = image_src(&vj["pbi"]["objects"], &files) {
                    vj["src"] = json!(src);
                    if let Some(f) = fit {
                        vj["fit"] = json!(f);
                    }
                    if let Some(t) = transp {
                        vj["transparency"] = json!(t);
                    }
                    if let Some(a) = alt {
                        vj["alt"] = json!(a);
                    }
                }
            }
        }
        if (pg.width - 1280.0).abs() > f64::EPSILON || (pg.height - 720.0).abs() > f64::EPSILON {
            diags.push(Diag::info("OBC209", format!("page {}: size {}x{} kept as the page's own canvas; visuals keep their exact pixel positions (Binam Data grid cell 64x32 px, fractions allowed, no rounding)", pg.name, pg.width, pg.height)).at(&pg.name));
        }

        let raw_pg = raw_pages.get(&pg.name);
        import_interactions(raw_pg, &mut visuals);
        let pimp = import_filters(raw_pg.and_then(|r| r.get("filterConfig")));
        if !pimp.unmapped.is_empty() {
            diags.push(Diag::info("OBC210", format!("page {}: {} page filter(s) kept for re-export but not applied (shape not verified)", pg.display_name, pimp.unmapped.len())).at(&pg.name));
        }
        let mut pbi = json!({ "name": pg.name, "width": pg.width, "height": pg.height, "displayOption": pg.display_option.as_str() });
        if let (Some(r), Some(o)) = (raw_pg, pbi.as_object_mut()) {
            store_filters(o, &pimp);
            // everything else the page has (pageBinding, type, visibility, visualInteractions...) goes back unchanged
            let known = ["$schema", "name", "displayName", "displayOption", "height", "width", "filterConfig", "objects"];
            let extra: Map<String, Value> = r.as_object().map(|m| m.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
            if !extra.is_empty() {
                o.insert("extra".into(), Value::Object(extra));
            }
        }
        if pg.is_hidden {
            pbi["hidden"] = json!(true);
        }
        if !pg.objects.is_null() {
            pbi["objects"] = pg.objects.clone();
        }
        if !skipped.is_empty() {
            pbi["skipped"] = json!(skipped);
        }
        let tabs: Vec<(String, Option<i64>)> = visuals.iter().map(|v| (v["id"].as_str().unwrap_or("").to_string(), v["pbi"]["tabOrder"].as_i64())).collect();
        let mut page_json = json!({ "id": pg.name, "name": pg.display_name, "visuals": visuals, "filters": pimp.mapped, "pbi": pbi });
        for (k, x) in crate::pagefmt::import_page(raw_pg, pg.width, pg.height, &files) {
            page_json[k.as_str()] = x;
        }
        let order = crate::pagefmt::tab_order(&tabs);
        if !order.is_empty() {
            page_json["tabOrder"] = json!(order);
        }
        pages.push(page_json);
    }
    let rimp = import_filters(raw_report.as_ref().and_then(|r| r.get("filterConfig")));
    if !rimp.unmapped.is_empty() {
        diags.push(Diag::info("OBC211", format!("report: {} report-level filter(s) kept for re-export but not applied (shape not verified)", rimp.unmapped.len())));
    }
    let mut rpbi = json!({ "name": rep.name, "activePage": rep.active_page });
    let mut theme_custom: Option<Value> = None;
    if let (Some(r), Some(o)) = (raw_report.as_ref(), rpbi.as_object_mut()) {
        store_filters(o, &rimp);
        let known = ["$schema", "themeCollection", "filterConfig", "resourcePackages"];
        let extra: Map<String, Value> = r.as_object().map(|m| m.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        if !extra.is_empty() {
            o.insert("extra".into(), Value::Object(extra));
        }
        if let Some(base) = r["themeCollection"].get("baseTheme").filter(|b| b["type"] == "SharedResources") {
            o.insert("baseTheme".into(), base.clone());
            if let Some(name) = base["name"].as_str() {
                let path = format!("StaticResources/SharedResources/BaseThemes/{name}.json");
                if let Some(theme) = files.files.get(&path)
                    .filter(|b| crate::layout::base_theme_path(&path) && b.len() <= 2 << 20)
                    .and_then(|b| crate::container::decode_text(b).ok())
                    .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                    .filter(Value::is_object)
                {
                    o.insert("baseThemeDefaults".into(), theme);
                }
            }
        } else if r["themeCollection"]["customTheme"].is_object() {
            o.insert("baseTheme".into(), Value::Null);
        }
        let mut base_files = Map::new();
        let mut remaining = 2 << 20;
        for (path, file) in &files.files {
            if crate::layout::base_theme_path(path) && file.len() <= remaining {
                remaining -= file.len();
                base_files.insert(path.clone(), json!(crate::pagefmt::b64_encode(file)));
            }
        }
        if !base_files.is_empty() {
            o.insert("baseThemeFiles".into(), Value::Object(base_files));
        }
        if let Some(ct) = r.get("themeCollection").and_then(|t| t.get("customTheme")) {
            let file = ct["name"].as_str().unwrap_or("");
            let text = (ct["type"] == "RegisteredResources" && theme_file_ok(file)).then(|| files.files.get(&format!("StaticResources/RegisteredResources/{file}")).and_then(|b| String::from_utf8(b.clone()).ok())).flatten();
            match text {
                Some(t) => {
                    let mapped = serde_json::from_str::<Value>(&t).ok().and_then(|j| map_theme(&j));
                    let msg = if mapped.is_some() {
                        format!("report: custom theme {file}: data colours and background imported as the Binam Data theme; the rest of the theme file (text classes, visual styles) is kept for re-export while the colours are not changed")
                    } else {
                        format!("report: custom theme {file} has no usable dataColors (at least two are needed); not applied, kept for re-export unchanged")
                    };
                    diags.push(Diag::info("OBC215", msg));
                    theme_custom = mapped.clone();
                    rpbi["theme"] = json!({ "file": file, "text": t, "mapped": mapped.unwrap_or(Value::Null), "cv": ct["reportVersionAtImport"] });
                }
                None => diags.push(Diag::info("OBC215", "report: custom theme not carried over (its resource file was not found or is not a RegisteredResources file); the base theme is written")),
            }
        }
        let other_res = r["resourcePackages"].as_array().into_iter().flatten().flat_map(|p| p["items"].as_array().into_iter().flatten()).filter(|i| i["type"] != "CustomTheme").count();
        if other_res > 0 {
            diags.push(Diag::info("OBC217", format!("report: {other_res} resource item(s) other than the custom theme (images, base themes) are not carried over")));
        }
    }
    if let Some(n) = files.files.get(".platform").and_then(|b| serde_json::from_slice::<Value>(b).ok()).and_then(|p| p["metadata"]["displayName"].as_str().map(String::from)) {
        rpbi["displayName"] = json!(n);
    }
    // imagenes de RegisteredResources (no el tema): viajan en `pbi.resources` (base64) para reescribirlas al guardar
    {
        let theme_file = rpbi["theme"]["file"].as_str().unwrap_or("").to_string();
        let mut res = Map::new();
        let mut total = 0usize;
        let mut names: Vec<&String> = files.files.keys().collect();
        names.sort();
        for p in names {
            let Some(n) = p.strip_prefix("StaticResources/RegisteredResources/") else { continue };
            let b = &files.files[p];
            if n.is_empty() || n.contains(['/', '\\']) || n == theme_file || n.to_ascii_lowercase().ends_with(".json") || b.len() > MAX_IMAGE_BYTES || total + b.len() > MAX_RESOURCES_BYTES {
                continue;
            }
            total += b.len();
            res.insert(n.to_string(), json!(crate::pagefmt::b64_encode(b)));
        }
        if !res.is_empty() {
            rpbi["resources"] = Value::Object(res);
        }
    }
    let mut remaining = 64 << 20;
    let mut custom = Map::new();
    for (path, bytes) in &files.files {
        if custom_resource_path(path) && bytes.len() <= remaining && custom.len() < 256 {
            remaining -= bytes.len();
            custom.insert(path.clone(), json!(crate::pagefmt::b64_encode(bytes)));
        }
    }
    if !custom.is_empty() {
        rpbi["customResources"] = Value::Object(custom);
    }
    if let Some(packages) = raw_report.as_ref().and_then(|r| r["resourcePackages"].as_array()) {
        let custom: Vec<_> = packages.iter().filter(|p| matches!(p["type"].as_str(),
            Some("CustomVisual" | "OrganizationalStoreCustomVisual"))).cloned().collect();
        if !custom.is_empty() {
            rpbi["customResourcePackages"] = json!(custom);
        }
    }
    let (bookmarks, bm_meta) = import_bookmarks(&files, diags);
    if !bookmarks.is_empty() {
        diags.push(Diag::info("OBC212", format!("report: {} bookmark(s) imported (page and slicer selections)", bookmarks.len())));
    }
    if let (Some(m), Some(o)) = (bm_meta, rpbi.as_object_mut()) {
        o.insert("bookmarksMeta".into(), m);
    }
    let mut out = json!({ "pages": pages, "filters": rimp.mapped, "pbi": rpbi });
    // la página activa guardada (PBIR `activePage` / Layout `activeSectionIndex`) también va arriba:
    // la web la lee como `report.activePage` (id, nombre o índice; chrome.js)
    if let Some(a) = out["pbi"]["activePage"].as_str().filter(|a| !a.is_empty()).map(str::to_string) {
        out["activePage"] = json!(a);
    }
    if !bookmarks.is_empty() {
        out["bookmarks"] = Value::Array(bookmarks);
    }
    if let Some(t) = theme_custom {
        out["themeCustom"] = t;
    }
    if pages_is_empty(&out) {
        out["pages"] = json!([{ "id": "p1", "name": "Página 1", "visuals": [] }]);
    }
    Ok(out)
}
fn pages_is_empty(v: &Value) -> bool {
    v["pages"].as_array().is_none_or(Vec::is_empty)
}

/// Report folders of a project path: the `.pbip` artifacts, else `*.Report` folders next to it.
pub fn report_dirs(path: &Path, root: &Path, g: &mut Guard) -> Vec<PathBuf> {
    // a project folder: follow its .pbip so the same report is chosen as when the .pbip is opened
    if path.is_dir() {
        if let Ok(es) = g.list(path) {
            if let Some(e) = es.iter().find(|e| !e.is_dir && e.path.extension().is_some_and(|x| x.eq_ignore_ascii_case("pbip"))) {
                return report_dirs(&e.path.clone(), root, g);
            }
        }
    }
    let base = if path.is_file() { path.parent().unwrap_or(root).to_path_buf() } else { path.to_path_buf() };
    let mut out = Vec::new();
    if path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pbip")) {
        if let Ok(b) = g.read(path) {
            if let Ok(v) = serde_json::from_slice::<Value>(&b) {
                for a in v["artifacts"].as_array().into_iter().flatten() {
                    if let Some(p) = a["report"]["path"].as_str() {
                        if let Ok(d) = g.resolve(&base, p) {
                            if d.is_dir() {
                                out.push(d);
                            }
                        }
                    }
                }
            }
        }
    }
    // a .pbip opens one report; sibling *.Report folders bound (definition.pbir) to the same semantic model belong to the project too
    if !out.is_empty() && path.is_file() {
        fn bound(g: &mut Guard, d: &Path) -> Option<String> {
            let b = g.read(&d.join("definition.pbir")).ok()?;
            serde_json::from_slice::<Value>(&b).ok()?["datasetReference"]["byPath"]["path"].as_str().map(String::from)
        }
        if let Some(want) = bound(g, &out[0]) {
            if let Ok(es) = g.list(&base) {
                let mut sib: Vec<_> = es.into_iter().filter(|e| e.is_dir && e.name.ends_with(".Report") && !out.iter().any(|o| o.file_name().is_some_and(|n| n.to_string_lossy() == e.name))).collect();
                sib.sort_by(|a, b| a.name.cmp(&b.name));
                for e in sib {
                    if bound(g, &e.path).as_deref() == Some(want.as_str()) {
                        out.push(e.path);
                    }
                }
            }
        }
    }
    if out.is_empty() {
        if let Ok(es) = g.list(&base) {
            out.extend(es.into_iter().filter(|e| e.is_dir && e.name.ends_with(".Report")).map(|e| e.path));
        }
        if out.is_empty() && base.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".Report")) {
            out.push(base);
        }
    }
    out
}

/// First report of a project path (or `None` without a report), the other reports (`{folder, report}`, kept for
/// re-export as they are) and diagnostics.
pub fn import_project_report(path: &Path, root: &Path, diags: &mut Vec<Diag>, model: Option<&SemanticModel>) -> Res<Option<(Value, Vec<Value>)>> {
    let mut g = Guard::new(root);
    let dirs = report_dirs(path, root, &mut g);
    let Some(first) = dirs.first() else {
        diags.push(Diag::info("OBC200", "the project has no PBIR report"));
        return Ok(None);
    };
    if !first.join("definition").is_dir() {
        diags.push(Diag::warning("OBC214", format!("{}: not a PBIR report (no definition folder; legacy report.json is not supported)", first.display())));
        return Ok(None);
    }
    let main = import_report_dir(first, &mut g, diags, model)?;
    let mut extra = Vec::new();
    for d in dirs.iter().skip(1) {
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !d.join("definition").is_dir() {
            diags.push(Diag::warning("OBC214", format!("{}: not a PBIR report (no definition folder); not imported", d.display())));
            continue;
        }
        let mut sub = Vec::new();
        let rep = import_report_dir(d, &mut g, &mut sub, model)?;
        diags.extend(sub.into_iter().map(|x| Diag { origin: x.origin.or_else(|| Some(json!({ "path": name.clone() }))), ..x }));
        extra.push(json!({ "folder": name.strip_suffix(".Report").unwrap_or(&name), "report": rep }));
    }
    if !extra.is_empty() {
        diags.push(Diag::info("OBC213", format!("{} reports found: {} is the one Binam Data edits; the other {} are kept in project.reports_extra and written again unchanged on export (not editable)", dirs.len(), first.display(), extra.len())));
    }
    Ok(Some((main, extra)))
}

// ---------------------------------------------------------------- export

fn safe_id(s: &str, fallback: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    if t.is_empty() { fallback.to_string() } else { t }
}

fn page_name(page: &Value, index: usize) -> String {
    safe_id(page["pbi"]["name"].as_str().or(page["id"].as_str()).unwrap_or(""), &format!("page{index}"))
}

fn visual_name(visual: &Value, index: usize) -> String {
    safe_id(visual["pbi"]["name"].as_str().or(visual["id"].as_str()).unwrap_or(""), &format!("visual{index}"))
}

fn local_element(v: &Value) -> bool {
    v["pbi"]["visualType"].as_str().is_none()
        && (v["type"] == "shape" || (v["type"] == "image"
            && !v["src"].as_str().is_some_and(|u| u.starts_with("data:image/"))))
}

fn field_json(table: &str, prop: &str, measure: bool) -> Value {
    let k = if measure { "Measure" } else { "Column" };
    json!({ k: { "Expression": { "SourceRef": { "Entity": table } }, "Property": prop } })
}

/// Format values with no verified PBIR form are reported, never invented.
fn fmt_skipped(name: &str, skipped: Vec<String>, diags: &mut Vec<Diag>) {
    if !skipped.is_empty() {
        diags.push(Diag::info("OBC306", format!("visual {name}: format value(s) {} have no verified PBIR form; not exported", skipped.join(", "))));
    }
}

/// Measure -> home table (Binam Data measures are global by name).
/// Opciones de exportacion de los visuales: `flatten` = niveles de jerarquia como columnas (el DataModel de un .pbix no lleva jerarquias),
/// `res` = `report.pbi.resources` (imagenes, base64) e `images` = imagenes nuevas a escribir en RegisteredResources.
struct Ctx<'a> {
    flatten: bool,
    res: &'a Value,
    images: &'a mut Vec<(String, Vec<u8>)>,
}

/// Imagen de un visual `image` editada en Binam Data (`src` data URI distinto del recurso guardado) o creada en Binam Data: se escribe como
/// recurso y el visual la referencia con `objects.general.imageUrl` (ResourcePackageItem), como la guarda Desktop.
fn write_image_src(v: &Value, objects: &mut Value, ctx: &mut Ctx) {
    let Some((mime, data)) = v["src"].as_str().and_then(|u| u.strip_prefix("data:image/")).and_then(|u| u.split_once(";base64,")) else { return };
    let Some(bytes) = crate::pagefmt::b64_decode(data) else { return };
    let cur = objects["general"].as_array().and_then(|a| a.iter().find_map(|g| g["properties"]["imageUrl"]["expr"]["ResourcePackageItem"]["ItemName"].as_str())).map(String::from);
    if let Some(name) = &cur {
        // sin cambios: el recurso original se reescribe tal cual desde `pbi.resources`
        if ctx.res[name.as_str()].as_str().and_then(crate::pagefmt::b64_decode).as_deref() == Some(bytes.as_slice()) {
            return;
        }
    }
    let item = format!("image{}.{}", crate::pagefmt::fnv(&bytes) % 10_000_000_000_000_000, crate::pagefmt::ext_of_mime(mime));
    let url = json!({ "expr": { "ResourcePackageItem": { "PackageName": "RegisteredResources", "PackageType": 1, "ItemName": item } } });
    if !objects.is_object() {
        *objects = json!({});
    }
    let list = objects["general"].as_array().cloned().unwrap_or_default();
    let mut list = if list.is_empty() { vec![json!({ "properties": {} })] } else { list };
    let at = list.iter().position(|g| g["properties"].is_object()).unwrap_or(0);
    if !list[at]["properties"].is_object() {
        list[at]["properties"] = json!({});
    }
    list[at]["properties"]["imageUrl"] = url;
    objects["general"] = Value::Array(list);
    ctx.images.push((item, bytes));
}

fn visual_file(v: &Value, home: &dyn Fn(&str) -> String, page_w: f64, idx: usize, diags: &mut Vec<Diag>, ctx: &mut Ctx) -> Option<(String, Value)> {
    let pbi = &v["pbi"];
    let name = visual_name(v, idx);
    let num = |k: &str| v[k].as_f64().unwrap_or(0.0);
    let z = pbi["z"].as_f64().unwrap_or(idx as f64 * 1000.0);
    let script_t = is_script_type(v["type"].as_str().unwrap_or(""));
    let (mut pw, mut ph) = (num("w") * PX_X, num("h") * PX_Y);
    if script_t && v["w"].as_f64().is_none_or(|x| x <= 0.0) {
        pw = SCRIPT_SIZE;
    }
    if script_t && v["h"].as_f64().is_none_or(|x| x <= 0.0) {
        ph = SCRIPT_SIZE;
    }
    let go = |i: usize| pbi["groupOffset"][i].as_f64().unwrap_or(0.0);
    let mut position = json!({ "x": jn(num("x") * PX_X - go(0)), "y": jn(num("y") * PX_Y - go(1)), "z": jn(z), "height": jn(ph), "width": jn(pw) });
    if let Some(t) = pbi["tabOrder"].as_i64() {
        position["tabOrder"] = json!(t);
    }
    let _ = page_w;
    let mut doc = json!({
        "$schema": "https://developer.microsoft.com/json-schemas/fabric/item/report/definition/visualContainer/2.4.0/schema.json",
        "name": name,
        "position": position,
    });
    let otype = v["type"].as_str().unwrap_or("");
    if let Some(guid) = otype.strip_prefix("custom:").filter(|guid| custom_guid(guid)) {
        if let Some(saved) = pbi["customContainer"].as_object() {
            let position = doc["position"].clone();
            doc = Value::Object(saved.clone());
            doc["position"] = position;
            doc["name"] = json!(name);
        }
        if !doc["visual"].is_object() {
            doc["visual"] = json!({});
        }
        doc["visual"]["visualType"] = json!(guid);
        for (well, fields) in v["fields"].as_object().into_iter().flatten() {
            let Some(role) = well.strip_prefix("cv_").filter(|s| custom_guid(s)) else { continue; };
            let projections: Vec<_> = fields.as_array().into_iter().flatten().take(16).filter_map(|entry| {
                let column = entry["column"].as_str();
                let table = entry["table"].as_str();
                let (field, reference, native) = match entry["type"].as_str() {
                    Some("measure") => {
                        let name = entry["name"].as_str()?;
                        let table = home(name);
                        (field_json(&table, name, true), format!("{table}.{name}"), name)
                    }
                    Some("agg") => {
                        let (t, c) = (table?, column?);
                        let code = agg_code_of(entry["agg"].as_str()?)?;
                        let f = pbi_model::AggregationFunction::from_code(code).query_ref_name().unwrap_or("Sum");
                        (json!({ "Aggregation": { "Expression": field_json(t, c, false), "Function": code } }), format!("{f}({t}.{c})"), c)
                    }
                    _ => {
                        let (t, c) = (table?, column?);
                        (field_json(t, c, false), format!("{t}.{c}"), c)
                    }
                };
                Some(json!({ "field": field, "queryRef": reference, "nativeQueryRef": native }))
            }).collect();
            if projections.is_empty() {
                if let Some(query) = doc["visual"]["query"]["queryState"].as_object_mut() { query.remove(role); }
            } else {
                doc["visual"]["query"]["queryState"][role]["projections"] = json!(projections);
            }
        }
        for (object, props) in v["customObjects"].as_object().into_iter().flatten() {
            if !custom_guid(object) { continue; }
            for (key, value) in props.as_object().into_iter().flatten() {
                if !custom_guid(key) { continue; }
                let literal = |v: &Value| filters::lit_out(v).map(|value| json!({ "expr": { "Literal": { "Value": value } } }));
                let expression = if let Some(color) = value["solid"]["color"].as_str() {
                    literal(&json!(color)).map(|color| json!({ "solid": { "color": color } }))
                } else { literal(value) };
                let Some(expression) = expression else { continue; };
                let rows = &mut doc["visual"]["objects"][object];
                if !rows.is_array() { *rows = json!([]); }
                let rows = rows.as_array_mut().unwrap();
                let index = rows.iter().position(|r| r["selector"].is_null()).unwrap_or(rows.len());
                if index == rows.len() { rows.push(json!({ "properties": {} })); }
                rows[index]["properties"][key] = expression;
            }
        }
        return Some((name, doc));
    }
    let mut visual = Map::new();
    if otype == "textbox" {
        visual.insert("visualType".into(), json!("textbox"));
        let objects = if pbi["objects"].is_object() {
            pbi["objects"].clone()
        } else {
            let text = v["html"].as_str().unwrap_or("").replace("</p>", "\n").replace("<p>", "");
            let paras: Vec<Value> = text.lines().map(|l| json!({ "textRuns": [{ "value": l.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&") }] })).collect();
            json!({ "general": [{ "properties": { "paragraphs": paras } }] })
        };
        visual.insert("objects".into(), objects);
        let mut container = if pbi["container"].is_object() { pbi["container"].clone() } else { json!({}) };
        let imported_defaults = pbi["visualType"] == "textbox"
            && pbi["container"].is_null()
            && v["format"] == json!({ "title": { "show": false }, "background": { "show": false }, "border": { "show": false } });
        if !imported_defaults {
            fmt_skipped(&name, export_format(&v["format"], &mut container), diags);
        }
        if container.as_object().is_some_and(|o| !o.is_empty()) {
            visual.insert("visualContainerObjects".into(), container);
        }
    } else {
        let (vt, roles): (String, &[Role]) = if pbi["visualType"].as_str() == Some("cardVisual") && (otype == "card" || otype == "multicard") {
            ("cardVisual".into(), CARD_VISUAL)
        } else if otype == "pyvis" && pbi["visualType"].as_str() == Some("scriptVisual") && script_of(&pbi["objects"]).and_then(|x| x.1).as_deref() == Some("Python") {
            ("scriptVisual".into(), spec_for_binam("rvis").map_or(&[][..], |s| s.2))
        } else if otype == "navigator" && v["nav"]["kind"] == "bookmarks" {
            ("bookmarkNavigator".into(), &[])
        } else if local_element(v) {
            diags.push(Diag::warning("OBC312", format!("El objeto «{name}» se conserva para Binam Data en una anotación del modelo y queda fuera del informe compatible.")));
            return None;
        } else if let Some(s) = spec_for_binam(otype) {
            // el `visualType` de Desktop que se abrió como este tipo (p. ej. `barChart` -> stackbar) se conserva
            let own = pbi["visualType"].as_str().filter(|o| ALIASES.iter().any(|a| a.0 == *o && a.1 == otype));
            let vt = if otype == "slicer" && pbi["visualType"] == "listSlicerVisual" { "listSlicer" } else { own.unwrap_or(s.0) };
            (vt.to_string(), s.2)
        } else {
            diags.push(Diag::warning("OBC301", format!("visual {name}: Binam Data type {otype} has no PBIR equivalent; not exported")));
            return None;
        };
        let mut qs = Map::new();
        let mut calcs_done = false;
        for r in roles {
            let mut projs = Vec::new();
            for (well, measure) in [(r.1, false), (r.2, true)] {
                if well.is_empty() || (measure && r.1 == r.2) {
                    continue;
                }
                // visuales de script: la web junta `groups` en `values` (charts.js `items`); el informe puede traer ambos
                let legacy = if script_t && !measure { v["fields"]["groups"].as_array() } else { None };
                for it in legacy.into_iter().flatten().chain(v["fields"][well].as_array().into_iter().flatten()) {
                    let (table, prop, is_m) = if it["type"] == "measure" {
                        let n = it["name"].as_str().unwrap_or("");
                        (home(n), n.to_string(), true)
                    } else if it["type"] == "agg" && it["table"].is_string() && it["column"].is_string() {
                        let (t, c) = (it["table"].as_str().unwrap_or(""), it["column"].as_str().unwrap_or(""));
                        let code = it["pbi"]["fn"].as_i64().or_else(|| agg_code_of(it["agg"].as_str().unwrap_or("")));
                        let Some(code) = code else {
                            diags.push(Diag::warning("OBC302", format!("visual {name}: field item {it} cannot be exported; dropped")));
                            continue;
                        };
                        let qref = it["pbi"]["queryRef"].as_str().map(String::from).unwrap_or_else(|| format!("{}({t}.{c})", pbi_model::AggregationFunction::from_code(code).query_ref_name().unwrap_or("Sum")));
                        let native = it["pbi"]["nativeQueryRef"].as_str().map(String::from).unwrap_or_else(|| {
                            use pbi_model::AggregationFunction::*;
                            let label = match pbi_model::AggregationFunction::from_code(code) {
                                Sum => "Suma", Avg => "Promedio", DistinctCount => "Recuento distinto",
                                Min => "Mínimo", Max => "Máximo", CountNonNull => "Recuento",
                                Median => "Mediana", StdDev => "Desv. estándar", Var => "Varianza",
                                Unknown(_) => return c.to_string(),
                            };
                            if it["pbi"].is_object() { c.to_string() } else { format!("{label} de {c}") }
                        });
                        let mut pj = json!({ "field": { "Aggregation": { "Expression": field_json(t, c, false), "Function": code } }, "queryRef": qref, "nativeQueryRef": native });
                        if let Some(a) = it["alias"].as_str().filter(|a| !a.is_empty()) {
                            pj["displayName"] = json!(a);
                        }
                        projs.push(pj);
                        continue;
                    } else if it["table"].is_string() && it["column"].is_string() && it["type"].is_null() {
                        // un nivel de jerarquía guarda su proyección PBIR original en `pbi.proj`
                        // (la expresión HierarchyLevel no se reconstruye desde el chip)
                        if ctx.flatten && it["pbi"]["proj"].is_object() {
                            // el .pbix no lleva jerarquias en su DataModel: el nivel se escribe como la columna que lo alimenta
                            let (t, c) = (it["table"].as_str().unwrap_or(""), it["column"].as_str().unwrap_or(""));
                            let mut pj = json!({ "field": field_json(t, c, false), "queryRef": format!("{t}.{c}"), "nativeQueryRef": c });
                            if let Some(a) = it["alias"].as_str().filter(|a| !a.is_empty()) {
                                pj["displayName"] = json!(a);
                            }
                            if let Some(a) = it["pbi"]["proj"]["active"].as_bool() {
                                pj["active"] = json!(a);
                            }
                            projs.push(pj);
                            continue;
                        }
                        if let Some(mut pr) = it["pbi"]["proj"].as_object().cloned() {
                            if let Some(a) = it["alias"].as_str().filter(|a| !a.is_empty()) {
                                pr.insert("displayName".into(), json!(a));
                            }
                            projs.push(Value::Object(pr));
                            continue;
                        }
                        (it["table"].as_str().unwrap_or("").to_string(), it["column"].as_str().unwrap_or("").to_string(), false)
                    } else {
                        diags.push(Diag::warning("OBC302", format!("visual {name}: field item {it} cannot be exported; dropped")));
                        continue;
                    };
                    let mut pj = json!({ "field": field_json(&table, &prop, is_m), "queryRef": format!("{table}.{prop}"), "nativeQueryRef": prop });
                    if let Some(a) = gantt_date_agg(otype, well).filter(|_| !is_m) {
                        pj["field"] = json!({ "Aggregation": { "Expression": field_json(&table, &prop, false), "Function": a.code() } });
                        let fname = if well == "startDate" { "Min" } else { "Max" };
                        pj["queryRef"] = json!(format!("{fname}({table}.{prop})"));
                    }
                    if let Some(a) = it["alias"].as_str().filter(|a| !a.is_empty()) {
                        pj["displayName"] = json!(a);
                    }
                    if let Some(a) = it["pbi"]["active"].as_bool() {
                        pj["active"] = json!(a);
                    }
                    projs.push(pj);
                }
            }
            // visual calculations and sparklines sit in the first role that holds measures (measured in Desktop 2.159, notes/25)
            if r.2 == "values" && !calcs_done {
                calcs_done = true;
                let hide: Vec<&str> = v["vcalcHide"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                for (k, c) in v["vcalcs"].as_array().into_iter().flatten().enumerate() {
                    let (label, expr) = (c["label"].as_str().unwrap_or("Cálculo"), c["expr"].as_str().unwrap_or(""));
                    let mut pj = json!({ "field": { "NativeVisualCalculation": { "Language": "dax", "Expression": expr, "Name": label } }, "queryRef": if k == 0 { "select".to_string() } else { format!("select{k}") }, "nativeQueryRef": label });
                    if hide.iter().any(|h| h.eq_ignore_ascii_case(label)) {
                        pj["hidden"] = json!(true);
                    }
                    projs.push(pj);
                }
                for sp in v["sparks"].as_array().into_iter().flatten() {
                    let (m, t, c) = (sp["y"]["name"].as_str().unwrap_or(""), sp["x"]["table"].as_str().unwrap_or(""), sp["x"]["column"].as_str().unwrap_or(""));
                    let home_t = home(m);
                    projs.push(json!({
                        "field": { "SparklineData": {
                            "Measure": { "Measure": { "Expression": { "SourceRef": { "Entity": home_t } }, "Property": m } },
                            "Groupings": [{ "Column": { "Expression": { "SourceRef": { "Entity": t } }, "Property": c } }],
                            // esquema PBIR: solo "Sparkline" o "Point"
                            "ApplyCalculationGroupTo": if sp["apply"].as_str().unwrap_or("Sparkline") == "Sparkline" { "Sparkline" } else { "Point" },
                        } },
                        "queryRef": format!("SparklineData({home_t}.{m}_[{t}.{c}])"),
                        "nativeQueryRef": format!("{m} por {c}"),
                    }));
                }
            }
            // fields Binam Data could not take (aggregations, hierarchy levels...) go back exactly as they were
            for d in pbi["droppedProj"].as_array().into_iter().flatten() {
                if d["role"].as_str().and_then(|role| canonical_role(otype, role)) == Some(r.0) {
                    projs.push(d["proj"].clone());
                }
            }
            if matches!((vt.as_str(), r.0), ("azureMap", "Category") | ("listSlicer", "Values")) {
                for proj in &mut projs {
                    if let Some(obj) = proj.as_object_mut() {
                        obj.entry("active").or_insert(json!(true));
                    }
                }
            }
            if !projs.is_empty() {
                qs.insert(r.0.to_string(), json!({ "projections": projs }));
            }
        }
        for (well, fields) in v["fields"].as_object().into_iter().flatten() {
            if fields.as_array().is_some_and(|a| !a.is_empty()) && !(script_t && well == "groups") && !roles.iter().any(|r| r.1 == well || r.2 == well) {
                diags.push(Diag::warning("OBC307", format!("visual {name} ({otype}): los campos de «{well}» no se pueden representar en este formato y no se guardan")));
            }
        }
        // roles Binam Data has no well for keep their fields as they were
        for d in pbi["droppedProj"].as_array().into_iter().flatten() {
            let Some(role) = d["role"].as_str().and_then(|role| canonical_role(otype, role)).filter(|r| !roles.iter().any(|x| x.0 == *r)) else { continue };
            let slot = qs.entry(role.to_string()).or_insert_with(|| json!({ "projections": [] }));
            if let Some(a) = slot["projections"].as_array_mut() {
                a.push(d["proj"].clone());
            }
        }
        unique_native_refs(&mut qs);
        visual.insert("visualType".into(), json!(vt));
        let qs_empty = qs.is_empty();
        // un circular o treemap nuevo se dibuja por valor: sin este orden, Desktop pasa al de la categoría (notes/68 R155)
        let sorted = matches!(otype, "pie" | "donut" | "treemap")
            || (v["fields"]["series"].as_array().is_none_or(|a| a.is_empty()) && (matches!(otype, "bar" | "stackbar" | "pctbar" | "funnel") || v["textSort"] == true));
        let by_value = (pbi["visualType"].is_null() && sorted)
            .then(|| roles.iter().find(|r| r.2 == "values").and_then(|r| qs.get(r.0)))
            .flatten()
            .map(|role| role["projections"][0]["field"].clone())
            .filter(|f| !f.is_null());
        let mut query = json!({ "queryState": qs });
        if let Some(field) = by_value {
            query["sortDefinition"] = json!({ "sort": [{ "field": field, "direction": "Descending" }], "isDefaultSort": true });
        }
        for (k, x) in pbi["qextra"].as_object().into_iter().flatten() {
            query[k.as_str()] = x.clone();
        }
        if let Some(sort) = crate::fidelity::sort_definition(v, home) {
            query["sortDefinition"] = sort;
        }
        if !(qs_empty && is_fieldless_type(otype)) {
            visual.insert("query".into(), query);
        }
        let mut objects = if pbi["objects"].is_object() { pbi["objects"].clone() } else { json!({}) };
        let format_type = if vt == "cardVisual" { "cardVisual" } else { otype };
        fmt_skipped(&name, export_objects(&v["format"], format_type, &mut objects), diags);
        crate::fidelity::export(v, &name, home, &|section, key| filters::has_row(format_type, section, key), &mut objects, diags);
        if script_t {
            if let Some(text) = v["script"].as_str() {
                let provider = if otype == "pyvis" { "Python" } else { "R" };
                let lit = |t: &str| json!({ "expr": { "Literal": { "Value": t } } });
                let mut sc = objects["script"].as_array().and_then(|a| a.first().cloned()).unwrap_or_else(|| json!({ "properties": {} }));
                if !sc["properties"].is_object() {
                    sc["properties"] = json!({});
                }
                // el literal solo se reescribe si el texto cambió: así se conserva la grafía original
                let same = script_of(&objects).is_some_and(|(t, _)| t == text.replace("\r\n", "\n"));
                if !same {
                    sc["properties"]["source"] = lit(&script_quote(text));
                }
                sc["properties"]["provider"] = lit(&script_quote(provider));
                let mut list: Vec<Value> = objects["script"].as_array().map(|a| a.iter().skip(1).cloned().collect()).unwrap_or_default();
                list.insert(0, sc);
                objects["script"] = Value::Array(list);
            }
        }
        if otype == "image" {
            write_image_src(v, &mut objects, ctx);
        }
        if otype == "slicer" {
            let style = v["format"]["slicer"]["style"].as_str();
            // «Mosaicos» es la segmentación de botones; las demás van en `data.mode`
            if style == Some("tiles") && (pbi["visualType"].is_null() || pbi["visualType"] == "slicer") {
                visual.insert("visualType".into(), json!("advancedSlicerVisual"));
            } else {
                crate::pagefmt::export_slicer_style(style, &mut objects, &name, diags);
            }
        }
        if otype == "navigator" && v["nav"]["orient"].is_string() {
            let orientation = if v["nav"]["orient"] == "v" { "1D" } else { "2D" };
            if !objects["layout"][0]["properties"].is_object() {
                objects["layout"] = json!([{ "properties": {} }]);
            }
            objects["layout"][0]["properties"]["orientation"] = json!({ "expr": { "Literal": { "Value": orientation } } });
        }
        if pbi["objects"].is_object() || objects.as_object().is_some_and(|o| !o.is_empty()) {
            visual.insert("objects".into(), objects);
        }
        let mut container = if pbi["container"].is_object() { pbi["container"].clone() } else { json!({}) };
        fmt_skipped(&name, export_format(&v["format"], &mut container), diags);
        export_visual_link(&v["action"], &mut container);
        if container.as_object().is_some_and(|o| !o.is_empty()) {
            visual.insert("visualContainerObjects".into(), container);
        }
    }
    if pbi["vextra"].is_object() {
        for (k, x) in pbi["vextra"].as_object().into_iter().flatten() {
            visual.insert(k.clone(), x.clone());
        }
    } else if otype != "textbox" && !script_t {
        visual.insert("drillFilterOtherVisuals".into(), json!(true));
    }
    // `syncGroup` como lo guarda Desktop; si se quitó en Binam Data no debe volver
    if let Some(group) = v["syncGroup"].as_str().filter(|g| !g.is_empty()) {
        if visual.get("syncGroup").is_none_or(|s| s["groupName"] != group) {
            visual.insert("syncGroup".into(), json!({ "groupName": group, "fieldChanges": true, "filterChanges": true }));
        }
    } else if v.get("syncGroup").is_some() {
        visual.remove("syncGroup");
    }
    // measured: Desktop writes visuals with calculations/sparklines under the 2.15.0 container schema
    if script_t || v["vcalcs"].as_array().is_some_and(|a| !a.is_empty()) || v["sparks"].as_array().is_some_and(|a| !a.is_empty()) {
        doc["$schema"] = json!("https://developer.microsoft.com/json-schemas/fabric/item/report/definition/visualContainer/2.15.0/schema.json");
    }
    doc["visual"] = Value::Object(visual);
    for (k, x) in pbi["vtop"].as_object().into_iter().flatten() {
        doc[k.as_str()] = x.clone();
    }
    if v["hidden"] == true {
        doc["isHidden"] = json!(true);
    }
    let mut cfg = export_filters(&v["filters"], pbi, &format!("visual {name}"), diags);
    if script_t && pbi.is_null() {
        cfg = Some(script_filters(cfg, &doc["visual"]["query"]["queryState"]["Values"]["projections"]));
    }
    if let Some(cfg) = cfg {
        doc["filterConfig"] = cfg;
    }
    Some((name, doc))
}

/// Visual de script nuevo: un filtro `Advanced` por cada columna de Valores (como lo guarda Desktop, notes/47); no repite los que ya hay.
fn script_filters(cfg: Option<Value>, projections: &Value) -> Value {
    let mut cfg = cfg.unwrap_or_else(|| json!({}));
    let mut list = cfg["filters"].as_array().cloned().unwrap_or_default();
    for p in projections.as_array().into_iter().flatten() {
        let field = &p["field"];
        if field.get("Column").is_none() || list.iter().any(|f| f["field"] == *field) {
            continue;
        }
        let (t, c) = (field["Column"]["Expression"]["SourceRef"]["Entity"].as_str().unwrap_or(""), field["Column"]["Property"].as_str().unwrap_or(""));
        list.push(json!({ "name": filters::hex_id(&format!("{t}.{c}.script")), "field": field, "type": "Advanced" }));
    }
    cfg["filters"] = Value::Array(list);
    cfg
}

/// `visualInteractions[].type` <-> Binam Data `interactions.to[target]` (all three occur in the fixtures).
const INTER: &[(&str, &str)] = &[("DataFilter", "filter"), ("HighlightFilter", "highlight"), ("NoFilter", "none")];

/// Interactions between visuals of a page (`visualInteractions`) into each source visual's `interactions.to`.
/// The raw list stays in the page's `extra` so entries that cannot be mapped (unknown type, visuals not imported) go back as they were.
fn import_interactions(raw_pg: Option<&Value>, visuals: &mut [Value]) {
    let Some(list) = raw_pg.and_then(|r| r["visualInteractions"].as_array()) else { return };
    for e in list {
        let (Some(s), Some(t), Some(ty)) = (e["source"].as_str(), e["target"].as_str(), e["type"].as_str()) else { continue };
        let Some(mode) = INTER.iter().find(|i| i.0 == ty).map(|i| i.1) else { continue };
        if s == t || !visuals.iter().any(|v| v["id"].as_str() == Some(t)) {
            continue;
        }
        if let Some(src) = visuals.iter_mut().find(|v| v["id"].as_str() == Some(s)) {
            src["interactions"]["to"][t] = json!(mode);
        }
    }
}

/// The page's `visualInteractions` after export: raw entries kept as they were while Binam Data still says the same, retyped when the
/// mode changed, dropped when Binam Data went back to the default; new pairs appended. `None` = nothing to write.
fn export_interactions(raw: Option<&Value>, visuals: &[Value], ids: &[(String, String)]) -> Option<Value> {
    let name_of = |id: &str| ids.iter().find(|i| i.0 == id).map(|i| i.1.as_str());
    let mut cur: Vec<(String, String, &'static str)> = Vec::new();
    for v in visuals {
        let Some(s) = v["id"].as_str().and_then(name_of) else { continue };
        for (t, m) in v["interactions"]["to"].as_object().into_iter().flatten() {
            let (Some(t), Some(ty)) = (name_of(t), INTER.iter().find(|i| m.as_str() == Some(i.1)).map(|i| i.0)) else { continue };
            if t != s {
                cur.push((s.to_string(), t.to_string(), ty));
            }
        }
    }
    let mut used = vec![false; cur.len()];
    let mut out: Vec<Value> = Vec::new();
    for e in raw.and_then(Value::as_array).into_iter().flatten() {
        let (s, t, ty) = (e["source"].as_str().unwrap_or(""), e["target"].as_str().unwrap_or(""), e["type"].as_str().unwrap_or(""));
        let mappable = INTER.iter().any(|i| i.0 == ty) && name_of_exported(ids, s) && name_of_exported(ids, t);
        if !mappable {
            out.push(e.clone());
            continue;
        }
        match cur.iter().position(|c| c.0 == s && c.1 == t) {
            Some(i) if !used[i] => {
                used[i] = true;
                let mut e = e.clone();
                if cur[i].2 != ty {
                    e["type"] = json!(cur[i].2);
                }
                out.push(e);
            }
            _ => {}
        }
    }
    for (i, c) in cur.iter().enumerate() {
        if !used[i] && !out.iter().any(|e| e["source"] == c.0.as_str() && e["target"] == c.1.as_str()) {
            out.push(json!({ "source": c.0, "target": c.1, "type": c.2 }));
        }
    }
    if out.is_empty() && raw.is_none() { None } else { Some(Value::Array(out)) }
}
fn name_of_exported(ids: &[(String, String)], name: &str) -> bool {
    ids.iter().any(|i| i.1 == name)
}

// ---------------------------------------------------------------- bookmarks and theme

const BM_SCHEMA: &str = "https://developer.microsoft.com/json-schemas/fabric/item/report/definition/bookmark/1.4.0/schema.json";
const BM_META_SCHEMA: &str = "https://developer.microsoft.com/json-schemas/fabric/item/report/definition/bookmarksMetadata/1.0.0/schema.json";

/// Slicer selection of a bookmark's `singleVisual.objects`: `Some(values)` = `merge general.filter In(values)`,
/// `Some([])` = `remove general.filter` (no selection); `None` = anything else.
fn bookmark_selection(sv: &Value) -> Option<Vec<Value>> {
    let o = sv.get("objects")?.as_object()?;
    if o.len() != 1 {
        return None;
    }
    if let Some(rm) = o.get("remove") {
        let a = rm.as_array()?;
        let one = a.len() == 1 && a[0]["object"] == "general" && a[0]["property"] == "filter" && a[0]["selector"].as_object().is_some_and(Map::is_empty);
        return one.then(Vec::new);
    }
    let g = o.get("merge")?.get("general")?.as_array()?;
    if g.len() != 1 || g[0].as_object()?.len() != 1 {
        return None;
    }
    let props = g[0].get("properties")?.as_object()?;
    if props.len() != 1 {
        return None;
    }
    filters::in_values(props.get("filter")?.get("filter")?)
}

/// PBIR bookmarks (`definition/bookmarks`) -> Binam Data bookmarks `{id, name, state, pbi}` plus the raw `bookmarks.json`.
/// Binam Data's state is the page and the slicer selections; the original file goes back unchanged while that state is untouched.
fn import_bookmarks(files: &MemoryFileSource, diags: &mut Vec<Diag>) -> (Vec<Value>, Option<Value>) {
    let meta = files.files.get("definition/bookmarks/bookmarks.json").and_then(|b| serde_json::from_slice::<Value>(b).ok());
    let mut names: Vec<String> = Vec::new();
    let mut groups: std::collections::HashMap<String, String> = Default::default();
    let push_name = |n: &str, names: &mut Vec<String>| {
        if !names.iter().any(|x| x == n) {
            names.push(n.to_string());
        }
    };
    for it in meta.as_ref().and_then(|m| m["items"].as_array()).into_iter().flatten() {
        if let Some(n) = it["name"].as_str().filter(|_| !it["children"].is_array()) {
            push_name(n, &mut names);
        }
        for c in it["children"].as_array().into_iter().flatten() {
            // measured: children are plain bookmark names
            if let Some(n) = c.as_str().or_else(|| c["name"].as_str()) {
                push_name(n, &mut names);
                if let Some(g) = it["displayName"].as_str() {
                    groups.insert(n.to_string(), g.to_string());
                }
            }
        }
    }
    let mut rest: Vec<&String> = files.files.keys().filter(|k| k.starts_with("definition/bookmarks/") && k.ends_with(".bookmark.json")).collect();
    rest.sort();
    for k in rest {
        let n = k.trim_start_matches("definition/bookmarks/").trim_end_matches(".bookmark.json");
        push_name(n, &mut names);
    }
    let mut out = Vec::new();
    for n in names {
        let path = format!("definition/bookmarks/{n}.bookmark.json");
        let Some(raw) = files.files.get(&path).and_then(|b| serde_json::from_slice::<Value>(b).ok()) else { continue };
        let at = format!("bookmarks/{n}");
        let ex = &raw["explorationState"];
        let sections = ex["sections"].as_object();
        let active = ex["activeSection"].as_str().map(String::from).or_else(|| sections.and_then(|s| s.keys().next().cloned())).unwrap_or_default();
        let mut slicers = Map::new();
        let mut other: Vec<&str> = Vec::new();
        if raw["options"].as_object().is_some_and(|o| o.keys().any(|k| !["applyOnlyToTargetVisuals", "targetVisualNames", "suppressData", "suppressDisplay", "suppressActiveSection", "preserveNewVisualVisibility"].contains(&k.as_str()))) {
            other.push("other options");
        }
        if ex.as_object().is_some_and(|o| o.keys().any(|k| !["version", "activeSection", "sections"].contains(&k.as_str()))) {
            other.push("exploration settings");
        }
        if sections.is_some_and(|s| s.len() > 1 || s.keys().any(|k| *k != active)) {
            other.push("other pages");
        }
        for (vid, c) in ex["sections"][active.as_str()]["visualContainers"].as_object().into_iter().flatten() {
            let sv = &c["singleVisual"];
            let tidy = c.as_object().is_some_and(|o| o.len() == 1) && sv.as_object().is_some_and(|o| o.keys().all(|k| k == "visualType" || k == "objects"));
            match bookmark_selection(sv).filter(|_| tidy && sv["visualType"] == "slicer") {
                Some(vals) => {
                    slicers.insert(vid.clone(), json!({ "selected": vals, "range": null }));
                }
                None => {
                    if !other.contains(&"visual state") {
                        other.push("visual state");
                    }
                }
            }
        }
        if ex["sections"][active.as_str()].as_object().is_some_and(|o| o.keys().any(|k| k != "visualContainers")) && !other.contains(&"visual state") {
            other.push("visual state");
        }
        if !other.is_empty() {
            diags.push(Diag::info("OBC216", format!("bookmark {}: {} kept for re-export but not applied (Binam Data applies the page and the slicer selections)", raw["displayName"].as_str().unwrap_or(&n), other.join(", "))).at(&at));
        }
        let state = json!({ "page": active, "cross": null, "slicers": slicers, "hidden": {}, "vf": {}, "pf": [], "rf": [] });
        let opts = crate::pagefmt::bookmark_opts(&raw["options"]);
        let mut item = json!({
            "id": n, "name": raw["displayName"].as_str().unwrap_or(&n), "state": state.clone(), "opts": opts,
            "pbi": { "raw": raw, "state0": state },
        });
        if let Some(g) = groups.get(&n) {
            item["group"] = json!(g);
        }
        out.push(item);
    }
    (out, meta)
}

/// Binam Data bookmark -> PBIR bookmark, from its page and slicer selections only (the shapes in the fixtures).
fn gen_bookmark(b: &Value, name: &str, report: &Value, diags: &mut Vec<Diag>) -> Value {
    let st = &b["state"];
    let page = st["page"].as_str().unwrap_or("");
    let mut containers = Map::new();
    let pg = report["pages"].as_array().into_iter().flatten().enumerate().find(|(_, p)| p["id"].as_str() == Some(page));
    let page = pg.map(|(pi, p)| page_name(p, pi))
        .unwrap_or_else(|| page.to_string());
    for (vi, v) in pg.into_iter().flat_map(|(_, p)| p["visuals"].as_array().into_iter().flatten().enumerate()) {
        if v["type"] != "slicer" {
            continue;
        }
        let vname = visual_name(v, vi);
        let (t, c) = (v["fields"]["groups"][0]["table"].as_str(), v["fields"]["groups"][0]["column"].as_str());
        let slicer = &st["slicers"][v["id"].as_str().unwrap_or("")];
        let sel = slicer["selected"].as_array().cloned().unwrap_or_default();
        if !slicer["range"].is_null() {
            diags.push(Diag::warning("OBC307", format!("Marcador «{}»: el intervalo de «{vname}» solo se recupera en Binam Data.", b["name"].as_str().unwrap_or(name))));
        }
        let objects = match (t, c, filters::in_body(t.unwrap_or(""), c.unwrap_or(""), &sel)) {
            (Some(_), Some(_), Some(body)) => json!({ "merge": { "general": [{ "properties": { "filter": { "filter": body } } }] } }),
            _ => {
                if !sel.is_empty() {
                    diags.push(Diag::warning("OBC307", format!("Marcador «{}»: la selección de «{vname}» solo se recupera en Binam Data.", b["name"].as_str().unwrap_or(name))));
                }
                json!({ "remove": [{ "object": "general", "property": "filter", "selector": {} }] })
            }
        };
        containers.insert(vname, json!({ "singleVisual": { "visualType": "slicer", "objects": objects } }));
    }
    let filled = |k: &str| st[k].as_array().is_some_and(|a| !a.is_empty()) || st[k].as_object().is_some_and(|o| !o.is_empty());
    if filled("vf") || filled("pf") || filled("rf") || filled("hidden") || !st["cross"].is_null() {
        diags.push(Diag::warning("OBC307", format!("Marcador «{}»: los filtros, la visibilidad y el resaltado cruzado capturados solo se recuperan en Binam Data.", b["name"].as_str().unwrap_or(name))));
    }
    let opts = if b["opts"].is_object() { b["opts"].clone() } else { json!({ "data": false, "display": true, "page": true, "scope": "selected" }) };
    json!({
        "$schema": BM_SCHEMA,
        "displayName": b["name"].as_str().unwrap_or(name),
        "name": name,
        "options": crate::pagefmt::bookmark_options(&opts),
        "explorationState": { "version": "1.3", "activeSection": page, "sections": { page: { "visualContainers": containers } } },
    })
}

fn bookmark_names(list: &[Value]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (i, b) in list.iter().enumerate() {
        let raw = &b["pbi"]["raw"];
        let mut name = safe_id(raw["name"].as_str().or(b["id"].as_str()).unwrap_or(""), &format!("bookmark{i}"));
        while names.contains(&name) {
            name.push('_');
        }
        names.push(name);
    }
    names
}

fn unchanged_bookmark(b: &Value) -> bool {
    let raw = &b["pbi"]["raw"];
    let opts_same = !b["opts"].is_object() || crate::pagefmt::bookmark_opts(&raw["options"]) == b["opts"];
    raw.is_object() && b["state"] == b["pbi"]["state0"] && opts_same
}

const LOCAL_REPORT_ANNOTATION: &str = "OpenBI_ReportState";

/// Conserva los elementos y el estado que el informe compatible no puede expresar.
pub(crate) fn save_local_report(model: &mut pbi_model::Model, report: &Value, file: impl Fn(&str) -> Option<Value>) {
    let pages = report["pages"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut elements = Map::new();
    let mut numbers = Map::new();
    for (pi, page) in pages.iter().enumerate() {
        let local: Vec<_> = page["visuals"].as_array().into_iter().flatten().enumerate()
            .filter(|(_, v)| local_element(v))
            .map(|(vi, v)| {
                let mut visual = v.clone();
                visual["id"] = json!(visual_name(v, vi));
                if matches!(visual["action"]["type"].as_str(), Some("page" | "drillthrough")) {
                    if let Some((i, target)) = pages.iter().enumerate().find(|(_, p)| p["id"].is_string() && p["id"] == visual["action"]["target"]) {
                        visual["action"]["target"] = json!(page_name(target, i));
                    }
                }
                json!({ "index": vi, "visual": visual })
            }).collect();
        if !local.is_empty() {
            elements.insert(page_name(page, pi), json!(local));
        }
        let page_numbers: Map<String, Value> = page["visuals"].as_array().into_iter().flatten().enumerate()
            .filter(|(_, v)| !local_element(v) && v["format"]["numbers"].as_object().is_some_and(|m| !m.is_empty()))
            .map(|(vi, v)| (visual_name(v, vi), json!({ "type": v["type"], "numbers": v["format"]["numbers"] })))
            .collect();
        if !page_numbers.is_empty() {
            numbers.insert(page_name(page, pi), Value::Object(page_numbers));
        }
    }
    let list = report["bookmarks"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut bookmarks = Map::new();
    for (b, name) in list.iter().zip(bookmark_names(list)) {
        if unchanged_bookmark(b) || !b["state"].is_object() {
            continue;
        }
        let Some(native) = file(&format!("definition/bookmarks/{name}.bookmark.json")) else { continue };
        let mut state = b["state"].clone();
        let Some((pi, page)) = pages.iter().enumerate().find(|(_, p)| p["id"].is_string() && p["id"] == state["page"]) else {
            continue;
        };
        let ids: Map<String, Value> = page["visuals"].as_array().into_iter().flatten().enumerate()
            .filter_map(|(i, v)| Some((v["id"].as_str()?.to_string(), json!(visual_name(v, i)))))
            .collect();
        let mapped = |id: &str| ids.get(id).and_then(Value::as_str).unwrap_or(id).to_string();
        state["page"] = json!(page_name(page, pi));
        for key in ["slicers", "hidden", "vf"] {
            // get_mut: indexar para escribir añadiría la clave como null
            if let Some(entries) = state.get_mut(key).and_then(Value::as_object_mut) {
                *entries = std::mem::take(entries).into_iter().map(|(id, v)| (mapped(&id), v)).collect();
            }
        }
        for id in state.get_mut("vis").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(s) = id.as_str() {
                *id = json!(mapped(s));
            }
        }
        if let Some(id) = state["cross"]["vid"].as_str() {
            state["cross"]["vid"] = json!(mapped(id));
        }
        bookmarks.insert(name, json!({ "state": state, "native": native["explorationState"], "options": native["options"] }));
    }
    if !elements.is_empty() || !bookmarks.is_empty() || !numbers.is_empty() {
        let value = json!({ "elements": elements, "bookmarks": bookmarks, "numbers": numbers }).to_string();
        model.annotations.push(pbi_model::Annotation { name: LOCAL_REPORT_ANNOTATION.into(), value });
    }
}

pub(crate) fn restore_local_report(model: &pbi_model::Model, report: &mut Value) {
    let Some(saved) = model.annotations.iter().find(|a| a.name == LOCAL_REPORT_ANNOTATION)
        .and_then(|a| serde_json::from_str::<Value>(&a.value).ok()) else { return };
    let Some(pages) = report["pages"].as_array_mut() else { return };
    let mut page_indices = Map::new();
    for (index, page) in pages.iter_mut().enumerate() {
        let Some(name) = page["id"].as_str() else { continue };
        let entries = &saved["elements"][name];
        page_indices.insert(name.to_string(), json!(index));
        let number_formats = &saved["numbers"][name];
        let Some(visuals) = page["visuals"].as_array_mut() else { continue };
        for visual in visuals.iter_mut() {
            let Some(id) = visual["id"].as_str() else { continue };
            let entry = &number_formats[id];
            if entry["type"] != visual["type"] {
                continue;
            }
            if let Some(props) = entry["numbers"].as_object() {
                for (key, value) in props {
                    if visual["format"]["numbers"].get(key).is_none() {
                        visual["format"]["numbers"][key] = value.clone();
                    }
                }
            }
        }
        for entry in entries.as_array().into_iter().flatten() {
            let visual = &entry["visual"];
            if local_element(visual) && visual["id"].is_string() && !visuals.iter().any(|v| v["id"] == visual["id"]) {
                let index = entry["index"].as_u64().and_then(|i| usize::try_from(i).ok()).unwrap_or(visuals.len());
                visuals.insert(index.min(visuals.len()), visual.clone());
            }
        }
    }
    for bookmark in report["bookmarks"].as_array_mut().into_iter().flatten() {
        let Some(id) = bookmark["id"].as_str() else { continue };
        let entry = &saved["bookmarks"][id];
        let state = &entry["state"];
        let raw = &bookmark["pbi"]["raw"];
        if !state.is_object() || state["page"] != bookmark["state"]["page"]
            || entry["native"] != raw["explorationState"] || entry["options"] != raw["options"] {
            continue;
        }
        let Some(index) = state["page"].as_str().and_then(|p| page_indices.get(p)) else { continue };
        let mut state = state.clone();
        if state["cross"].is_object() {
            state["cross"]["page"] = index.clone();
        }
        bookmark["state"] = state;
    }
}

/// `definition/bookmarks/*` files of a report.
fn write_bookmarks(report: &Value, out: &mut Vec<(String, Vec<u8>)>, diags: &mut Vec<Diag>) -> Vec<String> {
    let list = report["bookmarks"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let names = bookmark_names(list);
    for (b, name) in list.iter().zip(&names) {
        let raw = &b["pbi"]["raw"];
        let doc = if unchanged_bookmark(b) {
            let mut doc = raw.clone();
            doc["displayName"] = json!(b["name"].as_str().or(raw["displayName"].as_str()).unwrap_or(name));
            doc["name"] = json!(name);
            // Desktop rejects the whole report on this option (R171); older Binam Data exports carry it
            if let Some(o) = doc["options"].as_object_mut() {
                o.remove("preserveNewVisualVisibility");
            }
            doc
        } else {
            if raw.is_object() {
                diags.push(Diag::warning("OBC308", format!("Marcador «{}» editado en Binam Data: el informe compatible guarda la página y la selección de los segmentadores.", b["name"].as_str().unwrap_or(name))));
            }
            gen_bookmark(b, name, report, diags)
        };
        out.push((format!("definition/bookmarks/{name}.bookmark.json"), pretty(&doc)));
    }
    if names.is_empty() {
        return names;
    }
    let meta = &report["pbi"]["bookmarksMeta"];
    // groups: `items[] {name, displayName, children: [bookmark names]}` (measured); ungrouped bookmarks are `{name}`
    let gid = |g: &str| -> String {
        meta["items"].as_array().into_iter().flatten().find(|it| it["displayName"].as_str() == Some(g) && it["children"].is_array()).and_then(|it| it["name"].as_str().map(String::from)).unwrap_or_else(|| {
            let h = g.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, x| (h ^ u64::from(x)).wrapping_mul(0x100_0000_01b3));
            format!("{:016x}{:04x}", h, (h >> 7) & 0xffff)
        })
    };
    let mut items: Vec<Value> = Vec::new();
    for (i, b) in list.iter().enumerate() {
        match b["group"].as_str().filter(|g| !g.is_empty()) {
            None => items.push(json!({ "name": names[i] })),
            Some(g) => {
                if let Some(it) = items.iter_mut().find(|it| it["displayName"].as_str() == Some(g)) {
                    if let Some(a) = it["children"].as_array_mut() {
                        a.push(json!(names[i]));
                    }
                } else {
                    items.push(json!({ "name": gid(g), "displayName": g, "children": [names[i]] }));
                }
            }
        }
    }
    let mut m = if meta.is_object() { meta.clone() } else { json!({ "$schema": BM_META_SCHEMA }) };
    m["items"] = Value::Array(items);
    out.push(("definition/bookmarks/bookmarks.json".into(), pretty(&m)));
    names
}

/// Nombre de imagen de RegisteredResources (los de Desktop llevan `@`, p. ej. `icon_card_2@4x963.png`): sin separadores, sin punto inicial.
/// Desktop rechaza un visual si dos campos distintos comparten `nativeQueryRef` (dos agregados de una columna, Min y
/// Max del Gantt): al segundo se le añade un número. El mismo `queryRef` en dos roles es el mismo campo.
fn unique_native_refs(qs: &mut Map<String, Value>) {
    let mut given: Vec<(String, String)> = Vec::new();
    for proj in qs.values_mut().filter_map(|r| r["projections"].as_array_mut()).flatten() {
        let (Some(qref), Some(native)) = (proj["queryRef"].as_str(), proj["nativeQueryRef"].as_str()) else { continue };
        let name = given.iter().find(|g| g.0 == qref).map(|g| g.1.clone()).unwrap_or_else(|| {
            let taken = |n: &str| given.iter().any(|g| g.1.to_lowercase() == n.to_lowercase());
            let mut name = native.to_string();
            let mut i = 0;
            while taken(&name) {
                i += 1;
                name = format!("{native}{i}");
            }
            given.push((qref.to_string(), name.clone()));
            name
        });
        proj["nativeQueryRef"] = json!(name);
    }
}

fn custom_guid(guid: &str) -> bool {
    !guid.is_empty() && guid.len() <= 128
        && guid.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(crate) fn custom_resource_path(path: &str) -> bool {
    let Some(rel) = path.strip_prefix("CustomVisuals/") else { return false; };
    let Some((guid, file)) = rel.split_once('/') else { return false; };
    custom_guid(guid)
        && (file == "package.json" || file.strip_prefix("resources/").is_some_and(|name| {
            name.len() <= 255 && !name.starts_with('.') && !name.ends_with('.')
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                && name.contains('.')
        }))
}

// Read only the files used by Desktop's bundled manifest format.
fn local_custom_package(visual: &Value, budget: usize) -> Option<(Value, Vec<(String, Vec<u8>)>)> {
    let guid = visual["guid"].as_str().filter(|s| custom_guid(s))?;
    let encoded = visual["package"].as_str().filter(|s| s.len() <= ((25 << 20) / 3 + 1) * 4)?;
    let bytes = crate::pagefmt::b64_decode(encoded)?;
    if bytes.len() > 25 << 20 { return None; }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    if zip.len() > 256 { return None; }
    let metadata = format!("{guid}.pbiviz.json");
    let manifest_path = format!("resources/{metadata}");
    let mut total = 0;
    let mut read = |name: &str, limit: usize| {
        let entry = zip.by_name(name).ok()?;
        let limit = limit.min(budget - total);
        if entry.size() > limit as u64 || entry.is_symlink() { return None; }
        let mut bytes = Vec::new();
        entry.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() > limit { return None; }
        total += bytes.len();
        Some(bytes)
    };
    let package_bytes = read("package.json", 1 << 20)?;
    let package: Value = serde_json::from_slice(&package_bytes).ok()?;
    let id = package["metadata"]["pbivizjson"]["resourceId"].as_str()?;
    if package["visual"]["guid"].as_str() != Some(guid)
        || !package["resources"].as_array()?.iter()
            .any(|entry| entry["resourceId"].as_str() == Some(id) && entry["file"].as_str() == Some(&manifest_path))
    {
        return None;
    }
    let manifest = read(&manifest_path, 32 << 20)?;
    let prefix = format!("CustomVisuals/{guid}");
    Some((json!({ "name": guid, "type": "CustomVisual", "items": [{
        "name": metadata, "path": metadata, "type": "CustomVisualMetadata"
    }] }), vec![
        (format!("{prefix}/package.json"), package_bytes),
        (format!("{prefix}/{manifest_path}"), manifest),
    ]))
}

fn resource_name_ok(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('.') && n.len() <= 200 && !n.contains(['/', '\\']) && !n.chars().any(char::is_control)
}

/// File names we accept inside `StaticResources/RegisteredResources` (no separators, no leading dot).
fn theme_file_ok(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('.') && n.len() <= 120 && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
}

/// Theme JSON -> Binam Data theme `{n, bg, c}` (as Binam Data's own "Importar tema": at least two `dataColors`, the first five, padded with the first).
fn map_theme(j: &Value) -> Option<Value> {
    let cols: Vec<String> = j["dataColors"].as_array()?.iter().filter_map(|c| c.as_str().map(String::from)).collect();
    if cols.len() < 2 || cols.len() != j["dataColors"].as_array()?.len() {
        return None;
    }
    let mut c: Vec<String> = cols.into_iter().take(5).collect();
    while c.len() < 5 {
        c.push(c[0].clone());
    }
    Some(json!({ "n": j["name"].as_str().unwrap_or("Personalizado"), "bg": j["background"].as_str().unwrap_or("#fff"), "c": c }))
}

/// The custom theme resource to write: `(file name, text)`. The imported file goes back unchanged while Binam Data's colours are the ones
/// it was imported as; an edited or new Binam Data theme is written as `{name, dataColors, background}` (the same JSON Binam Data saves).
fn export_theme(report: &Value, diags: &mut Vec<Diag>) -> Option<(String, String)> {
    let (tc, raw) = (&report["themeCustom"], &report["pbi"]["theme"]);
    let raw_ft = raw["file"].as_str().filter(|f| theme_file_ok(f)).zip(raw["text"].as_str());
    if tc.is_object() {
        let cols: Vec<&str> = tc["c"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if let Some((f, t)) = raw_ft.filter(|_| raw["mapped"] == *tc) {
            return Some((f.to_string(), t.to_string()));
        }
        if cols.len() < 2 {
            diags.push(Diag::warning("OBC309", "report: custom theme has fewer than two colours; not exported"));
            return None;
        }
        let name = tc["n"].as_str().unwrap_or("Personalizado");
        let file = raw_ft.map(|r| r.0.to_string()).unwrap_or_else(|| format!("{}.json", safe_id(name, "theme")));
        let doc = json!({ "name": name, "dataColors": cols, "background": tc["bg"].as_str().unwrap_or("#fff") });
        return Some((file, String::from_utf8(pretty(&doc)).unwrap_or_default()));
    }
    if raw["mapped"].is_null() {
        if let Some((f, t)) = raw_ft {
            return Some((f.to_string(), t.to_string())); // a theme Binam Data could not read: back as it was
        }
    }
    if report["theme"].as_i64().unwrap_or(0) > 0 {
        diags.push(Diag::info("OBC309", "report: a built-in Binam Data theme is selected; its colours are not written as a PBIR theme (the base theme is)"));
    }
    None
}

/// A number as an integer when it is one (PBIR files write 1280, not 1280.0).
pub(crate) fn jn(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 1e15 { json!(f as i64) } else { json!(f) }
}

fn pretty(v: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(v).unwrap_or_default()
}

/// Binam Data report JSON -> PBIR files (paths relative to the `.Report` folder).
/// Columnas nuevas sobre una categoría de texto: la web las ordena por valor y el informe debe decirlo (notes/68 R155). Los tipos de
/// columna están en el proyecto y no en el informe, así que se anotan antes de escribirlo.
pub(crate) fn mark_text_sort(report: &mut Value, project: &Value) {
    for page in report["pages"].as_array_mut().into_iter().flatten() {
        for v in page["visuals"].as_array_mut().into_iter().flatten() {
            let g = &v["fields"]["groups"][0];
            let text = g["table"].as_str().zip(g["column"].as_str()).is_some_and(|(t, c)| {
                project["tables"][t]["columns"].as_array().is_some_and(|cols| cols.iter().any(|x| x["name"] == c && matches!(crate::export::dtype(x["dtype"].as_str().unwrap_or("")), pbi_model::DataType::String)))
            });
            if text && matches!(v["type"].as_str(), Some("column" | "stackcol" | "pctcol")) {
                v["textSort"] = json!(true);
            }
        }
    }
}

pub fn write_report(report: &Value, display: &str, model_dir: &str, home: &dyn Fn(&str) -> String, diags: &mut Vec<Diag>) -> Vec<(String, Vec<u8>)> {
    let base = "https://developer.microsoft.com/json-schemas/fabric";
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let logical = {
        // deterministic uuid-shaped id from the name
        let mut h: u64 = 0xcbf29ce484222325;
        for b in display.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        let h2 = h.rotate_left(17).wrapping_mul(0x9E3779B97F4A7C15);
        format!("{:08x}-{:04x}-{:04x}-{:04x}-{:012x}", h >> 32, (h >> 16) & 0xffff, h & 0xffff, h2 >> 48, h2 & 0xffff_ffff_ffff)
    };
    out.push((".platform".into(), pretty(&json!({
        "$schema": format!("{base}/gitIntegration/platformProperties/2.0.0/schema.json"),
        "metadata": { "type": "Report", "displayName": display },
        "config": { "version": "2.0", "logicalId": logical },
    }))));
    out.push(("definition.pbir".into(), pretty(&json!({
        "$schema": format!("{base}/item/report/definitionProperties/2.0.0/schema.json"),
        "version": "4.0",
        "datasetReference": { "byPath": { "path": format!("../{model_dir}") } },
    }))));
    out.push(("definition/version.json".into(), pretty(&json!({
        "$schema": format!("{base}/item/report/definition/versionMetadata/1.0.0/schema.json"),
        "version": "2.0.0",
    }))));
    let mut rj = json!({
        "$schema": format!("{base}/item/report/definition/report/3.3.0/schema.json"),
        "themeCollection": { "baseTheme": { "name": "CY24SU10", "reportVersionAtImport": { "visual": "2.4.0", "report": "3.3.0", "page": "2.1.0" }, "type": "SharedResources" } },
    });
    if let Some(cfg) = export_filters(&report["filters"], &report["pbi"], "report", diags) {
        rj["filterConfig"] = cfg;
    }
    let legacy = &report["pbi"]["legacyLayout"];
    let imported_base = &report["pbi"]["baseTheme"];
    if legacy["baseTheme"]["name"].is_string() {
        rj["themeCollection"]["baseTheme"]["name"] = legacy["baseTheme"]["name"].clone();
        if legacy["baseTheme"]["version"].is_object() {
            rj["themeCollection"]["baseTheme"]["reportVersionAtImport"] = legacy["baseTheme"]["version"].clone();
        }
    } else if imported_base["name"].is_string() && imported_base["type"] == "SharedResources" {
        rj["themeCollection"]["baseTheme"] = imported_base.clone();
    }
    let theme = export_theme(report, diags);
    if let Some((file, text)) = &theme {
        let cv = if report["pbi"]["theme"]["cv"].is_object() { report["pbi"]["theme"]["cv"].clone() } else { json!({ "visual": "2.4.0", "report": "3.3.0", "page": "2.1.0" }) };
        rj["themeCollection"]["customTheme"] = json!({ "name": file, "reportVersionAtImport": cv, "type": "RegisteredResources" });
        if report["pbi"].get("baseTheme").is_some_and(Value::is_null) {
            if let Some(collection) = rj["themeCollection"].as_object_mut() {
                collection.remove("baseTheme");
            }
        }
        rj["resourcePackages"] = json!([{ "name": "RegisteredResources", "type": "RegisteredResources", "items": [{ "name": file, "path": file, "type": "CustomTheme" }] }]);
        out.push((format!("StaticResources/RegisteredResources/{file}"), text.clone().into_bytes()));
    }
    for (k, x) in report["pbi"]["extra"].as_object().into_iter().flatten() {
        rj[k.as_str()] = x.clone();
    }
    let bookmark_names = write_bookmarks(report, &mut out, diags);
    let mut images: Vec<(String, Vec<u8>)> = Vec::new();
    let flatten = report["pbi"]["flattenHierarchies"] == true;
    let res_in = report["pbi"]["resources"].clone();
    let pages = report["pages"].as_array().cloned().unwrap_or_default();
    let mut order = Vec::new();
    for (pi, pg) in pages.iter().enumerate() {
        let pname = page_name(pg, pi);
        order.push(pname.clone());
        let pb = &pg["pbi"];
        let (w, h) = (pb["width"].as_f64().unwrap_or(1280.0), pb["height"].as_f64().unwrap_or(720.0));
        let mut page = json!({
            "$schema": format!("{base}/item/report/definition/page/2.1.0/schema.json"),
            "name": pname,
            "displayName": pg["name"].as_str().unwrap_or(&pname),
            "displayOption": pb["displayOption"].as_str().unwrap_or("FitToPage"),
            "height": jn(h), "width": jn(w),
        });
        for (k, x) in pb["extra"].as_object().into_iter().flatten() {
            page[k.as_str()] = x.clone();
        }
        if pb["hidden"].as_bool() == Some(true) && page["visibility"].is_null() {
            page["visibility"] = json!("HiddenInViewMode");
        }
        if let Some(cfg) = export_filters(&pg["filters"], pb, &format!("page {pname}"), diags) {
            page["filterConfig"] = cfg;
        }
        if pb["objects"].is_object() {
            page["objects"] = pb["objects"].clone();
        }
        crate::pagefmt::export_page(pg, &mut page, &res_in, &mut images, diags);
        let page_w = page["width"].as_f64().unwrap_or(w);
        let cur: Vec<String> = pg["tabOrder"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        let was = crate::pagefmt::tab_order(&pg["visuals"].as_array().into_iter().flatten().map(|v| (v["id"].as_str().unwrap_or("").to_string(), v["pbi"]["tabOrder"].as_i64())).collect::<Vec<_>>());
        // only an order edited in Binam Data is written; an untouched one keeps the original numbers
        let tab_ids: Vec<&str> = if cur == was { Vec::new() } else { cur.iter().map(String::as_str).collect() };
        let mut ids: Vec<(String, String)> = Vec::new(); // (Binam Data visual id, exported name)
        let mut vfiles = Vec::new();
        for (vi, v) in pg["visuals"].as_array().into_iter().flatten().enumerate() {
            if let Some((n, mut doc)) = visual_file(v, home, page_w, vi, diags, &mut Ctx { flatten, res: &res_in, images: &mut images }) {
                if let Some(i) = v["id"].as_str().and_then(|id| tab_ids.iter().position(|t| *t == id)) {
                    doc["position"]["tabOrder"] = json!(i);
                }
                let action = &v["action"];
                if let Some(target) = action["target"].as_str().filter(|t| !t.is_empty()) {
                    let exported = match action["type"].as_str() {
                        Some("page" | "drillthrough") => pages.iter().enumerate().find(|(_, p)| p["id"] == target)
                            .map(|(i, p)| safe_id(p["pbi"]["name"].as_str().unwrap_or(target), &format!("page{i}"))),
                        Some("bookmark") => report["bookmarks"].as_array().into_iter().flatten().enumerate().find(|(_, b)| b["id"] == target)
                            .and_then(|(i, _)| bookmark_names.get(i).cloned()),
                        _ => None,
                    };
                    if let Some(exported) = exported.filter(|id| id != target) {
                        let mut rewritten = action.clone();
                        rewritten["target"] = json!(exported);
                        export_visual_link(&rewritten, &mut doc["visual"]["visualContainerObjects"]);
                    }
                }
                ids.push((v["id"].as_str().unwrap_or("").to_string(), n.clone()));
                vfiles.push((format!("definition/pages/{pname}/visuals/{n}/visual.json"), pretty(&doc)));
            }
        }
        let vi_list = export_interactions(page.get("visualInteractions"), pg["visuals"].as_array().map_or(&[][..], Vec::as_slice), &ids);
        if let Some(l) = vi_list {
            page["visualInteractions"] = l;
        }
        out.push((format!("definition/pages/{pname}/page.json"), pretty(&page)));
        out.extend(vfiles);
        for s in pb["skipped"].as_array().into_iter().flatten() {
            if let Some(raw) = s["raw"].as_object() {
                if let Some(n) = raw.get("name").and_then(Value::as_str) {
                    out.push((format!("definition/pages/{pname}/visuals/{}/visual.json", safe_id(n, "skipped")), pretty(&Value::Object(raw.clone()))));
                }
            }
        }
    }
    // imagenes del informe original (recursos de RegisteredResources que no son el tema), con los mismos nombres
    for (n, b64) in res_in.as_object().into_iter().flatten() {
        if let (true, Some(b)) = (resource_name_ok(n) && !images.iter().any(|i| i.0 == *n), b64.as_str().and_then(crate::pagefmt::b64_decode)) {
            images.push((n.clone(), b));
        }
    }
    images.sort_by(|x, y| x.0.cmp(&y.0));
    images.dedup_by(|x, y| x.0 == y.0);
    if !images.is_empty() {
        let mut pk = rj["resourcePackages"].as_array().cloned().unwrap_or_default();
        let at = pk.iter().position(|p| p["name"] == "RegisteredResources");
        let at = at.unwrap_or_else(|| {
            pk.push(json!({ "name": "RegisteredResources", "type": "RegisteredResources", "items": [] }));
            pk.len() - 1
        });
        for (n, b) in images {
            if let Some(items) = pk[at]["items"].as_array_mut() {
                items.push(json!({ "name": n, "path": n, "type": "Image" }));
            }
            out.push((format!("StaticResources/RegisteredResources/{n}"), b));
        }
        rj["resourcePackages"] = Value::Array(pk);
    }
    let base_name = rj["themeCollection"]["baseTheme"]["name"].as_str().unwrap_or("").to_owned();
    let base_path = format!("BaseThemes/{base_name}.json");
    let mut remaining = 64 << 20;
    for (path, encoded) in report["pbi"]["customResources"].as_object().into_iter().flatten().take(256) {
        if let Some(data) = encoded.as_str().filter(|s| custom_resource_path(path) && s.len() <= 2 * remaining)
            .and_then(crate::pagefmt::b64_decode)
        {
            if data.len() <= remaining {
                remaining -= data.len();
                out.push((path.clone(), data));
            }
        }
    }
    if let Some(custom) = report["pbi"]["customResourcePackages"].as_array() {
        let mut packages = rj["resourcePackages"].as_array().cloned().unwrap_or_default();
        packages.extend(custom.iter().filter(|p| matches!(p["type"].as_str(),
            Some("CustomVisual" | "OrganizationalStoreCustomVisual"))).cloned());
        rj["resourcePackages"] = Value::Array(packages);
    }
    for visual in report["meta"]["customVisuals"].as_object().into_iter().flatten().map(|(_, v)| v).take(256) {
        let guid = &visual["guid"];
        // ya registrado por los recursos con los que se abrio el archivo: no se duplica ni se avisa
        if report["pbi"]["customResourcePackages"].as_array().into_iter().flatten().any(|p| &p["name"] == guid) {
            continue;
        }
        if rj["resourcePackages"].as_array().into_iter().flatten().any(|p| &p["name"] == guid)
            || rj["publicCustomVisuals"].as_array().is_some_and(|ids| ids.contains(guid))
        {
            diags.push(Diag::warning("OBC224", format!("custom visual {guid}: duplicate registration; local package omitted")));
            continue;
        }
        if let Some((registration, resources)) = local_custom_package(visual, remaining) {
            remaining -= resources.iter().map(|(_, b)| b.len()).sum::<usize>();
            if !rj["resourcePackages"].is_array() {
                rj["resourcePackages"] = json!([]);
            }
            rj["resourcePackages"].as_array_mut().unwrap().push(registration);
            out.extend(resources);
        } else {
            diags.push(Diag::warning("OBC224", format!("custom visual {guid}: unsupported Desktop package layout or resource limit exceeded")));
        }
    }
    let relative = format!("StaticResources/SharedResources/{base_path}");
    if let Some(bytes) = report["pbi"]["baseThemeFiles"][&relative].as_str().or_else(|| legacy["baseFiles"][&relative].as_str())
        .filter(|s| crate::layout::base_theme_path(&relative) && s.len() <= 3 << 20)
        .and_then(crate::pagefmt::b64_decode)
    {
        let mut packages = rj["resourcePackages"].as_array().cloned().unwrap_or_default();
        packages.insert(0, json!({ "name": "SharedResources", "type": "SharedResources",
            "items": [{ "name": base_name, "path": base_path, "type": "BaseTheme" }] }));
        rj["resourcePackages"] = Value::Array(packages);
        out.push((relative, bytes));
    }
    out.push(("definition/report.json".into(), pretty(&rj)));
    let active = report["pbi"]["activePage"].as_str().filter(|a| order.iter().any(|o| o == a)).map(String::from).or_else(|| order.first().cloned());
    out.push(("definition/pages/pages.json".into(), pretty(&json!({
        "$schema": format!("{base}/item/report/definition/pagesMetadata/1.1.0/schema.json"),
        "pageOrder": order, "activePageName": active,
    }))));
    out
}

#[cfg(test)]
mod spec_tests {
    use super::*;

    #[test]
    fn gallery_types_map_both_ways() {
        for (pbir, ob) in [("stackedAreaChart", "stackarea"), ("hundredPercentStackedAreaChart", "pctarea"), ("lineStackedColumnComboChart", "combostack"), ("ribbonChart", "ribbon")] {
            assert_eq!(spec_for_pbir(pbir).map(|s| s.1), Some(ob));
            assert_eq!(spec_for_binam(ob).map(|s| s.0), Some(pbir));
        }
    }

    #[test]
    fn private_custom_visual_keeps_resources_registration_and_query() {
        let guid = "BinamDataPrueba";
        let manifest = "BinamDataPrueba.pbiviz.json";
        let package_path = "CustomVisuals/BinamDataPrueba/package.json";
        let manifest_path = "CustomVisuals/BinamDataPrueba/resources/BinamDataPrueba.pbiviz.json";
        let package = br#"{"visual":{"guid":"BinamDataPrueba"}}"#;
        let bundled = br#"{"content":{"js":"/* fixture */"}}"#;
        let report = json!({
            "pages": [{ "id": "p", "visuals": [{
                "id": "v", "type": format!("custom:{guid}"), "x": 0, "y": 0, "w": 5, "h": 8,
                "pbi": { "customContainer": { "visual": {
                    "query": { "queryState": { "Category": { "projections": [{
                        "field": field_json("Sales", "Place", false),
                        "queryRef": "Sales.Place", "nativeQueryRef": "Place"
                    }] } } }
                } } }
            }] }],
            "pbi": { "customResources": {
                (package_path): crate::pagefmt::b64_encode(package),
                (manifest_path): crate::pagefmt::b64_encode(bundled)
            }, "customResourcePackages": [{
                "name": guid, "type": "CustomVisual", "items": [{
                    "name": manifest, "path": manifest, "type": "CustomVisualMetadata"
                }]
            }] }
        });
        let mut diags = Vec::new();
        let pbir: crate::layout::Files =
            write_report(&report, "R", "R.SemanticModel", &|_| "Sales".into(), &mut diags).into_iter().collect();
        let legacy = crate::layout::pbir_to_layout(&pbir, &mut diags);
        let resources = legacy.resources.into_iter().map(|(p, b)| (p[7..].to_string(), b)).collect();
        let restored = crate::layout::layout_to_pbir(&legacy.layout, &resources, &mut diags);
        for files in [pbir, restored] {
            assert_eq!(files[manifest_path], bundled);
            assert_eq!(files[package_path], package);
            let mut mem = MemoryFileSource::new();
            for (path, bytes) in files {
                mem.insert(path, bytes);
            }
            let restored = import_report_files(mem, "test", &mut diags, None).unwrap();
            let v = &restored["pages"][0]["visuals"][0];
            assert_eq!(v["type"], format!("custom:{guid}"));
            assert_eq!(v["pbi"]["customContainer"]["visual"]["query"]["queryState"]["Category"]["projections"][0]["queryRef"], "Sales.Place");
            assert_eq!(restored["pbi"]["customResourcePackages"], report["pbi"]["customResourcePackages"]);
        }
    }

    #[test]
    fn legacy_layout_keeps_the_aggregation_name_for_automatic_titles() {
        let report = json!({ "pages": [{ "id": "p", "visuals": [{
            "id": "line", "type": "line", "x": 0, "y": 0, "w": 5, "h": 8,
            "fields": { "groups": [{"table":"Ventas","column":"Mes"}],
                "values": [{"type":"agg","agg":"SUM","table":"Ventas","column":"Importe"}] }
        }] }] });
        let mut diags = Vec::new();
        let pbir: crate::layout::Files = write_report(&report, "R", "R.SemanticModel", &|_| "Ventas".into(), &mut diags).into_iter().collect();
        let layout = crate::layout::pbir_to_layout(&pbir, &mut diags).layout;
        let config: Value = serde_json::from_str(layout["sections"][0]["visualContainers"][0]["config"].as_str().unwrap()).unwrap();
        let single = &config["singleVisual"];
        assert_eq!(single["prototypeQuery"]["Select"][1]["NativeReferenceName"], "Suma de Importe");
        assert!(single["vcObjects"]["title"].is_null());
        let back = crate::layout::layout_to_pbir(&layout, &Default::default(), &mut diags);
        assert!(back.values().any(|data| String::from_utf8_lossy(data).contains(r#""nativeQueryRef": "Suma de Importe""#)));
    }

    #[test]
    fn repeated_native_names_in_one_visual_are_numbered() {
        let agg = |f: i64| json!({ "type": "agg", "table": "Ventas", "column": "Cantidad", "pbi": { "fn": f } });
        let date = json!({ "table": "Ventas", "column": "Fecha" });
        let report = json!({ "pages": [{ "id": "p", "visuals": [
            { "id": "t", "type": "table", "x": 0, "y": 0, "w": 5, "h": 8, "fields": { "values": [agg(0), agg(1)] } },
            { "id": "g", "type": "gantt", "x": 0, "y": 8, "w": 5, "h": 8, "fields": { "startDate": [date], "endDate": [date] } }
        ] }] });
        let mut diags = Vec::new();
        let files: crate::layout::Files = write_report(&report, "R", "R.SemanticModel", &|_| "Ventas".into(), &mut diags).into_iter().collect();
        let layout = crate::layout::pbir_to_layout(&files, &mut diags).layout.to_string();
        let mut natives: Vec<String> = files
            .iter()
            .filter(|(path, _)| path.ends_with("visual.json"))
            .flat_map(|(_, bytes)| {
                let doc: Value = serde_json::from_slice(bytes).unwrap();
                let qs = doc["visual"]["query"]["queryState"].as_object().unwrap().clone();
                qs.values().flat_map(|r| r["projections"].as_array().unwrap().clone()).map(|p| p["nativeQueryRef"].as_str().unwrap().to_string()).collect::<Vec<_>>()
            })
            .collect();
        natives.sort();
        assert_eq!(natives, ["Cantidad", "Cantidad1", "Fecha", "Fecha1"]);
        let col = |t: &str| json!({ "table": t, "column": "Nombre" });
        let two = json!({ "pages": [{ "id": "p", "visuals": [{ "id": "n", "type": "table", "x": 0, "y": 0, "w": 5, "h": 8, "fields": { "values": [col("A"), col("B")] } }] }] });
        let pbir: crate::layout::Files = write_report(&two, "R", "R.SemanticModel", &|_| "A".into(), &mut diags).into_iter().collect();
        let back = crate::layout::layout_to_pbir(&crate::layout::pbir_to_layout(&pbir, &mut diags).layout, &Default::default(), &mut diags);
        assert!(back.values().all(|b| !String::from_utf8_lossy(b).contains("\"displayName\": \"Nombre1")), "el desempate no es un renombre");
        for n in ["Cantidad1", "Fecha1"] {
            assert!(layout.contains(n), "{n} falta en el Layout");
        }
    }

    #[test]
    fn measured_desktop_visuals_upgrade_legacy_types_and_roles() {
        let cases = [
            ("keyDriversVisual", "keyDriversVisual", "keyinf", "Explain", "ExplainBy", "groups"),
            ("keyDriversVisual", "keyDriversVisual", "keyinf", "ExpandBy", "Details", "expandBy"),
            ("esriVisual", "esriVisual", "arcgis", "JoinLayer", "JoinField", "join"),
            ("cardVisual", "cardVisual", "card", "TrendAxis", "TrendVisualCategory", "trend"),
            ("decompositionTreeVisual", "decompositionTreeVisual", "decomp", "Explain", "ExplainBy", "groups"),
            ("listSlicerVisual", "listSlicer", "slicer", "Values", "Values", "groups"),
            ("goalVisual", "scorecard", "goals", "Goal", "", "groups"),
            ("paginatedReportVisual", "rdlVisual", "paginated", "", "parameterValues", "groups"),
            ("powerAppsVisual", "PowerApps_PBI_CV_C29F1DCC_81F5_4973_94AD_0517D44CC06A", "powerapps", "Values", "table", "groups"),
            ("powerAutomateVisual", "FlowVisual_C29F1DCC_81F5_4973_94AD_0517D44CC06A", "automate", "Values", "table", "groups"),
            ("ganttChart", "ganttChart", "gantt", "StartDate", "StartDate", "startDate"),
            ("ganttChart", "ganttChart", "gantt", "EndDate", "EndDate", "endDate"),
            ("ganttChart", "ganttChart", "gantt", "Progress", "Progress", "values"),
            ("ganttChart", "ganttChart", "gantt", "Task", "Task", "groups"),
            ("aiNarratives", "aiNarratives", "smart", "Category", "", "groups"),
            ("shapeMap", "shapeMap", "shapemap", "Color", "Value", "values"),
            ("shapeMap", "shapeMap", "shapemap", "Series", "Series", "series"),
        ];
        for (old_type, native_type, binam_type, old_role, native_role, well) in cases {
            for (input_type, input_role) in [(old_type, old_role), (native_type, native_role)] {
                let mut files = MemoryFileSource::new();
                files.insert("definition/report.json", br#"{"$schema":"s"}"#.to_vec());
                files.insert("definition/pages/pages.json", br#"{"$schema":"s","pageOrder":["page"]}"#.to_vec());
                files.insert("definition/pages/page/page.json", br#"{"$schema":"s","name":"page","displayName":"Page"}"#.to_vec());
                let mut state = json!({});
                if !input_role.is_empty() {
                    let field = if well == "values" { "Measure" } else { "Column" };
                    state[input_role] = json!({"projections": [{
                        "field": {field: {"Expression": {"SourceRef": {"Entity": "Sales"}}, "Property": "Region"}},
                        "queryRef": "Sales.Region", "nativeQueryRef": "Region"
                    }]});
                }
                let doc = json!({
                    "$schema": "s", "name": "v", "position": {"x": 0, "y": 0, "width": 320, "height": 160},
                    "visual": {"visualType": input_type, "query": {"queryState": state}}
                });
                files.insert("definition/pages/page/visuals/v/visual.json", serde_json::to_vec(&doc).unwrap());
                let mut diags = Vec::new();
                let report = import_report_files(files, "test", &mut diags, None).unwrap();
                let visual = &report["pages"][0]["visuals"][0];
                assert_eq!(visual["type"], binam_type, "{input_type}");
                if !input_role.is_empty() {
                    let field = if well == "values" { "name" } else { "column" };
                    assert_eq!(visual["fields"][well][0][field], "Region", "{input_type}/{input_role}");
                }
                let files = write_report(&report, "R", "R.SemanticModel", &|_| "Sales".into(), &mut diags).into_iter().collect();
                let legacy = crate::layout::pbir_to_layout(&files, &mut diags);
                let rebuilt = crate::layout::layout_to_pbir(&legacy.layout, &legacy.resources.into_iter().collect(), &mut diags);
                let exported: Value = serde_json::from_slice(rebuilt.iter().find(|(p, _)| p.ends_with("/visual.json")).unwrap().1).unwrap();
                assert_eq!(exported["visual"]["visualType"], native_type);
                let query_state = &exported["visual"]["query"]["queryState"];
                if old_role != native_role {
                    assert!(query_state[old_role].is_null(), "{exported}");
                }
                if !input_role.is_empty() && !native_role.is_empty() {
                    let want = match well { "startDate" => "Min(Sales.Region)", "endDate" => "Max(Sales.Region)", _ => "Sales.Region" };
                    assert_eq!(query_state[native_role]["projections"][0]["queryRef"], want, "{exported}");
                }
            }
        }
    }

    #[test]
    fn azure_map_location_is_active_in_layout() {
        let report = json!({ "pages": [{ "name": "Page", "visuals": [{
            "id": "geo", "type": "azuremap", "w": 5, "h": 5, "fields": {
                "groups": [
                    { "table": "Places", "column": "City" },
                    { "table": "Places", "column": "State", "pbi": { "active": false } }
                ],
                "values": [{ "type": "measure", "name": "Total" }]
            }
        }] }] });
        let mut diags = Vec::new();
        let files = write_report(&report, "R", "R.SemanticModel", &|_| "Places".into(), &mut diags).into_iter().collect();
        let legacy = crate::layout::pbir_to_layout(&files, &mut diags);
        let cfg: Value = serde_json::from_str(legacy.layout["sections"][0]["visualContainers"][0]["config"].as_str().unwrap()).unwrap();
        let projections = &cfg["singleVisual"]["projections"];
        assert_eq!(projections["Category"][0], json!({"queryRef": "Places.City", "active": true}));
        assert_eq!(projections["Category"][1], json!({"queryRef": "Places.State", "active": false}));
        assert_eq!(projections["Size"][0], json!({"queryRef": "Places.Total"}));
    }

    #[test]
    fn gauge_limits_and_button_slicer_round_trip_in_pbir_and_layout() {
        let report = json!({ "pages": [{ "name": "Page", "visuals": [
            { "id": "dial", "type": "gauge", "x": 0, "y": 0, "w": 5, "h": 5, "fields": {
                "values": [{ "type": "agg", "agg": "SUM", "table": "Sales", "column": "Amount" }],
                "minimum": [{ "type": "agg", "agg": "MIN", "table": "Sales", "column": "Amount" }],
                "maximum": [{ "type": "agg", "agg": "MAX", "table": "Sales", "column": "Amount" }]
            } },
            { "id": "buttons", "type": "slicer", "x": 5, "y": 0, "w": 5, "h": 5,
              "fields": { "groups": [{ "table": "Sales", "column": "Region" }] },
              "pbi": { "visualType": "advancedSlicerVisual" } }
        ] }] });
        let mut diags = Vec::new();
        let files: crate::layout::Files = write_report(&report, "R", "R.SemanticModel", &|_| "Sales".into(), &mut diags).into_iter().collect();
        let legacy = crate::layout::pbir_to_layout(&files, &mut diags);
        let resources = legacy.resources.into_iter().collect();
        let reconstructed = crate::layout::layout_to_pbir(&legacy.layout, &resources, &mut diags);
        for source in [files, reconstructed] {
            let mut memory = MemoryFileSource::new();
            for (name, data) in source {
                memory.insert(name, data);
            }
            let imported = import_report_files(memory, "test", &mut diags, None).unwrap();
            let visuals = imported["pages"][0]["visuals"].as_array().unwrap();
            let gauge = visuals.iter().find(|v| v["type"] == "gauge").unwrap();
            assert_eq!(gauge["fields"]["minimum"][0]["agg"], "MIN");
            assert_eq!(gauge["fields"]["maximum"][0]["agg"], "MAX");
            let slicer = visuals.iter().find(|v| v["type"] == "slicer").unwrap();
            assert_eq!(slicer["pbi"]["visualType"], "advancedSlicerVisual");
            assert_eq!(slicer["fields"]["groups"][0]["column"], "Region");
        }
    }
    #[test]
    fn editing_link_tooltip_preserves_a_dynamic_destination() {
        let destination = json!({ "expr": { "Measure": { "Property": "Site" } } });
        let mut container = json!({ "visualLink": [{ "properties": {
            "show": { "expr": { "Literal": { "Value": "true" } } },
            "type": { "expr": { "Literal": { "Value": "'WebUrl'" } } },
            "webUrl": destination,
        } }] });
        let mut action = import_visual_link(&container).unwrap();
        action["tooltip"] = json!("Site");
        export_visual_link(&action, &mut container);
        assert_eq!(container["visualLink"][0]["properties"]["webUrl"], destination);
        assert_eq!(import_visual_link(&container).unwrap(), action);
    }

    #[test]
    fn visual_links_round_trip_through_pbir_and_layout() {
        let link = |kind, target, enabled| json!({ "type": kind, "target": target, "enabled": enabled });
        let actions = [
            link("back", "", true),
            link("page", "destination", true),
            link("clear", "", true),
            json!({ "type": "url", "target": "https://example.test/it's", "enabled": false, "tooltip": "A'B <C>" }),
            link("bookmark", "bookmark", true),
            link("drillthrough", "destination", true),
            link("qna", "", true),
            link("applyall", "", true),
        ];
        let mut visuals: Vec<Value> = actions.iter().enumerate().map(|(i, action)| json!({
            "id": format!("button{i}"), "type": "button", "w": 2, "h": 2, "action": action,
        })).collect();
        visuals.push(json!({ "id": "navigator", "type": "navigator", "w": 2, "h": 2, "nav": { "kind": "bookmarks" } }));
        let report = json!({ "pages": [
            { "id": "source", "name": "Source", "visuals": visuals },
            { "id": "destination", "name": "Destination", "visuals": [] }
        ] });
        let mut diags = Vec::new();
        let pbir: crate::layout::Files = write_report(&report, "R", "R.SemanticModel", &|_| String::new(), &mut diags).into_iter().collect();
        let legacy = crate::layout::pbir_to_layout(&pbir, &mut diags);
        let reconstructed = crate::layout::layout_to_pbir(&legacy.layout, &legacy.resources.into_iter().collect(), &mut diags);
        for files in [pbir, reconstructed] {
            let mut memory = MemoryFileSource::new();
            for (path, bytes) in files {
                memory.insert(path, bytes);
            }
            let report = import_report_files(memory, "test", &mut diags, None).unwrap();
            let visuals = report["pages"][0]["visuals"].as_array().unwrap();
            for (i, action) in actions.iter().enumerate() {
                let v = visuals.iter().find(|v| v["id"] == format!("button{i}")).unwrap();
                assert_eq!(&v["action"], action);
            }
            let nav = visuals.iter().find(|v| v["id"] == "navigator").unwrap();
            assert_eq!(nav["nav"]["kind"], "bookmarks");
        }
    }

    #[test]
    fn qna_has_no_equivalent() {
        assert!(spec_for_binam("qa").is_none());
        assert!(spec_for_pbir("qnaVisual").is_none());
    }

    #[test]
    fn legacy_table_uses_table_ex_roles() {
        assert_eq!(spec_for_pbir("table"), spec_for_pbir("tableEx"));
        assert_eq!(spec_for_binam("table").unwrap().0, "tableEx");
    }

    #[test]
    fn no_duplicate_types_in_specs() {
        for (i, a) in SPECS.iter().enumerate() {
            for b in &SPECS[i + 1..] {
                assert!(a.0 != b.0 && a.1 != b.1, "duplicado {} / {}", a.0, b.0);
            }
        }
    }

    // ---- hierarchies, images and active page (muestra A, notes/53) ----

    fn pbir_files() -> MemoryFileSource {
        let mut f = MemoryFileSource::new();
        f.insert("definition/report.json", br#"{"$schema":"s","themeCollection":{"baseTheme":{"name":"CY24SU10","reportVersionAtImport":1}},"resourcePackages":[]}"#.to_vec());
        f.insert("definition/pages/pages.json", br#"{"$schema":"s","pageOrder":["pg1","pg2"],"activePageName":"pg2"}"#.to_vec());
        f.insert("definition/pages/pg1/page.json", br#"{"$schema":"s","name":"pg1","displayName":"Home","displayOption":"FitToPage","height":720,"width":1280}"#.to_vec());
        f.insert("definition/pages/pg2/page.json", br#"{"$schema":"s","name":"pg2","displayName":"Dashboard","displayOption":"FitToPage","height":720,"width":1280}"#.to_vec());
        // segmentación con dos niveles de la jerarquía de variación de DimDate.Date (como muestra A)
        let hier_field = |level: &str| json!({ "field": { "HierarchyLevel": { "Expression": { "Hierarchy": { "Expression": { "PropertyVariationSource": { "Expression": { "SourceRef": { "Entity": "DimDate" } }, "Name": "Variation", "Property": "Date" } }, "Hierarchy": "Date Hierarchy" } }, "Level": level } }, "queryRef": format!("DimDate.Date.Variation.Date Hierarchy.{level}"), "nativeQueryRef": format!("Date {level}") });
        let vis = json!({
            "$schema": "s", "name": "v1",
            "position": { "x": 0, "y": 0, "z": 0, "height": 100, "width": 200 },
            "visual": { "visualType": "slicer", "query": { "queryState": { "Values": { "projections": [hier_field("Year"), hier_field("Month")] } } }, "objects": {} }
        });
        f.insert("definition/pages/pg1/visuals/v1/visual.json", vis.to_string().into_bytes());
        // visual de imagen con recurso RegisteredResources
        let img = json!({
            "$schema": "s", "name": "v2",
            "position": { "x": 0, "y": 0, "z": 1, "height": 50, "width": 50 },
            "visual": { "visualType": "image", "objects": { "general": [{ "properties": { "imageUrl": { "expr": { "ResourcePackageItem": { "PackageName": "RegisteredResources", "PackageType": 1, "ItemName": "logo.png" } } } } }] } }
        });
        f.insert("definition/pages/pg1/visuals/v2/visual.json", img.to_string().into_bytes());
        f.insert("StaticResources/RegisteredResources/logo.png", vec![0x89, 0x50, 0x4E, 0x47]);
        f
    }

    fn hier_model() -> SemanticModel {
        use pbi_model::semantic::{Column, Hierarchy, Level, Table};
        let mut date = Column { name: "Date".into(), ..Default::default() };
        date.extra.insert("variations".into(), PropValue::Json(json!([{ "name": "Variation", "isDefault": true, "hierarchyTable": "LocalDateTable_x", "hierarchy": "Date Hierarchy" }])));
        let h = Hierarchy {
            name: "Date Hierarchy".into(),
            levels: ["Year", "Quarter", "Month", "Day"].iter().enumerate().map(|(i, n)| Level { name: (*n).into(), ordinal: Some(i as i64), column: (*n).into(), ..Default::default() }).collect(),
            ..Default::default()
        };
        SemanticModel {
            tables: vec![
                Table { name: "DimDate".into(), columns: vec![date], ..Default::default() },
                Table { name: "LocalDateTable_x".into(), columns: vec![], hierarchies: vec![h], ..Default::default() },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn repeated_visual_names_keep_page_metadata() {
        let mut files = pbir_files();
        let mut second: Value = serde_json::from_slice(&files.files["definition/pages/pg1/visuals/v2/visual.json"]).unwrap();
        second["visual"]["query"] = json!({"queryState":{},"sortDefinition":{"sort":[]}});
        files.insert("definition/pages/pg2/visuals/v2/visual.json", second.to_string().into_bytes());
        let rep = import_report_files(files, "test", &mut vec![], Some(&hier_model())).unwrap();
        for (i, page) in rep["pages"].as_array().unwrap().iter().enumerate() {
            let v = page["visuals"].as_array().unwrap().iter().find(|v| v["id"] == "v2").unwrap();
            assert_eq!(v["pbi"]["qextra"]["sortDefinition"].is_object(), i == 1);
        }
    }

    #[test]
    fn page_folder_may_differ_from_the_page_name() {
        let mut files = MemoryFileSource::new();
        for (p, b) in pbir_files().files {
            files.insert(p.replace("definition/pages/pg1/", "definition/pages/Ventas/"), b);
        }
        let want = import_report_files(pbir_files(), "test", &mut vec![], Some(&hier_model())).unwrap();
        let got = import_report_files(files, "test", &mut vec![], Some(&hier_model())).unwrap();
        assert_eq!(got["pages"], want["pages"]);
    }

    #[test]
    fn hierarchy_levels_of_a_variation_become_binam_chips() {
        let model = hier_model();
        let mut diags = Vec::new();
        let rep = import_report_files(pbir_files(), "test", &mut diags, Some(&model)).unwrap();
        let vs = rep["pages"][0]["visuals"].as_array().unwrap();
        let sl = vs.iter().find(|v| v["id"] == "v1").unwrap();
        let chips: Vec<&Value> = sl["fields"]["groups"].as_array().unwrap().iter().collect();
        assert_eq!(chips.len(), 2);
        assert_eq!(chips[0]["table"], "LocalDateTable_x");
        assert_eq!(chips[0]["column"], "Year");
        assert_eq!(chips[0]["hier"], "Date Hierarchy");
        assert_eq!(chips[0]["lv"], 0);
        assert_eq!(chips[0]["hs"], "Year|Quarter|Month|Day");
        assert_eq!(chips[1]["lv"], 2);
        assert!(!diags.iter().any(|d| d.message.contains("OBC204") || d.code == "OBC204"), "{:?}", diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    }

    #[test]
    fn hierarchy_level_without_model_is_still_dropped() {
        let mut diags = Vec::new();
        let rep = import_report_files(pbir_files(), "test", &mut diags, None).unwrap();
        let sl = rep["pages"][0]["visuals"].as_array().unwrap().iter().find(|v| v["id"] == "v1").unwrap();
        assert!(sl["fields"]["groups"].as_array().is_none_or(|a| a.is_empty()));
        assert!(diags.iter().any(|d| d.code == "OBC204"));
    }

    #[test]
    fn image_visual_gets_a_data_uri_src_and_active_page_is_top_level() {
        let model = hier_model();
        let mut diags = Vec::new();
        let rep = import_report_files(pbir_files(), "test", &mut diags, Some(&model)).unwrap();
        assert_eq!(rep["activePage"], "pg2");
        let img = rep["pages"][0]["visuals"].as_array().unwrap().iter().find(|v| v["id"] == "v2").unwrap();
        assert_eq!(img["type"], "image");
        assert_eq!(img["src"], "data:image/png;base64,iVBORw==");
    }

    #[test]
    fn group_children_get_the_group_origin_and_export_subtracts_it() {
        // muestra A: tarjeta en (0, 14) dentro del grupo en (1101, 665)
        let skipped = vec![json!({ "name": "g1", "x": 1101.0, "y": 665.0, "raw": { "visualGroup": { "displayName": "Group 2" } } })];
        let mut visuals = vec![json!({ "id": "c", "x": 0.0, "y": 14.0 / PX_Y, "pbi": { "parentGroupName": "g1" } }), json!({ "id": "free", "x": 1.0, "y": 1.0, "pbi": {} })];
        apply_group_offsets(&mut visuals, &skipped);
        assert_eq!(visuals[0]["x"].as_f64().unwrap() * PX_X, 1101.0);
        assert_eq!(visuals[0]["y"].as_f64().unwrap() * PX_Y, 679.0);
        assert_eq!(visuals[0]["pbi"]["groupOffset"], json!([1101.0, 665.0]));
        assert_eq!(visuals[1]["x"], 1.0, "un visual fuera de grupo no se mueve");
    }

    #[test]
    fn image_scaling_object_fit_stretches_and_card_rows_make_a_multicard() {
        let objects = json!({ "general": [{ "properties": { "imageUrl": { "expr": { "Literal": { "Value": "'data:image/png;base64,iVBORw=='" } } } } }], "imageScaling": [{ "properties": { "imageScalingType": { "expr": { "Literal": { "Value": "'Fit'" } } } } }] });
        let (_, fit, _, _) = image_src(&objects, &MemoryFileSource::default()).unwrap();
        assert_eq!(fit.as_deref(), Some("fill"));
        let http = json!({ "general": [{ "properties": { "imageUrl": { "expr": { "Literal": { "Value": "'https://example.com/a.png'" } } } } }] });
        assert!(image_src(&http, &MemoryFileSource::default()).is_none(), "una URL http(s) no se persiste como src");
        assert!(CARD_VISUAL.iter().any(|r| r.0 == "Rows" && r.1 == "groups"));
    }
    #[test]
    fn page_background_reuses_original_resource_after_layout_round_trip() {
        let item = "cover@2x.png";
        let png = "iVBORw==";
        let report = json!({ "pages": [{
            "id": "p", "name": "Portada",
            "bg": { "img": format!("data:image/png;base64,{png}"), "fit": "fill" },
            "pbi": { "objects": { "background": [{ "properties": { "image": { "image": {
                "url": { "expr": { "ResourcePackageItem": { "PackageName": "RegisteredResources", "PackageType": 1, "ItemName": item } } }
            } } } }] } }
        }], "pbi": { "resources": { item: png } } });
        let mut diags = Vec::new();
        let files = write_report(&report, "R", "R.SemanticModel", &|_| String::new(), &mut diags).into_iter().collect();
        let layout = crate::layout::pbir_to_layout(&files, &mut diags);
        let pngs: Vec<_> = layout.resources.iter().filter(|(name, _)| name.ends_with(".png")).collect();
        assert_eq!(pngs.len(), 1);
        assert_eq!(pngs[0].0, format!("Report/StaticResources/RegisteredResources/{item}"));
    }

    #[test]
    fn local_state_restores_number_formats_and_remaps_shape_actions() {
        let report = json!({ "pages": [{
            "id": "origin", "pbi": { "name": "ReportSectionOrigin" }, "visuals": [
                { "id": "card", "type": "card", "format": { "numbers": { "num": "pct" } } },
                { "id": "kpi", "type": "kpi", "format": { "numbers": { "units": "k", "decimals": "2" } } },
                { "id": "shape", "type": "shape", "action": { "type": "page", "target": "target" } }
            ]
        }, { "id": "target", "pbi": { "name": "ReportSectionTarget" } }] });
        let mut model = pbi_model::Model::default();
        save_local_report(&mut model, &report, |_| None);
        let mut reopened = json!({ "pages": [{
            "id": "ReportSectionOrigin", "visuals": [
                { "id": "card", "type": "card", "format": { "title": { "show": true } } },
                { "id": "kpi", "type": "kpi", "format": { "numbers": { "decimals": "1" } } }
            ]
        }, { "id": "ReportSectionTarget", "visuals": [] }] });
        restore_local_report(&model, &mut reopened);
        let visuals = &reopened["pages"][0]["visuals"];
        assert_eq!(visuals[0]["format"], json!({ "title": { "show": true }, "numbers": { "num": "pct" } }));
        assert_eq!(visuals[1]["format"]["numbers"], json!({ "units": "k", "decimals": "1" }));
        assert_eq!(visuals[2]["action"]["target"], "ReportSectionTarget");
    }

    #[test]
    fn images_survive_a_round_trip_and_new_ones_get_a_resource() {
        // el recurso original (nombre con `@`, como los de Desktop) vuelve con los mismos bytes
        let original = "icon@4x123.png";
        let png = "iVBORw==";
        let new_png = "iVBORw0K";
        let mk = |src: &str| {
            json!({ "pages": [{ "id": "p", "name": "P", "visuals": [
                { "id": "i1", "type": "image", "x": 0, "y": 0, "w": 2, "h": 2, "src": format!("data:image/png;base64,{src}"), "fields": {}, "format": {},
                  "pbi": { "name": "i1", "visualType": "image", "objects": { "general": [{ "properties": { "imageUrl": { "expr": { "ResourcePackageItem": { "PackageName": "RegisteredResources", "PackageType": 1, "ItemName": original } } } } }] } } },
                { "id": "i2", "type": "image", "x": 3, "y": 0, "w": 2, "h": 2, "src": format!("data:image/png;base64,{new_png}"), "fields": {}, "format": {} }
            ] }], "pbi": { "resources": { original: png } } })
        };
        let files = write_report(&mk(png), "R", "R.SemanticModel", &|_| String::new(), &mut Vec::new());
        let get = |n: &str| files.iter().find(|f| f.0 == n).map(|f| f.1.clone());
        assert_eq!(get(&format!("StaticResources/RegisteredResources/{original}")).as_deref(), crate::pagefmt::b64_decode(png).as_deref());
        let v1: Value = serde_json::from_slice(&get("definition/pages/p/visuals/i1/visual.json").unwrap()).unwrap();
        assert_eq!(v1["visual"]["objects"]["general"][0]["properties"]["imageUrl"]["expr"]["ResourcePackageItem"]["ItemName"], original);
        let v2: Value = serde_json::from_slice(&get("definition/pages/p/visuals/i2/visual.json").unwrap()).unwrap();
        let item = v2["visual"]["objects"]["general"][0]["properties"]["imageUrl"]["expr"]["ResourcePackageItem"]["ItemName"].as_str().unwrap().to_string();
        assert_eq!(get(&format!("StaticResources/RegisteredResources/{item}")).as_deref(), crate::pagefmt::b64_decode(new_png).as_deref());
        // una imagen editada en Binam Data (src distinto del recurso) se escribe con otro nombre y el visual la referencia
        let files = write_report(&mk("iVBORw0KGgo="), "R", "R.SemanticModel", &|_| String::new(), &mut Vec::new());
        let v1: Value = serde_json::from_slice(&files.iter().find(|f| f.0 == "definition/pages/p/visuals/i1/visual.json").unwrap().1).unwrap();
        assert_ne!(v1["visual"]["objects"]["general"][0]["properties"]["imageUrl"]["expr"]["ResourcePackageItem"]["ItemName"], original);
    }
}
