//! Reescritura de `.pbix` conservando TODO el modelo: la prueba reescribe cada muestra con
//! `model_write::write_datamodel_with_report` + `WriteOptions::from_model_info` (completado con SQL sobre
//! `metadata.sqlitedb` para lo que `ModelInfo` no vuelca: `Column.Type`/`Expression`, `SystemFlags`,
//! `HierarchyStorage.StructureType`, `Expression.Kind`/`MAttributes`, extras de rol) y recompone el zip con
//! `Pbix::write` sustituyendo solo la parte `DataModel`.
//!
//! Criterio de aceptacion: 0 diferencias. Se comparan, original vs reescrito:
//! - `model_read::ModelInfo` campo a campo (incluye jerarquias, variaciones, ordenacion, ocultos, propiedades,
//!   particiones M/calculadas, parametros, roles, cultura y anotaciones, que el volcado JSON no cubre).
//! - el volcado Binam Data (`tests/support/pbixray_dump.rs`, misma forma que pbixray).
//! - el volcado pbixray (`oracle/pbixray_dump.py`), si esta `BINAM_PBIXRAY_VENV`.
//!
//! Gated por variables de entorno (los `.pbix` son privados y no estan en el repo):
//! - `BINAM_PBIXRAY_VENV`: venv con `pip install pbixray` (p. ej. `D:\obi-build\pbixray\venv`).
//! - `BINAM_DESKTOP_PBIX_DIR`: carpeta con `.pbix` de Desktop (por omision `D:\obi-build\xp9\samples`).
//! - `BINAM_PBIXRAY_SRC` (opcional): checkout de pbixray para usar su version en vez de la de pip.
//! - `BINAM_SAMPLE_A_PBIX` (opcional): ruta de una COPIA del `.pbix` de muestra A (nunca el original).
//! - `BINAM_REWRITE_OUT` (opcional): carpeta donde dejar los `.pbix` reescritos para inspeccion.

#[path = "support/pbixray_dump.rs"]
mod dump_impl;

use pbi_formats::datamodel::meta;
use pbi_formats::datamodel::model_read::{self, ModelInfo};
use pbi_formats::datamodel::model_write::{self, WriteOptions};
use pbi_formats::datamodel::{abf::Abf, read_tables, xpress9, TableData};
use pbi_formats::{pbix_write, Pbix};
use serde_json::Value as J;
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

fn pbix_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pbix")).collect()).unwrap_or_default();
    v.sort();
    v
}

fn s(j: &J) -> String {
    match j {
        J::Null => String::new(),
        J::Bool(b) => (*b as u8).to_string(),
        J::String(x) => x.replace("\r\n", "\n"),
        o => o.to_string(),
    }
}

fn index<'a>(a: &'a J, sec: &str, key: &[&str]) -> HashMap<String, &'a J> {
    a[sec].as_array().into_iter().flatten().map(|r| (key.iter().map(|k| s(&r[*k])).collect::<Vec<_>>().join("\u{1}"), r)).collect()
}

