//! Genera variantes aisladas de un modelo sintético existente.
//! Uso: rel_variants plantilla.pbit tablas.abf directorio-de-salida
use pbi_formats::datamodel::{
    abf::Abf,
    model_read::read_info,
    model_write::{write_datamodel, MeasureDef, RelDef, RelationshipStorage, WriteOptions},
    read_tables, xpress9,
};
use pbi_formats::pbix_write::{datamodel_of_pbix, from_pbit};
use std::{error::Error, fs, io::Write, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [template, reference, output] = args.as_slice() else {
        return Err("uso: rel_variants plantilla.pbit tablas.abf directorio-de-salida".into());
    };
    let template = fs::read(template)?;
    let reference = fs::read(reference)?;
    let abf = Abf::parse(&reference)?;
    let tables = read_tables(&abf)?;
    let info = read_info(&abf)?;
    let relationships: Vec<_> = info
        .relationships
        .into_iter()
        .map(|r| RelDef {
            from_table: r.from_table,
            from_column: r.from_column,
            to_table: r.to_table,
            to_column: r.to_column,
            active: r.active,
            both: r.both,
        })
        .collect();
    if relationships.len() != 1 || relationships[0].from_table != "Hechos" {
        return Err("se espera la muestra sintética D3d, con una relación desde Hechos".into());
    }
    let output = Path::new(output);
    fs::create_dir_all(output)?;
    for (filename, relationship_storage, with_relationship) in [
        ("rel_v0.pbix", RelationshipStorage::Legacy, false),
        ("rel_v1.pbix", RelationshipStorage::Logical, true),
        ("rel_v2.pbix", RelationshipStorage::Materialized, true),
        (
            "rel_v3.pbix",
            RelationshipStorage::MaterializedWithStatistics,
            true,
        ),
        ("rel_v4.pbix", RelationshipStorage::Legacy, true),
    ] {
        let opts = WriteOptions {
            db_guid: Some("20921b52-67f7-4ba5-9b44-8e9a03144436".into()),
            relationships: if with_relationship {
                relationships.clone()
            } else {
                vec![]
            },
            relationship_storage,
            measures: vec![MeasureDef {
                table: "Hechos".into(),
                name: "Total Valor".into(),
                expression: "SUM(Hechos[Valor])".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let pbix = from_pbit(&template, &write_datamodel(&tables, &opts)?)?;
        let back = xpress9::unpack(&datamodel_of_pbix(&pbix)?)?;
        let back = Abf::parse(&back)?;
        assert_eq!(
            read_info(&back)?.relationships.len(),
            opts.relationships.len()
        );
        let reread = read_tables(&back)?;
        assert_eq!(reread.len(), tables.len());
        for (actual, expected) in reread.iter().zip(&tables) {
            assert_eq!(actual.name, expected.name);
            assert_eq!(actual.columns.len(), expected.columns.len());
            for (actual, expected) in actual.columns.iter().zip(&expected.columns) {
                assert_eq!(actual.name, expected.name);
                assert_eq!(actual.values, expected.values);
            }
        }
        fs::File::create_new(output.join(filename))?.write_all(&pbix)?;
        println!("{filename}");
    }
    Ok(())
}
