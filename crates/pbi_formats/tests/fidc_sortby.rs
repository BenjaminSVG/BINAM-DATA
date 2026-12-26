//! «Ordenar por columna» del DataModel (`Column.SortByColumnID`, notes/50 fila 8): `read_info` lo lee
//! y `synth_tmsl` lo emite como `sortByColumn` para que el importador lo lleve a `meta.cols[*].sortby`.
//! Usa \`BINAM_SAMPLE_E_ABF\` (se salta si no esta).

use pbi_formats::datamodel::{abf::Abf, model_read, read_tables};

#[test]
fn sortby_column_del_datamodel_llega_al_tmsl() {
    let Some(path) = std::env::var_os("BINAM_SAMPLE_E_ABF") else { return };
    let path = std::path::Path::new(&path);
    let Ok(bytes) = std::fs::read(path) else {
        eprintln!("SALTADO: falta {}", path.display());
        return;
    };
    let abf = Abf::parse(&bytes).unwrap();
    let info = model_read::read_info(&abf).unwrap();
    assert!(
        info.sort_columns.iter().any(|(t, c, s)| t == "CALENDARIO" && c == "MESES" && s == "NMES"),
        "sort_columns: {:?}",
        info.sort_columns
    );
    assert!(info.sort_columns.iter().any(|(t, c, s)| t == "LocalDateTable_42d1f4e6-a992-4707-90b6-a79662de47ba" && c == "Mes" && s == "NroMes"));

    let tables = read_tables(&abf).unwrap();
    let tmsl: serde_json::Value = serde_json::from_str(&model_read::synth_tmsl("X", &tables, &info)).unwrap();
    let ts = tmsl["model"]["tables"].as_array().unwrap();
    let col = |t: &str, c: &str| {
        ts.iter()
            .find(|x| x["name"] == t)
            .and_then(|x| x["columns"].as_array().unwrap().iter().find(|y| y["name"] == c))
            .unwrap_or_else(|| panic!("falta {t}[{c}]"))
            .clone()
    };
    assert_eq!(col("CALENDARIO", "MESES")["sortByColumn"], "NMES");
    assert_eq!(col("CALENDARIO", "AÑOS")["sortByColumn"], serde_json::Value::Null);
    assert_eq!(col("LocalDateTable_42d1f4e6-a992-4707-90b6-a79662de47ba", "Mes")["sortByColumn"], "NroMes");
}
