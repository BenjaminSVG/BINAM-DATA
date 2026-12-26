//! Escritor de modelo: ida y vuelta propia (escribir -> leer) para todos los tipos, nulos, texto Unicode y varios segmentos.

use pbi_formats::datamodel::{abf::Abf, model_write, read_tables, xpress9, ColumnData, TableData, Value};

fn sample() -> Vec<TableData> {
    let n = 1000;
    let col = |name: &str, dt: u32, f: &dyn Fn(usize) -> Value| ColumnData { name: name.into(), data_type: dt, values: (0..n).map(f).collect() };
    vec![
        TableData {
            name: "Ventas".into(),
            columns: vec![
                col("Id", 6, &|i| Value::Int(i as i64 * 3 - 500)),
                col("Grande", 6, &|i| if i % 7 == 0 { Value::Null } else { Value::Int(10_000_000_000 + i as i64) }),
                col("Precio", 8, &|i| if i % 11 == 0 { Value::Null } else { Value::Float(i as f64 * 0.37) }),
                col("Moneda", 10, &|i| Value::Currency(i as i64 * 12345)),
                col("Fecha", 9, &|i| Value::Date(43000.0 + (i % 40) as f64)),
                col("Activo", 11, &|i| Value::Bool(i % 3 == 0)),
                col("Texto", 2, &|i| if i % 5 == 0 { Value::Null } else { Value::Str(format!("cliente {} ñandú €{}", i % 37, i % 3)) }),
                col("Constante", 6, &|_| Value::Int(7)),
                col("SoloNulos", 2, &|_| Value::Null),
            ],
        },
        TableData { name: "Vacia".into(), columns: vec![ColumnData { name: "x".into(), data_type: 2, values: vec![] }] },
        TableData { name: "Una fila".into(), columns: vec![ColumnData { name: "y".into(), data_type: 6, values: vec![Value::Int(-1)] }] },
    ]
}

fn same(a: &[TableData], b: &[TableData]) {
    assert_eq!(a.len(), b.len());
    for t in a {
        let u = b.iter().find(|u| u.name == t.name).unwrap_or_else(|| panic!("falta {}", t.name));
        assert_eq!(t.columns.len(), u.columns.len(), "{}", t.name);
        for c in &t.columns {
            let d = u.columns.iter().find(|d| d.name == c.name).unwrap();
            assert_eq!(c.values.len(), d.values.len(), "{}[{}]", t.name, c.name);
            for (i, (x, y)) in c.values.iter().zip(&d.values).enumerate() {
                let ok = match (x, y) {
                    (Value::Float(p), Value::Float(q)) => p == q,
                    _ => x == y,
                };
                assert!(ok, "{}[{}] fila {i}: {x:?} vs {y:?}", t.name, c.name);
            }
        }
    }
}

#[test]
fn escribir_y_leer_abf() {
    let t = sample();
    let abf = model_write::write_abf(&t, &Default::default()).unwrap();
    let p = Abf::parse(&abf).unwrap();
    let back = read_tables(&p).unwrap();
    same(&t, &back);
}

#[test]
fn segmento_con_vacios_conserva_los_valores_segun_la_cabecera_nativa() {
    use pbi_formats::datamodel::vertipaq::{self, Dict};
    let column = ColumnData {
        name: "Cantidad".into(),
        data_type: 6,
        values: vec![Value::Int(12), Value::Null, Value::Int(8), Value::Int(12), Value::Int(9)],
    };
    let encoded = pbi_formats::datamodel::vertipaq_write::encode_column(&column, 0).unwrap();
    let segments = vertipaq::parse_idf(&encoded.idf).unwrap();
    let meta = vertipaq::parse_idfmeta(&encoded.idfmeta).unwrap();
    let Dict::Long(dictionary) = vertipaq::parse_dictionary(&encoded.dictionary).unwrap() else {
        panic!("se esperaba un diccionario de enteros");
    };
    let ids = vertipaq::decode_segment(&segments[0], &meta[0], i64::from(meta[0].first_run_value)).unwrap();
    let values: Vec<_> = ids.into_iter().map(|id| {
        dictionary.get((id - vertipaq::XM_FIRST_DATA_ID) as usize).map_or(Value::Null, |&value| Value::Int(value))
    }).collect();
    assert_eq!(values, column.values);

    let mut invalid = encoded.idfmeta;
    invalid[69..73].copy_from_slice(&3u32.to_le_bytes()); // first_run_value
    let error = pbi_formats::validate::vertipaq_column(&invalid).unwrap_err();
    assert!(error.starts_with("[OBC452]"), "{error}");
}

