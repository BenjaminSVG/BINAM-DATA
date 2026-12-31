//! INFO.* DAX functions: model metadata as tables. Column names and order are the engine's (info_cols.rs, generated from its output);
//! rows come from what the in-memory model holds (tables, columns, measures, relationships, calculation groups, and security roles). Everything else is
//! returned empty (right columns, no rows), which is what the engine returns for a model without that kind of object.
//! Model metadata the model does not derive from its data (hierarchies, levels, partitions, data sources, expressions, KPIs, annotations)
//! comes from `Model::info_meta` (key = function name without `INFO.`, value = rows `{column: value}`; see oracle/export_info_meta.py;
//! Binam Data user hierarchies in the project's `meta.hierarchies` become HIERARCHIES/LEVELS). Without it: no hierarchies, data sources,
//! expressions, KPIs or annotations, and one partition per table (what the engine returns for an imported model of the same shape).
//! INFO.FUNCTIONS is engine metadata independent of the model (info_functions.json, oracle/gen_info_functions.py).
//! Verified against the live engine for the columns listed in tests/m10.rs (oracle/info_cases.py).

use super::*;
use crate::info_cols::INFO_COLS;
use crate::tables::{Lineage, Tbl};

/// Name of the hidden row-number column every engine table has.
pub(crate) const ROW_NUMBER: &str = "RowNumber-2662979B-1795-4F74-8F37-6A1BA8059B61";

pub(crate) fn is_info_fn(f: &str) -> bool {
    INFO_COLS.iter().any(|c| c.0 == f)
}

/// Engine data type code of a column, inferred from its values.
fn type_code(col: &[Value]) -> i64 {
    match col.iter().find(|v| **v != Value::Blank) {
        Some(Value::Currency(_)) => 10,
        Some(Value::Num(_) | Value::Int(_)) if col.iter().all(|v| matches!(v, Value::Num(n) if n.fract() == 0.0) || matches!(v, Value::Blank | Value::Int(_))) => 6,
        Some(Value::Num(_) | Value::Int(_)) => 8,
        Some(Value::Date(_)) => 9,
        Some(Value::Bool(_)) => 11,
        _ => 2,
    }
}

fn type_name(code: i64) -> &'static str {
    match code {
        6 => "Integer",
        8 => "Double",
        9 => "DateTime",
        10 => "Decimal",
        11 => "Boolean",
        20 => "Variant",
        _ => "Text",
    }
}

/// Compatibility level of the model when `info_meta._compat` is absent: 1606, what Desktop 2.160 measured on a copy of an Binam Data model (notes/44).
const DEFAULT_COMPAT: i64 = 1606;

/// Lowest compatibility level at which the engine answers these INFO functions: the lowest level measured to work (1702; 1606 fails),
/// and 1000000 for EXCLUDEDARTIFACTS (its object cannot even be created below that). Levels in between were not measured.
fn new_info_min_compat(f: &str) -> Option<i64> {
    match f {
        "INFO.CALENDARS" | "INFO.CALENDARCOLUMNGROUPS" | "INFO.CALENDARCOLUMNREFERENCES" | "INFO.USERDEFINEDFUNCTIONS" => Some(1702),
        "INFO.EXCLUDEDARTIFACTS" => Some(1_000_000),
        _ => None,
    }
}

const FUNCTIONS_JSON: &str = include_str!("info_functions.json");

