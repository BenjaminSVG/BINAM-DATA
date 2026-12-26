use pbi_formats::{pbix_write, validate, Pbix};
use serde_json::json;
use std::io::{Cursor, Write};

const TYPES: &[u8] = br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#;

fn parts(version: &str) -> Vec<(String, Vec<u8>)> {
    vec![
        ("Version".into(), version.encode_utf16().flat_map(u16::to_le_bytes).collect()),
        ("[Content_Types].xml".into(), TYPES.into()),
    ]
}

fn zip(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn expected(parts: &[(String, Vec<u8>)], code: &str) {
    for result in [validate::package_parts(parts), validate::package_bytes(&zip(parts))] {
        let error = result.unwrap_err();
        assert!(error.starts_with(&format!("[{code}]")), "{error}");
    }
}

#[test]
fn version_obligatoria_y_lista_cerrada() {
    for v in ["0.1", "1.0", "1.19", "1.28", "1.36"] {
        validate::package_bytes(&zip(&parts(v))).unwrap();
    }
    expected(&parts("1.37"), "OBC443");
    expected(&parts("2.0"), "OBC443");
    for v in ["0.2", "1.5.1", "1.036", "1.-1", ""] {
        expected(&parts(v), "OBC442");
    }
    expected(&parts("1.28")[1..], "OBC441");
}

#[test]
fn ajustes_binarios_conservan_version_y_tipo_en_pbix_y_pbit() {
    let mut legacy = parts("1.11");
    legacy.extend(["Settings", "Metadata"].map(|name| (name.into(), vec![2, 0, 0, 0, 255])));
    let source = zip(&legacy);
    let (report, _, original) = pbix_write::preservation_parts(&source).unwrap();
    let template = pbix_write::to_pbit(&zip(&parts("1.28")), "{}").unwrap();
    let mut pbix = Cursor::new(Vec::new());
    pbix_write::write_pbix(&template, b"model", &report, None, Some(&original), &mut pbix).unwrap();
    let pbit = pbix_write::pbit_with_original_report(&template, &report, Some(&original)).unwrap();
    for bytes in [pbix.into_inner(), pbit, pbix_write::to_pbit(&source, "{}").unwrap()] {
        let output = Pbix::open(bytes.as_slice()).unwrap();
        assert_eq!(output.read_text("Version").as_deref(), Some("1.11"));
        let types = output.read_text("[Content_Types].xml").unwrap();
        for (name, original) in &report {
            assert_eq!(output.read(name).unwrap(), *original);
            assert!(types.contains(&format!("PartName=\"/{name}\" ContentType=\"\"")));
        }
    }
}

#[test]
fn version_moderna_exige_json_y_mime_para_ambas_partes() {
    for name in ["Settings", "Metadata"] {
        let mut p = parts("1.28");
        p.push((name.into(), b"{}".to_vec()));
        expected(&p, "OBC457");
        p[1].1 = format!(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/{name}" ContentType="application/json"/></Types>"#).into_bytes();
        validate::package_bytes(&zip(&p)).unwrap();
        p[2].1 = vec![2, 0, 0, 0, 255];
        expected(&p, "OBC457");
    }
}

#[test]
fn excluyentes_tamano_y_xml_opc() {
    for pair in [
        ["DataModel", "DataModelSchema"],
        ["Report/Layout", "Report/definition/report.json"],
    ] {
        let mut p = parts("1.28");
        p.extend(pair.map(|n| (n.into(), vec![])));
        expected(&p, "OBC444");
        for error in [
            pbix_write::datamodel_of_pbix(&zip(&p)).unwrap_err(),
            pbix_write::from_pbit(&zip(&p), b"model").unwrap_err(),
        ] {
            assert!(error.starts_with("[OBC444]"), "{error}");
        }
    }
    let mut p = parts("1.28");
    p.push(("docProps/custom.xml".into(), vec![0; (2 << 20) + 1]));
    expected(&p, "OBC445");
    p.pop();
    for malformed in [
        b"<Types>".as_slice(),
        b"<Override PartName='/Version'/>",
        br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/Version"/></Types>"#,
    ] {
        p[1].1 = malformed.into();
        expected(&p, "OBC446");
    }
    expected(&p[..1], "OBC446");
}

#[test]
fn pbir_nombres_unicos_por_ambito_y_limites() {
    let mut p = parts("1.32");
    let part = |path: &str, doc: serde_json::Value| (format!("Report/definition/{path}"), doc.to_string().into_bytes());
    p.extend([
        part("pages/Uno/page.json", json!({"name": "Uno", "pageBinding": {"name": "detalle_1"}})),
        part("pages/Dos/page.json", json!({"name": "Dos"})),
        part("pages/Uno/visuals/v-1/visual.json", json!({"name": "v-1"})),
        part("pages/Dos/visuals/v-1/visual.json", json!({"name": "v-1"})),
    ]);
    validate::package_bytes(&zip(&p)).unwrap();
    p.push(part("pages/Dos/visuals/v-2/visual.json", json!({"name": "v-1"})));
    expected(&p, "OBC447");
    p.pop();
    p.push(part("pages/Tres/page.json", json!({"name": "Uno"})));
    expected(&p, "OBC447");
    p.pop();
    p.push(part("pages/Tres/page.json", json!({"name": "Tres", "pageBinding": {"name": "mal nombre"}})));
    expected(&p, "OBC447");
    p.pop();
    p.push(part("pages/Tres/page.json", json!({})));
    expected(&p, "OBC447");
    for kind in ["pages", "visuals", "resources"] {
        let mut p = parts("1.32");
        for i in 0..1001 {
            let name = format!("n{i}");
            let path = match kind {
                "pages" => format!("pages/{name}/page.json"),
                "visuals" => format!("pages/p/visuals/{name}/visual.json"),
                _ => break,
            };
            p.push(part(&path, json!({"name": name})));
        }
        if kind == "resources" {
            p.push(part("report.json", json!({"resourcePackages": vec![json!({}); 1001]})));
        }
        expected(&p, "OBC448");
    }
}

#[test]
fn version_calculada_y_connections_reescrita() {
    for (names, remote, version) in [
        (&[][..], false, "1.28"),
        (&[][..], true, "1.29"),
        (&["UnappliedChanges"][..], false, "1.30"),
        (&["DAXQueries/queries.json"][..], false, "1.31"),
        (&["DAXQueries", "Report/definition/report.json"][..], false, "1.32"),
        (&["TMDLScripts", "Report/definition/report.json"][..], true, "1.33"),
    ] {
        assert_eq!(validate::package_version(names.iter().copied(), remote), version);
    }
    let cases = [
        (json!({}), 1),
        (json!({"Connections":[{"ConnectionType":"pbiServiceLive","PbiServiceGroupId":""}]}), 2),
        (json!({"RemoteArtifacts":[{"DatasetId":"sample"}]}), 3),
        (json!({"Connections":[{"ConnectionType":"pbiServiceXmlaStyleLive"}]}), 4),
        (json!({"Connections":[{"ConnectionType":"pbiServiceXmlaStyleLive"},{"ConnectionType":"atScaleDatabaseLive"}]}), 5),
        (json!({"RemoteArtifacts":[{"OriginalWorkspaceObjectId":"sample"}],"Connections":[{"ConnectionType":"atScaleDatabaseLive"}]}), 6),
    ];
    for (mut connections, expected_version) in cases {
        connections["Version"] = 0.into();
        let mut p = parts("1.36");
        p.push(("Connections".into(), connections.to_string().into_bytes()));
        p.push(("UnappliedChanges".into(), vec![]));
        p.push(("DAXQueries/test".into(), vec![]));
        let b = pbix_write::from_pbit(&zip(&p), b"model").unwrap();
        let b = Pbix::open(b.as_slice()).unwrap();
        assert_eq!(b.read_text("Version").as_deref(), Some("1.31"));
        assert!(b.part("UnappliedChanges").is_none());
        let output: serde_json::Value = serde_json::from_slice(&b.read("Connections").unwrap()).unwrap();
        connections["Version"] = expected_version.into();
        assert_eq!(output, connections);
    }
}