#[test]
fn diccionario_largo_latin1_conserva_valores() {
    let values = vec![
        Value::Str("a".into()),
        Value::Str("ábc1".repeat(2500)),
        Value::Null,
        Value::Str("ábc2".repeat(2500)),
        Value::Str("a".into()),
    ];
    let tables = vec![TableData {
        name: "Texto largo".into(),
        columns: vec![ColumnData {
            name: "Texto".into(),
            data_type: 2,
            values,
        }],
    }];
    let raw = model_write::write_abf(&tables, &Default::default()).unwrap();
    let abf = Abf::parse(&raw).unwrap();
    let dictionary = abf.files.iter().find(|f| f.path.ends_with(".dictionary")).unwrap();
    assert_eq!(&abf.bytes(dictionary)[87..91], &703121u32.to_le_bytes());
    same(&tables, &read_tables(&abf).unwrap());
}

#[test]
fn particion_externa_sin_fuente_se_guarda_en_import() {
    let tables = sample();
    let opts = model_write::WriteOptions {
        partition_modes: [("Vacia".into(), 1), ("Ventas".into(), 4), ("Una fila".into(), 5)].into(),
        ..Default::default()
    };
    let raw = model_write::write_abf(&tables, &opts).unwrap();
    let abf = Abf::parse(&raw).unwrap();
    let info = pbi_formats::datamodel::model_read::read_info(&abf).unwrap();
    assert_eq!(info.partition_modes.len(), 3);
    assert!(info.partition_modes.iter().all(|(_, mode)| *mode == 0));
    same(&tables, &read_tables(&abf).unwrap());
}

/// Tabla de 0 filas con columna de texto: como en _Measures de muestra A (Desktop), no hay fichero .dictionary,
/// DictionaryStorage queda sin StorageFileID, AttributeHierarchyStorage.MaterializationType=2 y no existe tabla H$.
#[test]
fn tablas_calculadas_marcan_particion_tabla_y_columnas() {
    let tables = sample();
    let opts = model_write::WriteOptions {
        calc_tables: [("Una fila".into(), "ROW(\"y\", -1)".into())].into(),
        column_meta: [(("Una fila".into(), "y".into()), model_write::ColumnMetaW {
            column_type: 4,
            system_flags: Some(0),
            ..Default::default()
        })].into(),
        ..Default::default()
    };
    let raw = model_write::write_abf(&tables, &opts).unwrap();
    let abf = Abf::parse(&raw).unwrap();
    let meta = pbi_formats::datamodel::meta::open(&abf).unwrap();
    let mut stmt = meta.conn.prepare(
        "SELECT p.Type, t.SystemFlags, p.SystemFlags, c.Type, c.SystemFlags
         FROM Partition p JOIN [Table] t ON t.ID = p.TableID JOIN [Column] c ON c.TableID = t.ID
         WHERE t.Name IN ('Una fila', 'Vacia') ORDER BY p.Type, c.Type",
    ).unwrap();
    let flags: Vec<_> = stmt.query_map([], |r| Ok((
        r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?,
    ))).unwrap().collect::<Result<_, _>>().unwrap();
    assert_eq!(flags, [(2, 2, 2, 3, 2), (2, 2, 2, 4, 2), (4, 0, 0, 1, 0), (4, 0, 0, 3, 0)]);
    same(&tables, &read_tables(&abf).unwrap());

    pbi_formats::validate::metadata(&meta.conn).unwrap();
}

