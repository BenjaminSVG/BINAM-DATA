//! Run the real authenticated HTTP routes with an isolated settings file.
use binam::App;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;

fn request(
    server: &binam::Handle,
    method: &str,
    path: &str,
    auth: bool,
    body: Value,
) -> (u16, Value) {
    let mut stream = TcpStream::connect(server.addr).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(120)))
        .unwrap();
    let token = if auth {
        format!("X-Binam-Token: {}\r\n", server.token)
    } else {
        String::new()
    };
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{token}Content-Length: {}\r\n\r\n{body}", server.addr, body.len()).unwrap();
    // bytes: un trozo de la respuesta puede partir un carácter de varios bytes
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let headers = String::from_utf8_lossy(&response[..split]).into_owned();
    let mut body = &response[split + 4..];
    let mut decoded = Vec::new();
    if headers
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        loop {
            let end = body.windows(2).position(|w| w == b"\r\n").unwrap();
            let len = usize::from_str_radix(std::str::from_utf8(&body[..end]).unwrap(), 16).unwrap();
            if len == 0 {
                break;
            }
            let (chunk, rest) = body[end + 2..].split_at(len);
            decoded.extend_from_slice(chunk);
            body = rest.strip_prefix(b"\r\n").unwrap();
        }
        body = &decoded;
    }
    (
        headers.split_whitespace().nth(1).unwrap().parse().unwrap(),
        serde_json::from_slice(body).unwrap(),
    )
}

