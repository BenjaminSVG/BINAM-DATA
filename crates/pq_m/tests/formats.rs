mod common;

/// File-format cases from the real engine (python oracle/m_cases.py formats): Parquet, .xls (ACE), .ods (rejected), Csv options, Web.Page/Html.Table, Pdf.Tables.
/// MAX_BAD only goes down.
const MAX_BAD: usize = 0;

#[test]
fn formats_match_engine() {
    pq_m::allow_files(true);
    common::check("/w/corpus/eval/m_formats.json", MAX_BAD, Some("/w"));
}

// ---- self-contained checks on the committed fixtures (oracle/formats_fixtures): they run without the engine corpus ----
fn fx(p: &str) -> String {
    format!("{}/../../oracle/formats_fixtures/{p}", env!("CARGO_MANIFEST_DIR"))
}

fn s(src: &str) -> String {
    pq_m::allow_files(true);
    pq_m::eval_str(src).map(|v| v.show()).unwrap_or_else(|e| format!("ERR {e}"))
}

#[test]
fn parquet_every_encoding_and_codec_gives_the_same_table() {
    let base = s(&format!("Table.ToRows(Parquet.Document(File.Contents(\"{}\")))", fx("plain.parquet")));
    assert!(base.contains("\"alpha\"") && base.contains("#date(2024, 1, 15)") && base.contains("12.34"), "{base}");
    for f in ["dict_snappy", "gzip", "zstd", "v2", "delta", "lz4"] {
        let t = s(&format!("Table.ToRows(Parquet.Document(File.Contents(\"{}\")))", fx(&format!("{f}.parquet"))));
        assert_eq!(t, base, "{f}");
    }
}

#[test]
fn parquet_brotli_pages_v1_and_v2_match_the_plain_table() {
    let rows = |p: &str| s(&format!("Table.ToRows(Parquet.Document(File.Contents(\"{p}\")))"));
    let base = rows(&fx("plain.parquet"));
    // Generated from plain.parquet with PyArrow, using dictionary encoding only for v1.
    for f in ["brotli_v1.parquet", "brotli_v2.parquet"] {
        let path = format!("{}/tests/fixtures/{f}", env!("CARGO_MANIFEST_DIR"));
        assert_eq!(rows(&path), base, "{f}");
    }
}

#[test]
fn parquet_types_nesting_and_row_groups() {
    let p = |f: &str| fx(&format!("{f}.parquet"));
    assert_eq!(s(&format!("Table.Schema(Parquet.Document(File.Contents(\"{}\")))[TypeName]", p("plain"))), "{\"Int32.Type\", \"Int64.Type\", \"Double.Type\", \"Single.Type\", \"Logical.Type\", \"Text.Type\", \"Date.Type\", \"DateTime.Type\", \"DateTime.Type\", \"Decimal.Type\", \"Time.Type\", \"Int8.Type\", \"Int32.Type\", \"Binary.Type\"}");
    assert_eq!(s(&format!("Table.Schema(Parquet.Document(File.Contents(\"{}\")))[TypeName]", p("t_u8"))), "{\"Byte.Type\"}");
    assert_eq!(s(&format!("Table.Schema(Parquet.Document(File.Contents(\"{}\")))[TypeName]", p("t_u32"))), "{\"Int64.Type\"}");
    assert_eq!(s(&format!("Table.Schema(Parquet.Document(File.Contents(\"{}\")))[TypeName]", p("t_ts_tz"))), "{\"DateTimeZone.Type\"}");
    assert_eq!(s(&format!("Table.Schema(Parquet.Document(File.Contents(\"{}\")))[IsNullable]", p("t_reqd"))), "{false}");
    assert_eq!(s(&format!("Parquet.Document(File.Contents(\"{}\")){{0}}[l]", p("lists"))), "{1, null}");
    assert_eq!(s(&format!("Parquet.Document(File.Contents(\"{}\")){{1}}[l]", p("lists"))), "null");
    assert_eq!(s(&format!("Parquet.Document(File.Contents(\"{}\")){{2}}[l]", p("lists"))), "{}");
    assert_eq!(s(&format!("Parquet.Document(File.Contents(\"{}\")){{0}}[s]", p("struct"))), "[x = 1, y = \"a\"]");
    assert_eq!(s(&format!("Parquet.Document(File.Contents(\"{}\")){{1}}[s]", p("struct"))), "null");
    assert_eq!(s(&format!("Table.RowCount(Parquet.Document(File.Contents(\"{}\")))", p("big"))), "5000");
    assert_eq!(s(&format!("List.Sum(Parquet.Document(File.Contents(\"{}\"))[k])", p("big"))), "14995");
    assert_eq!(s(&format!("Table.RowCount(Parquet.Document(File.Contents(\"{}\")))", p("multi_rg"))), "3");
    assert_eq!(s(&format!("Table.RowCount(Parquet.Document(File.Contents(\"{}\")))", p("empty"))), "0");
    assert_eq!(s(&format!("Table.ToRows(Parquet.Document(File.Contents(\"{}\")))", p("colorder"))), "{{1, \"x\"}, {2, \"y\"}, {3, \"z\"}}");
    // invalid Parquet file
    assert!(s("Parquet.Document(Text.ToBinary(\"not parquet\"))").starts_with("ERR DataFormat.Error"));
}