/// Binam Data user hierarchies (`[{table, name, levels: [column, ...]}]`) as `info_meta` rows; Null when there are none.
pub(crate) fn meta_from_user_hierarchies(h: &Json) -> Json {
    let Some(a) = h.as_array().filter(|a| !a.is_empty()) else { return Json::Null };
    let (mut hs, mut ls) = (vec![], vec![]);
    for x in a {
        let (t, n) = (x["table"].as_str().unwrap_or(""), x["name"].as_str().unwrap_or(""));
        hs.push(serde_json::json!({ "TableID": format!("@t:{t}"), "Name": n, "IsHidden": false, "State": 1, "HideMembers": 0 }));
        for (i, c) in x["levels"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).enumerate() {
            let name = x["levelNames"][i].as_str().unwrap_or(c);
            ls.push(serde_json::json!({ "HierarchyID": format!("@h:{t}|{n}"), "Ordinal": i, "Name": name, "ColumnID": format!("@c:{t}|{c}") }));
        }
    }
    serde_json::json!({ "HIERARCHIES": hs, "LEVELS": ls, "_user": true })
}

/// Deterministic GUID-shaped name suffix for a table's default partition (the engine names it `Table-<guid>`).
fn guid_of(s: &str) -> String {
    let mut h: u128 = 0x6c62272e07bb014262b821756295c58d;
    for b in s.bytes() {
        h = (h ^ b as u128).wrapping_mul(0x0000000001000000000000000000013b);
    }
    let x = format!("{h:032x}");
    format!("{}-{}-4{}-a{}-{}", &x[0..8], &x[8..12], &x[13..16], &x[17..20], &x[20..32])
}

mod dependencies;
mod roles;

struct Obj {
    tables: Vec<(i64, String)>,
}

pub(crate) fn project_info_meta(meta: &Json) -> Json {
    Json::Object(["cols", "measures", "tables", "rels", "storage"].into_iter().filter_map(|bucket| {
        let entries = meta[bucket].as_object()?;
        let by_name = entries.iter().map(|(name, value)| (name.to_lowercase(), value.clone())).collect();
        Some((bucket.to_owned(), Json::Object(by_name)))
    }).collect())
}

impl Model {
    pub fn set_info_project_meta(&mut self, meta: &Json) {
        self.info_project_meta = project_info_meta(meta);
    }

