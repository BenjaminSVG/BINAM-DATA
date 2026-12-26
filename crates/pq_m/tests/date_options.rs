use pq_m::eval_str;

#[test]
fn text_options_are_cultures() {
    for (kind, culture) in [("Date", "es-ES"), ("Date", "de-DE"), ("DateTime", "en-GB")] {
        let m = format!(r#"Date.Month({kind}.FromText("05/03/2024", "{culture}"))"#);
        assert_eq!(eval_str(&m).unwrap().show(), "3");
    }
    assert!(eval_str(r#"Date.FromText("14/03/2024", "dd/MM/yyyy")"#).is_err());
    assert!(eval_str(r#"Date.FromText("14/03/2024", [Format="dd/MM/yyyy"])"#).is_ok());
}

#[test]
fn one_bad_date_is_one_cell_error() {
    let m = r#"let t = Table.AddColumn(#table({"IdVenta"}, {{1005},{1006},{1007}}), "n", each if [IdVenta] = 1006 then Date.FromText("xx") else 1) in {t{0}[n], try t{1}[n] otherwise 0, t{2}[n]}"#;
    assert_eq!(eval_str(m).unwrap().show(), "{1, 0, 1}");
}

#[test]
fn explicit_host_culture_survives_query_threads() {
    pq_m::culture::set_host_default("es-MX".into());
    let text = std::thread::spawn(|| {
        eval_str(r#"Table.TransformColumnTypes(#table({"Fecha"}, {{#date(2024,1,1)}}), {{"Fecha", type text}}){0}[Fecha]"#).unwrap().show()
    }).join().unwrap();
    assert_eq!(text, r#""01/01/2024""#);
}
