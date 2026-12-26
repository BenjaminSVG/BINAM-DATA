use binam::{App, Handle};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SETTINGS: &str = "/api/scripting/settings";
const VISUAL: &str = "/api/scripting/visual";

fn request(server: &Handle, method: &str, path: &str, auth: bool, body: Value) -> (u16, Value) {
    let mut stream = TcpStream::connect(server.addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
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

#[test]
fn authenticated_visual_limits_and_python_rendering() {
    let root = std::env::temp_dir().join(format!("binam-visual-test-{}", std::process::id()));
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
    let server = binam::serve("127.0.0.1:0", App::new()).unwrap();
    let post = |body| request(&server, "POST", VISUAL, true, body);
    let settings = |body| request(&server, "PUT", SETTINGS, true, body);
    let payload = |script: &str| {
        json!({
            "language": "python", "script": script, "confirm_run": true,
            "dataset": {"columns": ["x", "y"], "rows": [[1, 2], [1, 2], [3, 5]]},
            "width": 317, "height": 217, "dpi": 97,
        })
    };
    let disabled = payload("raise AssertionError('El proceso no debe arrancar')");
    assert_eq!(
        request(&server, "POST", VISUAL, false, disabled.clone()).0,
        401
    );
    let denial = error(
        post(disabled.clone()),
        403,
        "Scripting de Python desactivado",
    );
    assert_eq!(denial["stderr"], "");
    let mut r = disabled;
    r["language"] = json!("r");
    assert_eq!(
        error(post(r), 403, "Scripting de R desactivado")["stderr"],
        ""
    );

    let home = std::env::var_os("BINAM_TEST_PYTHON_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            let path = PathBuf::from(r"D:\obi-build\script\venv");
            (cfg!(windows) && path.exists()).then_some(path)
        });
    let Some(home) = home else {
        eprintln!(
            "SKIP: Binam Data visual Python requiere BINAM_TEST_PYTHON_HOME con pandas y matplotlib"
        );
        server.stop();
        return;
    };
    assert_eq!(
        settings(json!({
            "python": {"enabled": true, "home": home},
            "timeout_seconds": 15, "confirm_script_exec": true,
        }))
        .0,
        200
    );
    let mut pending = payload("raise AssertionError('Confirmación omitida')");
    pending.as_object_mut().unwrap().remove("confirm_run");
    error(post(pending), 403, "Ejecutará código arbitrario");
    let mut large = payload("raise AssertionError('Filas fuera de rango')");
    large["dataset"]["rows"] = Value::Array(vec![json!([1, 2]); 150_001]);
    error(post(large), 400, "150 000 filas");
    let mut oversized = payload("raise AssertionError('Bytes fuera de rango')");
    oversized["dataset"]["rows"][0][0] = Value::String("a".repeat((50 << 20) + 1));
    error(post(oversized), 400, "50 MiB");
    let mut bad_size = payload("raise AssertionError('Imagen fuera de rango')");
    bad_size["width"] = json!(4097);
    error(post(bad_size), 400, "4096 píxeles");

    let (status, rendered) = post(payload(
        "import os, sys\nimport matplotlib.pyplot as plt\n\
         assert os.environ['MPLBACKEND'] == 'Agg'\n\
         assert 'BINAM_VISUAL_TEST_SECRET' not in os.environ\n\
         assert list(dataset.columns) == ['x', 'y'] and len(dataset) == 2\n\
         assert str(os.path.abspath('.')) == os.environ['TEMP']\n\
         print('renderizado')\nprint('x' * 20000, file=sys.stderr)\n\
         plt.plot(dataset['x'], dataset['y'])\nplt.show()",
    ));
    assert_eq!(status, 200, "{rendered}");
    assert_eq!(rendered["ok"], true);
    assert_eq!(rendered["stdout"].as_str().unwrap().trim(), "renderizado");
    assert_eq!(rendered["truncated"], true);
    assert!(rendered["stderr"].as_str().unwrap().len() < 17_000);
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
        post(payload("import matplotlib.pyplot as plt\nplt.plot([1, 2])")),
        422,
        "El script no ha producido ninguna imagen: llama a plt.show()",
    );
    let exception = error(
        post(payload("raise ValueError('fallo visual')")),
        422,
        "fallo visual",
    );
    assert!(exception["stderr"].as_str().unwrap().contains("Traceback"));

    assert_eq!(settings(json!({"timeout_seconds": 5})).0, 200);
    let started = Instant::now();
    let timeout = error(
        post(payload(
            "import time\nprint('inicio', flush=True)\ntime.sleep(30)",
        )),
        408,
        "superó el tiempo límite",
    );
    assert!(started.elapsed() < Duration::from_secs(25));
    assert_eq!(timeout["stdout"].as_str().unwrap().trim(), "inicio");
    server.stop();
}
