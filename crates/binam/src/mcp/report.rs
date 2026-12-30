//! Paginas y visuales: de referencias en texto a los pozos del informe, colocados sin solaparse.

use super::edit::{closest, name_of, same, split_ref};
use super::tools::{arg, Fail, Outcome, Project};
use crate::ai;
use dax_eval::Value;
use serde_json::{json, Map, Value as Json};

const MAX_VISUALS: usize = 12;

/// (pozo, «col» o «val», maximo de campos)
type Well = (&'static str, &'static str, usize);
const fn c(name: &'static str, max: usize) -> Well {
    (name, "col", max)
}
const fn v(name: &'static str, max: usize) -> Well {
    (name, "val", max)
}

const CART: &[Well] = &[c("groups", 4), v("values", 8), c("series", 1), c("smallmult", 1), v("tooltips", 4)];
const LINE: &[Well] = &[c("groups", 4), v("values", 8), v("y2", 4), c("series", 1), c("smallmult", 1), v("tooltips", 4)];
const ROUND: &[Well] = &[c("groups", 4), v("values", 1), c("series", 1), v("tooltips", 4)];

/// Copia de los pozos de `web/charts.js` (la compara `tests/mcp_pozos.mjs`). Tamaño en celdas sobre 20 columnas.
const TYPES: &[(&str, &[Well], (f64, f64))] = &[
    ("card", &[v("values", 1), c("groups", 1), v("tooltips", 4), c("trend", 1)], (5.0, 4.0)),
    ("multicard", &[c("groups", 1), v("values", 6)], (8.0, 8.0)),
    ("kpi", &[v("values", 1), c("groups", 1), v("target", 1)], (5.0, 5.0)),
    ("gauge", &[v("values", 1), v("minimum", 1), v("maximum", 1), v("target", 1), v("tooltips", 4)], (6.0, 6.0)),
    ("table", &[c("groups", 12), v("values", 8)], (10.0, 9.0)),
    ("matrix", &[c("groups", 4), c("series", 1), v("values", 6)], (10.0, 9.0)),
    ("bar", CART, (10.0, 9.0)),
    ("column", CART, (10.0, 9.0)),
    ("stackbar", CART, (10.0, 9.0)),
    ("stackcol", CART, (10.0, 9.0)),
    ("line", LINE, (10.0, 9.0)),
    ("area", LINE, (10.0, 9.0)),
    ("combo", &[c("groups", 4), v("values", 8), v("y2", 4), c("series", 1), c("smallmult", 1), v("tooltips", 4)], (10.0, 9.0)),
    ("pie", ROUND, (10.0, 9.0)),
    ("donut", ROUND, (10.0, 9.0)),
    ("treemap", &[c("groups", 4), c("series", 1), v("values", 1), v("tooltips", 4)], (10.0, 9.0)),
    ("scatter", &[c("groups", 1), v("x", 1), v("y", 1), c("series", 1), v("size", 1), c("play", 1), v("tooltips", 4)], (10.0, 9.0)),
    ("slicer", &[c("groups", 8)], (4.0, 6.0)),
];

pub(crate) fn wells_json() -> Json {
    TYPES.iter().map(|(name, wells, _)| (name.to_string(), json!(wells))).collect::<Map<_, _>>().into()
}

/// `tipo: pozo, pozo` de cada visual, para que el modelo no tenga que fallar para descubrirlos.
pub(crate) fn wells_hint() -> String {
    let list: Vec<String> = TYPES.iter().map(|(name, wells, _)| format!("{name}: {}", wells.iter().map(|w| w.0).collect::<Vec<_>>().join(", "))).collect();
    list.join("; ")
}

pub(crate) fn known_well(well: &str) -> bool {
    TYPES.iter().any(|t| t.1.iter().any(|w| w.0 == well))
}

pub(crate) fn type_names() -> Vec<&'static str> {
    TYPES.iter().map(|t| t.0).collect()
}

fn alias(well: &str) -> &str {
    match well {
        "category" => "groups",
        "legend" => "series",
        other => other,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }

    fn of(j: &Json) -> Option<Rect> {
        Some(Rect { x: j["x"].as_f64()?, y: j["y"].as_f64()?, w: j["w"].as_f64()?, h: j["h"].as_f64()? })
    }
}

/// Primer hueco libre, por filas; si la pagina esta llena, debajo de todo.
fn place(taken: &[Rect], w: f64, h: f64, columns: f64, rows: f64) -> Rect {
    let mut y = 0.0;
    while y + h <= rows {
        let mut x = 0.0;
        while x + w <= columns {
            let r = Rect { x, y, w, h };
            if !taken.iter().any(|t| r.overlaps(t)) {
                return r;
            }
            x += 0.5;
        }
        y += 0.5;
    }
    Rect { x: 0.0, y: taken.iter().fold(0.0, |m, t| f64::max(m, t.y + t.h)), w, h }
}

