//! Genera variantes `.pbix` reescritas con distintos `WriteOptions::storage_profile` para la prueba DBCC de Desktop.
//! Uso: cargo run --release --example dbcc_variants -- <dir_entrada> <dir_salida> [muestra A.pbix]
//! Produce `<nombre>_p0.pbix` (control compatible con Desktop) y los perfiles experimentales p1–p3.
use pbi_formats::datamodel::meta;
use pbi_formats::datamodel::model_read::{self};
use pbi_formats::datamodel::model_write::{self, WriteOptions};
use pbi_formats::datamodel::{abf::Abf, read_tables, xpress9, TableData};
use pbi_formats::{pbix_write, Pbix};
use std::io::Cursor;
use std::path::{Path, PathBuf};

fn supplement(abf: &Abf, o: &mut WriteOptions) {
    let Ok(m) = meta::open(abf) else { return };
    let c = &m.conn;
    let tcol = model_read::column_type_col(c);
    if let Ok(mut st) = c.prepare(&format!(
        "SELECT t.Name, COALESCE(c.ExplicitName, c.InferredName), {tcol}, c.Expression, c.SystemFlags FROM [Column] c JOIN [Table] t ON c.TableID = t.ID WHERE {tcol} IN (1, 2, 4)"
    )) {
        if let Ok(rows) = st.query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get::<_, Option<i64>>(2)?.unwrap_or(1) as u32,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<i64>>(4)?.unwrap_or(0),
            ))
        }) {
            for row in rows.flatten() {
                let (t, cn, ty, e, sf) = row;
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
    }
    if let Ok(mut st) = c.prepare("SELECT Name, IsHidden, SystemFlags, SystemManaged, ShowAsVariationsOnly, IsPrivate FROM [Table]") {
        if let Ok(rows) = st.query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<i64>>(1)?.unwrap_or(0) != 0,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                r.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0,
                r.get::<_, Option<i64>>(4)?.unwrap_or(0) != 0,
                r.get::<_, Option<i64>>(5)?.unwrap_or(0) != 0,
            ))
        }) {
            for (t, hid, sf, sm, sav, priv_) in rows.flatten() {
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
    }
    if model_read::has_column(c, "HierarchyStorage", "StructureType") {
        if let Ok(mut st) = c.prepare("SELECT t.Name, h.Name, COALESCE(hs.StructureType, 1) FROM Hierarchy h JOIN [Table] t ON h.TableID = t.ID LEFT JOIN HierarchyStorage hs ON hs.HierarchyID = h.ID") {
            if let Ok(rows) = st.query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(2)?.unwrap_or(1),
                ))
            }) {
                for (t, h, st_) in rows.flatten() {
                    if let Some(hw) = o.hierarchies.iter_mut().find(|x| x.table == t && x.name == h) {
                        hw.structure_type = st_;
                    }
                }
            }
        }
    }
    if model_read::has_column(c, "Expression", "Kind") {
        if let Ok(mut st) = c.prepare("SELECT Name, Kind, MAttributes FROM Expression") {
            if let Ok(rows) = st.query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    r.get::<_, Option<String>>(2)?,
                ))
            }) {
                for (n, k, ma) in rows.flatten() {
                    if let Some(e) = o.expressions.iter_mut().find(|x| x.name == n) {
                        e.kind = k;
                        e.m_attributes = ma.filter(|s| !s.is_empty());
                    }
                }
            }
        }
    }
    if model_read::has_column(c, "TablePermission", "MetadataPermission") {
        if let Ok(mut st) = c.prepare("SELECT rn.Name, tn.Name, tp.State, tp.MetadataPermission FROM TablePermission tp JOIN Role rn ON tp.RoleID = rn.ID JOIN [Table] tn ON tp.TableID = tn.ID") {
            if let Ok(rows) = st.query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(2)?.unwrap_or(1),
                    r.get::<_, Option<i64>>(3)?,
                ))
            }) {
                for (rn, tn, state, mp) in rows.flatten() {
                    if let Some(p) = o.roles.iter_mut().find(|x| x.name == rn).and_then(|r| r.permissions.iter_mut().find(|p| p.table == tn)) {
                        p.state = state;
                        p.metadata_permission = mp;
                    }
                }
            }
        }
        if let Ok(mut st) = c.prepare("SELECT Name, ModelPermission FROM Role") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get::<_, Option<i64>>(1)?.unwrap_or(0)))) {
                for (rn, mp) in rows.flatten() {
                    if let Some(r) = o.roles.iter_mut().find(|x| x.name == rn) {
                        r.model_permission = mp;
                    }
                }
            }
        }
    }
}

fn rewrite(pbix: &[u8], profile: u8) -> Result<Vec<u8>, String> {
    let dm = pbix_write::datamodel_of_pbix(pbix)?;
    let abf_bytes = xpress9::unpack(&dm).map_err(|e| e.to_string())?;
    drop(dm);
    let abf = Abf::parse(&abf_bytes).map_err(|e| e.to_string())?;
    let tables: Vec<TableData> = read_tables(&abf).map_err(|e| e.to_string())?;
    let info = model_read::read_info(&abf).map_err(|e| e.to_string())?;
    let opts = WriteOptions::from_model_info(&info);
    let mut opts = if profile == 0 {
        // El control materializa los calculos. Desktop 2.160 rechaza el TOM enriquecido
        // de este helper aun con los mismos archivos de datos VertiPaq.
        WriteOptions {
            annotations: opts.annotations,
            culture: opts.culture,
            measures: opts.measures,
            relationships: opts.relationships,
            one_to_one: opts.one_to_one,
            m_expressions: opts.m_expressions,
            partition_modes: opts.partition_modes,
            column_formats: info.column_props.iter()
                .filter_map(|col| Some(((col.table.clone(), col.name.clone()), col.format.clone()?)))
                .collect(),
            ..Default::default()
        }
    } else {
        let mut opts = opts;
        supplement(&abf, &mut opts);
        opts
    };
    opts.storage_profile = profile;
    let (dm2, omitted) = model_write::write_datamodel_with_report(&tables, &opts).map_err(|e| e.to_string())?;
    if !omitted.is_empty() {
        return Err(format!("relaciones omitidas: {omitted:?}"));
    }
    let p = Pbix::open(Cursor::new(pbix)).map_err(|e| e.to_string())?;
    p.write(Cursor::new(Vec::new()), &[("DataModel", dm2)]).map(|w| w.into_inner()).map_err(|e| e.to_string())
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let dir = Path::new(&a[0]);
    let out = Path::new(&a[1]);
    std::fs::create_dir_all(out).unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pbix")).collect())
        .unwrap_or_default();
    files.sort();
    if let Some(h) = a.get(2) {
        files.push(PathBuf::from(h));
    }
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let orig = std::fs::read(f).unwrap();
        for profile in [0u8, 1, 2, 3] {
            match rewrite(&orig, profile) {
                Ok(b) => {
                    let dst = out.join(format!("{name}_p{profile}.pbix"));
                    std::fs::write(&dst, &b).unwrap();
                    println!("{name}_p{profile}.pbix  {} bytes", b.len());
                }
                Err(e) => println!("{name}_p{profile}: ERROR {e}"),
            }
        }
    }
}
