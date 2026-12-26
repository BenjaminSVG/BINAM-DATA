//! R real (D:\R\R-4.6.2 o BINAM_TEST_R_HOME) a través de las rutas HTTP autenticadas.
use binam::{App, Handle};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SETTINGS: &str = "/api/scripting/settings";
const DETECT: &str = "/api/scripting/detect";
const VISUAL: &str = "/api/scripting/visual";

fn request(server: &Handle, method: &str, path: &str, auth: bool, body: Value) -> (u16, Value) {
    let mut stream = TcpStream::connect(server.addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .unwrap();
    let token = if auth {
        format!("X-Binam-Token: {}\r\n", server.token)
    } else {
        String::new()
    };
    let body = body.to_string();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n{token}Content-Length: {}\r\n\r\n{body}",
        server.addr,
        body.len(),
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    (
        headers.split_whitespace().nth(1).unwrap().parse().unwrap(),
        serde_json::from_str(body).unwrap(),
    )
}

fn error(response: (u16, Value), status: u16, expected: &str) -> Value {
    assert_eq!(response.0, status, "{}", response.1);
    assert_eq!(response.1["ok"], false);
    assert!(
        response.1["error"].as_str().unwrap().contains(expected),
        "{}",
        response.1
    );
    assert!(response.1["stdout"].is_string() && response.1["stderr"].is_string());
    response.1
}

fn r_home() -> Option<PathBuf> {
    std::env::var_os("BINAM_TEST_R_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            let path = PathBuf::from(r"D:\R\R-4.6.2");
            (cfg!(windows) && path.exists()).then_some(path)
        })
}