    /// Relationships as the engine lists them: a pair A.c -> B.c' / B.c' -> A.c is one bidirectional one-to-one relationship.
    fn info_relationships(&self) -> Vec<(usize, bool)> {
        let mut out: Vec<(usize, bool)> = vec![];
        'r: for (i, r) in self.rels.iter().enumerate() {
            for (j, o) in out.iter_mut().enumerate() {
                let _ = j;
                let q = &self.rels[o.0];
                if q.from.0.eq_ignore_ascii_case(&r.to.0) && q.from.1.eq_ignore_ascii_case(&r.to.1) && q.to.0.eq_ignore_ascii_case(&r.from.0) && q.to.1.eq_ignore_ascii_case(&r.from.1) {
                    o.1 = true;
                    continue 'r;
                }
            }
            out.push((i, false));
        }
        out
    }

    pub(crate) fn info_table(&self, f: &str) -> R<Option<Tbl>> {
        let Some((_, spec)) = INFO_COLS.iter().find(|c| c.0 == f) else { return Ok(None) };
        // calendars, exclusions and user-defined functions exist only above a compatibility level (notes/44); `_compat` in `info_meta` sets it
        if let Some(min) = new_info_min_compat(f) {
            if self.info_meta["_compat"].as_i64().unwrap_or(DEFAULT_COMPAT) < min {
                return crate::scalar::dax_err("The operation cannot be performed because it references an object or property that is unavailable in the current edition of the server or the compatibility level of the database.");
            }
        }
        let cols: Vec<(String, Lineage)> = spec.iter().map(|c| (c.0.to_string(), None)).collect();
        let stride = self.tables.iter().map(|t| t.cols.len() as i64 + 2).max().unwrap_or(0).max(100);
        let table_id = |i: usize| 1000 + stride * i as i64;
        let obj = Obj { tables: self.tables.iter().enumerate().map(|(i, t)| (table_id(i), t.name.clone())).collect() };
        let tid = |name: &str| obj.tables.iter().find(|t| t.1.eq_ignore_ascii_case(name)).map_or(Value::Blank, |t| Value::Num(t.0 as f64));
        let cid = |t: &str, c: &str| -> Value {
            let Some(tab) = self.tables.iter().position(|x| x.name.eq_ignore_ascii_case(t)) else { return Value::Blank };
            let k = self.tables[tab].cols.iter().position(|x| x.0.eq_ignore_ascii_case(c));
            Value::Num((table_id(tab) + 1 + k.map_or(0, |k| k as i64 + 1)) as f64)
        };
        let blank_row = || -> Vec<Value> { spec.iter().map(|c| if c.1 == 'B' { Value::Bool(false) } else { Value::Blank }).collect() };
        let mk = |pairs: Vec<(&str, Value)>| -> Vec<Value> {
            let mut r = blank_row();
            for (n, v) in pairs {
                if let Some(p) = spec.iter().position(|c| c.0 == n) {
                    r[p] = v;
                }
            }
            r
        };
        let num = |n: i64| Value::Num(n as f64);
        let st = |s: &str| Value::Str(s.to_string().into());
        let string = |v: &Json| v.as_str().map_or(Value::Blank, st);
        let mut rows: Vec<Vec<Value>> = vec![];
        // every table's columns, the hidden row-number column first
        // heuristic (the model carries no visibility flags): key columns, sort-helper columns and every column of a fact table
        // (a table that only points at others) are hidden, as in the engine's AdventureWorks model
        let rel_list = self.info_relationships();
        let is_fact = |t: &str| {
            rel_list.iter().any(|&(i, both)| !both && self.rels[i].from.0.eq_ignore_ascii_case(t)) && !rel_list.iter().any(|&(i, both)| !both && self.rels[i].to.0.eq_ignore_ascii_case(t))
        };
        let attribute_id = |column_id: i64| num(-column_id);
        let col_rows = |view: bool| -> Vec<Vec<Value>> {
            let mut out = vec![];
            for (ti, t) in self.tables.iter().enumerate() {
                let base = table_id(ti);
                let mut push = |k: i64, name: &str, code: i64, ty: i64, hidden: bool| {
                    let id = num(base + 1 + k);
                    // engine metadata (when the export carries it) wins over what the values suggest
                    let key = (t.name.to_lowercase(), name.to_lowercase());
                    let meta = self.col_meta.get(&key);
                    let props = &self.info_project_meta["cols"][format!("{}[{}]", key.0, key.1)];
                    let (code, ty, hidden) = meta.map_or((code, ty, hidden), |m| (m.type_code, m.kind, m.hidden));
                    let expr = meta.and_then(|m| m.expr.as_deref()).or_else(|| props["expr"].as_str());
                    let ty = if ty == 1 && expr.is_some() { 2 } else { ty };
                    let hidden = props["hidden"].as_bool().unwrap_or(hidden);
                    let kind = ["", "Data", "Calculated", "RowNumber"][ty as usize];
                    let type_str = meta.map_or_else(|| type_name(code).to_string(), |m| m.type_name.clone());
                    let source = match meta {
                        Some(m) => (if view { &m.source } else { &m.info_source }).clone().map_or(Value::Blank, |s| st(&s)),
                        None => if ty == 3 && view || ty == 1 { st(name) } else { Value::Blank },
                    };
                    let expr = expr.map_or(Value::Blank, st);
                    // user data category (meta) and the key column of a marked date table
                    let ucat = self.data_cat.get(&key).map(String::as_str).or_else(|| props["cat"].as_str());
                    let is_date_key = self.date_tables.get(&t.name.to_lowercase()).is_some_and(|c| c.eq_ignore_ascii_case(name));
                    let sort_by = self.sort_by.get(&key).map(|(_, by)| by.as_str()).or_else(|| props["sortby"].as_str());
                    let mut fields = if view {
                        let summarize = match props["summarize"].as_str() {
                            Some("none") => st("None"),
                            Some("sum") => st("Sum"),
                            Some("min") => st("Min"),
                            Some("max") => st("Max"),
                            Some("count") => st("Count"),
                            Some("average") => st("Average"),
                            Some("distinctcount") => st("DistinctCount"),
                            _ => Value::Blank,
                        };
                        vec![("Name", st(name)), ("Table", st(&t.name)), ("DataType", st(&type_str)),
                            ("DataCategory", st(if ty == 3 { "RowNumber" } else { ucat.unwrap_or("Regular") })),
                            ("Type", st(kind)), ("SortByColumn", sort_by.map_or(Value::Blank, st)), ("SummarizeBy", summarize)]
                    } else {
                        vec![("TableID", num(base)), ("ExplicitName", st(name)), ("AttributeHierarchyID", attribute_id(base + 1 + k)),
                            ("ExplicitDataType", num(code)), ("DataCategory", ucat.map_or(Value::Blank, st)),
                            ("State", num(1)), ("Type", num(ty))]
                    };
                    fields.extend([("ID", id), ("IsKey", Value::Bool(is_date_key)), ("IsHidden", Value::Bool(hidden)),
                        ("SourceColumn", source), ("Expression", expr), ("IsAvailableInMDX", Value::Bool(true)),
                        ("FormatString", string(&props["fmt"]["s"])), ("Description", string(&props["desc"])),
                        ("DisplayFolder", string(&props["folder"]))]);
                    out.push(mk(fields));
                };
                push(0, ROW_NUMBER, 6, 3, true);
                for (k, (n, v)) in t.cols.iter().enumerate() {
                    push(k as i64 + 1, n, type_code(v), 1, n.ends_with("Key") || n == "Sorting" || is_fact(&t.name));
                }
            }
            out
        };
        match f {
            "INFO.ROLES" | "INFO.TABLEPERMISSIONS" | "INFO.COLUMNPERMISSIONS" | "INFO.ROLEMEMBERSHIPS" => {
                rows = roles::rows(f, &self.role_defs, tid, |table, column| {
                    if self.tables.iter().any(|t| t.name.eq_ignore_ascii_case(table) && t.col(column).is_some()) {
                        cid(table, column)
                    } else {
                        Value::Blank
                    }
                }, mk);
            }
            "INFO.ATTRIBUTEHIERARCHIES" => {
                for (i, table) in self.tables.iter().enumerate() {
                    for offset in 0..=table.cols.len() {
                        let id = table_id(i) + 1 + offset as i64;
                        rows.push(mk(vec![("ID", attribute_id(id)), ("ColumnID", num(id)), ("State", num(1))]));
                    }
                }
            }
            "INFO.CALCDEPENDENCY" | "INFO.DEPENDENCIES" => {
                rows = self.info_dependencies(&rel_list);
            }
            "INFO.CULTURES" => {
                if let Some(name) = self.info_meta["_culture"].as_str() {
                    rows.push(mk(vec![("ID", num(1)), ("ModelID", num(1)), ("Name", st(name))]));
                }
            }
            "INFO.TABLES" | "INFO.VIEW.TABLES" => {
                for (i, t) in self.tables.iter().enumerate() {
                    let id = num(table_id(i));
                    let group = self.calc_groups.iter().position(|g| g.table.eq_ignore_ascii_case(&t.name));
                    let key = t.name.to_lowercase();
                    let props = &self.info_project_meta["tables"][&key];
                    let tcat = if self.date_tables.contains_key(&key) { st("Time") } else { Value::Blank };
                    let mut fields = if f == "INFO.TABLES" {
                        vec![("ModelID", num(1)), ("CalculationGroupID", group.map_or(Value::Blank, |g| num(5000 + g as i64))),
                            ("SystemFlags", num(0)), ("AlternateSourcePrecedence", num(0))]
                    } else {
                        let mode = match self.info_project_meta["storage"][&key]["mode"].as_str() {
                            Some(s) if s.eq_ignore_ascii_case("directquery") => "DirectQuery",
                            Some(s) if s.eq_ignore_ascii_case("dual") => "Dual",
                            _ => "Import",
                        };
                        vec![("StorageMode", st(mode)), ("CalculationGroupPrecedence", group.map_or(Value::Blank, |g| num(self.calc_groups[g].prec))),
                            ("Expression", string(&props["expr"]))]
                    };
                    fields.extend([("ID", id), ("Name", st(&t.name)), ("DataCategory", tcat), ("Description", string(&props["desc"])),
                        ("IsHidden", Value::Bool(props["hidden"] == true))]);
                    rows.push(mk(fields));
                }
            }
            "INFO.COLUMNS" => rows = col_rows(false),
            "INFO.VIEW.COLUMNS" => rows = col_rows(true),
            "INFO.MEASURES" | "INFO.VIEW.MEASURES" => {
                for (i, (name, home, expr)) in self.measure_list().into_iter().enumerate() {
                    let id = num(2000 + i as i64);
                    let props = &self.info_project_meta["measures"][name.to_lowercase()];
                    let mut fields = if f == "INFO.MEASURES" {
                        vec![("TableID", tid(&home)), ("DataType", num(20)), ("State", num(1))]
                    } else {
                        vec![("Table", st(&home)), ("DataType", st("Variant")), ("State", st("Valid")),
                            ("FormatStringDefinition", string(&props["extra"]["formatStringDefinition"]["json"]["expression"]))]
                    };
                    fields.extend([("ID", id), ("Name", st(&name)), ("Expression", st(&expr)),
                        ("FormatString", string(&props["fmt"]["s"])), ("Description", string(&props["desc"])),
                        ("DisplayFolder", string(&props["folder"])), ("IsHidden", Value::Bool(props["hidden"] == true))]);
                    rows.push(mk(fields));
                }
            }
            "INFO.RELATIONSHIPS" | "INFO.VIEW.RELATIONSHIPS" => {
                for (n, (i, both)) in self.info_relationships().into_iter().enumerate() {
                    let r = &self.rels[i];
                    let id = num(3000 + n as i64);
                    let one_to_one = both;
                    let both = one_to_one || r.both; // varios a uno bidireccional (notes/68 R111)
                    let name = dependencies::relationship_name(r);
                    let mut extra = None;
                    rows.push(if f == "INFO.RELATIONSHIPS" {
                        mk(vec![("ID", id), ("Name", st(&name)), ("ModelID", num(1)), ("IsActive", Value::Bool(r.active)), ("Type", num(1)), ("CrossFilteringBehavior", num(if both { 2 } else { 1 })), ("FromTableID", tid(&r.from.0)), ("FromColumnID", cid(&r.from.0, &r.from.1)), ("FromCardinality", num(if one_to_one { 1 } else { 2 })), ("ToTableID", tid(&r.to.0)), ("ToColumnID", cid(&r.to.0, &r.to.1)), ("ToCardinality", num(1)), ("State", num(1))])
                    } else {
                        let key = format!("{}[{}]>{}[{}]", r.from.0, r.from.1, r.to.0, r.to.1).to_lowercase();
                        let security = st(if self.info_project_meta["rels"][key]["sec"] == true { "BothDirections" } else { "OneDirection" });
                        let arrow = if one_to_one { "1[<->]1" } else if both { "*[<->]1" } else { "*[<-]1" };
                        if one_to_one {
                            // the engine's view lists a one-to-one relationship in both directions
                            let rid = num(3000 + n as i64);
                            extra = Some(mk(vec![
                                ("ID", rid),
                                ("Name", st(&name)),
                                ("Relationship", st(&format!("'{}'[{}] {arrow} '{}'[{}]", r.to.0, r.to.1, r.from.0, r.from.1))),
                                ("IsActive", Value::Bool(r.active)),
                                ("CrossFilteringBehavior", st("BothDirections")),
                                ("FromTable", st(&r.to.0)),
                                ("FromColumn", st(&r.to.1)),
                                ("FromCardinality", st("One")),
                                ("ToTable", st(&r.from.0)),
                                ("ToColumn", st(&r.from.1)),
                                ("ToCardinality", st("One")),
                                ("State", st("Ready")),
                                ("SecurityFilteringBehavior", security.clone()),
                            ]));
                        }
                        mk(vec![
                            ("ID", id),
                            ("Name", st(&name)),
                            ("Relationship", st(&format!("'{}'[{}] {arrow} '{}'[{}]", r.from.0, r.from.1, r.to.0, r.to.1))),
                            ("IsActive", Value::Bool(r.active)),
                            ("CrossFilteringBehavior", st(if both { "BothDirections" } else { "OneDirection" })),
                            ("FromTable", st(&r.from.0)),
                            ("FromColumn", st(&r.from.1)),
                            ("FromCardinality", st(if one_to_one { "One" } else { "Many" })),
                            ("ToTable", st(&r.to.0)),
                            ("ToColumn", st(&r.to.1)),
                            ("ToCardinality", st("One")),
                            ("State", st("Ready")),
                            ("SecurityFilteringBehavior", security),
                        ])
                    });
                    rows.extend(extra);
                }
            }
            "INFO.CALCULATIONGROUPS" => {
                for (g, cg) in self.calc_groups.iter().enumerate() {
                    rows.push(mk(vec![("ID", num(5000 + g as i64)), ("TableID", tid(&cg.table)), ("Precedence", num(cg.prec))]));
                }
            }
            "INFO.CALCULATIONITEMS" => {
                for (g, cg) in self.calc_groups.iter().enumerate() {
                    for (k, (n, e)) in cg.items.iter().enumerate() {
                        let id = 6000 + 100 * g as i64 + k as i64;
                        rows.push(mk(vec![("ID", num(id)), ("CalculationGroupID", num(5000 + g as i64)), ("FormatStringDefinitionID", if cg.fmts.contains_key(n) { num(id + 50_000) } else { Value::Blank }), ("Name", st(n)), ("Expression", st(e)), ("State", num(1)), ("Ordinal", num(k as i64))]));
                    }
                }
            }
            // dynamic format string of a calculation item: ObjectType 47 (measured in Desktop 2.159, notes/17)
            "INFO.FORMATSTRINGDEFINITIONS" => {
                for (g, cg) in self.calc_groups.iter().enumerate() {
                    for (k, (n, _)) in cg.items.iter().enumerate() {
                        if let Some(f) = cg.fmts.get(n) {
                            let id = 6000 + 100 * g as i64 + k as i64;
                            rows.push(mk(vec![("ID", num(id + 50_000)), ("ObjectID", num(id)), ("ObjectType", num(47)), ("Expression", st(f)), ("State", num(1))]));
                        }
                    }
                }
            }
            "INFO.FUNCTIONS" => {
                let all: Vec<Vec<Json>> = serde_json::from_str(FUNCTIONS_JSON).unwrap_or_default();
                for r in all {
                    rows.push(r.iter().map(|v| match v { Json::Null => Value::Blank, Json::Number(n) => Value::Num(n.as_f64().unwrap_or(0.0)), Json::String(s) => st(s), Json::Bool(b) => Value::Bool(*b), _ => Value::Blank }).collect());
                }
            }
            "INFO.HIERARCHIES" | "INFO.LEVELS" | "INFO.PARTITIONS" | "INFO.DATASOURCES" | "INFO.EXPRESSIONS" | "INFO.KPIS" | "INFO.ANNOTATIONS" | "INFO.CALENDARS" | "INFO.CALENDARCOLUMNGROUPS" | "INFO.CALENDARCOLUMNREFERENCES" | "INFO.EXCLUDEDARTIFACTS" | "INFO.USERDEFINEDFUNCTIONS" => {
                let key = &f["INFO.".len()..];
                let base = match key { "HIERARCHIES" => 7000, "LEVELS" => 7500, "DATASOURCES" => 8000, "PARTITIONS" => 8200, "EXPRESSIONS" => 8700, "KPIS" => 8800, "CALENDARS" => 9100, "CALENDARCOLUMNGROUPS" => 9200, "CALENDARCOLUMNREFERENCES" => 9300, "EXCLUDEDARTIFACTS" => 9400, "USERDEFINEDFUNCTIONS" => 9500, _ => 9000 };
                let hier_keys: Vec<String> = self.info_meta["HIERARCHIES"].as_array().map_or(vec![], |a| a.iter().map(|h| format!("{}|{}", h["TableID"].as_str().unwrap_or("").trim_start_matches("@t:"), h["Name"].as_str().unwrap_or("")).to_lowercase()).collect());
                let mnames: Vec<String> = if matches!(key, "KPIS" | "ANNOTATIONS") { self.measure_list().into_iter().map(|m| m.0.to_lowercase()).collect() } else { vec![] };
                let resolve = |col: &str, ty: char, v: &Json| -> Value {
                    if let (Some(s), "TableID" | "ColumnID" | "MeasureID" | "HierarchyID" | "ObjectID" | "ParameterValuesColumnID") = (v.as_str(), col) {
                        let pair = |x: &str| x.split_once('|').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
                        if let Some(n) = s.strip_prefix("@t:") {
                            return tid(n);
                        } else if let Some(n) = s.strip_prefix("@c:") {
                            let (t, c) = pair(n);
                            return cid(&t, &c);
                        } else if let Some(n) = s.strip_prefix("@m:") {
                            return mnames.iter().position(|m| *m == n.to_lowercase()).map_or(Value::Blank, |i| num(2000 + i as i64));
                        } else if let Some(n) = s.strip_prefix("@h:") {
                            return hier_keys.iter().position(|h| *h == n.to_lowercase()).map_or(Value::Blank, |i| num(7000 + i as i64));
                        }
                    }
                    match v {
                        Json::Number(n) => Value::Num(n.as_f64().unwrap_or(0.0)),
                        Json::Bool(b) => Value::Bool(*b),
                        Json::String(s) if ty == 'D' => parse_iso(s).map_or(Value::Blank, Value::Date),
                        Json::String(s) => st(s),
                        _ => Value::Blank,
                    }
                };
                let default_parts: Vec<Json>;
                let src: &[Json] = match self.info_meta[key].as_array() {
                    Some(a) => a,
                    None if key == "PARTITIONS" => {
                        default_parts = self
                            .tables
                            .iter()
                            .map(|t| {
                                let calc = self.calc_groups.iter().any(|g| g.table.eq_ignore_ascii_case(&t.name));
                                serde_json::json!({ "TableID": format!("@t:{}", t.name), "Name": if calc { format!("Partition_{}", t.name) } else { format!("{}-{}", t.name, guid_of(&t.name)) },
                                    "State": 1, "Type": if calc { 7 } else { 4 }, "Mode": if calc { 2 } else { 0 }, "DataView": 3, "SystemFlags": 0, "RetainDataTillForceCalculate": false, "RangeGranularity": -1 })
                            })
                            .collect();
                        &default_parts
                    }
                    None => &[],
                };
                for (i, d) in src.iter().enumerate() {
                    let mut r = blank_row();
                    for (p, c) in spec.iter().enumerate() {
                        if c.0 == "ID" {
                            r[p] = num(base + i as i64);
                        } else if let Some(v) = d.get(c.0) {
                            r[p] = resolve(c.0, c.1, v);
                        }
                    }
                    rows.push(r);
                }
            }
            "INFO.MODEL" => rows.push(mk(vec![("ID", num(1)), ("Name", st("Model")), ("Culture", self.info_meta["_culture"].as_str().map_or(Value::Blank, st))])),
            _ => {}
        }
        Ok(Some(Tbl::Virt { cols, rows }))
    }
}
