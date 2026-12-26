//! Genera variantes de `.pbix` para medir en Power BI Desktop (notes/57 §9): reescribe SOLO la parte `DataModel` de un .pbix de Desktop con el
//! escritor propio y un grupo de metadatos a la vez (el informe y el resto del zip se conservan).
//! Uso: `tb_variants entrada.pbix salida_dir etiqueta variante [variante...]`
//! Variantes: base (todo salvo jerarquias/variaciones/ShowAsVariationsOnly, la base buena de notes/57 §9), datahier (jerarquias de fecha automatica
//! con U$, sin variacion), datavar (jerarquias de fecha + variacion + ShowAsVariationsOnly juntas), userhier (jerarquias de usuario con U$),
//! allhier (todas), roles2/roles0 (roles con ModelPermission 2/0), modes (Partition.Mode), card (cardinalidades), exprs (parametros M),
//! reltypes (relaciones de tipos distintos como logicas), rellogical (todas logicas), sinH (todo salvo jerarquias, con los flags de sistema y sin ShowAsVariationsOnly),
//! default (perfil por defecto: read_info + supplement completos; el escritor aplica DEFAULT_GROUPS, lo que realmente exporta Binam Data).
use pbi_formats::datamodel::meta;
use pbi_formats::datamodel::model_read::{self};
use pbi_formats::datamodel::model_write::{self, WriteOptions};
use pbi_formats::datamodel::{abf::Abf, read_tables, xpress9, TableData};
use pbi_formats::{pbix_write, Pbix};
use std::io::Cursor;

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
            if let Some(hw) = o
                .hierarchies
                .iter_mut()
                .find(|x| x.table == t && x.name == h)
            {
                hw.structure_type = st_;
            }
        }
    }
    if model_read::has_column(c, "Expression", "Kind") {
        let mut st = c
            .prepare("SELECT Name, Kind, MAttributes FROM Expression")
            .map_err(sq)?;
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
            if let Some(p) = o
                .roles
                .iter_mut()
                .find(|x| x.name == rn)
                .and_then(|r| r.permissions.iter_mut().find(|p| p.table == tn))
            {
                p.state = state;
                p.metadata_permission = mp;
            }
        }
        let mut st = c
            .prepare("SELECT Name, ModelPermission FROM Role")
            .map_err(sq)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                ))
            })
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

fn is_date_auto(n: &str) -> bool {
    n.starts_with("LocalDateTable_") || n.starts_with("DateTableTemplate_")
}