#[test]
fn settings_detection_and_project_trust() {
    const SETTINGS: &str = "/api/scripting/settings";
    const DETECT: &str = "/api/scripting/detect";
    let root = std::env::temp_dir().join(format!("binam-scripting-api-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    // This integration binary has a single test and owns every server that reads APPDATA.
    std::env::set_var("APPDATA", &root);
    let mut app = App::new();
    app.load_sample();
    let server = binam::serve("127.0.0.1:0", app).unwrap();
    let call = |m, p, j| request(&server, m, p, true, j);
    for (method, path) in [("GET", SETTINGS), ("PUT", SETTINGS), ("POST", DETECT)] {
        assert_eq!(request(&server, method, path, false, Value::Null).0, 401);
    }
    let (status, defaults) = call("GET", SETTINGS, Value::Null);
    assert_eq!(status, 200);
    assert_eq!(defaults["python"], json!({"enabled": false, "home": null}));
    assert_eq!(defaults["r"], defaults["python"]);
    assert_eq!(defaults["timeout_seconds"], 30);
    assert_eq!(defaults["cache_ttl_seconds"], 60);
    assert!(defaults["warning"]
        .as_str()
        .unwrap()
        .contains("Ejecutará código arbitrario con tus permisos"));
    assert_eq!(call("PUT", SETTINGS, json!({"timeout_seconds": 0})).0, 400);
    assert_eq!(
        call("PUT", SETTINGS, json!({"cache_ttl_seconds": 601})).0,
        400
    );
    assert_eq!(
        call("PUT", SETTINGS, json!({"r": {"home": "relative"}})).0,
        400
    );
    let (status, denied) = call("PUT", SETTINGS, json!({"python": {"enabled": true}}));
    assert_eq!(status, 403);
    assert!(denied
        .to_string()
        .contains("Ejecutará código arbitrario con tus permisos"));

    let (status, detected) = call("POST", DETECT, Value::Null);
    assert_eq!(status, 200);
    assert!(detected["python"].is_array() && detected["r"].is_array());
    assert_eq!(call("GET", SETTINGS, Value::Null).1, defaults);

    let home = std::env::var_os("BINAM_TEST_PYTHON_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            let path = PathBuf::from(r"D:\obi-build\script\venv");
            (cfg!(windows) && path.exists()).then_some(path)
        });
    if let Some(home) = &home {
        assert!(pq_m::lib_script::Language::Python
            .executable(home)
            .is_some());
        assert_eq!(
            call(
                "PUT",
                SETTINGS,
                json!({"python": {"home": home}, "timeout_seconds": 15})
            )
            .0,
            200
        );
        let (status, detected) = call("POST", DETECT, Value::Null);
        assert_eq!(status, 200);
        assert!(detected["python"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["home"] == json!(home)
                && entry["version"].as_str().unwrap().starts_with("Python ")));
        assert_eq!(
            call("PUT", SETTINGS, json!({"python": {"enabled": true}})).0,
            403
        );
        assert_eq!(
            call(
                "PUT",
                SETTINGS,
                json!({"python": {"enabled": true}, "confirm_script_exec": true})
            )
            .0,
            200
        );
        assert_eq!(
            call("PUT", SETTINGS, json!({"python": {"home": root}})).0,
            403
        );
    } else {
        eprintln!("SKIP Python real: falta BINAM_TEST_PYTHON_HOME y el venv de D:");
    }

    let marker = root.join("ejecutado.txt");
    let marker_python = serde_json::to_string(&marker).unwrap();
    let source = format!("from pathlib import Path\nwith Path({marker_python}).open('a') as f: f.write('1')\nimport pandas as pd\nout = pd.DataFrame({{'x': [1]}})");
    let m = format!("Python.Execute(\"{}\")", source.replace('"', "\"\""));
    let nested = format!("let Origen = {m}, out = Origen{{[Name=\"out\"]}}[Value] in out");
    let (_, mut project) = call("GET", "/api/project", Value::Null);
    project["queries"] = json!([{"name": "Script", "m": m}, {"name": "R script", "m": "R.Execute(\"stop('R')\")", "noload": true}]);
    let (status, pending) = call("POST", "/api/project", project.clone());
    assert_eq!(status, 200);
    assert_eq!(pending["status"], "pending_confirmation");
    assert_eq!(pending["executes_code"], true);
    assert!(pending["message"]
        .as_str()
        .unwrap()
        .contains("ejecuta código"));
    assert_eq!(pending["external_paths"].as_array().unwrap().len(), 2);
    assert!(!pending.to_string().contains("Path("));
    assert!(!marker.exists());
    project["confirm_paths"] = pending["external_paths"].clone();
    let mut edited = project.clone();
    edited["queries"][0]["m"] = json!("Python.Execute(\"pass\")");
    assert_eq!(
        call("POST", "/api/project", edited).1["status"],
        "pending_confirmation"
    );
    assert_eq!(call("POST", "/api/project", project).0, 200);
    assert!(!marker.exists(), "Abrir el proyecto evaluó la consulta");
    let inspect = |confirm_run| {
        call(
            "POST",
            "/api/m/steps",
            json!({"m": format!("let Pure = 17, Step = {m}, Caught = try Step otherwise 0, After = Step, Broken = error \"boom\" in After"), "steps": ["Pure", "Step", "Caught", "After", "Broken"], "confirm_run": confirm_run}),
        )
    };
    let deferred = |step| {
        json!({
            "name": step, "status": "not_evaluated",
            "message": "No evaluado: confirma la ejecución de scripts"
        })
    };
    let expect_deferred = |confirmed| {
        let (status, steps) = inspect(confirmed);
        assert_eq!(status, 200, "{steps}");
        assert_eq!(steps["steps"][0], json!({"name":"Pure", "kind":"number"}));
        for (index, step) in [(1, "Step"), (2, "Caught"), (3, "After")] {
            assert_eq!(steps["steps"][index], deferred(step), "{steps}");
        }
        assert!(steps["steps"][4]["error"]
            .as_str()
            .unwrap()
            .contains("boom"));
    };
    expect_deferred(false);
    assert!(!marker.exists(), "La inspección de pasos ejecutó el script");
    if home.is_some() {
        let count = || std::fs::read_to_string(&marker).map_or(0, |buffer| buffer.len());
        let (status, pending) = call("POST", "/api/m/run", json!({"m": m}));
        assert_eq!(status, 403);
        assert_eq!(pending["code"], "script_confirmation_required");
        assert_eq!(count(), 0);

        // Las dos vistas previas de Obtener datos y la carga eligen la misma ejecución.
        let preview = |text: &str| {
            call(
                "POST",
                "/api/m/run",
                json!({"m": text, "confirm_run": true}),
            )
        };
        let (status, preview_nav) = preview(&m);
        assert_eq!(status, 200, "{preview_nav}");
        assert_eq!(preview_nav["columns"], json!(["Name", "Value"]));
        let (status, preview_frame) = preview(&nested);
        assert_eq!(status, 200, "{preview_frame}");
        assert_eq!(preview_frame["columns"], json!(["x"]));
        let (status, saved) = call(
            "POST",
            "/api/queries",
            json!({"name":"Script", "m":nested, "load": false}),
        );
        assert_eq!(status, 200, "{saved}");
        let (status, loaded) = call("POST", "/api/queries/refresh", Value::Null);
        assert_eq!((status, loaded["code"].as_str()), (403, Some("script_confirmation_required")), "{loaded}");
        assert_eq!(count(), 1, "Sin confirmar no se ejecuta");
        let (status, loaded) = call("POST", "/api/queries/refresh", json!({"confirm_run": true}));
        assert_eq!(status, 200, "{loaded}");
        assert!(loaded["tables"].as_array().unwrap().iter().any(|table| {
            table["name"] == "Script" && table["rows"] == 1
        }));
        assert_eq!(
            count(),
            1,
            "El flujo de Obtener datos debe ejecutar una sola vez"
        );
        eprintln!("Ejecuciones de Python en el flujo de Obtener datos: {}", count());

        // Una entrada caliente sigue requiriendo confirmación y política.
        assert_eq!(call("POST", "/api/m/run", json!({"m": m})).0, 403);
        expect_deferred(false);
        let (status, evaluated) = inspect(true);
        assert_eq!(status, 200, "{evaluated}");
        assert_eq!(
            evaluated["steps"][1],
            json!({"name":"Step", "columns":2, "total":1})
        );
        assert_eq!(
            evaluated["steps"][3],
            json!({"name":"After", "columns":2, "total":1})
        );
        assert_eq!(count(), 1);
        let (status, refreshed) = call("POST", "/api/refresh", json!({"confirm_run": true}));
        assert_eq!(status, 200, "{refreshed}");
        assert_eq!(count(), 2, "Actualizar debe saltar la caché");

        assert_eq!(call("PUT", SETTINGS, json!({"timeout_seconds": 16})).0, 200);
        let (status, response) = preview(&m);
        assert_eq!(status, 200, "{response}");
        assert_eq!(count(), 3, "Cambiar ajustes debe invalidar la caché");
        assert_eq!(
            call("PUT", SETTINGS, json!({"python":{"enabled":false}})).0,
            200
        );
        expect_deferred(true);
        let (status, denied) = preview(&m);
        assert_eq!(status, 400, "{denied}");
        assert!(denied["error"].as_str().unwrap().contains("desactivada"));
        assert_eq!(count(), 3);

        assert_eq!(call("PUT", SETTINGS, json!({"python":{"enabled":true}, "confirm_script_exec":true, "timeout_seconds":15, "cache_ttl_seconds":1})).0, 200);
        let (status, response) = preview(&m);
        assert_eq!(status, 200, "{response}");
        assert_eq!(count(), 4);
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let (status, response) = preview(&m);
        assert_eq!(status, 200, "{response}");
        assert_eq!(count(), 5, "Un resultado vencido debe volver a ejecutar");

        // Verifica la puerta también con caché caliente, antes y después de confirmar la apertura.
        let (_, mut fresh) = call("GET", "/api/project", Value::Null);
        fresh["name"] = json!("Abrir con caché caliente");
        fresh["queries"] = json!([{"name": "Script al abrir", "m": nested}]);
        let (status, pending) = call("POST", "/api/project", fresh.clone());
        assert_eq!(status, 200, "{pending}");
        assert_eq!(pending["status"], "pending_confirmation");
        let mut granted = fresh;
        granted["confirm_paths"] = pending["external_paths"].clone();
        let (status, opened) = call("POST", "/api/project", granted);
        assert_eq!(status, 200, "{opened}");
        assert!(opened["tables"]
            .as_array()
            .unwrap()
            .iter()
            .all(|table| table["name"] != "Script al abrir"));
        assert_eq!(count(), 5, "La apertura debe seguir sin ejecutar");
    }

    if let Some(converter) = std::env::var_os("BINAM_CONVERT") {
        assert!(PathBuf::from(converter).is_file());
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/pbip_mini");
        let pbip = root.join("Mini.pbip");
        for file in [
            "Mini.pbip",
            "Mini.SemanticModel/definition.pbism",
            "Mini.SemanticModel/definition/model.tmdl",
            "Mini.SemanticModel/definition/database.tmdl",
            "Mini.SemanticModel/definition/tables/Sales.tmdl",
        ] {
            let target = root.join(file);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            let data = std::fs::read_to_string(fixture.join(file)).unwrap();
            let data = if file.ends_with("Sales.tmdl") {
                let body = data.split_once("\t\tsource =").unwrap().0;
                let escaped = source.replace('\n', "#(lf)").replace('"', "\"\"");
                format!("{body}\t\tsource =\n\t\t\tlet Run = Python.Execute(\"{escaped}\") in Run{{[Name=\"out\"]}}[Value]\n")
            } else {
                data
            };
            std::fs::write(target, data).unwrap();
        }

        if marker.exists() {
            std::fs::remove_file(&marker).unwrap();
        }
        let (status, pending) = call("POST", "/api/import_pbip", json!({"path":pbip}));
        assert_eq!(status, 200, "{pending}");
        assert_eq!(pending["status"], "pending_confirmation", "{pending}");
        assert_eq!(pending["executes_code"], true, "{pending}");
        assert!(!marker.exists());
        let (status, opened) = call(
            "POST",
            "/api/import_pbip",
            json!({"path":pbip, "confirm_paths":pending["external_paths"]}),
        );
        assert_eq!(status, 200, "{opened}");
        assert_eq!(opened["ok"], true, "{opened}");
        assert!(
            !marker.exists(),
            "La importación PBIP ejecutó el script al cargar el proyecto"
        );

        let pbit = root.join("script.pbit");
        let (status, exported) = call("POST", "/api/export_pbit", json!({"path":pbit}));
        assert_eq!(status, 200, "{exported}");
        let (status, pending) = call("POST", "/api/import_pbip", json!({"path":pbit}));
        assert_eq!(status, 200, "{pending}");
        assert_eq!(pending["status"], "pending_confirmation", "{pending}");
        assert_eq!(pending["executes_code"], true, "{pending}");
        assert!(!marker.exists());

        // Keep a materialized table in the PBIX while retaining its M script for refresh.
        let (_, mut model) = call("GET", "/api/project", Value::Null);
        model["tables"]["Sales"]["columns"] = json!([
            {"name":"Region","dtype":"string","values":["Guardado"]},
            {"name":"Qty","dtype":"number","values":[1]},
            {"name":"Price","dtype":"number","values":[2]},
        ]);
        let (status, retry) = call("POST", "/api/project", model.clone());
        assert_eq!(status, 200, "{retry}");
        model["confirm_paths"] = retry["external_paths"].clone();
        assert_eq!(call("POST", "/api/project", model).0, 200);
        let pbix = root.join("script.pbix");
        let (status, exported) = call("POST", "/api/export_pbix", json!({"path":pbix}));
        assert_eq!(status, 200, "{exported}");
        let (status, pending) = call("POST", "/api/import_pbip", json!({"path":pbix}));
        assert_eq!(status, 200, "{pending}");
        // el .pbix se abre con sus datos guardados; el script no corre hasta dar el permiso al actualizar
        assert_eq!(pending["ok"], true, "{pending}");
        assert!(pending["external_pending"].is_array(), "{pending}");
        let (status, refused) = call("POST", "/api/refresh", Value::Null);
        assert_eq!(status, 409, "{refused}");
        assert!(!marker.exists(), "La importación PBIX ejecutó el script");
        let (_, wanted) = call("GET", "/api/trust", Value::Null);
        assert_eq!(wanted["executes_code"], true, "{wanted}");
        assert_eq!(call("POST", "/api/trust", json!({"confirm_paths":wanted["external_paths"]})).1["ok"], true);
    } else {
        eprintln!("SKIP PBIP/PBIT/PBIX: falta BINAM_CONVERT");
    }

    server.stop();
    let persisted = std::fs::read_to_string(root.join("Binam Data/settings.json"));
    if home.is_some() {
        let saved: Value = serde_json::from_str(&persisted.unwrap()).unwrap();
        assert_eq!(saved["scripting"]["python"]["enabled"], true);
        assert_eq!(saved["scripting"]["r"]["enabled"], false);
        assert_eq!(saved["scripting"]["timeout_seconds"], 15);
        assert!(saved["scripting"]["confirm_script_exec"].is_null());
        let restarted = binam::serve("127.0.0.1:0", App::new()).unwrap();
        assert_eq!(
            request(&restarted, "GET", SETTINGS, true, Value::Null).1["python"]["enabled"],
            true
        );
        restarted.stop();
    }
    std::fs::remove_dir_all(root).unwrap();
}