#[test]
fn validador_rechaza_flags_incompletos_en_tablas_calculadas() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE [Table] (ID INTEGER, Name TEXT, SystemFlags INTEGER);
         CREATE TABLE Partition (TableID INTEGER, Name TEXT, Type INTEGER, SystemFlags INTEGER);
         CREATE TABLE [Column] (TableID INTEGER, Type INTEGER, SystemFlags INTEGER);
         INSERT INTO [Table] VALUES (1, 'Una fila', 2), (2, 'Importada', 0);
         INSERT INTO Partition VALUES (1, 'Una fila', 2, 2), (2, 'Importada', 4, 0);
         INSERT INTO [Column] VALUES (1, 3, 2), (1, 4, 2), (2, 1, 0);",
    ).unwrap();
    pbi_formats::validate::metadata(&conn).unwrap();
    for update in [
        "UPDATE Partition SET SystemFlags = 0 WHERE Type = 2",
        "UPDATE [Table] SET SystemFlags = 0 WHERE Name = 'Una fila'",
        "UPDATE [Column] SET SystemFlags = NULL WHERE Type = 4",
    ] {
        conn.execute_batch("SAVEPOINT invalid_flags").unwrap();
        assert_eq!(conn.execute(update, []).unwrap(), 1);
        let error = pbi_formats::validate::metadata(&conn).unwrap_err();
        assert!(error.starts_with("[OBC451]"), "{error}");
        assert!(error.contains("Una fila"), "{error}");
        conn.execute_batch("ROLLBACK TO invalid_flags; RELEASE invalid_flags").unwrap();
    }
}

