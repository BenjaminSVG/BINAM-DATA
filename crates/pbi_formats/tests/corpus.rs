use pbi_formats::{Pbix, ReportLayout};
use std::fs::File;

const ROOT: &str = "/samples/";

fn sample_path(name: &str) -> std::path::PathBuf {
    if name == "__SAMPLE_D__" {
        return std::env::var_os("BINAM_SAMPLE_D_PBIT").expect("define BINAM_SAMPLE_D_PBIT").into();
    }
    std::path::Path::new(ROOT).join(name)
}

/// Expected values come from oracle/survey_parts.py (Python zipfile = independent oracle).
const CASES: &[(&str, usize, ReportLayout, Option<u64>)] = &[
    ("new/Adventure Works DW 2020.pbix", 14, ReportLayout::Legacy, Some(7657413)),
    ("new/AdventureWorks Sales.pbix", 42, ReportLayout::Pbir, Some(8360255)),
    ("new/Artificial Intelligence Sample.pbix", 15, ReportLayout::Legacy, Some(1036582)),
    ("new/Competitive Marketing Analysis.pbix", 17, ReportLayout::Legacy, Some(6559712)),
    ("new/Employee Hiring and History.pbix", 19, ReportLayout::Legacy, Some(8389006)),
    ("new/Human Resources Sample PBIX.pbix", 13, ReportLayout::Legacy, Some(8619561)),
    ("new/Sales & Returns Sample v201912.pbix", 36, ReportLayout::Legacy, Some(1042011)),
    ("new/Store Sales.pbix", 45, ReportLayout::Pbir, Some(9668394)),
    ("new/Supply Chain Sample.pbix", 25, ReportLayout::Legacy, Some(660183)),
    ("__SAMPLE_D__", 25, ReportLayout::Legacy, None),
    ("pbix/Corporate Spend.pbix", 60, ReportLayout::Pbir, Some(669460)),
    ("pbix/Power BI Visuals.pbix", 373, ReportLayout::Pbir, Some(220403)),
    ("pbix/Regional Sales Sample.pbix", 20, ReportLayout::Legacy, Some(673169)),
    ("pbix/Revenue Opportunities.pbix", 40, ReportLayout::Pbir, Some(210698)),
];

#[test]
fn corpus_matches_oracle() {
    if !std::path::Path::new("/samples/pbix/Corporate Spend.pbix").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    for (f, n, layout, dm) in CASES {
        if *f == "__SAMPLE_D__" && std::env::var_os("BINAM_SAMPLE_D_PBIT").is_none() {
            continue;
        }
        let p = Pbix::open(File::open(sample_path(f)).unwrap()).unwrap();
        assert_eq!(p.parts.len(), *n, "{f}: part count");
        assert_eq!(p.layout(), *layout, "{f}: layout");
        assert_eq!(p.part("DataModel").map(|x| x.size), *dm, "{f}: DataModel size");
        assert_eq!(p.has_data_model(), dm.is_some());
        if let Some(x) = p.part("DataModel") {
            assert!(x.stored, "{f}: DataModel is stored, not deflated");
        }
    }
}

#[test]
fn text_parts_decode() {
    if !std::path::Path::new("/samples/pbix/Corporate Spend.pbix").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    for (f, _, layout, _) in CASES {
        if *f == "__SAMPLE_D__" && std::env::var_os("BINAM_SAMPLE_D_PBIT").is_none() {
            continue;
        }
        let p = Pbix::open(File::open(sample_path(f)).unwrap()).unwrap();
        let v = p.read_text("Version").unwrap_or_else(|| panic!("{f}: Version"));
        assert!(v.chars().next().unwrap().is_ascii_digit(), "{f}: Version={v:?}");
        let ct = p.read_text("[Content_Types].xml").unwrap();
        assert!(ct.contains("<Types"), "{f}");
        if *layout == ReportLayout::Legacy && p.part("Report/Layout").is_some() {
            let l = p.read_text("Report/Layout").unwrap();
            assert!(l.trim_start().starts_with('{'), "{f}: Layout is JSON");
        }
    }
}

#[test]
fn pbir_counts_match_oracle() {
    if !std::path::Path::new("/samples/pbix/Corporate Spend.pbix").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    // Oracle: oracle/survey_pbir.py -> 32 page.json, 352 visual.json (21 groups) across the 5 PBIR files.
    let (mut pages, mut visuals, mut groups) = (0, 0, 0);
    for (f, _, layout, _) in CASES {
        if *f == "__SAMPLE_D__" && std::env::var_os("BINAM_SAMPLE_D_PBIT").is_none() {
            continue;
        }
        if *layout != ReportLayout::Pbir {
            continue;
        }
        let p = Pbix::open(File::open(sample_path(f)).unwrap()).unwrap();
        let r = pbi_formats::pbir::PbirReport::read(&p).unwrap_or_else(|| panic!("{f}: pbir"));
        assert!(r.pages.iter().all(|x| x.width > 0.0 && x.height > 0.0 && !x.display_name.is_empty()), "{f}");
        pages += r.pages.len();
        for pg in &r.pages {
            visuals += pg.visuals.len();
            groups += pg.visuals.iter().filter(|v| v.is_group).count();
            assert!(pg.visuals.iter().all(|v| v.is_group == v.visual_type.is_none()), "{f}");
        }
    }
    assert_eq!((pages, visuals, groups), (32, 352, 21));
}

