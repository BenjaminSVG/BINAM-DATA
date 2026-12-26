mod common;
use pq_m::eval_str;

/// Connector cases from the real engine (python oracle/m_cases.py conn): Excel, Folder, File, Csv options. MAX_BAD only goes down.
/// Sqlite/Web have no engine counterpart; they are covered by the unit tests below.
const MAX_BAD: usize = 0;

#[test]
fn connectors_match_engine() {
    pq_m::allow_files(true);
    common::check("/w/corpus/eval/m_conn.json", MAX_BAD, Some("/w"));
}

fn fix(p: &str) -> String {
    format!("{}/../../oracle/fixtures/{p}", env!("CARGO_MANIFEST_DIR"))
}

fn s(src: &str) -> String {
    pq_m::allow_files(true);
    eval_str(src).map(|v| v.show()).unwrap_or_else(|e| format!("ERR {e}"))
}

#[test]
fn excel_shapes_and_types() {
    let b = fix("book1.xlsx");
    assert_eq!(s(&format!("Table.ColumnNames(Excel.Workbook(File.Contents(\"{b}\")))")), "{\"Name\", \"Data\", \"Item\", \"Kind\", \"Hidden\"}");
    assert_eq!(s(&format!("Table.RowCount(Excel.Workbook(File.Contents(\"{b}\")))")), "6");
    let t = format!("Excel.Workbook(File.Contents(\"{b}\"), true){{[Item=\"Sheet1\",Kind=\"Sheet\"]}}[Data]");
    assert_eq!(s(&format!("Table.ColumnNames({t})")), "{\"Name\", \"Qty\", \"Price\", \"Date\", \"Ok\"}");
    assert_eq!(s(&format!("Table.RowCount({t})")), "3");
    assert_eq!(s(&format!("Table.ColumnNames(Excel.Workbook(File.Contents(\"{b}\")){{[Item=\"Sheet2\",Kind=\"Sheet\"]}}[Data])")), "{\"Column1\", \"Column2\"}");
    assert_eq!(s(&format!("Excel.Workbook(File.Contents(\"{b}\")){{[Item=\"Dates\",Kind=\"Sheet\"]}}[Data]{{1}}[Column1]")), "#date(2024, 1, 15)");
    assert!(s("Excel.Workbook(Text.ToBinary(\"nope\"))").starts_with("ERR DataFormat.Error"));
}

#[test]
fn folder_and_combine() {
    let d = fix("folder");
    assert_eq!(s(&format!("Table.Column(Folder.Files(\"{d}\"), \"Name\")")), "{\"a.csv\", \"b.csv\", \"n.txt\"}");
    assert_eq!(s(&format!("Folder.Files(\"{d}\"){{0}}[Attributes][Size]")), "16");
    let m = format!("Table.Combine(List.Transform(Table.ToRecords(Table.SelectRows(Folder.Files(\"{d}\"), each [Extension] = \".csv\")), each Table.PromoteHeaders(Csv.Document([Content]))))");
    assert_eq!(s(&format!("Table.RowCount({m})")), "3");
    assert!(s(&format!("Folder.Files(\"{d}/nodir\")")).starts_with("ERR DataSource.Error"));
}

#[test]
fn sqlite_navigation() {
    let p = fix("t.db");
    assert_eq!(s(&format!("Sqlite.Database(\"{p}\")[Name]")), "{\"people\", \"v1\"}");
    assert_eq!(s(&format!("Sqlite.Database(\"{p}\"){{[Name=\"people\"]}}[Data][name]")), "{\"ana\", \"bo\"}");
    assert_eq!(s(&format!("Sqlite.Database(\"{p}\"){{[Name=\"people\"]}}[Data][score]")), "{1.5, null}");
}