impl Project {
    /// Un campo del pozo, ya en la forma que guarda el informe.
    fn item(&self, reference: &str, kind: &str, label: &str) -> Result<Json, Fail> {
        let (table, name) = split_ref(reference);
        let measure = self.app.model.measure_list().into_iter().find(|m| same(&m.0, name));
        let column = self.column(reference);
        if let (Ok((t, col)), true) = (&column, table.is_some()) {
            if kind == "col" {
                return Ok(json!({"table": t, "column": col}));
            }
            let values = self.app.model.tables.iter().find(|x| &x.name == t).and_then(|x| x.col(col)).expect("validada");
            let number = matches!(values.iter().find(|x| **x != Value::Blank), Some(Value::Num(_) | Value::Currency(_) | Value::Int(_)));
            if !number {
                return Err(Fail::new(
                    format!("El pozo «{label}» no admite la columna de texto {reference}."),
                    "Usa una medida o una columna numérica; el texto va en groups.",
                ));
            }
            let summarize = self.app.meta["cols"][format!("{t}[{col}]")]["summarize"].as_str().unwrap_or("").to_ascii_lowercase();
            let agg = match summarize.as_str() {
                "average" | "avg" => "AVERAGE",
                "min" => "MIN",
                "max" => "MAX",
                "count" => "COUNT",
                "distinctcount" | "countd" => "DISTINCTCOUNT",
                _ => "SUM",
            };
            return Ok(json!({"type": "agg", "agg": agg, "table": t, "column": col}));
        }
        match measure {
            Some(m) if kind == "val" => Ok(json!({"type": "measure", "name": m.0})),
            Some(_) => Err(Fail::new(format!("El pozo «{label}» no admite medidas."), "Usa una columna Tabla[Columna].")),
            None => Err(Fail::new(format!("No existe {reference}."), "Usa una de estas referencias.")
                .options(closest(reference, self.references()))),
        }
    }

    pub(crate) fn visual(&self, spec: &Json) -> Result<(Json, (f64, f64), Option<Rect>), Fail> {
        let ty = arg(spec, "type")?;
        let Some((ty, wells, size)) = TYPES.iter().find(|t| t.0 == ty) else {
            return Err(Fail::new(format!("Tipo de visual no admitido: {ty}."), "Usa uno de estos tipos.")
                .options(type_names().into_iter().map(String::from).collect()));
        };
        let title = crate::ai_proposals::clean(&json!(arg(spec, "title")?), 256)
            .map_err(|_| Fail::new("Título no válido.", "Usa texto sin HTML ni URL."))?;
        let fields = spec["fields"].as_object().filter(|f| !f.is_empty()).ok_or_else(|| {
            Fail::new("Faltan los campos del visual.", "Envía fields: {pozo: referencia o lista}.")
        })?;
        let mut out = Map::new();
        for (key, value) in fields {
            let Some(&(name, kind, max)) = wells.iter().find(|w| w.0 == alias(key)) else {
                return Err(Fail::new(format!("«{ty}» no admite el pozo «{key}»."), "Usa uno de estos pozos.")
                    .options(wells.iter().map(|w| w.0.to_string()).collect()));
            };
            let refs = value.as_array().map_or(std::slice::from_ref(value), Vec::as_slice);
            if refs.len() > max {
                return Err(Fail::new(format!("«{name}» admite {max} campo(s)."), "Quita campos."));
            }
            let items = refs.iter()
                .map(|r| {
                    let reference = r.as_str().ok_or_else(|| Fail::new("Cada campo es un texto.", "Usa Tabla[Columna] o [Medida]."))?;
                    self.item(reference, kind, name)
                })
                .collect::<Result<Vec<_>, _>>()?;
            out.insert(name.to_string(), Json::Array(items));
        }
        let position = match &spec["position"] {
            Json::Null => None,
            p => Some(Rect::of(p).filter(|r| r.x >= 0.0 && r.y >= 0.0 && r.w >= 2.0 && r.h >= 2.0 && r.x + r.w <= 1000.0 && r.y + r.h <= 10000.0)
                .ok_or_else(|| Fail::new("Posición no válida.", "Usa x, y, w, h en celdas (w y h de 2 o más), o no envíes position."))?),
        };
        let visual = json!({"type": ty, "fields": out, "format": {"title": {"text": title}}, "filters": [], "interactions": {}});
        Ok((visual, *size, position))
    }

    fn pages(&self) -> &[Json] {
        self.app.report["pages"].as_array().map_or(&[], Vec::as_slice)
    }

    fn new_id(&self, prefix: &str) -> String {
        let used = self.app.report.to_string();
        (1..).map(|i| format!("{prefix}{i}")).find(|id| !used.contains(&format!("\"{id}\""))).expect("siempre hay uno libre")
    }

