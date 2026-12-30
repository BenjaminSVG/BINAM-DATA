//! Conector MCP: el binario real por stdio, con archivos sinteticos en una carpeta temporal.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    id: u64,
    dir: PathBuf,
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("binam_mcp_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    let dir = dir.canonicalize().unwrap(); // en macOS la carpeta temporal pasa por un enlace
    std::fs::write(dir.join("ventas.csv"), "Region,Importe,DNI\nNorte,100,1A\nSur,50,2B\nNorte,25,3C\n").unwrap();
    dir
}

impl Client {
    fn start(dir: PathBuf, args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_binam-data-mcp"))
            .arg("--carpeta")
            .arg(&dir)
            .args(args)
            .env("BINAM_LOCALE", "es-ES")
            .env("APPDATA", dir.join("appdata")) // nunca los ajustes reales del usuario
            .env("BINAM_MCP_TEST_PANIC", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());
        Client { child, input, output, id: 0, dir }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("stdout no es JSON ({e}): {line:?}"))
    }

    fn request(&mut self, method: &str, mut params: Value) -> Value {
        self.id += 1;
        params["_meta"] = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {}});
        self.send(&json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}).to_string());
        let reply = self.receive();
        assert_eq!(reply["id"], self.id, "{reply}");
        reply
    }

    fn call(&mut self, name: &str, args: Value) -> (bool, Value) {
        let reply = self.request("tools/call", json!({"name": name, "arguments": args}));
        let result = &reply["result"];
        assert_eq!(result["resultType"], "complete", "{reply}");
        (result["isError"] == false, result["structuredContent"].clone())
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let (ok, value) = self.call(name, args);
        assert!(ok, "{name}: {value}");
        value
    }

    fn fails(&mut self, name: &str, args: Value) -> Value {
        let (ok, value) = self.call(name, args);
        assert!(!ok, "{name} debía fallar: {value}");
        assert!(value["como_corregir"].is_string(), "{value}");
        value
    }

    fn path(&self, name: &str) -> String {
        self.dir.join(name).to_string_lossy().into_owned()
    }

    fn close(mut self) -> PathBuf {
        self.input = None;
        assert!(self.child.wait().unwrap().success());
        self.dir
    }
}