#[test]
fn sqlite_extension_shapes_query_and_read_only() {
    let p = fix("t.db");
    // same navigation shape as the SQL connectors of the engine; the engine itself has no Sqlite.Database (notes/29-conectores-locales.md)
    assert_eq!(s(&format!("Table.ColumnNames(Sqlite.Database(\"{p}\"))")), "{\"Name\", \"Data\", \"Schema\", \"Item\", \"Kind\"}");
    assert_eq!(s(&format!("Sqlite.Tables(\"{p}\")[Kind]")), "{\"Table\", \"View\"}");
    assert_eq!(s(&format!("Table.Column(Table.Schema(Sqlite.Database(\"{p}\"){{[Item=\"people\"]}}[Data]), \"TypeName\")")), "{\"Int64.Type\", \"Text.Type\", \"Double.Type\", \"Text.Type\"}");
    assert_eq!(s(&format!("Sqlite.Database(\"{p}\", [Query=\"select name from people where id = 1\"])[name]")), "{\"ana\"}");
    // read only: nothing but one SELECT runs, and the file is opened read only anyway
    for q in ["drop table people", "delete from people", "select 1; drop table people", "update people set id = 9", "attach database 'x.db' as x"] {
        let r = s(&format!("Sqlite.Database(\"{p}\", [Query=\"{q}\"])"));
        assert!(r.starts_with("ERR Expression.Error: Binam Data only runs read-only queries"), "{q}: {r}");
    }
    assert_eq!(s(&format!("Table.RowCount(Sqlite.Database(\"{p}\"){{[Item=\"people\"]}}[Data])")), "2");
    assert!(s(&format!("Sqlite.Database(\"{p}\", [Foo=1])")).starts_with("ERR Expression.Error"));
    assert!(s(&format!("Sqlite.Database(\"{p}.nope\")")).starts_with("ERR DataSource.Error: Sqlite:"));
    assert!(s(&format!("Sqlite.Database(\"{}\")", fix("j.json"))).contains("not a database"));
}

#[test]
fn web_contents_loopback_only() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for st in l.incoming().take(2) {
            let mut st = st.unwrap();
            let mut buf = [0u8; 2048];
            let n = st.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let (code, body) = if req.starts_with("GET /data.json") { ("200 OK", "[{\"a\":1},{\"a\":2}]") } else { ("404 Not Found", "") };
            let _ = st.write_all(format!("HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        }
    });
    assert_eq!(s(&format!("Table.RowCount(Table.FromRecords(Json.Document(Web.Contents(\"http://127.0.0.1:{port}/data.json\"))))")), "2");
    assert!(s(&format!("Web.Contents(\"http://127.0.0.1:{port}/nope\")")).contains("(404)"));
    assert!(s("Web.Contents(\"http://example.com/\")").starts_with("ERR DataSource.Error"));
    assert!(s("Web.Contents(\"not a url\")").starts_with("ERR DataFormat.Error"));
}

#[test]
fn csv_edge_options() {
    assert_eq!(s("Csv.Document(\"a,x\"\"y\"\"z,c\"){0}[Column2]"), "\"xyz\"");
    assert_eq!(s("Table.ColumnNames(Csv.Document(Binary.FromText(\"YSxi\"), {\"x\",\"y\"}))"), "{\"x\", \"y\"}");
    assert_eq!(s("Table.RowCount(Csv.Document(\"a,b,c#(lf)1,2,3,4#(lf)5\", [Columns=3]))"), "3");
}

#[test]
fn web_headers_loopback_only() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for st in l.incoming().take(1) {
            let mut st = st.unwrap();
            let mut buf = [0u8; 2048];
            let n = st.read(&mut buf).unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).starts_with("HEAD /h "));
            let _ = st.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nX-Test: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    assert_eq!(s(&format!("Web.Headers(\"http://127.0.0.1:{port}/h\")[#\"X-Test\"]")), "\"1\"");
    assert_eq!(s("Record.FieldNames(Web.Headers(\"http://127.0.0.1:1/\", [Timeout=#duration(0,0,0,1)]))").split(' ').next(), Some("ERR"));
    assert!(s("Web.Headers(\"ftp://x\")").starts_with("ERR Expression.Error"));
    assert!(s("Web.Headers(\"http://127.0.0.1:1/\", [Content=Binary.FromText(\"\")])").starts_with("ERR Expression.Error"));
}