#[test]
fn xls_biff8_goes_through_the_access_engine_shape() {
    let b = fx("book.xls");
    assert_eq!(s(&format!("Table.ColumnNames(Excel.Workbook(File.Contents(\"{b}\")))")), "{\"Name\", \"Data\"}");
    assert_eq!(s(&format!("Excel.Workbook(File.Contents(\"{b}\"))[Name]")), "{\"Hoja ñ\", \"Sheet1\"}");
    assert_eq!(s(&format!("Excel.Workbook(File.Contents(\"{b}\"), true){{[Name=\"Sheet1\"]}}[Data]{{0}}[Date]")), "#datetime(\"2024-01-15T00:00:00\")");
    assert_eq!(s(&format!("Excel.Workbook(File.Contents(\"{b}\")){{[Name=\"Sheet1\"]}}[Data]{{1}}[Column4]")), "\"2024-01-15\"");
    assert!(s(&format!("Excel.Workbook(File.Contents(\"{}\"))", fx("book.ods"))).starts_with("ERR DataFormat.Error"));
}

#[test]
fn html_pages_tables_and_selectors() {
    let h = fx("page.html");
    assert_eq!(s(&format!("Table.ColumnNames(Web.Page(File.Contents(\"{h}\")))")), "{\"Caption\", \"Source\", \"ClassName\", \"Id\", \"Data\"}");
    assert_eq!(s(&format!("Web.Page(File.Contents(\"{h}\"))[Caption]")), "{\"Cap\", \"Hello\", \"Document\"}");
    assert_eq!(s(&format!("Web.Page(File.Contents(\"{h}\")){{0}}[Data]{{1}}[Name]")), "\"pear & co\"");
    assert_eq!(s("Html.Table(\"<ul><li>x</li><li>y</li></ul>\", {{\"v\", \"li\"}})[v]"), "{\"x\", \"y\"}");
    assert_eq!(s("Html.Table(\"<table><tr><td>1</td><td>2</td></tr></table>\", {{\"a\", \"td:nth-child(2)\"}}, [RowSelector=\"tr\"])[a]"), "{\"2\"}");
    assert!(s("Html.Table(\"<p>x</p>\", {{\"a\", \"p!\"}})").contains("did not match the expected pattern"));
    // a table needs two rows and two columns; duplicate header names drop it
    assert_eq!(s("Table.RowCount(Web.Page(Text.ToBinary(\"<table><tr><td>1</td></tr><tr><td>2</td></tr></table>\")))"), "1");
}

#[test]
fn csv_record_form_drops_extra_values_and_positional_form_checks_them() {
    let e = fx("extra.csv");
    assert!(s(&format!("Table.RowCount(Csv.Document(File.Contents(\"{e}\"), [Delimiter=\",\"]))")) == "4");
    assert!(s(&format!("Table.RowCount(Csv.Document(File.Contents(\"{e}\")))")).starts_with("ERR"));
    assert_eq!(s(&format!("Table.ColumnNames(Csv.Document(File.Contents(\"{e}\"), null, \",\", ExtraValues.List))")), "{\"Column1\", \"Column2\", \"Column3\"}");
    assert!(s(&format!("Csv.Document(File.Contents(\"{}\"), [Delimiter=\"; \"])", fx("semi.csv"))).starts_with("ERR Expression.Error"));
    assert!(s(&format!("Csv.Document(File.Contents(\"{}\"), [CsvStyle=2])", fx("q.csv"))).contains("CsvStyle"));
    // a byte order mark wins over the Encoding argument
    assert_eq!(s(&format!("Csv.Document(File.Contents(\"{}\"), [Encoding=1252]){{1}}[Column1]", fx("bom.csv"))), "\"café\"");
}

#[test]
fn pdf_tables_is_a_clear_diagnostic() {
    assert_eq!(s("Pdf.Tables(Text.ToBinary(\"hello\"))"), "ERR DataSource.Error: Pdf failed to load with result: Corrupted");
    // A valid PDF returns tables in the reference engine (notes/26); this diagnostic is Binam Data's.
    assert_eq!(
        s(&format!("Pdf.Tables(File.Contents(\"{}\"))", fx("book.pdf"))),
        "ERR DataSource.Error: Binam Data no admite Pdf.Tables. Exporta la tabla a CSV o Excel y carga ese archivo."
    );
}

#[test]
fn una_consulta_puede_combinar_otra_consulta_con_un_archivo() {
    pq_m::allow_files(true);
    let queries = [("Ventas anteriores".to_owned(), r#"#table({"a"}, {{"4"}})"#.to_owned())];
    let m = format!(r##"let
        Origen = Csv.Document(File.Contents("{}"), [Delimiter = ",", QuoteStyle = QuoteStyle.Csv]),
        Encabezados = Table.PromoteHeaders(Origen),
        Combinadas = Table.Combine({{Encabezados, #"Ventas anteriores"}})
    in
        Table.RowCount(Combinadas)"##, fx("q.csv"));
    let (value, _) = pq_m::eval_queries(&m, &queries, None).unwrap();
    assert_eq!(value.as_num().unwrap(), 4.0);
}

#[test]
fn json_document_decodifica_los_bytes_segun_el_origen_de_archivo() {
    assert_eq!(
        s(r#"Json.Document(Binary.FromList({123,34,97,34,58,34,241,34,125}), 1252)[a]"#),
        r#""ñ""#
    );
}