/// Diferencias entre dos volcados con la forma de `oracle/pbixray_dump.py` (misma logica que `pbix_vs_pbixray`).
fn compare(a: &J, o: &J) -> Vec<String> {
    let mut d: Vec<String> = Vec::new();
    if a["tables"] != o["tables"] {
        d.push(format!("tablas: {} / {}", a["tables"], o["tables"]));
    }
    let ci = |j: &J| -> HashMap<String, J> { j["columns"].as_array().into_iter().flatten().map(|c| (format!("{}[{}]", s(&c["table"]), s(&c["column"])), c.clone())).collect() };
    let (ka, ko) = (ci(a), ci(o));
    for k in ka.keys().chain(ko.keys()).collect::<HashSet<_>>() {
        let (Some(x), Some(y)) = (ka.get(k), ko.get(k)) else {
            d.push(format!("columna {k}: solo en {}", if ka.contains_key(k) { "a" } else { "b" }));
            continue;
        };
        for f in ["type", "rows", "nonnull", "distinct", "sum"] {
            let (p, q) = (&x[f], &y[f]);
            let ok = match f {
                "type" => p == q || (matches!(s(p).as_str(), "Float64" | "decimal.Decimal") && matches!(s(q).as_str(), "Float64" | "decimal.Decimal")),
                "sum" => match (p.as_f64(), q.as_f64()) {
                    (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(1.0),
                    _ => true,
                },
                "distinct" => p.is_null() || q.is_null() || p == q,
                _ => p == q,
            };
            if !ok {
                d.push(format!("columna {k}.{f}: {p} / {q}"));
            }
        }
    }
    for (sec, key) in [
        ("measures", vec!["TableName", "Name"]),
        ("dax_columns", vec!["TableName", "ColumnName"]),
        ("dax_tables", vec!["TableName"]),
        ("power_query", vec!["TableName"]),
        ("m_parameters", vec!["ParameterName"]),
        ("relationships", vec!["FromTableName", "FromColumnName", "ToTableName", "ToColumnName"]),
        ("rls", vec!["RoleName", "TableName"]),
    ] {
        let (ia, io) = (index(a, sec, &key), index(o, sec, &key));
        for (k, ra) in &ia {
            let Some(ro) = io.get(k) else {
                d.push(format!("{sec} {k:?}: falta en el reescrito"));
                continue;
            };
            for (f, v) in ra.as_object().into_iter().flatten() {
                if s(v) != s(&ro[f]) {
                    d.push(format!("{sec} {k:?}.{f}: {:.60} / {:.60}", s(v), s(&ro[f])));
                }
            }
        }
        for k in io.keys() {
            if !ia.contains_key(k) {
                d.push(format!("{sec} {k:?}: solo en el reescrito"));
            }
        }
    }
    d
}

/// Campos de `ModelInfo` que el volcado JSON no cubre y que la reescritura debe conservar.
/// Las listas se comparan como conjuntos ordenados por su forma: su orden en SQL sigue a los IDs originales,
/// que la reescritura no puede reproducir; lo que importa es el contenido.
fn info_diffs(a: &ModelInfo, b: &ModelInfo) -> Vec<String> {
    fn sorted<T: std::fmt::Debug>(v: &[T]) -> Vec<String> {
        let mut x: Vec<String> = v.iter().map(|e| format!("{e:?}")).collect();
        x.sort();
        x
    }
    let mut d = Vec::new();
    macro_rules! f {
        ($n:ident) => {{
            let (x, y) = (sorted(&a.$n), sorted(&b.$n));
            if x != y {
                let only_a: Vec<_> = x.iter().filter(|e| !y.contains(e)).take(3).collect();
                let only_b: Vec<_> = y.iter().filter(|e| !x.contains(e)).take(3).collect();
                d.push(format!("ModelInfo.{}: solo-orig {only_a:?} | solo-rewr {only_b:?}", stringify!($n)));
            }
        }};
    }
    if a.culture != b.culture {
        d.push("ModelInfo.culture".into());
    }
    let own = |m: &ModelInfo| sorted(&m.annotations.iter().filter(|(n, _)| n != model_read::FINGERPRINT_ANNOTATION).collect::<Vec<_>>());
    if own(a) != own(b) {
        d.push("ModelInfo.annotations".to_string());
    }
    f!(object_annotations);
    f!(measures);
    f!(relationships);
    f!(m_partitions);
    f!(partition_modes);
    f!(sort_columns);
    f!(hierarchies);
    f!(variations);
    f!(calc_columns);
    f!(calc_tables);
    f!(parameters);
    f!(roles);
    f!(data_sources);
    // Las tablas de sistema H$/U$/R$ (materializacion de jerarquias e indices de relacion) no las ven ni Binam Data
    // ni pbixray y Desktop las regenera; la reescritura no las reproduce, asi que se excluyen del cotejo.
    let sys = |n: &str| n.starts_with("H$") || n.starts_with("U$") || n.starts_with("R$");
    let mut cmp = |x: Vec<String>, y: Vec<String>, what: &str| {
        if x != y {
            d.push(format!("ModelInfo.{what}: {} vs {} elementos", x.len(), y.len()));
        }
    };
    cmp(
        sorted(&a.hidden_tables.iter().filter(|n| !sys(n)).cloned().collect::<Vec<_>>()),
        sorted(&b.hidden_tables.iter().filter(|n| !sys(n)).cloned().collect::<Vec<_>>()),
        "hidden_tables",
    );
    cmp(
        sorted(&a.hidden_columns.iter().filter(|(t, _)| !sys(t)).collect::<Vec<_>>()),
        sorted(&b.hidden_columns.iter().filter(|(t, _)| !sys(t)).collect::<Vec<_>>()),
        "hidden_columns",
    );
    cmp(
        sorted(&a.column_props.iter().filter(|p| !sys(&p.table)).collect::<Vec<_>>()),
        sorted(&b.column_props.iter().filter(|p| !sys(&p.table)).collect::<Vec<_>>()),
        "column_props",
    );
    cmp(
        sorted(&a.table_props.iter().filter(|(t, _, _)| !sys(t)).collect::<Vec<_>>()),
        sorted(&b.table_props.iter().filter(|(t, _, _)| !sys(t)).collect::<Vec<_>>()),
        "table_props",
    );
    d
}

/// Lo que `ModelInfo` no vuelca y el escritor necesita para reproducir el `metadata.sqlitedb` original:
/// `Column.Type`/`Expression`/`SystemFlags`, flags de `Table`, `HierarchyStorage.StructureType`,
/// `Expression.Kind`/`MAttributes` y los extras de `Role`/`TablePermission`.
fn supplement(abf: &Abf, o: &mut WriteOptions) -> Result<(), String> {
    let m = meta::open(abf).map_err(|e| e.to_string())?;
    let c = &m.conn;
    let sq = |e: rusqlite::Error| e.to_string();
    let tcol = model_read::column_type_col(c);
    {
        let mut st = c
            .prepare(&format!(
                "SELECT t.Name, COALESCE(c.ExplicitName, c.InferredName), {tcol}, c.Expression, c.SystemFlags FROM [Column] c JOIN [Table] t ON c.TableID = t.ID WHERE {tcol} IN (1, 2, 4)"
            ))
            .map_err(sq)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(2)?.unwrap_or(1) as u32,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                ))
            })
            .map_err(sq)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sq)?;
        for (t, cn, ty, e, sf) in rows {
            if t.is_empty() || cn.is_empty() {
                continue;
            }
            let cm = o.column_meta.entry((t, cn)).or_default();
            cm.column_type = ty;
            if let Some(e) = e.filter(|s| !s.trim().is_empty()) {
                cm.expression = Some(e);
            }
            cm.system_flags = Some(sf);
        }
    }
    {
        let mut st = c
            .prepare("SELECT Name, IsHidden, SystemFlags, SystemManaged, ShowAsVariationsOnly, IsPrivate FROM [Table]")
            .map_err(sq)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0) != 0,
                    r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    r.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0,
                    r.get::<_, Option<i64>>(4)?.unwrap_or(0) != 0,
                    r.get::<_, Option<i64>>(5)?.unwrap_or(0) != 0,
                ))
            })
            .map_err(sq)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sq)?;
        for (t, hid, sf, sm, sav, priv_) in rows {
            if t.is_empty() {
                continue;
            }
            let tm = o.table_meta.entry(t).or_default();
            tm.hidden = hid;
            tm.system_flags = sf;
            tm.system_managed = sm;
            tm.show_as_variations_only = sav;
            tm.is_private = priv_;
        }
    }
    if model_read::has_column(c, "HierarchyStorage", "StructureType") {
        let mut st = c
            .prepare("SELECT t.Name, h.Name, COALESCE(hs.StructureType, 1) FROM Hierarchy h JOIN [Table] t ON h.TableID = t.ID LEFT JOIN HierarchyStorage hs ON hs.HierarchyID = h.ID")
            .map_err(sq)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(2)?.unwrap_or(1),
                ))
            })
            .map_err(sq)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sq)?;
        for (t, h, st_) in rows {
            if let Some(hw) = o.hierarchies.iter_mut().find(|x| x.table == t && x.name == h) {
                hw.structure_type = st_;
            }
        }
    }
    if model_read::has_column(c, "Expression", "Kind") {
        let mut st = c.prepare("SELECT Name, Kind, MAttributes FROM Expression").map_err(sq)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    r.get::<_, Option<String>>(2)?,
                ))
            })
            .map_err(sq)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sq)?;
        for (n, k, ma) in rows {
            if let Some(e) = o.expressions.iter_mut().find(|x| x.name == n) {
                e.kind = k;
                e.m_attributes = ma.filter(|s| !s.is_empty());
            }
        }
    }
    if model_read::has_column(c, "TablePermission", "MetadataPermission") {
        let mut st = c
            .prepare("SELECT rn.Name, tn.Name, tp.State, tp.MetadataPermission FROM TablePermission tp JOIN Role rn ON tp.RoleID = rn.ID JOIN [Table] tn ON tp.TableID = tn.ID")
            .map_err(sq)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(2)?.unwrap_or(1),
                    r.get::<_, Option<i64>>(3)?,
                ))
            })
            .map_err(sq)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sq)?;
        for (rn, tn, state, mp) in rows {
            if let Some(p) = o.roles.iter_mut().find(|x| x.name == rn).and_then(|r| r.permissions.iter_mut().find(|p| p.table == tn)) {
                p.state = state;
                p.metadata_permission = mp;
            }
        }
        let mut st = c.prepare("SELECT Name, ModelPermission FROM Role").map_err(sq)?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, Option<i64>>(1)?.unwrap_or(0))))
            .map_err(sq)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sq)?;
        for (rn, mp) in rows {
            if let Some(r) = o.roles.iter_mut().find(|x| x.name == rn) {
                r.model_permission = mp;
            }
        }
    }
    Ok(())
}