    /// Añade un visual a una pagina; devuelve id y posicion.
    fn add_to(&mut self, page: usize, spec: (Json, (f64, f64), Option<Rect>)) -> Json {
        let (mut visual, size, position) = spec;
        let id = self.new_id("mcpv");
        let p = &mut self.app.report["pages"][page];
        let columns = p["size"]["w"].as_f64().or(p["pbi"]["width"].as_f64()).unwrap_or(1280.0) / 64.0;
        let rows = p["size"]["h"].as_f64().or(p["pbi"]["height"].as_f64()).unwrap_or(720.0) / 32.0;
        let taken: Vec<Rect> = p["visuals"].as_array().into_iter().flatten().filter_map(Rect::of).collect();
        // el tamaño esta pensado sobre 20 columnas: escala con la pagina
        let scale = columns / 20.0;
        let r = position.unwrap_or_else(|| place(&taken, size.0 * scale, size.1 * scale.min(1.34), columns, rows));
        visual["id"] = json!(id);
        for (key, value) in [("x", r.x), ("y", r.y), ("w", r.w), ("h", r.h)] {
            visual[key] = json!(value);
        }
        if !p["visuals"].is_array() {
            p["visuals"] = json!([]);
        }
        p["visuals"].as_array_mut().expect("lista").push(visual);
        json!({"id": id, "position": {"x": r.x, "y": r.y, "w": r.w, "h": r.h}})
    }

    pub(crate) fn create_page(&mut self, args: &Json) -> Outcome {
        self.need_open()?;
        let name = name_of(args, "name")?;
        let specs = args["visuals"].as_array().ok_or_else(|| Fail::new("Falta «visuals».", "Envía una lista (puede estar vacía)."))?;
        if specs.len() > MAX_VISUALS {
            return Err(Fail::new("Máximo 12 visuales por página.", "Reparte en dos páginas."));
        }
        let visuals = specs.iter().map(|s| self.visual(s)).collect::<Result<Vec<_>, _>>()?;
        let existing = self.pages().iter().position(|p| p["name"].as_str().is_some_and(|n| same(n, &name)));
        if existing.is_some() && args["replace"].as_bool() != Some(true) {
            return Err(Fail::new(format!("Ya existe la página «{name}»."), "Usa otro nombre o replace: true."));
        }
        // la pagina en blanco inicial de un proyecto recien creado se aprovecha
        let blank = existing.or_else(|| {
            let pages = self.pages();
            (pages.len() == 1 && pages[0]["name"] == "Página 1" && pages[0]["visuals"].as_array().is_some_and(Vec::is_empty)).then_some(0)
        });
        let id = self.new_id("mcpp");
        let mut page = crate::empty_report(false)["pages"][0].clone();
        if let Some(first) = self.pages().first() {
            for key in ["size", "pbi"] {
                if !first[key].is_null() {
                    page[key] = first[key].clone();
                }
            }
        }
        page["id"] = json!(id);
        page["name"] = json!(name);
        if !self.app.report["pages"].is_array() {
            self.app.report["pages"] = json!([]);
        }
        let pages = self.app.report["pages"].as_array_mut().expect("lista");
        let index = match blank {
            Some(i) => {
                pages[i] = page;
                i
            }
            None => {
                pages.push(page);
                pages.len() - 1
            }
        };
        let placed: Vec<Json> = visuals.into_iter().map(|v| self.add_to(index, v)).collect();
        self.changed();
        Ok(json!({"page": id, "name": name, "visuals": placed}))
    }

    pub(crate) fn page_index(&self, wanted: &str) -> Result<usize, Fail> {
        // primero los selectores publicados, en toda la lista; el nombre solo si es unico
        let named: Vec<usize> = self.pages().iter()
            .enumerate()
            .filter(|(_, p)| p["name"].as_str().is_some_and(|n| same(n, wanted)))
            .map(|(i, _)| i)
            .collect();
        let selected = super::tools::selectors(self.pages()).iter().position(|id| id == wanted);
        if selected.is_none() && named.len() > 1 {
            return Err(Fail::new("Varias páginas tienen ese nombre.", "Indica en page el id que da get_schema."));
        }
        selected
            .or_else(|| named.first().copied())
            .ok_or_else(|| {
                let marked = self.privacy().values(&self.app);
                let names = self.pages().iter().filter_map(|p| p["name"].as_str().filter(|n| !crate::sensitive::quotes(&marked, n)).map(String::from)).collect();
                Fail::new(format!("No existe la página «{wanted}»."), "Usa una de estas o create_page.").options(closest(wanted, names))
            })
    }

    pub(crate) fn add_visual(&mut self, args: &Json) -> Outcome {
        self.need_open()?;
        let wanted = arg(args, "page")?;
        let index = self.page_index(wanted)?;
        let visual = self.visual(args)?;
        let placed = self.add_to(index, visual);
        self.changed();
        Ok(placed)
    }

    /// Columnas sensibles que un archivo guardado sigue conteniendo.
    pub(crate) fn sensitive_columns(&self) -> Vec<String> {
        let private = ai::analyze(&self.app);
        self.app.model.tables.iter()
            .flat_map(|t| t.cols.iter().filter(|c| private.column(&t.name, &c.0)).map(|c| format!("{}[{}]", t.name, c.0)))
            .collect()
    }
}