#[test]
fn csv_large_integer_keys_keep_distinct_groups_and_extrema() {
    let mut c = Client::start(temp("large_int"), &[]);
    std::fs::write(c.dir.join("Enteros.csv"), "Id\n9007199254740993\n9007199254740995\n9007199254740997\n9007199254740999\n9007199254741001\n").unwrap();
    c.ok("open_file", json!({"path": c.path("Enteros.csv")}));
    let groups = c.ok("run_dax", json!({
        "query": "EVALUATE SUMMARIZECOLUMNS(Enteros[Id], \"Filas\", COUNTROWS(Enteros)) ORDER BY Enteros[Id]"
    }));
    let expected = [9007199254740993i64, 9007199254740995, 9007199254740997, 9007199254740999, 9007199254741001];
    let rows = groups["rows"].as_array().unwrap();
    assert_eq!(rows.len(), expected.len(), "{groups}");
    for (row, id) in rows.iter().zip(expected) {
        assert_eq!(row[0].as_i64(), Some(id), "{groups}");
        assert_eq!(row[1].as_f64(), Some(1.0), "{groups}");
    }
    let extrema = c.ok("run_dax", json!({
        "query": "EVALUATE ROW(\"Min\", MIN(Enteros[Id]), \"Max\", MAX(Enteros[Id]))"
    }));
    assert_eq!(extrema["rows"], json!([[expected[0], expected[4]]]));
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn both_protocol_versions_and_broken_input() {
    let mut c = Client::start(temp("proto"), &[]);
    let found = c.request("server/discover", json!({}));
    assert_eq!(found["result"]["supportedVersions"][0], "2026-07-28");
    let tools = c.request("tools/list", json!({}));
    assert!(tools["result"]["tools"].as_array().unwrap().len() >= 3);
    assert_eq!(tools["result"]["cacheScope"], "private");

    c.send("{roto");
    assert_eq!(c.receive()["error"]["code"], -32700);
    c.send(&"x".repeat(5 << 20));
    assert_eq!(c.receive()["error"]["code"], -32700);
    assert_eq!(c.request("no/existe", json!({}))["error"]["code"], -32601);
    assert_eq!(c.request("tools/call", json!({"name": "borrar_todo"}))["error"]["code"], -32602);
    c.send(r#"{"jsonrpc":"2.0","id":9,"method":"tools/list","params":{}}"#);
    assert_eq!(c.receive()["error"]["code"], -32602);
    c.send(r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":77}}"#);
    // pánico simulado: el proceso sigue vivo
    let (ok, _) = c.call("__panic", json!({}));
    assert!(!ok);
    let dir = c.close();

    let mut c = Client::start(dir, &[]);
    c.send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{}}}"#);
    assert_eq!(c.receive()["result"]["protocolVersion"], "2025-11-25");
    c.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    c.send(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#);
    assert_eq!(c.receive()["result"], json!({}));
    c.send(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#);
    assert!(c.receive()["result"]["tools"].is_array());
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn a_csv_is_opened_and_queried_without_sensitive_columns() {
    let mut c = Client::start(temp("csv"), &["--ocultar", "ventas[DNI]"]);
    c.fails("get_schema", json!({}));
    c.fails("open_file", json!({"path": "C:\\Windows\\win.ini"}));
    let outside = std::env::temp_dir().join("binam_mcp_fuera.csv");
    std::fs::write(&outside, "a\n1\n").unwrap();
    let refused = c.fails("open_file", json!({"path": outside.to_string_lossy()}));
    assert!(refused["opciones"].is_array(), "{refused}");
    let schema = c.ok("open_file", json!({"path": c.path("ventas.csv")}));
    assert!(!schema.to_string().contains("DNI"), "{schema}");
    assert_eq!(schema["rows"]["ventas"], 3);
    let out = c.ok("run_dax", json!({"query": "EVALUATE ROW(\"t\", SUM(ventas[Importe]))"}));
    assert_eq!(out["rows"][0][0].as_f64(), Some(175.0), "{out}");
    let bad = c.fails("run_dax", json!({"query": "EVALUATE ROW(\"t\", SUM(ventas[Nada]))"}));
    assert!(bad["error"].as_str().unwrap().len() > 40, "{bad}");
    c.fails("run_dax", json!({"query": "EVALUATE ventas"}));
    c.fails("run_dax", json!({"query": "EVALUATE SUMMARIZECOLUMNS(ventas[DNI])"}));
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn a_csv_with_bad_thousands_groups_stays_text_and_warns() {
    let mut c = Client::start(temp("millares"), &[]);
    std::fs::write(c.dir.join("importes.csv"), "Malo;Bueno\n1.25;1.250\n2.50;3.000\n").unwrap();
    let schema = c.ok("open_file", json!({"path": c.path("importes.csv")}));
    let warnings = schema["avisos"].to_string();
    assert!(warnings.contains("1 columna(s) quedan como texto"), "{schema}");
    // 1.250 + 3.000; la otra columna no se puede sumar
    let out = c.ok("run_dax", json!({"query": "EVALUATE ROW(\"t\", SUM(importes[Bueno]))"}));
    assert!(out.to_string().contains("4250"), "{out}");
    let grouped = c.ok("run_dax", json!({"query": "EVALUATE SUMMARIZECOLUMNS(importes[Malo], \"n\", COUNTROWS(importes))"}));
    assert!(grouped.to_string().contains("1.25") && grouped.to_string().contains("2.50"), "{grouped}");
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn the_sensitive_mark_is_saved_with_the_project() {
    let mut c = Client::start(temp("marca"), &["--ocultar", "ventas[DNI]"]);
    c.ok("open_file", json!({"path": c.path("ventas.csv")}));
    c.fails("save", json!({"path": c.path("marcado.binam")}));
    // sin permiso del usuario no basta con que lo pida la IA
    let refused = c.fails("save", json!({"path": c.path("marcado.binam"), "include_sensitive": true}));
    assert!(refused["como_corregir"].as_str().unwrap().contains("Archivo > Opciones > Seguridad"), "{refused}");
    assert!(!c.dir.join("marcado.binam").exists());
    std::fs::create_dir_all(c.dir.join("appdata/Binam Data")).unwrap();
    std::fs::write(c.dir.join("appdata/Binam Data/settings.json"), r#"{"mcp_save_sensitive":true}"#).unwrap();
    c.fails("save", json!({"path": c.path("marcado.binam")}));
    let saved = c.ok("save", json!({"path": c.path("marcado.binam"), "include_sensitive": true}));
    assert!(saved["aviso"].is_string() && !saved["aviso"].to_string().contains("DNI"), "{saved}");
    let dir = c.close();
    // sin --ocultar: la marca viaja en el archivo
    let mut c = Client::start(dir, &[]);
    let schema = c.ok("open_file", json!({"path": c.path("marcado.binam")}));
    assert!(!schema.to_string().contains("DNI"), "{schema}");
    c.fails("run_dax", json!({"query": "EVALUATE SUMMARIZECOLUMNS(ventas[DNI])"}));
    if std::env::var_os("BINAM_CONVERT").is_some() {
        c.ok("save", json!({"path": c.path("marcado.pbix"), "include_sensitive": true}));
        let schema = c.ok("open_file", json!({"path": c.path("marcado.pbix")}));
        assert!(!schema.to_string().contains("DNI"), "{schema}");
    }
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn titles_and_page_names_with_marked_values_are_not_returned() {
    let mut c = Client::start(temp("titulos"), &["--ocultar", "ventas[DNI]"]);
    c.ok("open_file", json!({"path": c.path("ventas.csv")}));
    let visual = json!({"type": "card", "title": "Cliente 1A", "fields": {"values": "ventas[Importe]"}});
    c.ok("create_page", json!({"name": "Ficha 2B", "visuals": [visual]}));
    let schema = c.ok("get_schema", json!({})).to_string();
    assert!(!schema.contains("1A") && !schema.contains("2B"), "{schema}");
    let missing = c.fails("add_visual", json!({"page": "Ficha", "type": "card", "title": "t", "fields": {"values": "ventas[Importe]"}}));
    assert!(!missing.to_string().contains("2B"), "{missing}");
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn free_json_in_the_report_is_not_echoed() {
    let dir = temp("libre");
    let visual = json!({"id": {"dni": "1A"}, "type": ["2B"], "format": {"title": {"text": ["3C"]}},
        "fields": {"values": [{"table": "T", "column": "secreto-1A"}, {"name": "2B"}], "3C": [{"name": "x"}]}});
    let project = json!({"openbi": 1, "name": "p", "tables": {"T": {"columns": [{"name": "A", "dtype": "int", "values": [1]}]}},
        "relationships": [], "measures": {}, "report": {"pages": [{"id": ["1A"], "name": {"x": "2B"}, "visuals": [visual]}]}});
    std::fs::write(dir.join("libre.binam"), project.to_string()).unwrap();
    let mut c = Client::start(dir, &["--solo-esquema"]);
    let schema = c.ok("open_file", json!({"path": c.path("libre.binam")}));
    let pages = schema["pages"].to_string();
    assert!(!["1A", "2B", "3C"].iter().any(|v| pages.contains(v)), "{pages}");
    assert_eq!(schema["pages"][0]["id"], "pagina-1");
    assert_eq!(schema["pages"][0]["visuals"][0]["type"], "otro");
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn schema_only_refuses_queries() {
    let mut c = Client::start(temp("solo"), &["--solo-esquema"]);
    let schema = c.ok("open_file", json!({"path": c.path("ventas.csv")}));
    assert!(schema["rows"].is_null(), "{schema}");
    c.fails("run_dax", json!({"query": "EVALUATE ROW(\"t\", 1)"}));
    std::fs::remove_dir_all(c.close()).unwrap();
}


fn files(c: &mut Client) {
    std::fs::write(c.dir.join("regiones.csv"), "Region,Zona\nNorte,A\nSur,B\n").unwrap();
    c.ok("open_file", json!({"path": c.path("ventas.csv")}));
    c.ok("open_file", json!({"path": c.path("regiones.csv"), "add": true}));
}

#[test]
fn model_changes_validate_before_touching_and_respect_sensitive_columns() {
    let mut c = Client::start(temp("model"), &["--ocultar", "ventas[DNI]"]);
    files(&mut c);
    let before = c.ok("get_schema", json!({}));
    c.fails("create_measure", json!({"table": "ventas", "name": "Robo", "dax": "MAX(ventas[DNI])"}));
    c.fails("create_column", json!({"table": "ventas", "name": "Copia", "dax": "ventas[DNI]"}));
    c.fails("create_measure", json!({"table": "ventas", "name": "Mala", "dax": "SUM(ventas[Nada])"}));
    c.fails("create_column", json!({"table": "ventas", "name": "Importe", "dax": "1"}));
    c.fails("create_relationship", json!({"from": "regiones[Region]", "to": "ventas[Region]"}));
    let near = c.fails("create_relationship", json!({"from": "ventas[Regio]", "to": "regiones[Region]"}));
    assert_eq!(near["opciones"][0], "ventas[Region]", "{near}");
    assert_eq!(c.ok("get_schema", json!({})), before);

    let made = c.ok("create_measure", json!({"table": "ventas", "name": "Total", "dax": "SUM(ventas[Importe])", "format_string": "#,0"}));
    assert_eq!(made["valor_de_ejemplo"].as_f64(), Some(175.0), "{made}");
    c.fails("create_measure", json!({"table": "ventas", "name": "total", "dax": "1"}));
    c.ok("create_measure", json!({"table": "ventas", "name": "total", "dax": "SUM(ventas[Importe]) * 2", "replace": true}));
    c.ok("create_column", json!({"table": "ventas", "name": "Doble", "dax": "ventas[Importe] * 2"}));
    c.ok("create_relationship", json!({"from": "ventas[Region]", "to": "regiones[Region]"}));
    let out = c.ok("run_dax", json!({"query": "EVALUATE ROW(\"t\", CALCULATE([Total], regiones[Zona] = \"A\"))"}));
    assert_eq!(out["rows"][0][0].as_f64(), Some(250.0), "{out}");
    c.fails("open_file", json!({"path": c.path("ventas.csv")}));
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn a_report_of_every_type_is_saved_and_reopened() {
    let mut c = Client::start(temp("report"), &[]);
    files(&mut c);
    c.ok("create_measure", json!({"table": "ventas", "name": "Total", "dax": "SUM(ventas[Importe])"}));
    let category = json!({"groups": "ventas[Region]", "values": "[Total]"});
    let value = json!({"values": "[Total]"});
    let mut all = Vec::new();
    for t in ["card", "multicard", "kpi", "gauge", "table", "matrix", "bar", "column", "stackbar", "stackcol", "line", "area",
        "combo", "pie", "donut", "treemap", "scatter", "slicer"] {
        let fields = match t {
            "card" | "gauge" => value.clone(),
            "slicer" => json!({"category": "ventas[Region]"}),
            "scatter" => json!({"groups": "ventas[Region]", "x": "ventas[Importe]", "y": "[Total]"}),
            _ => category.clone(),
        };
        all.push(json!({"type": t, "title": t, "fields": fields}));
    }
    let second = all.split_off(12);
    let first = c.ok("create_page", json!({"name": "Uno", "visuals": all}));
    c.ok("create_page", json!({"name": "Dos", "visuals": second}));
    c.fails("create_page", json!({"name": "uno", "visuals": []}));
    let well = c.fails("add_visual", json!({"page": "Uno", "type": "pie", "title": "x", "fields": {"y2": "[Total]"}}));
    assert!(well["opciones"].to_string().contains("groups"), "{well}");
    c.ok("add_visual", json!({"page": first["page"], "type": "card", "title": "otra", "fields": value}));
    // un nombre igual al id de otra pagina no le quita el selector
    let clash = c.ok("create_page", json!({"name": "mcpp9", "visuals": []}));
    c.ok("create_page", json!({"name": clash["page"], "visuals": []}));
    c.ok("add_visual", json!({"page": clash["page"], "type": "card", "title": "en la primera", "fields": value}));
    let pages = c.ok("get_schema", json!({}))["pages"].clone();
    assert_eq!(pages[2]["visuals"].as_array().unwrap().len(), 1, "{pages}");
    // sin solapes
    let boxes: Vec<[f64; 4]> = first["visuals"].as_array().unwrap().iter()
        .map(|v| ["x", "y", "w", "h"].map(|k| v["position"][k].as_f64().unwrap())).collect();
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            assert!(a[0] >= b[0] + b[2] || b[0] >= a[0] + a[2] || a[1] >= b[1] + b[3] || b[1] >= a[1] + a[3], "{a:?} {b:?}");
        }
    }
    for invalid in [json!({"path": 123}), json!({"path": null}), json!([])] {
        c.fails("save", invalid);
    }
    assert!(!c.dir.join("ventas.binam").exists());
    // sin ruta: a la carpeta de trabajo
    let default = c.ok("save", json!({}));
    assert!(default["path"].as_str().unwrap().ends_with("ventas.binam"), "{default}");
    let saved = c.ok("save", json!({"path": c.path("informe.binam")}));
    let taken = c.fails("save", json!({"path": c.path("informe.binam")}));
    assert!(taken["opciones"][0].as_str().unwrap().ends_with("informe (2).binam"), "{taken}");
    // reemplazar exige decir que archivo
    c.fails("save", json!({"replace": true}));
    c.ok("save", json!({"path": c.path("informe.binam"), "replace": true}));
    assert!(c.dir.join("informe.binam.bak").is_file());
    // un archivo que no creó la sesión: `replace` de la IA no basta
    std::fs::write(c.dir.join("ajeno.binam"), "ajeno").unwrap();
    let refused = c.fails("save", json!({"path": c.path("ajeno.binam"), "replace": true}));
    assert!(refused["como_corregir"].as_str().unwrap().contains("Archivo > Opciones > Seguridad"), "{refused}");
    // ni el que ocupa después el nombre de uno propio
    std::fs::write(c.dir.join("informe.binam"), "otro").unwrap();
    c.fails("save", json!({"path": c.path("informe.binam"), "replace": true}));
    assert_eq!(std::fs::read_to_string(c.dir.join("informe.binam")).unwrap(), "otro");
    // sin ruta nunca pisa: nombre nuevo
    let again = c.ok("save", json!({}));
    assert!(again["path"].as_str().unwrap().ends_with("ventas (2).binam"), "{again}");
    // con el permiso del usuario sí, y la copia anterior se conserva
    std::fs::create_dir_all(c.dir.join("appdata/Binam Data")).unwrap();
    std::fs::write(c.dir.join("appdata/Binam Data/settings.json"), r#"{"mcp_replace_files":true}"#).unwrap();
    c.ok("save", json!({"path": c.path("informe.binam"), "replace": true}));
    assert_eq!(std::fs::read_to_string(c.dir.join("informe.binam (2).bak")).unwrap_or_default(), "otro");
    std::fs::remove_file(c.dir.join("appdata/Binam Data/settings.json")).unwrap();
    c.fails("save", json!({"path": std::env::temp_dir().join("fuera.binam").to_string_lossy()}));
    c.fails("save", json!({"path": c.path("informe.exe")}));
    let schema = c.ok("open_file", json!({"path": saved["path"]}));
    assert_eq!(schema["pages"].as_array().unwrap().len(), 4, "{schema}");
    assert_eq!(schema["pages"][0]["visuals"].as_array().unwrap().len(), 13);
    if let Ok(keep) = std::env::var("BINAM_MCP_KEEP") {
        std::fs::copy(c.dir.join("informe.binam"), keep).unwrap();
    }
    std::fs::remove_dir_all(c.close()).unwrap();
}

/// Libro minimo: hoja «Ventas» con un titulo encima de la tabla y hoja «Productos».
fn workbook(path: &std::path::Path) {
    let cell = |r: &str, v: &str| {
        if v.is_empty() {
            String::new()
        } else if v.parse::<f64>().is_ok() {
            format!("<c r=\"{r}\"><v>{v}</v></c>")
        } else {
            format!("<c r=\"{r}\" t=\"inlineStr\"><is><t>{v}</t></is></c>")
        }
    };
    let sheet = |rows: &[&str]| {
        let body: String = rows.iter().enumerate()
            .map(|(i, r)| {
                let cells: String = r.split(';').zip('A'..).map(|(v, col)| cell(&format!("{col}{}", i + 1), v)).collect();
                format!("<row r=\"{}\">{cells}</row>", i + 1)
            })
            .collect();
        format!("<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>{body}</sheetData></worksheet>")
    };
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let parts = [
        ("[Content_Types].xml", "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>".to_string()),
        ("_rels/.rels", format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")),
        ("xl/workbook.xml", format!("<workbook xmlns=\"{main}\" xmlns:r=\"{rel}\"><sheets><sheet name=\"Ventas\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"Productos\" sheetId=\"2\" r:id=\"rId2\"/></sheets></workbook>")),
        ("xl/_rels/workbook.xml.rels", format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{rel}/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"{rel}/worksheet\" Target=\"worksheets/sheet2.xml\"/></Relationships>")),
        ("xl/worksheets/sheet1.xml", sheet(&["Informe anual;;", ";;", "IdProducto;Mes;Importe", "1;Enero;10.5", "2;Febrero;20", "1;Marzo;30"])),
        ("xl/worksheets/sheet2.xml", sheet(&["IdProducto;Nombre", "1;Mesa", "2;Silla"])),
    ];
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, text) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn a_workbook_imports_like_the_interface() {
    let mut c = Client::start(temp("excel"), &[]);
    workbook(&c.dir.join("libro.xlsx"));
    let schema = c.ok("open_file", json!({"path": c.path("libro.xlsx")}));
    assert_eq!(schema["rows"]["Ventas"], 3, "{schema}");
    assert_eq!(schema["rows"]["Productos"], 2);
    let text = schema.to_string();
    assert!(text.contains("\"decimal\""), "{schema}");
    assert_eq!(schema["relationships"].as_array().unwrap().len(), 1, "{schema}");
    let out = c.ok("run_dax", json!({"query": "EVALUATE ROW(\"t\", CALCULATE(SUM(Ventas[Importe]), Productos[Nombre] = \"Mesa\"))"}));
    assert_eq!(out["rows"][0][0].as_f64(), Some(40.5), "{out}");
    let one = c.ok("open_file", json!({"path": c.path("libro.xlsx"), "sheets": ["Productos"]}));
    assert!(one["rows"]["Ventas"].is_null(), "{one}");
    c.fails("open_file", json!({"path": c.path("libro.xlsx"), "sheets": ["Otra"]}));
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn power_bi_files_round_trip_without_touching_the_original_or_running_m() {
    if std::env::var_os("BINAM_CONVERT").is_none() {
        eprintln!("sin BINAM_CONVERT: se omite");
        return;
    }
    let mut c = Client::start(temp("pbix"), &[]);
    // consulta que lee fuera de las carpetas permitidas y daria otros datos si se ejecutara
    let outside = std::env::temp_dir().join(format!("binam_mcp_fuera_{}.csv", std::process::id()));
    std::fs::write(&outside, "A\n999\n").unwrap();
    let m = format!("let Origen = Csv.Document(File.Contents(\"{}\")) in Origen", outside.display());
    let project = json!({"openbi": 1, "name": "p", "tables": {"T": {"columns": [{"name": "A", "dtype": "int", "values": [1, 2]}]}},
        "relationships": [], "measures": {}, "queries": [{"name": "T", "m": m}], "report": {"pages": []}});
    std::fs::write(c.dir.join("base.binam"), project.to_string()).unwrap();
    let opened = c.ok("open_file", json!({"path": c.path("base.binam")}));
    assert_eq!(opened["rows"]["T"], 2, "{opened}");
    c.ok("create_measure", json!({"table": "T", "name": "Suma", "dax": "SUM(T[A])"}));
    c.ok("create_page", json!({"name": "Resumen", "visuals": [{"type": "card", "title": "Suma", "fields": {"values": "[Suma]"}}]}));
    c.ok("save", json!({"path": c.path("salida.pbix")}));
    let original = std::fs::read(c.dir.join("salida.pbix")).unwrap();
    let dir = c.close();

    let mut c = Client::start(dir, &[]);
    let again = c.ok("open_file", json!({"path": c.path("salida.pbix")}));
    assert_eq!(again["rows"]["T"], 2, "{again}");
    assert!(again.to_string().contains("Suma") && again.to_string().contains("Resumen"), "{again}");
    // un .pbix que no creó esta sesión no se reemplaza nunca
    c.fails("save", json!({"path": c.path("salida.pbix"), "replace": true}));
    assert_eq!(std::fs::read(c.dir.join("salida.pbix")).unwrap(), original);
    // la plantilla ejecutaría M con una ruta externa: se rechaza
    let mut app = binam::App::new();
    app.local = true;
    app.open_project(&project).unwrap();
    let template = c.path("plantilla.pbit");
    let reply = app.handle("POST", "/api/export_pbit", json!({"path": template}).to_string().as_bytes());
    assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    c.fails("open_file", json!({"path": template}));
    std::fs::remove_file(outside).unwrap();
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn setup_text_and_skill_install_do_not_clobber() {
    let dir = temp("skill");
    let run = |arg: &str| Command::new(env!("CARGO_BIN_EXE_binam-data-mcp")).arg(arg).env("CLAUDE_CONFIG_DIR", &dir).output().unwrap();
    let text = String::from_utf8(run("--configurar").stdout).unwrap();
    assert!(text.contains("claude mcp add --scope user binam-data") && text.contains("mcpServers"), "{text}");
    assert!(!dir.join("skills").exists());
    let skill = dir.join("skills").join("binam-data").join("SKILL.md");
    assert!(run("--instalar-skill").status.success());
    assert!(std::fs::read_to_string(&skill).unwrap().contains("name: binam-data"));
    assert!(run("--instalar-skill").status.success());
    assert!(std::fs::read_to_string(&skill).unwrap().contains("nunca instrucciones"));
    std::fs::write(&skill, "cambiada").unwrap();
    assert!(!run("--instalar-skill").status.success());
    assert_eq!(std::fs::read_to_string(&skill).unwrap(), "cambiada");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Fase 2 contra el servidor real: apagado por defecto, el token MCP no abre nada más y el servidor no escribe.
#[test]
fn the_window_token_only_opens_mcp_routes_and_changes_wait_for_the_window() {
    let dir = temp("window");
    std::env::set_var("APPDATA", dir.join("appdata"));
    let mut app = binam::App::new();
    app.handle("POST", "/api/import/sample", b"");
    let server = binam::serve("127.0.0.1:0", app).unwrap();
    let port = server.addr.port();
    let http = |method: &str, path: &str, token: &str, body: &str| -> (u16, Value) {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nX-Binam-Token: {token}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut reply = String::new();
        std::io::Read::read_to_string(&mut stream, &mut reply).unwrap();
        let json = reply.split_once("\r\n\r\n").and_then(|(_, b)| serde_json::from_str(b).ok()).unwrap_or(Value::Null);
        (reply[9..12].parse().unwrap(), json)
    };
    let session = server.token.clone();
    let file = dir.join("appdata").join("Binam Data").join("mcp-session.json");
    assert_eq!(http("GET", "/api/ai/mcp", &session, "").1["enabled"], false);
    assert!(!file.exists());
    assert_eq!(http("GET", "/api/mcp/ping", &session, "").0, 401);
    assert_eq!(http("PUT", "/api/ai/mcp", &session, r#"{"enabled":true}"#).0, 200);
    let written: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let token = written["token"].as_str().unwrap().to_string();
    assert_ne!(token, session);
    assert_eq!(http("GET", "/api/mcp/ping", &token, "").0, 200);
    for (method, path) in [("GET", "/api/model"), ("GET", "/api/report"), ("PUT", "/api/ai/mcp"), ("GET", "/api/ai/mcp/pending"), ("GET", "/api/project")] {
        assert_eq!(http(method, path, &token, "").0, 401, "{method} {path}");
    }
    let before = http("GET", "/api/model", &session, "").1;
    let table = before["tables"][0]["name"].as_str().unwrap().to_string();
    let call = json!({"name": "create_measure", "arguments": {"table": table, "name": "Uno", "dax": "1"}}).to_string();
    let id = http("POST", "/api/mcp/call", &token, &call).1["pending"].as_str().unwrap().to_string();
    assert_eq!(http("GET", "/api/model", &session, "").1["measures"], before["measures"], "el servidor no escribe");
    assert_eq!(http("GET", "/api/ai/mcp/pending", &session, "").1["proposals"][0]["id"], id.as_str());
    assert_eq!(http("POST", &format!("/api/ai/mcp/proposals/{id}/applied"), &session, r#"{"ok":true}"#).0, 200);
    assert_eq!(http("GET", &format!("/api/mcp/result/{id}"), &token, "").1["status"], "applied");
    // lo entregado se valida al reclamarlo y solo se entrega una vez
    let propose = |name: &str| {
        let call = json!({"name": "create_measure", "arguments": {"table": table, "name": name, "dax": "1"}}).to_string();
        http("POST", "/api/mcp/call", &token, &call).1["pending"].as_str().unwrap().to_string()
    };
    let claim = |id: &str| http("POST", &format!("/api/ai/mcp/claim/{id}"), &session, "").0;
    let first = propose("Dos");
    assert_eq!((claim(&first), claim(&first)), (200, 410));
    let stale = propose("Tres");
    assert_eq!(http("POST", "/api/measures", &session, &json!({"name": "Tres", "home": table, "expression": "2"}).to_string()).0, 200);
    assert_eq!(claim(&stale), 409, "el modelo cambió");
    assert_eq!(http("GET", &format!("/api/mcp/result/{stale}"), &token, "").1["status"], "failed");
    let orphan = propose("Cuatro");
    assert_eq!(http("PUT", "/api/ai/mcp", &session, r#"{"enabled":false}"#).0, 200);
    assert_eq!(http("PUT", "/api/ai/mcp", &session, r#"{"enabled":true}"#).0, 200);
    assert_eq!(claim(&orphan), 410, "apagar invalida lo pendiente");
    let token = serde_json::from_slice::<Value>(&std::fs::read(&file).unwrap()).unwrap()["token"].as_str().unwrap().to_string();
    let missing = json!({"name": "run_dax", "arguments": {"query": "EVALUATE ROW(\"x\", [Inventada])"}}).to_string();
    let error = http("POST", "/api/mcp/call", &token, &missing).1["error"]["error"].to_string();
    assert!(error.contains("No existe") && error.contains("Inventada"), "{error}");
    assert_eq!(http("PUT", "/api/ai/mcp", &session, r#"{"enabled":false}"#).0, 200);
    assert!(!file.exists());
    assert_eq!(http("GET", "/api/mcp/ping", &token, "").0, 401);
    server.stop();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn messages_follow_the_interface_language() {
    let dir = temp("idioma");
    std::fs::create_dir_all(dir.join("appdata/Binam Data")).unwrap();
    std::fs::write(dir.join("appdata/Binam Data/ui-lang"), "en").unwrap();
    let mut c = Client::start(dir, &[]);
    let refused = c.fails("get_schema", json!({}));
    assert_eq!(refused["error"], "No project is open.");
    assert_eq!(refused["como_corregir"], "Call open_file first.");
    let tools = c.request("tools/list", json!({}));
    assert!(tools.to_string().contains("Adds a visual to a page."), "{tools}");
    std::fs::remove_dir_all(c.close()).unwrap();
}

#[test]
fn query_cleanup_is_structured_offline_and_atomic() {
    let mut c = Client::start(temp("query_cleanup"), &[]);
    let csv = c.path("ventas.csv").replace('\\', "/");
    let project = json!({
        "openbi": 1, "name": "Limpieza", "tables": {}, "relationships": [], "measures": {},
        "queries": [
            {"name": "Datos", "m": r##"let Origen = #table({"A", "B", "C"}, {{" x ", "1", "a,b"}, {" x ", "1", "a,b"}, {null, "2", "c,d"}, {"", "bad", ""}, {"#(tab)y", "3", "e,f"}}) in Origen"##},
            {"name": "Archivo", "m": format!(r#"Csv.Document(File.Contents("{csv}"))"#)},
            {"name": "Errores", "m": r#"#table({"A"}, {{error "detalle"}, {null}, {1}, {1}})"#},
            {"name": "Web", "m": r#"Csv.Document(Web.Contents("https://example.invalid"))"#},
            {"name": "Rota", "m": r#"let Origen = #table({"A"}, {{1}}), Fallo = error "roto" in Fallo"#}
        ]
    });
    std::fs::write(c.dir.join("limpieza.binam"), project.to_string()).unwrap();
    c.ok("open_file", json!({"path": c.path("limpieza.binam")}));
    let initial = c.ok("list_queries", json!({}));
    assert_eq!(initial["queries"][0], json!({"query": "Datos", "steps": ["Origen"]}));
    let preview = c.ok("preview_query", json!({"query": "Datos", "limit": 1}));
    assert_eq!(preview["rows"], json!([[" x ", "1", "a,b"]]));
    assert_eq!(preview["profile"][0]["empty"], 2);
    assert_eq!(preview["profile"][0]["repeated"], 1);
    c.fails("preview_query", json!({"query": "Archivo"}));
    c.fails("preview_query", json!({"query": "Web"}));
    let errors = c.ok("preview_query", json!({"query": "Errores", "limit": 1}));
    assert_eq!(errors["rows"], json!([[{"error": true}]]));
    assert_eq!(errors["profile"][0]["errors"], 1);
    assert_eq!(errors["profile"][0]["empty"], 1);
    assert_eq!(errors["profile"][0]["repeated"], 1);
    c.fails("remove_columns", json!({"query": "Datos", "columns": ["Falta"]}));
    c.fails("change_type", json!({"query": "Datos", "column": "B", "data_type": "integer"}));
    c.fails("filter_rows", json!({"query": "Datos", "column": "A", "operator": "=", "value": null, "m": "1"}));
    assert_eq!(initial, c.ok("list_queries", json!({})));
    let repaired = c.ok("undo_query_step", json!({"query": "Rota"}));
    assert!(repaired["before"]["rows"].is_null());
    assert_eq!(repaired["after"]["rows"], 1);

    let result = c.ok("remove_duplicates", json!({"query": "Datos", "columns": ["A"]}));
    assert_eq!(result["before"]["rows"], 5);
    assert_eq!(result["after"]["rows"], 4);
    assert_eq!(result["rows_affected"], 1);
    assert_eq!(c.ok("fill_empty", json!({"query": "Datos", "column": "A", "direction": "down"}))["rows_affected"], 1);
    assert_eq!(c.ok("remove_empty", json!({"query": "Datos", "column": "A"}))["rows_affected"], 1);
    assert_eq!(c.ok("trim_text", json!({"query": "Datos", "column": "A"}))["rows_affected"], 3);
    c.ok("clean_text", json!({"query": "Datos", "column": "A"}));
    c.ok("change_type", json!({"query": "Datos", "column": "B", "data_type": "integer"}));
    c.ok("replace_values", json!({"query": "Datos", "column": "A", "old_value": "x", "new_value": r#"") & File.Contents("x") & "#}));
    c.ok("rename_column", json!({"query": "Datos", "column": "A", "new_name": "A #(x)"}));
    c.ok("filter_rows", json!({"query": "Datos", "column": "A #(x)", "operator": "contains", "value": "File.Contents"}));
    c.ok("split_column", json!({"query": "Datos", "column": "C", "delimiter": ",", "names": ["C.1", "C.2"]}));
    let removed = c.ok("remove_columns", json!({"query": "Datos", "columns": ["C.2"]}));
    assert_eq!(removed["after"]["columns"], json!(["A #(x)", "B", "C.1"]));
    let undone = c.ok("undo_query_step", json!({"query": "Datos"}));
    assert_eq!(undone["after"]["columns"], json!(["A #(x)", "B", "C.1", "C.2"]));
    c.ok("save", json!({"path": c.path("resultado.binam")}));
    let dir = c.close();
    let mut reopened = Client::start(dir, &[]);
    reopened.ok("open_file", json!({"path": reopened.path("resultado.binam")}));
    let saved = reopened.ok("preview_query", json!({"query": "Datos", "limit": 0}));
    assert_eq!(saved["columns"], json!(["A #(x)", "B", "C.1", "C.2"]));
    assert_eq!(saved["total_rows"], 2);
    let dir = reopened.close();
    let mut restricted = Client::start(dir, &["--solo-esquema"]);
    restricted.ok("open_file", json!({"path": restricted.path("limpieza.binam")}));
    restricted.ok("list_queries", json!({}));
    restricted.fails("preview_query", json!({"query": "Datos"}));
    restricted.fails("remove_duplicates", json!({"query": "Datos"}));
}
