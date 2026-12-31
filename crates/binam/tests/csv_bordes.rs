// Bordes del lector de CSV de /api/import/csv: filas desiguales, comillas, última fila sin salto y archivo grande.
use binam::parse_csv;
use dax_eval::Value;

fn text(v: &[Value]) -> Vec<String> {
    v.iter().map(|x| match x { Value::Str(s) => s.to_string(), Value::Blank => "∅".into(), other => format!("{other:?}") }).collect()
}

#[test]
fn filas_cortas_largas_comillas_y_ultima_sin_salto() {
    let c = parse_csv("a,b,c\r\nx\r\ny,\"2\n3\",\"di \"\"sí\"\"\",sobra\r\n\r\nz,w,v").unwrap();
    assert_eq!(c.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(text(&c[0].1), ["x", "y", "∅", "z"]);
    assert_eq!(text(&c[1].1), ["∅", "2\n3", "∅", "w"]);
    assert_eq!(text(&c[2].1), ["∅", "di \"sí\"", "∅", "v"]);
}

#[test]
fn solo_cabecera_o_vacio() {
    assert_eq!(parse_csv("a;b").unwrap().iter().map(|(_, v)| v.len()).collect::<Vec<_>>(), [0, 0]);
    assert!(parse_csv("").is_err());
    assert!(parse_csv("\"\"").is_err());
}

#[test]
fn archivo_grande_en_varios_nucleos_conserva_orden_y_columnas() {
    let mut csv = String::from("n,t,u\n");
    for i in 0..200_000 {
        csv.push_str(&format!("{i},rojo{},único {i}\n", i % 3));
    }
    let c = parse_csv(&csv).unwrap();
    assert_eq!(c.iter().map(|(n, v)| (n.as_str(), v.len())).collect::<Vec<_>>(), [("n", 200_000), ("t", 200_000), ("u", 200_000)]);
    assert_eq!(c[0].1[199_999], Value::Num(199_999.0));
    assert_eq!(text(&c[1].1[..4]), ["rojo0", "rojo1", "rojo2", "rojo0"]);
    assert_eq!(text(&c[2].1[199_999..]), ["único 199999"]);
}

#[test]
fn un_csv_pequeno_no_puede_pedir_gigabytes_en_celdas_vacias() {
    let header = (0..2_000).map(|i| format!("c{i}")).collect::<Vec<_>>().join(",");
    let csv = format!("{header}\n{}", "x\n".repeat(20_000));
    assert!(parse_csv(&csv).unwrap_err().contains("filas incompletas"));
}