#[test]
fn tabla_vacia_sin_diccionario_ni_h() {
    use pbi_formats::datamodel::{meta, model_write::WriteOptions};
    let t = vec![
        TableData { name: "Vacia".into(), columns: vec![
            ColumnData { name: "Texto".into(), data_type: 2, values: vec![] },
            ColumnData { name: "Numero".into(), data_type: 6, values: vec![] },
        ] },
        TableData { name: "Una".into(), columns: vec![ColumnData { name: "x".into(), data_type: 2, values: vec![Value::Str("a".into())] }] },
    ];
    for profile in [0u8, 1, 2, 3] {
        let o = WriteOptions { storage_profile: profile, ..Default::default() };
        let dm = model_write::write_datamodel(&t, &o).unwrap();
        let raw = xpress9::unpack(&dm).unwrap();
        let abf = Abf::parse(&raw).unwrap();
        let m = meta::open(&abf).unwrap();
        let c = &m.conn;
        // H$ solo en columnas con vacios: aqui ninguna.
        let h_empty: i64 = c.query_row("SELECT COUNT(*) FROM [Table] WHERE Name LIKE 'H$Vacia %'", [], |r| r.get(0)).unwrap();
        let h_una: i64 = c.query_row("SELECT COUNT(*) FROM [Table] WHERE Name LIKE 'H$Una %'", [], |r| r.get(0)).unwrap();
        assert_eq!((h_empty, h_una), (0, 0), "perfil {profile}");
        // Column1 de la tabla vacia: DictionaryStorage sin StorageFileID y sin .dictionary en StorageFile
        let (mt, sfid): (i64, i64) = c.query_row(
            "SELECT ahs.MaterializationType, ds.StorageFileID FROM [Column] col
             JOIN ColumnStorage cs ON cs.ID = col.ColumnStorageID
             JOIN DictionaryStorage ds ON ds.ID = cs.DictionaryStorageID
             JOIN AttributeHierarchy ah ON ah.ColumnID = col.ID
             JOIN AttributeHierarchyStorage ahs ON ah.AttributeHierarchyStorageID = ahs.ID
             JOIN [Table] t ON t.ID = col.TableID
             WHERE t.Name = 'Vacia' AND COALESCE(col.ExplicitName, col.InferredName) = 'Texto'",
            [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((mt, sfid), (2, 0), "perfil {profile}");
        let dict_files: i64 = c.query_row(
            "SELECT COUNT(*) FROM StorageFile sf JOIN StorageFolder f ON sf.StorageFolderID = f.ID
             WHERE f.Path LIKE 'Vacia (%).tbl' AND sf.FileName LIKE '%.dictionary'", [], |r| r.get(0)).unwrap();
        assert_eq!(dict_files, 0, "perfil {profile}");
        // y la tabla con filas si tiene diccionario
        let dict_una: i64 = c.query_row(
            "SELECT COUNT(*) FROM StorageFile sf JOIN StorageFolder f ON sf.StorageFolderID = f.ID
             WHERE f.Path LIKE 'Una (%).tbl' AND sf.FileName LIKE '%.dictionary'", [], |r| r.get(0)).unwrap();
        assert_eq!(dict_una, 1, "perfil {profile}");
    }
    // la lectura sigue funcionando: 0 filas en las vacias, 1 en la otra
    let o = WriteOptions::default();
    let dm = model_write::write_datamodel(&t, &o).unwrap();
    let back = read_tables(&Abf::parse(&xpress9::unpack(&dm).unwrap()).unwrap()).unwrap();
    same(&t, &back);
}

#[test]
fn escribir_y_leer_datamodel_empaquetado() {
    let t = sample();
    let dm = model_write::write_datamodel(&t, &Default::default()).unwrap();
    let abf = xpress9::unpack(&dm).unwrap();
    let back = read_tables(&Abf::parse(&abf).unwrap()).unwrap();
    same(&t, &back);
}

#[test]
fn leer_y_reescribir_muestra_real() {
    // Si existe el ABF de una muestra real (out/pbix_dm), leerlo, reescribirlo con el escritor propio y volver a leerlo.
    let Ok(bytes) = std::fs::read(r"C:\w\out\pbix_dm\Revenue_Opportunities.abf") else {
        eprintln!("SALTADO: falta out/pbix_dm/Revenue_Opportunities.abf (oracle/pbix_golden.py)");
        return;
    };
    let t = read_tables(&Abf::parse(&bytes).unwrap()).unwrap();
    let abf = model_write::write_abf(&t, &Default::default()).unwrap();
    let back = read_tables(&Abf::parse(&abf).unwrap()).unwrap();
    same(&t, &back);
}

/// Metadatos que acompanan a las tablas: anotacion del modelo (OpenBI.Schema), medidas, relaciones y particion M se leen de vuelta;
/// con ellos se reconstruye un TMSL valido y `to_pbit` / `schema_of_pbit` lo llevan al formato de plantilla y de vuelta.
#[test]
fn metadatos_ida_y_vuelta_y_tmsl() {
    use pbi_formats::datamodel::model_read::{self, SCHEMA_ANNOTATION};
    use pbi_formats::datamodel::model_write::{MeasureDef, RelDef, WriteOptions};
    let t = sample();
    let mut o = WriteOptions::default();
    o.annotations.push((SCHEMA_ANNOTATION.into(), "{\"model\":{\"tables\":[]},\"ñ\":\"€\"}".into()));
    o.measures.push(MeasureDef { table: "Ventas".into(), name: "Total".into(), expression: "SUM(Ventas[Precio])".into(), format: Some("#,0.00".into()), description: Some("d".into()), hidden: true, folder: Some("F".into()), data_type: None });
    o.measures.push(MeasureDef { table: "Ventas".into(), name: "Filas".into(), expression: "COUNTROWS(Ventas)".into(), data_type: Some(6), ..Default::default() });
    o.relationships.push(RelDef { from_table: "Ventas".into(), from_column: "Id".into(), to_table: "Una fila".into(), to_column: "y".into(), active: false, both: true });
    o.m_expressions.insert("Ventas".into(), "let\n    Source = 1\nin\n    Source".into());
    let dm = model_write::write_datamodel(&t, &o).unwrap();
    let abf = xpress9::unpack(&dm).unwrap();
    let abf = Abf::parse(&abf).unwrap();
    let info = model_read::read_info(&abf).unwrap();
    assert_eq!(info.annotation(SCHEMA_ANNOTATION), Some("{\"model\":{\"tables\":[]},\"ñ\":\"€\"}"));
    assert_eq!(info.measures.len(), 2);
    let m = &info.measures[0];
    assert_eq!((m.table.as_str(), m.name.as_str(), m.expression.as_str(), m.format.as_deref(), m.hidden, m.folder.as_deref()), ("Ventas", "Total", "SUM(Ventas[Precio])", Some("#,0.00"), true, Some("F")));
    let unformatted = &info.measures[1];
    assert_eq!((unformatted.name.as_str(), unformatted.format.as_deref(), unformatted.data_type), ("Filas", None, Some(6)));
    assert_eq!(info.relationships.len(), 1);
    let r = &info.relationships[0];
    assert_eq!((r.from_table.as_str(), r.from_column.as_str(), r.to_table.as_str(), r.to_column.as_str(), r.active, r.both), ("Ventas", "Id", "Una fila", "y", false, true));
    assert!(info.m_partitions.iter().any(|(n, e)| n == "Ventas" && e.contains("Source = 1")));
    let tables = read_tables(&abf).unwrap();
    let tm: serde_json::Value = serde_json::from_str(&model_read::synth_tmsl("X", &tables, &info)).unwrap();
    let ts = tm["model"]["tables"].as_array().unwrap();
    assert_eq!(ts.len(), 3);
    let v = ts.iter().find(|x| x["name"] == "Ventas").unwrap();
    assert_eq!(v["measures"][0]["isHidden"], true);
    assert_eq!(tm["model"]["relationships"][0]["crossFilteringBehavior"], "bothDirections");
    assert_eq!(tm["model"]["relationships"][0]["isActive"], false);

    // .pbix -> .pbit -> esquema
    let pbit0 = {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let op = zip::write::SimpleFileOptions::default();
        for (n, b) in [("Version", b"1\0.\x003\x000\0".to_vec()), ("[Content_Types].xml", br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/DataModelSchema" ContentType=""/></Types>"#.to_vec()), ("Report/Layout", b"{}".to_vec())] {
            z.start_file(n, op).unwrap();
            std::io::Write::write_all(&mut z, &b).unwrap();
        }
        z.finish().unwrap().into_inner()
    };
    let pbix = pbi_formats::pbix_write::from_pbit(&pbit0, &dm).unwrap();
    assert_eq!(pbi_formats::pbix_write::datamodel_of_pbix(&pbix).unwrap(), dm);
    let pbit = pbi_formats::pbix_write::to_pbit(&pbix, "{\"a\":\"ñ€\"}").unwrap();
    assert_eq!(pbi_formats::pbix_write::schema_of_pbit(&pbit).unwrap(), "{\"a\":\"ñ€\"}");
    let z = pbi_formats::Pbix::open(std::io::Cursor::new(&pbit)).unwrap();
    assert!(z.part("DataModelSchema").is_some() && z.part("DataModel").is_none() && z.part("Report/Layout").is_some());
    assert!(z.read_text_utf8("[Content_Types].xml").unwrap().contains("/DataModelSchema\""));
}


/// Verifica el enlace hasta el IDF de sistema y el orden de sus posiciones.
/// El orden del destino difiere del origen y el último ID no tiene destino.
#[test]
fn indice_de_relacion_materializado() {
    use pbi_formats::datamodel::{
        meta, model_read::read_info,
        model_write::{RelDef, RelationshipStorage, WriteOptions},
        vertipaq::parse_idfmeta,
    };
    let table = |name: &str, values: &[i64]| TableData {
        name: name.into(),
        columns: vec![ColumnData {
            name: "Id".into(),
            data_type: 6,
            values: values.iter().copied().map(Value::Int).collect(),
        }],
    };
    let tables = [table("Dim", &[20, 10]), table("Fact", &[10, 99, 20, 10])];
    let relation = RelDef {
        from_table: "Fact".into(),
        from_column: "Id".into(),
        to_table: "Dim".into(),
        to_column: "Id".into(),
        active: true,
        both: false,
    };
    for storage in [RelationshipStorage::default(), RelationshipStorage::MaterializedWithStatistics] {
        let opts = WriteOptions {
            relationships: vec![relation.clone()],
            relationship_storage: storage,
            ..Default::default()
        };
        let data = model_write::write_datamodel(&tables, &opts).unwrap();
        let bytes = xpress9::unpack(&data).unwrap();
        let abf = Abf::parse(&bytes).unwrap();
        same(&tables, &read_tables(&abf).unwrap());
        let model = read_info(&abf).unwrap();
        assert_eq!(model.relationships.len(), 1);
        let rel = &model.relationships[0];
        assert_eq!((rel.from_table.as_str(), rel.to_table.as_str(), rel.active, rel.both), ("Fact", "Dim", true, false));

        let meta = meta::open(&abf).unwrap();
        let (n, filename, metaname): (usize, String, String) = meta.conn.query_row(
            "SELECT idx.RecordCount, f.FileName, fm.FileName FROM Relationship AS r
             JOIN RelationshipStorage rs ON rs.ID=r.RelationshipStorageID
             JOIN RelationshipIndexStorage idx ON idx.ID=rs.RelationshipIndexStorageID
             JOIN [Table] st ON st.ID=idx.SystemTableID AND st.ModelID=0 AND st.SystemFlags=1
             JOIN [Column] c ON c.TableID=st.ID AND c.ExplicitName='INDEX'
             JOIN ColumnPartitionStorage cp ON cp.ColumnStorageID=c.ColumnStorageID
             JOIN SegmentStorage s ON s.ID=cp.SegmentStorageID
             JOIN StorageFile f ON f.ID=cp.StorageFileID
             JOIN StorageFile fm ON fm.ID=s.StorageFileID",
            [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).unwrap();
        let idf = abf.by_name(&filename).unwrap();
        let seg = &parse_idfmeta(abf.by_name(&metaname).unwrap()).unwrap()[0];
        assert_eq!((n, seg.records, seg.bit_width), (6, 6, 2));
        assert_eq!(idf.len(), 16);
        assert_eq!(u64::from_le_bytes(idf[..8].try_into().unwrap()), 1);
        let packed = u64::from_le_bytes(idf[8..].try_into().unwrap());
        let decoded: Vec<_> = (0..n).map(|slot| (packed >> (slot * seg.bit_width as usize)) & 3).collect();
        assert_eq!(decoded, [0, 0, 0, 2, 1, 0]);
    }
}

// ---- limites y cultura (hallazgos de la revision F)

#[test]
fn rle_enorme_se_rechaza_antes_de_reservar() {
    use pbi_formats::datamodel::vertipaq::{decode_segment_max, IdfSegment, SegMeta};
    // un RLE que declara 399 M filas cabe en MAX_ROWS (400 M) pero no en el presupuesto del llamador: debe fallar sin materializarlo
    let seg = IdfSegment { entries: vec![(5, 399_000_000)], packed: vec![] };
    let m = SegMeta { records: 399_000_000, min_data_id: 3, ..Default::default() };
    assert!(decode_segment_max(&seg, &m, 3, 1000).is_err());
    // bit-packed: 10 palabras de 1 bit = 640 valores, mas que el tope de 100
    let seg = IdfSegment { entries: vec![(0xFFFF_FFFF, 640)], packed: vec![1; 10] };
    let m = SegMeta { records: 640, min_data_id: 3, count_bit_packed: 640, bit_width: 1, ..Default::default() };
    assert!(decode_segment_max(&seg, &m, 3, 100).is_err());
    assert_eq!(decode_segment_max(&seg, &m, 3, 1000).unwrap().len(), 640);
}

#[test]
fn presupuesto_comun_de_celdas_y_texto() {
    use pbi_formats::datamodel::read_tables_with_limits;
    let t = sample();
    let abf = model_write::write_abf(&t, &Default::default()).unwrap();
    let p = Abf::parse(&abf).unwrap();
    // 9 columnas x 1000 filas + 2 pequenas: con 5000 celdas en total debe rechazarse (antes cada columna tenia su propio tope)
    assert!(read_tables_with_limits(&p, 5000, u64::MAX).is_err());
    assert!(read_tables_with_limits(&p, u64::MAX, 100).is_err(), "tope de bytes de texto");
    assert!(read_tables_with_limits(&p, 1_000_000, 1 << 30).is_ok());
}

#[test]
fn conserva_funciones_en_los_metadatos_del_datamodel() {
    use pbi_formats::datamodel::model_read::{read_info, synth_tmsl};
    use serde_json::{json, Value};

    let tables = sample();
    let function = json!({
        "name": "Binam.Doble",
        "expression": "(x : NUMERIC = 3) => x * 2",
        "description": ["Función de ejemplo", "Segunda línea"],
        "isHidden": true,
        "lineageTag": "c03ca235-269a-465d-9a77-b76eb8f2d472"
    });
    let options = model_write::WriteOptions { functions: vec![function.clone()], function_compatibility: Some(1800), ..Default::default() };
    let data = model_write::write_abf(&tables, &options).unwrap();
    let info = read_info(&Abf::parse(&data).unwrap()).unwrap();
    let mut expected = function;
    expected["description"] = json!("Función de ejemplo\nSegunda línea");
    assert_eq!(info.functions, [expected.clone()]);
    assert_eq!(info.compatibility_level, Some(1800));
    assert_eq!(model_write::WriteOptions::from_model_info(&info).function_compatibility, Some(1800));
    let schema: Value = serde_json::from_str(&synth_tmsl("Modelo", &tables, &info)).unwrap();
    assert_eq!(schema["model"]["functions"][0], expected);
    assert_eq!(schema["compatibilityLevel"], 1800);
}

#[test]
fn la_cultura_del_modelo_se_conserva() {
    use pbi_formats::datamodel::model_read::read_info;
    let t = sample();
    let o = model_write::WriteOptions { culture: Some("es-PY".into()), source_query_culture: Some("en-US".into()), ..Default::default() };
    let abf = model_write::write_abf(&t, &o).unwrap();
    let info = read_info(&Abf::parse(&abf).unwrap()).unwrap();
    assert_eq!(info.culture.as_deref(), Some("es-PY"));
    assert_eq!(info.source_query_culture.as_deref(), Some("en-US"));
    assert_eq!(model_write::lcid_of("es-PY"), 15370);
    let d = model_write::write_abf(&t, &Default::default()).unwrap();
    assert_eq!(read_info(&Abf::parse(&d).unwrap()).unwrap().culture.as_deref(), Some("en-US"));
}

#[test]
fn xpress9_bloque_con_bits_menores_que_la_cabecera_es_error_de_formato() {
    // bloque valido al que se le pone total_bits < 256 y se recalcula el CRC: antes `total_bits - 256` desbordaba
    let abf = vec![1u8; 100];
    let packed = xpress9::pack(&abf, 7);
    let bl = xpress9::blocks(&packed).unwrap();
    let (u, blk) = (bl[0].0, bl[0].1.to_vec());
    let mut b = blk[..32].to_vec(); // 32 bytes => ceil(bits/8)==32 admite total_bits en 249..=255 (< 256)
    b[8..12].copy_from_slice(&250u32.to_le_bytes());
    let crc = {
        let mut c = 0xFFFF_FFFFu32;
        for &x in &b[..28] {
            c ^= x as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
            }
        }
        !c
    };
    b[28..32].copy_from_slice(&crc.to_le_bytes());
    assert!(xpress9::decompress_block(&b, u).is_err());
}

#[test]
fn diccionarios_siguen_el_orden_de_valores() {
    use pbi_formats::datamodel::vertipaq::{parse_dictionary, Dict};
    use pbi_formats::datamodel::vertipaq_write::encode_column;

    let column = |data_type, values| ColumnData { name: "Valor".into(), data_type, values };
    let numbers = column(8, vec![Value::Float(12.0), Value::Float(1.0), Value::Float(3.0)]);
    let encoded = encode_column(&numbers, 0).unwrap();
    assert!(matches!(parse_dictionary(&encoded.dictionary).unwrap(), Dict::Real(v) if v == [1.0, 3.0, 12.0]));
    assert_eq!(encoded.ids, [5, 3, 4]);
    let mut unordered = encoded.dictionary;
    unordered[40..48].copy_from_slice(&13.0f64.to_le_bytes());
    assert!(pbi_formats::validate::vertipaq_dictionary(&unordered, 8, 1033).unwrap_err().starts_with("[OBC453]"));

    let names = column(2, ["Fever", "Cough", "Back Pain"].map(|v| Value::Str(v.into())).into());
    let encoded = encode_column(&names, 0).unwrap();
    assert!(matches!(parse_dictionary(&encoded.dictionary).unwrap(), Dict::Str(v) if v == ["Back Pain", "Cough", "Fever"]));
    assert_eq!(encoded.ids, [5, 4, 3]);
}

/// R123, medido en Desktop 2.161: la columna con vacios lleva jerarquia materializada (H$) y la
/// relacion con claves sin pareja `Flags = 1`.
#[test]
fn vacios_materializan_la_jerarquia_y_marcan_la_relacion() {
    use pbi_formats::datamodel::meta;
    let col = |name: &str, values: Vec<Value>| ColumnData { name: name.into(), data_type: 6, values };
    let ints = |v: &[i64]| v.iter().map(|&x| if x < 0 { Value::Null } else { Value::Int(x) }).collect::<Vec<_>>();
    let tables = vec![
        TableData { name: "Ventas".into(), columns: vec![col("IdCliente", ints(&[1, 2, -1, -1, 9, 1]))] },
        TableData { name: "Clientes".into(), columns: vec![col("IdCliente", ints(&[1, 2, 3]))] },
    ];
    let opts = model_write::WriteOptions {
        relationships: vec![model_write::RelDef { from_table: "Ventas".into(), from_column: "IdCliente".into(), to_table: "Clientes".into(), to_column: "IdCliente".into(), active: true, both: false }],
        ..Default::default()
    };
    let raw = model_write::write_abf(&tables, &opts).unwrap();
    let m = meta::open(&Abf::parse(&raw).unwrap()).unwrap();
    let one = |q: &str| m.conn.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap();
    let of = |what: &str| one(&format!("SELECT {what} FROM ColumnStorage cs JOIN [Column] c ON c.ID=cs.ColumnID JOIN [Table] t ON t.ID=c.TableID JOIN DictionaryStorage d ON d.ID=cs.DictionaryStorageID JOIN AttributeHierarchyStorage a ON a.AttributeHierarchyID=c.AttributeHierarchyID WHERE t.Name='Ventas' AND c.ExplicitName='IdCliente'"));
    assert_eq!((of("a.DistinctDataCount"), of("cs.Statistics_DistinctStates")), (4, 3), "1, 2, 9 y el vacio");
    assert_eq!((of("d.IsNullable"), of("a.MaterializationType"), of("a.ColumnDataToPosition")), (1, 0, 1));
    assert_eq!(of("(SELECT COUNT(*) FROM [Column] h WHERE h.TableID = a.SystemTableID)"), 2);
    assert_eq!(one("SELECT COUNT(*) FROM [Table] WHERE Name LIKE 'H$%'"), 1, "Clientes sin vacios no tiene H$");
    assert_eq!(one("SELECT Flags FROM RelationshipIndexStorage"), 1);
    pbi_formats::validate::metadata(&m.conn).unwrap();
}

#[test]
fn moneda_con_vacios_y_columna_toda_vacia() {
    use pbi_formats::datamodel::meta;
    let tables = vec![TableData { name: "T".into(), columns: vec![
        ColumnData { name: "Envio".into(), data_type: 10, values: vec![Value::Currency(10_000), Value::Null, Value::Currency(900_000_000_000)] },
        ColumnData { name: "Nada".into(), data_type: 2, values: vec![Value::Null, Value::Null, Value::Null] },
    ] }];
    let raw = model_write::write_abf(&tables, &Default::default()).unwrap();
    let abf = Abf::parse(&raw).unwrap();
    let m = meta::open(&abf).unwrap();
    let get = |name: &str| m.conn.query_row(
        "SELECT a.MaterializationType, a.ColumnDataToPosition, a.DistinctDataCount, cs.Statistics_DistinctStates,
                (SELECT COUNT(*) FROM [Column] h WHERE h.TableID = a.SystemTableID)
         FROM ColumnStorage cs JOIN [Column] c ON c.ID=cs.ColumnID JOIN AttributeHierarchyStorage a ON a.AttributeHierarchyID=c.AttributeHierarchyID
         WHERE c.ExplicitName=?",
        [name], |r| Ok([r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])).unwrap();
    // moneda con vacios: diccionario (por valor Desktop exige `.hidx` y no carga el modelo)
    assert_eq!(get("Envio"), [0, 1, 3, 2, 2]);
    assert_eq!(get("Nada"), [0, 1, 1, 1, 2]);
    pbi_formats::validate::metadata(&m.conn).unwrap();
    same(&tables, &read_tables(&abf).unwrap());
}

#[test]
fn diccionario_de_texto_con_vacios_o_sin_cadenas_como_desktop() {
    use pbi_formats::datamodel::vertipaq::{parse_dictionary, Dict};
    let dict = |values: Vec<Value>| {
        let c = ColumnData { name: "Nota".into(), data_type: 2, values };
        pbi_formats::datamodel::vertipaq_write::encode_column(&c, 1).unwrap().dictionary
    };
    // cabecera (36 B), longitud máxima (8), páginas (8); en la página, máscara (8) y el byte medido
    let pages = |d: &[u8]| u64::from_le_bytes(d[45..53].try_into().unwrap());
    let flag = |d: &[u8]| d[61];
    let s = |x: &str| Value::Str(x.into());

    let with_empty = dict(vec![s(""), s("b"), Value::Null]); // R153
    assert_eq!((pages(&with_empty), flag(&with_empty)), (1, 1));
    let plain = dict(vec![s("a"), s("b"), Value::Null]);
    assert_eq!((pages(&plain), flag(&plain)), (1, 0));
    // R153: con "" el diccionario largo va plano (Huffman no carga en Desktop)
    let long = dict(vec![s(""), s(&"abc1".repeat(2500)), s(&"abc2".repeat(2500))]);
    assert_eq!(long[78], 0);
    let all_null = dict(vec![Value::Null, Value::Null]); // R151
    assert_eq!(pages(&all_null), 0);
    assert!(matches!(parse_dictionary(&all_null).unwrap(), Dict::Str(v) if v.is_empty()));
}