fn build(abf: &Abf, variant: &str) -> Result<(Vec<TableData>, WriteOptions), String> {
    let tables = read_tables(abf).map_err(|e| e.to_string())?;
    let info = model_read::read_info(abf).map_err(|e| e.to_string())?;
    let mut o = WriteOptions::from_model_info(&info);
    if let Err(e) = supplement(abf, &mut o) {
        eprintln!("(esquema antiguo: sin complemento SQL: {e})");
    }
    if variant == "default" {
        // Perfil por defecto real (export_pbix): el modelo viaja en la anotacion OpenBI.Schema y
        // enriched() aplica DEFAULT_GROUPS; fuera quedan los roles y las relaciones lógicas.
        let schema = model_read::synth_tmsl("model", &tables, &info);
        o.annotations.retain(|(n, _)| n != "OpenBI.Schema");
        o.annotations.push(("OpenBI.Schema".to_string(), schema));
        o.roles.clear();
        o.logical_relationship_fallback = false;
        return Ok((tables, o));
    }
    o.no_auto_enrich = true;
    let all_h = std::mem::take(&mut o.hierarchies);
    let all_v = std::mem::take(&mut o.variations);
    let all_roles = std::mem::take(&mut o.roles);
    let all_exprs = std::mem::take(&mut o.expressions);
    let mut modes = std::mem::take(&mut o.partition_modes);
    if matches!(variant, "modes" | "full") {
        let m = meta::open(abf).map_err(|e| e.to_string())?;
        let mut statement = m.conn.prepare(
            "SELECT t.Name, p.Mode FROM Partition p JOIN [Table] t ON t.ID = p.TableID
             WHERE p.Type = 1 AND p.Mode IS NOT NULL GROUP BY t.ID HAVING COUNT(DISTINCT p.Mode) = 1"
        ).map_err(|e| e.to_string())?;
        let rows = statement
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (table, mode) = row.map_err(|e| e.to_string())?;
            modes.entry(table).or_insert(mode);
        }
    }
    let card = std::mem::take(&mut o.rel_cardinality);
    let ri = std::mem::take(&mut o.rel_rely_on_ri);
    let one = std::mem::take(&mut o.one_to_one);
    // base: sin ShowAsVariationsOnly (lo exige la variacion), con el resto
    for tm in o.table_meta.values_mut() {
        tm.show_as_variations_only = false;
    }
    let date_h: Vec<_> = all_h
        .iter()
        .filter(|h| is_date_auto(&h.table))
        .cloned()
        .collect();
    let user_h: Vec<_> = all_h
        .iter()
        .filter(|h| !is_date_auto(&h.table))
        .cloned()
        .collect();
    let date_v: Vec<_> = all_v
        .iter()
        .filter(|v| is_date_auto(&v.hierarchy_table))
        .cloned()
        .collect();
    let restore_modes = |o: &mut WriteOptions| {
        o.partition_modes = modes.clone();
    };
    let restore_card = |o: &mut WriteOptions| {
        o.rel_cardinality = card.clone();
        o.rel_rely_on_ri = ri.clone();
        o.one_to_one = one.clone();
    };
    match variant {
        "base" | "sinH" => {}
        "datahier" => o.hierarchies = date_h,
        "datavar" => {
            o.hierarchies = date_h;
            o.variations = date_v;
        }
        "userhier" => o.hierarchies = user_h,
        "allhier" => {
            o.hierarchies = all_h;
            o.variations = all_v;
        }
        "roles2" | "roles0" => {
            o.roles = all_roles;
            for r in &mut o.roles {
                r.model_permission = if variant == "roles2" { 2 } else { 0 };
            }
        }
        "reltypes" => o.logical_relationship_fallback = true,
        "rellogical" => o.relationship_storage = model_write::RelationshipStorage::Logical,
        "modes" => restore_modes(&mut o),
        "card" => restore_card(&mut o),
        "exprs" => o.expressions = all_exprs,
        "full" => {
            o.hierarchies = all_h;
            o.variations = all_v;
            o.roles = all_roles;
            o.expressions = all_exprs;
            restore_modes(&mut o);
            restore_card(&mut o);
        }
        other => return Err(format!("variante desconocida: {other}")),
    }
    // las tablas con ShowAsVariationsOnly = destinos de variacion: model_write lo fija al escribir las variaciones
    Ok((tables, o))
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 4 {
        eprintln!("uso: tb_variants entrada.pbix salida_dir etiqueta variante...");
        std::process::exit(2);
    }
    let pbix = std::fs::read(&a[0]).expect("leer .pbix");
    let dm = pbix_write::datamodel_of_pbix(&pbix).expect("DataModel");
    let abf_bytes = xpress9::unpack(&dm).expect("XPress9");
    let abf = Abf::parse(&abf_bytes).expect("ABF");
    std::fs::create_dir_all(&a[1]).unwrap();
    for variant in &a[3..] {
        let (tables, opts) = match build(&abf, variant) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("{variant}: {e}");
                continue;
            }
        };
        let (dm2, omitted) =
            model_write::write_datamodel_with_report(&tables, &opts).expect("escribir");
        let p = Pbix::open(Cursor::new(&pbix)).expect("abrir");
        let out = p
            .write(Cursor::new(Vec::new()), &[("DataModel", dm2)])
            .expect("componer")
            .into_inner();
        let name = format!("{}/{}_{}.pbix", a[1], a[2], variant);
        std::fs::write(&name, out).unwrap();
        println!(
            "{name} (hier {}, var {}, roles {}, relaciones omitidas {}: {:?})",
            opts.hierarchies.len(),
            opts.variations.len(),
            opts.roles.len(),
            omitted.len(),
            omitted
                .iter()
                .map(|x| {
                    let r = &opts.relationships[x.position];
                    let ty = |t: &str, c: &str| {
                        tables
                            .iter()
                            .find(|y| y.name == t)
                            .and_then(|y| y.columns.iter().find(|z| z.name == c))
                            .map(|z| z.data_type)
                    };
                    format!(
                        "{}: {} ({}[{}]={:?} > {}[{}]={:?})",
                        x.position,
                        x.reason,
                        r.from_table,
                        r.from_column,
                        ty(&r.from_table, &r.from_column),
                        r.to_table,
                        r.to_column,
                        ty(&r.to_table, &r.to_column)
                    )
                })
                .collect::<Vec<_>>()
        );
    }
}