#[test]
fn remote_sources_fail_like_the_engine() {
    // credentials step: the message names the kind and the normalized source path, and `try` cannot trap it
    assert_eq!(s("Sql.Database(\"LOCALHOST\", \"DB\")"), "ERR Credentials.Required: Credentials are required to connect to the SQL source. (Source at localhost;DB.)");
    assert!(s("try Sql.Database(\"a\", \"b\") otherwise 1").starts_with("ERR Credentials.Required"));
    assert!(s("(try OData.Feed(\"http://127.0.0.1:1/o/\"))[HasError]").contains("Credentials are required to connect to the OData source. (Source at http://127.0.0.1:1/o.)"));
    // A DSN now needs network approval first. Use a local file source to
    // keep testing the existing ODBC credentials error and normalized path.
    assert!(s("Odbc.DataSource([Driver=\"x\", DBQ=\"test.xlsx\"])").contains("(Source at dbq=test.xlsx;driver={x}.)"));
    assert!(s("SharePoint.Files(\"HTTP://LOCALHOST:80/Sites/X/\")").contains("(Source at http://localhost/Sites/X.)"));
    assert!(s("Sql.Database(\"s\", \"d\", [Query=\"select 1\"])").starts_with("ERR Permission.Required"));
    // argument validation comes first
    assert!(s("Sql.Database(\"s\")").starts_with("ERR Expression.Error"));
    assert!(s("Table.RowCount(Sql.Database(\"s\", \"d\", [Foo=1]))").starts_with("ERR DataSource.Error"));
    assert!(s("PostgreSQL.Database(\"\", \"d\")").starts_with("ERR Expression.Error"));
    assert!(s("OData.Feed(\"not a url\")").starts_with("ERR DataFormat.Error"));
    assert!(s("OData.Feed(\"http://x\", null, [Foo=1])").starts_with("ERR Expression.Error"));
    assert!(s("SharePoint.Tables(\"http://x\", [ViewMode=1])").starts_with("ERR Expression.Error"));
    assert!(s("Odbc.DataSource(\"DSN=a;UID=b\")").starts_with("ERR Expression.Error"));
    assert!(s("Odbc.Query(\"dsn=a\", \"select 1\", [Foo=1])").starts_with("ERR Expression.Error"));
}

#[test]
fn xml_shapes() {
    assert_eq!(s("Xml.Document(\"<a x=\"\"1\"\">hi</a>\"){0}[Attributes][Value]"), "{\"1\"}");
    assert_eq!(s("Table.ColumnNames(Xml.Document(\"<a/>\"))"), "{\"Name\", \"Namespace\", \"Value\", \"Attributes\"}");
    assert_eq!(s("Xml.Document(\"<a>x&lt;y</a>\"){0}[Value]"), "\"x&lt;y\"");
    assert_eq!(s("Xml.Document(\"<a><![CDATA[x<y]]></a>\"){0}[Value]"), "\"x<y\"");
    assert_eq!(s("Xml.Tables(\"<a><b>1</b><b>2</b></a>\"){[Name=\"b\"]}[Table][#\"Element:Text\"]"), "{\"1\", \"2\"}");
    assert_eq!(s("Xml.Tables(\"<a><b>1</b><c>2</c></a>\"){0}[c]"), "\"2\"");
    assert_eq!(s("Table.ColumnNames(Xml.Tables(\"<a/>\"))"), "{\"Name\", \"Table\"}");
    assert_eq!(s("Xml.Tables(\"<a x=\"\"1\"\"><b/></a>\"){0}[b]{0} = []"), "true");
    assert!(s("Xml.Document(\"<a><b></a>\")").starts_with("ERR DataFormat.Error"));
    assert!(s("Xml.Tables(\"\")").starts_with("ERR DataFormat.Error"));
    assert!(s("Xml.Document(null)").starts_with("ERR Expression.Error"));
    assert_eq!(s("Xml.Document(#binary({239,187,191,60,97,62,120,60,47,97,62})){0}[Value]"), "\"x\"");
}
