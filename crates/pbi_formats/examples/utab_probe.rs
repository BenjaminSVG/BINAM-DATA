//! Sonda de las tablas U$ (jerarquias) de un .pbix de Desktop: decodifica MULTI_LEVEL_ID/PARENT_POS/FIRST_CHILD_POS/CHILD_COUNT y
//! comprueba el orden de hijos y la repeticion de ids entre padres.
//! Uso: `utab_probe entrada.pbix [--compare]`; con `--compare` reescribe el modelo con el escritor propio y compara los arboles U$.
use pbi_formats::datamodel::{abf::Abf, meta, model_read, model_write, read_tables, xpress9};
use pbi_formats::pbix_write;

type Arrays = (Vec<i64>, Vec<i64>, Vec<i64>, Vec<i64>);

fn col(abf: &Abf, conn: &rusqlite::Connection, tid: i64, name: &str) -> Vec<i64> {
    let idf: String = conn
        .query_row(
            "SELECT sf.FileName FROM Column c JOIN ColumnStorage cs ON cs.ID=c.ColumnStorageID JOIN ColumnPartitionStorage cps ON cps.ColumnStorageID=cs.ID JOIN StorageFile sf ON sf.ID=cps.StorageFileID WHERE c.TableID=? AND c.ExplicitName=?",
            rusqlite::params![tid, name],
            |r| r.get(0),
        )
        .unwrap();
    let mb = abf.by_name(&format!("{idf}meta")).unwrap();
    let ib = abf.by_name(&idf).unwrap();
    let records = u64::from_le_bytes(mb[20..28].try_into().unwrap()) as usize;
    let cc = u32::from_le_bytes(mb[36..40].try_into().unwrap());
    let class = u32::from_le_bytes(mb[40..44].try_into().unwrap());
    if (cc, class) != (703062, 1) {
        println!("   U$ col {name}: cc={cc} class={class} idf_len={} records={records} (no 32-bit)", ib.len());
    }
    ib[8..].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as i64).take(records).collect()
}

/// (tabla, jerarquia, StructureType, LevelDefinition, arrays)
fn probe(abf: &Abf, verbose: bool) -> Vec<(String, String, i64, String, Arrays)> {
    let m = meta::open(abf).unwrap();
    let conn = &m.conn;
    let mut st = conn
        .prepare("SELECT t.Name, h.Name, hs.StructureType, hs.SystemTableID, hs.LevelDefinition FROM Hierarchy h JOIN [Table] t ON t.ID=h.TableID JOIN HierarchyStorage hs ON hs.ID=h.HierarchyStorageID")
        .unwrap();
    let rows: Vec<(String, String, i64, i64, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap().map(|x| x.unwrap()).collect();
    let mut out = Vec::new();
    for (t, h, stype, sys, ldef) in rows {
        if sys == 0 {
            continue;
        }
        let mid = col(abf, conn, sys, "MULTI_LEVEL_ID");
        let par = col(abf, conn, sys, "PARENT_POS");
        let fcp = col(abf, conn, sys, "FIRST_CHILD_POS");
        let cc = col(abf, conn, sys, "CHILD_COUNT");
        if verbose {
            let starts: Vec<usize> = ldef.split('$').skip(1).collect::<Vec<_>>().chunks(2).filter_map(|c| c.get(1).and_then(|x| x.parse().ok())).collect();
            let n = mid.len();
            let mut repeats = vec![false; starts.len()];
            let mut sorted = vec![true; starts.len()];
            for (lv, &s0) in starts.iter().enumerate() {
                let e0 = starts.get(lv + 1).copied().unwrap_or(n);
                let mut seen = std::collections::HashSet::new();
                for i in s0..e0.min(n) {
                    if !seen.insert(mid[i]) {
                        repeats[lv] = true;
                    }
                    if i > s0 && par[i] == par[i - 1] && mid[i] < mid[i - 1] {
                        sorted[lv] = false;
                    }
                }
            }
            println!("{t}.{h} ST={stype} nodes={n} starts={starts:?} repeats={repeats:?} sorted_by_id={sorted:?}");
        }
        out.push((t, h, stype, ldef, (mid, par, fcp, cc)));
    }
    out
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let bytes = std::fs::read(&a[0]).unwrap();
    let dm = pbix_write::datamodel_of_pbix(&bytes).unwrap();
    let abf_bytes = xpress9::unpack(&dm).unwrap();
    let abf = Abf::parse(&abf_bytes).unwrap();
    let orig = probe(&abf, a.len() < 2);
    if a.iter().any(|x| x == "--compare") {
        let tables = read_tables(&abf).unwrap();
        let info = model_read::read_info(&abf).unwrap();
        let mut o = model_write::WriteOptions::from_model_info(&info);
        o.no_auto_enrich = true;
        for h in &mut o.hierarchies {
            let _ = h;
        }
        let new_abf = model_write::write_abf(&tables, &o).unwrap();
        let abf2 = Abf::parse(&new_abf).unwrap();
        let ours = probe(&abf2, false);
        for (t, h, st, ld, (m1, p1, f1, c1)) in &orig {
            match ours.iter().find(|x| &x.0 == t && &x.1 == h) {
                None => println!("{t}.{h}: NO escrita por el escritor propio"),
                Some((_, _, st2, ld2, (m2, p2, f2, c2))) => {
                    let same_struct = p1 == p2 && f1 == f2 && c1 == c2;
                    println!("{t}.{h}: ST {st}/{st2} nodos {}/{} par/fcp/cc iguales={same_struct} mid iguales={} leveldef iguales(salvo ids)={}", m1.len(), m2.len(), m1 == m2, strip(ld) == strip(ld2));
                    if !same_struct && m1.len() == m2.len() {
                        let bad = (0..m1.len()).filter(|&i| p1[i] != p2[i] || f1[i] != f2[i] || c1[i] != c2[i]).take(5).collect::<Vec<_>>();
                        println!("   primeras diferencias en nodos {bad:?}");
                    }
                }
            }
        }
    }
}

fn strip(ld: &str) -> String {
    // quita los ids de columna "(nn)"
    let mut o = String::new();
    let mut depth = false;
    for ch in ld.chars() {
        match ch {
            '(' => depth = true,
            ')' => depth = false,
            _ if !depth => o.push(ch),
            _ => {}
        }
    }
    o
}