#[test]
fn pbit_model_matches_oracle() {
    if !std::path::Path::new("/samples/pbix/Corporate Spend.pbix").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    // Oracle: oracle/survey_model_text.py -> 6 tables, 10 measures, 2 relationships.
    let Some(path) = std::env::var_os("BINAM_SAMPLE_D_PBIT") else { return };
    let p = Pbix::open(File::open(path).unwrap()).unwrap();
    let m = pbi_formats::tom::Model::from_pbit(&p).unwrap();
    assert_eq!((m.tables.len(), m.tables.iter().map(|t| t.measures.len()).sum::<usize>(), m.relationships.len()), (6, 10, 2));
    assert!(m.tables.iter().flat_map(|t| &t.measures).all(|x| !x.expression.is_empty()));
}

#[test]
fn roundtrip_preserves_every_part() {
    if !std::path::Path::new("/samples/pbix/Corporate Spend.pbix").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    for (f, _, _, _) in CASES {
        if *f == "__SAMPLE_D__" && std::env::var_os("BINAM_SAMPLE_D_PBIT").is_none() {
            continue;
        }
        let p = Pbix::open(File::open(sample_path(f)).unwrap()).unwrap();
        let out = p.write(std::io::Cursor::new(Vec::new()), &[]).unwrap().into_inner();
        let q = Pbix::open(&out[..]).unwrap();
        assert_eq!(p.parts.len(), q.parts.len(), "{f}");
        for (a, b) in p.parts.iter().zip(&q.parts) {
            assert_eq!((&a.name, a.size, a.stored), (&b.name, b.size, b.stored), "{f}");
            if !a.name.ends_with('/') {
                assert_eq!(p.read(&a.name), q.read(&a.name), "{f}: {}", a.name);
            }
        }
    }
}

#[test]
fn replace_changes_only_target() {
    if !std::path::Path::new("/samples/pbix/Corporate Spend.pbix").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    let p = Pbix::open(File::open(format!("{ROOT}pbix/Corporate Spend.pbix")).unwrap()).unwrap();
    let out = p.write(std::io::Cursor::new(Vec::new()), &[("Version", b"1\x000\x00".to_vec())]).unwrap().into_inner();
    let q = Pbix::open(&out[..]).unwrap();
    assert_eq!(q.read("Version").unwrap(), b"1\x000\x00");
    assert_eq!(p.read("DataModel"), q.read("DataModel"));
}

#[test]
fn pbixray_models_load() {
    if !std::path::Path::new("/samples/pbix/Corporate Spend.pbix").exists() {
        eprintln!("skipped: needs local data (see oracle/ scripts); it is not redistributed");
        return;
    }

    // corpus/models/*.json from oracle/export_model.py. Expected (tables, measures, relationships) printed by that script.
    let exp: &[(&str, usize, usize, usize)] = &[
        ("Adventure_Works_DW_2020", 11, 0, 13), ("AdventureWorks_Sales", 10, 20, 9), ("Artificial_Intelligence_Sample", 18, 22, 10),
        ("Competitive_Marketing_Analysis", 9, 22, 8), ("Employee_Hiring_and_History", 9, 25, 8), ("Human_Resources_Sample_PBIX", 15, 30, 8),
        ("Sales_&_Returns_Sample_v201912", 16, 58, 8), ("Store_Sales", 7, 32, 4), ("Supply_Chain_Sample", 7, 4, 2),
        ("Corporate_Spend", 10, 19, 7), ("Power_BI_Visuals", 14, 65, 0), ("Regional_Sales_Sample", 11, 15, 7), ("Revenue_Opportunities", 9, 6, 5),
    ];
    for (f, t, m, r) in exp {
        let s = std::fs::read_to_string(format!("/w/corpus/models/{f}.json")).unwrap();
        let mo = pbi_formats::tom::Model::from_pbixray_json(&s).unwrap_or_else(|| panic!("{f}"));
        // Tables that only host measures are absent from pbixray's table list but exist in the model, so `>=`.
        assert!(mo.tables.len() >= *t, "{f}: tables {} < {t}", mo.tables.len());
        assert_eq!((mo.tables.iter().map(|x| x.measures.len()).sum::<usize>(), mo.relationships.len()), (*m, *r), "{f}");
    }
}