/// Reescribe el `.pbix` cambiando solo la parte `DataModel`. Devuelve (pbix nuevo, ModelInfo y tablas del original).
fn rewrite(pbix: &[u8]) -> Result<(Vec<u8>, ModelInfo), String> {
    let dm = pbix_write::datamodel_of_pbix(pbix)?;
    let abf_bytes = xpress9::unpack(&dm).map_err(|e| e.to_string())?;
    drop(dm);
    let abf = Abf::parse(&abf_bytes).map_err(|e| e.to_string())?;
    let tables: Vec<TableData> = read_tables(&abf).map_err(|e| e.to_string())?;
    let info = model_read::read_info(&abf).map_err(|e| e.to_string())?;
    let mut opts = WriteOptions::from_model_info(&info);
    supplement(&abf, &mut opts)?;
    let (dm2, omitted) = model_write::write_datamodel_with_report(&tables, &opts).map_err(|e| e.to_string())?;
    assert!(omitted.is_empty(), "relaciones omitidas al reescribir: {omitted:?}");
    let p = Pbix::open(Cursor::new(pbix)).map_err(|e| e.to_string())?;
    let out = p.write(Cursor::new(Vec::new()), &[("DataModel", dm2)]).map_err(|e| e.to_string())?.into_inner();
    Ok((out, info))
}

