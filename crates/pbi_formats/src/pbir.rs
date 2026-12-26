//! PBIR (`Report/definition/**`) reader. Layout observed in notes/01-formats.md; unknown fields stay in `raw`.

use crate::Pbix;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Visual {
    pub name: String,
    /// `visual.visualType`; `None` for visual groups.
    pub visual_type: Option<String>,
    pub is_group: bool,
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct Page {
    pub name: String,
    pub display_name: String,
    pub width: f64,
    pub height: f64,
    pub visuals: Vec<Visual>,
}

#[derive(Debug)]
pub struct PbirReport {
    pub page_order: Vec<String>,
    pub pages: Vec<Page>,
}

fn json(p: &Pbix, name: &str) -> Option<Value> {
    serde_json::from_str(p.read_text_utf8(name)?.trim_start_matches('\u{feff}')).ok()
}

impl PbirReport {
    /// Returns `None` when the archive has no PBIR layout.
    pub fn read(p: &Pbix) -> Option<Self> {
        const D: &str = "Report/definition/";
        let order = json(p, &format!("{D}pages/pages.json"))?;
        let page_order: Vec<String> = order["pageOrder"].as_array()?.iter().filter_map(|v| v.as_str().map(String::from)).collect();
        let mut pages = Vec::new();
        for id in &page_order {
            let pj = json(p, &format!("{D}pages/{id}/page.json"))?;
            let prefix = format!("{D}pages/{id}/visuals/");
            let mut ids: Vec<&str> = p.parts.iter().filter_map(|x| x.name.strip_prefix(&prefix)?.strip_suffix("/visual.json")).collect();
            ids.sort();
            let visuals = ids
                .into_iter()
                .filter_map(|v| {
                    let raw = json(p, &format!("{prefix}{v}/visual.json"))?;
                    Some(Visual {
                        name: raw["name"].as_str().unwrap_or(v).to_string(),
                        visual_type: raw["visual"]["visualType"].as_str().map(String::from),
                        is_group: raw.get("visualGroup").is_some(),
                        raw,
                    })
                })
                .collect();
            pages.push(Page {
                name: pj["name"].as_str().unwrap_or(id).to_string(),
                display_name: pj["displayName"].as_str().unwrap_or("").to_string(),
                width: pj["width"].as_f64().unwrap_or(0.0),
                height: pj["height"].as_f64().unwrap_or(0.0),
                visuals,
            });
        }
        Some(PbirReport { page_order, pages })
    }
}