#[test]
fn r_detection_visual_and_execute_over_http() {
    let root = std::env::temp_dir().join(format!("binam-r-api-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    // This binary owns the test server and its settings.
    std::env::set_var("APPDATA", &root);
    std::env::set_var("BINAM_VISUAL_TEST_SECRET", "sentinel");
    let Some(home) = r_home() else {
        eprintln!("SKIP R real: falta BINAM_TEST_R_HOME y D:\\R\\R-4.6.2");
        return;
    };
    let mut app = App::new();
    app.load_sample();
    let server = binam::serve("127.0.0.1:0", app).unwrap();
    let call = |m, p, j| request(&server, m, p, true, j);
    let post = |body| request(&server, "POST", VISUAL, true, body);
    let payload = |script: &str| {
        json!({
            "language": "r", "script": script, "confirm_run": true,
            "dataset": {"columns": ["a", "b"], "rows": [[1, 2], [1, 2], [3, 5]]},
            "width": 317, "height": 217, "dpi": 97,
        })
    };

    // Policy off: nothing runs.
    let denial = error(
        post(payload("stop('El proceso no debe arrancar')")),
        403,
        "Scripting de R desactivado",
    );
    assert_eq!(denial["stderr"], "");

    // A hand-picked home is detected even outside Program Files and the registry.
    assert_eq!(call("PUT", SETTINGS, json!({"r": {"home": home}})).0, 200);
    let (status, detected) = call("POST", DETECT, Value::Null);
    assert_eq!(status, 200);
    let entries = detected["r"].as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e["home"] == json!(home) && e["version"].as_str().unwrap().starts_with("Rscript")),
        "{detected}"
    );
    // Same home spelled with forward slashes is still accepted by the settings route.
    let (status, _) = call(
        "PUT",
        SETTINGS,
        json!({"r": {"home": home.to_str().unwrap().replace('\\', "/")}}),
    );
    assert_eq!(status, 200);
    assert_eq!(call("PUT", SETTINGS, json!({"r": {"home": home}})).0, 200);

    // Enabling needs the explicit confirmation.
    assert_eq!(call("PUT", SETTINGS, json!({"r": {"enabled": true}})).0, 403);
    assert_eq!(
        call(
            "PUT",
            SETTINGS,
            json!({"r": {"enabled": true}, "timeout_seconds": 20, "confirm_script_exec": true})
        )
        .0,
        200
    );

    // Visual guards.
    let mut pending = payload("stop('Confirmación omitida')");
    pending.as_object_mut().unwrap().remove("confirm_run");
    error(post(pending), 403, "Ejecutará código arbitrario");
    let mut large = payload("stop('Filas fuera de rango')");
    large["dataset"]["rows"] = Value::Array(vec![json!([1, 2]); 150_001]);
    error(post(large), 400, "150 000 filas");
    let mut oversized = payload("stop('Bytes fuera de rango')");
    oversized["dataset"]["rows"][0][0] = Value::String("a".repeat((50 << 20) + 1));
    error(post(oversized), 400, "50 MiB");
    let mut bad_size = payload("stop('Imagen fuera de rango')");
    bad_size["width"] = json!(4097);
    error(post(bad_size), 400, "4096 píxeles");

    // Visual rendering.
    let (status, rendered) = post(payload(
        "stopifnot(identical(names(dataset), c('a', 'b')), nrow(dataset) == 2L)\n\
         stopifnot(!nzchar(Sys.getenv('BINAM_VISUAL_TEST_SECRET')))\n\
         cat('renderizado\\n')\nplot(dataset$a, dataset$b)",
    ));
    assert_eq!(status, 200, "{rendered}");
    assert_eq!(rendered["ok"], true);
    assert_eq!(rendered["stdout"].as_str().unwrap().trim(), "renderizado");
    assert!(rendered["millis"].as_u64().unwrap() > 0);
    let mut png_header = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png_header.extend_from_slice(&317_u32.to_be_bytes());
    png_header.extend_from_slice(&217_u32.to_be_bytes());
    let encoded_header = pbi_formats::datamodel::vertipaq_write::base64(&png_header);
    assert!(rendered["image_png_base64"]
        .as_str()
        .unwrap()
        .starts_with(&encoded_header));

    error(
        post(payload("x <- 1")),
        422,
        "El script no ha producido ninguna imagen: dibuja un gráfico en R",
    );
    let failed = error(post(payload("stop('fallo visual')")), 422, "fallo visual");
    assert!(failed["stderr"].as_str().unwrap().contains("fallo visual"));

    // Project trust: an R.Execute query asks before anything is stored as trusted, never runs on open.
    let marker = root.join("ejecutado.txt").to_str().unwrap().replace('\\', "/");
    let source = format!("writeLines('x', '{marker}')\nout <- data.frame(x = 1)");
    let m = format!("R.Execute(\"{}\")", source.replace('"', "\"\""));
    let (_, mut project) = call("GET", "/api/project", Value::Null);
    project["queries"] = json!([{"name": "R script", "m": m}]);
    let (status, pending) = call("POST", "/api/project", project.clone());
    assert_eq!(status, 200);
    assert_eq!(pending["status"], "pending_confirmation", "{pending}");
    assert_eq!(pending["executes_code"], true);
    assert!(!pending.to_string().contains("writeLines"));
    assert!(!PathBuf::from(&marker).exists());
    project["confirm_paths"] = pending["external_paths"].clone();
    assert_eq!(call("POST", "/api/project", project).0, 200);
    assert!(
        !PathBuf::from(&marker).exists(),
        "Abrir el proyecto evaluó la consulta"
    );
    let (status, refused) = call("POST", "/api/m/run", json!({"m": m}));
    assert_eq!(status, 403, "{refused}");
    assert_eq!(refused["code"], "script_confirmation_required");
    assert!(!PathBuf::from(&marker).exists());
    let (status, preview) = call("POST", "/api/m/run", json!({"m": m, "confirm_run": true}));
    assert_eq!(status, 200, "{preview}");
    assert_eq!(preview["columns"], json!(["Name", "Value"]));
    assert!(PathBuf::from(&marker).is_file());

    // Timeout through the API.
    assert_eq!(call("PUT", SETTINGS, json!({"timeout_seconds": 3})).0, 200);
    let started = Instant::now();
    error(
        post(payload("cat('inicio\\n'); Sys.sleep(30)")),
        408,
        "superó el tiempo límite",
    );
    assert!(started.elapsed() < Duration::from_secs(25));
    server.stop();
}