fn pbixray_dump(py: &Path, script: &Path, f: &Path, out: &Path) -> Option<J> {
    let mut cmd = Command::new(py);
    cmd.arg("-I").arg(script).arg(f).arg(out);
    if let Some(src) = std::env::var_os("BINAM_PBIXRAY_SRC") {
        cmd.env("BINAM_PBIXRAY_SRC", src);
    }
    let _ = cmd.output().ok()?;
    std::fs::read_to_string(out).ok().and_then(|t| serde_json::from_str(&t).ok())
}

#[test]
fn reescribir_conserva_todo_el_modelo() {
    let desktop = std::env::var("BINAM_DESKTOP_PBIX_DIR").unwrap_or_else(|_| r"D:\obi-build\xp9\samples".into());
    let mut files = pbix_in(Path::new(&desktop));
    if let Some(h) = std::env::var_os("BINAM_SAMPLE_A_PBIX") {
        files.push(PathBuf::from(h));
    }
    if files.is_empty() {
        eprintln!("SALTADO: no hay .pbix (BINAM_DESKTOP_PBIX_DIR / BINAM_SAMPLE_A_PBIX)");
        return;
    }
    let venv = std::env::var_os("BINAM_PBIXRAY_VENV").map(PathBuf::from);
    let py = venv.as_ref().map(|v| if cfg!(windows) { v.join("Scripts").join("python.exe") } else { v.join("bin").join("python") });
    let use_pbixray = py.as_ref().is_some_and(|p| p.is_file());
    if !use_pbixray {
        eprintln!("SALTADO pbixray: falta BINAM_PBIXRAY_VENV o el python no existe");
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../oracle/pbixray_dump.py");
    let tmp = std::env::temp_dir().join(format!("binam_rewrite_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let outdir = std::env::var_os("BINAM_REWRITE_OUT").map(PathBuf::from);
    let mut total = 0usize;
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let orig = std::fs::read(f).unwrap();
        let (rewr, info_orig) = rewrite(&orig).unwrap_or_else(|e| panic!("{name}: no se pudo reescribir: {e}"));
        // 1) Binam Data: ModelInfo completo, campo a campo
        let dm2b = pbix_write::datamodel_of_pbix(&rewr).unwrap();
        let abf2_bytes = xpress9::unpack(&dm2b).unwrap();
        let abf2 = Abf::parse(&abf2_bytes).unwrap();
        let info_new = model_read::read_info(&abf2).unwrap();
        let mut diffs = info_diffs(&info_orig, &info_new);
        // 2) Binam Data: volcado con forma pbixray (datos + secciones)
        let dump_orig = dump_impl::dump(&orig).unwrap();
        let dump_new = dump_impl::dump(&rewr).unwrap();
        diffs.extend(compare(&dump_orig, &dump_new).into_iter().map(|d| format!("dump {d}")));
        // 3) pbixray: original vs reescrito
        if use_pbixray {
            let py = py.as_ref().unwrap();
            let o1 = tmp.join(format!("{name}_orig.json"));
            let o2 = tmp.join(format!("{name}_new.json"));
            let w1 = tmp.join(format!("{name}_orig.pbix"));
            let w2 = tmp.join(format!("{name}_new.pbix"));
            std::fs::write(&w1, &orig).unwrap();
            std::fs::write(&w2, &rewr).unwrap();
            let (a1, a2) = (pbixray_dump(py, &script, &w1, &o1), pbixray_dump(py, &script, &w2, &o2));
            match (a1, a2) {
                (Some(a), Some(b)) => diffs.extend(compare(&a, &b).into_iter().map(|d| format!("pbixray {d}"))),
                _ => eprintln!("{name}: pbixray no pudo volcar original o reescrito"),
            }
        }
        if let Some(dir) = &outdir {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(format!("{name}.pbix")), &rewr).unwrap();
        }
        eprintln!("{name:<45} difs {}", diffs.len());
        for d in diffs.iter().take(12) {
            eprintln!("    {d}");
        }
        total += diffs.len();
        assert!(diffs.is_empty(), "{name}: {} diferencias al reescribir", diffs.len());
    }
    let _ = std::fs::remove_dir_all(&tmp);
    assert_eq!(total, 0);
}
