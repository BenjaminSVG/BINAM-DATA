//! F5 (docs/PLAN-PARIDAD.md): token de sesion local, confianza al abrir proyectos con rutas externas (decision 3),
//! puertos de Web.Contents, carpetas de escritura elegidas por el usuario y exportacion Parquet.
//! Binario de pruebas propio: el interruptor de archivos, los puertos y las concesiones de escritura son globales del proceso.
//! Los tests que necesitan `binam-data-convert` imprimen SKIP sin `BINAM_CONVERT` (como convert_load.rs).

use binam::{trust, App};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Las pruebas que tocan estado global (concesiones de escritura, puertos de Web.Contents) no se solapan.
static GLOBAL: Mutex<()> = Mutex::new(());

fn raw(port: u16, method: &str, path: &str, headers: &[(&str, String)], body: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nHost: 127.0.0.1:{port}\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, head.to_string(), body.to_string())
}

fn call(a: &mut App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = a.handle(method, url, body.to_string().as_bytes());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("binam_sec2_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // en GitHub TEMP llega en formato corto (RUNNER~1) y el programa lista rutas largas
    let larga = std::fs::canonicalize(&d).unwrap();
    PathBuf::from(larga.to_string_lossy().trim_start_matches(r"\\?\"))
}

// ---------------------------------------------------------------- 2. token de sesion

#[test]
fn las_rutas_de_versiones_rechazan_sitios_ajenos_y_peticiones_sin_token() {
    let h = binam::serve("127.0.0.1:0", App::new()).unwrap();
    let (port, tok) = (h.addr.port(), h.token.clone());
    let id = r#"{"id":"0123456789abcdef0123456789abcdef"}"#;
    for (metodo, accion, cuerpo) in [
        ("GET", "estado", ""), ("POST", "permiso", r#"{"check":true}"#), ("POST", "buscar", "{}"),
        ("POST", "modo", r#"{"modo":"automaticas"}"#), ("POST", "omitir", r#"{"version":"0.1.1"}"#),
        ("POST", "descargar", "{}"), ("POST", "instalar", "{}"), ("POST", "recuperar", id), ("POST", "descartar", id),
    ] {
        let ruta = format!("/api/version/{accion}");
        assert_eq!(raw(port, metodo, &ruta, &[], cuerpo).0, 401, "{ruta} sin token");
        for ajeno in [("Origin", "https://example.invalid".to_string()), ("Sec-Fetch-Site", "cross-site".to_string())] {
            let cabeceras = [("X-Binam-Token", tok.clone()), ajeno];
            assert_eq!(raw(port, metodo, &ruta, &cabeceras, cuerpo).0, 403, "{ruta} desde otro sitio");
        }
    }
    let malo = r#"{"id":"../../Documents"}"#;
    for accion in ["recuperar", "descartar"] {
        let ruta = format!("/api/version/{accion}");
        assert_eq!(raw(port, "POST", &ruta, &[("X-Binam-Token", tok.clone())], malo).0, 400, "{ruta} con ruta relativa");
    }
}

#[test]
fn api_needs_the_session_token() {
    let mut a = App::new();
    a.load_sample();
    let h = binam::serve("127.0.0.1:0", a).unwrap();
    let (port, tok) = (h.addr.port(), h.token.clone());
    assert!(tok.len() >= 32 && tok.bytes().all(|b| b.is_ascii_alphanumeric()), "token aleatorio largo: {tok}");
    // sin token, con token equivocado (mismo largo, mas corto, vacio): 401 y ningun dato
    for bad in [String::new(), "x".repeat(tok.len()), tok[..tok.len() - 1].to_string(), format!("{tok}a")] {
        for (m, p, b) in [("GET", "/api/model", ""), ("GET", "/api/project", ""), ("POST", "/api/import_pbip", r#"{"path":"C:/x"}"#), ("POST", "/api/export_pbip", r#"{"dir":"C:/x"}"#), ("DELETE", "/api/table?name=Ventas", "")] {
            let hs: Vec<(&str, String)> = if bad.is_empty() { vec![] } else { vec![("X-Binam-Token", bad.clone())] };
            let (st, _, body) = raw(port, m, p, &hs, b);
            assert_eq!(st, 401, "{m} {p} con token {bad:?}: {body}");
            assert!(!body.contains("Ventas") && !body.contains("tables"), "{body}");
        }
    }
    // cookie equivocada tampoco vale; la de otro puerto tampoco
    let (st, _, _) = raw(port, "GET", "/api/model", &[("Cookie", format!("binam_session_{port}=nope"))], "");
    assert_eq!(st, 401);
    let (st, _, _) = raw(port, "GET", "/api/model", &[("Cookie", format!("binam_session_{}={tok}", port.wrapping_add(1)))], "");
    assert_eq!(st, 401);
    // con el token en cabecera o en la cookie de este puerto
    assert_eq!(raw(port, "GET", "/api/model", &[("X-Binam-Token", tok.clone())], "").0, 200);
    assert_eq!(raw(port, "GET", "/api/model", &[("Cookie", format!("a=b; binam_session_{port}={tok}"))], "").0, 200);
    // la pagina y los estaticos no llevan datos: se sirven sin token, y no contienen el token
    let (st, _, html) = raw(port, "GET", "/", &[], "");
    assert_eq!(st, 200);
    assert!(!html.contains(&tok));
    assert_eq!(raw(port, "GET", "/app.js", &[], "").0, 200);
    // GET / no entrega el token: sin `?t=` correcto no hay cookie
    for q in ["/?t=nope", "/?t=", "/?x=1"] {
        let (st, head, _) = raw(port, "GET", q, &[], "");
        assert_eq!(st, 200, "{q}");
        assert!(!head.to_lowercase().contains("set-cookie"), "{q}: {head}");
    }
    // el lanzador abre /?t=<token>: cookie HttpOnly + SameSite=Strict y redireccion a una URL sin token
    let (st, head, _) = raw(port, "GET", &format!("/?t={tok}"), &[], "");
    assert_eq!(st, 302, "{head}");
    let l = head.to_lowercase();
    assert!(l.contains(&format!("set-cookie: binam_session_{port}={}", tok.to_lowercase())) && l.contains("httponly") && l.contains("samesite=strict") && l.contains("location: /"), "{head}");
    // una pagina ajena no la usa: Host/Origin/Sec-Fetch-Site se comprueban antes que el token
    let (st, _, _) = raw(port, "GET", "/api/model", &[("X-Binam-Token", tok.clone()), ("Origin", "http://evil.example".into())], "");
    assert_eq!(st, 403);
    h.stop();
    // otro arranque, otro token
    let h2 = binam::serve("127.0.0.1:0", App::new()).unwrap();
    assert_ne!(h2.token, tok);
    h2.stop();
}

// ---------------------------------------------------------------- 1. rutas externas (analisis)

fn q(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items.iter().map(|(n, m)| (n.to_string(), m.to_string())).collect()
}

#[test]
fn external_paths_are_found_without_running_anything() {
    let root = tmp("root");
    let rs = root.to_string_lossy().replace('\\', "/");
    let inside = format!("let S = Csv.Document(File.Contents(\"{rs}/data/ventas.csv\")) in S");
    let inside_win = format!("let S = File.Contents(\"{}\\data\\x.csv\") in S", root.to_string_lossy());
    assert!(trust::external_paths(&q(&[("A", &inside), ("B", &inside_win)]), &root).is_empty(), "rutas dentro de la carpeta: sin aviso");
    assert!(trust::external_paths(&q(&[("C", "let S = #table({\"a\"}, {{1}}) in S")]), &root).is_empty());

    let other = if cfg!(windows) { "C:/Windows/win.ini" } else { "/etc/hosts" };
    let cases: Vec<(String, &str)> = vec![
        (format!("let S = File.Contents(\"{other}\") in S"), "File.Contents"),
        (format!("Folder.Files(\"{other}\")"), "Folder.Files"),
        (format!("Folder.Contents(\"{other}\")"), "Folder.Contents"),
        (format!("Sqlite.Database(\"{other}\")"), "Sqlite.Database"),
        (format!("let p = \"{other}\", S = Csv.Document(File.Contents(p)) in S"), "File.Contents"),
        (format!("Csv.Document(File.Contents(\"{rs}/../fuera.csv\"))"), "File.Contents"), // `..` sale de la carpeta
        ("File.Contents(\"\\\\\\\\servidor\\\\share\\\\a.csv\")".to_string(), "File.Contents"), // UNC
        (format!("/* File.Contents(\"nada\") */ File.Contents(\"{other}\") // otro"), "File.Contents"),
    ];
    for (m, f) in &cases {
        let r = trust::external_paths(&q(&[("X", m)]), &root);
        assert_eq!(r.len(), 1, "{m}: {r:?}");
        assert_eq!(r[0]["function"], *f, "{m}");
        assert_eq!(r[0]["query"], "X");
    }
    // un parametro constante se resuelve; uno de la carpeta del proyecto no avisa
    let params = q(&[("Base", &format!("\"{rs}/data\" meta [IsParameterQuery=true]")), ("Q", "File.Contents(Base & \"/ventas.csv\")")]);
    assert!(trust::external_paths(&params, &root).is_empty());
    let params = q(&[("Base", &format!("\"{other}\" meta [IsParameterQuery=true]")), ("Q", "File.Contents(Base)")]);
    assert_eq!(trust::external_paths(&params, &root).len(), 1);
    // una ruta que depende de la ejecucion se trata como externa (no se puede demostrar lo contrario)
    let dynamic = trust::external_paths(&q(&[("D", "let n = Text.From(1) in File.Contents(Text.Combine({\"C:\\\", n}))")]), &root);
    assert_eq!(dynamic.len(), 1);
    assert_eq!(dynamic[0]["dynamic"], true);
    assert!(dynamic[0]["path"].as_str().unwrap().starts_with("(ruta calculada)"));
    // la lista que se confirma es plana, unica y ordenada
    let two = q(&[("X", &format!("File.Contents(\"{other}\")")), ("Y", &format!("File.Contents(\"{other}\")"))]);
    assert_eq!(trust::flat(&trust::external_paths(&two, &root)).len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn project_root_of_pbip_and_tmdl() {
    let d = tmp("pr");
    let sm = d.join("M.SemanticModel").join("definition");
    std::fs::create_dir_all(&sm).unwrap();
    std::fs::write(d.join("M.pbip"), "{}").unwrap();
    assert_eq!(trust::project_root(&d.join("M.pbip")), d);
    assert_eq!(trust::project_root(&sm), d);
    assert_eq!(trust::project_root(&d.join("M.SemanticModel")), d);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------- 1. rutas externas (apertura de un .pbip real)

fn exe() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("BINAM_CONVERT")?);
    p.is_file().then_some(p)
}

/// Copia `tests/data/pbip_mini` con las consultas apuntando a `data` (el CSV queda alli, no en el proyecto).
fn mini_with_data_in(proj: &Path, data: &Path) -> PathBuf {
    fn copy(from: &Path, to: &Path, data: &str, skip_csv: bool) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let (p, t) = (e.path(), to.join(e.file_name()));
            if p.is_dir() {
                copy(&p, &t, data, skip_csv);
            } else if p.extension().is_some_and(|x| x == "csv") {
                let target = Path::new(data).join(e.file_name());
                if skip_csv {
                    std::fs::create_dir_all(data).unwrap();
                    std::fs::write(target, std::fs::read(&p).unwrap()).unwrap();
                }
            } else {
                match String::from_utf8(std::fs::read(&p).unwrap()) {
                    Ok(txt) => std::fs::write(&t, txt.replace("__DATA__", data)).unwrap(),
                    Err(_) => std::fs::write(&t, std::fs::read(&p).unwrap()).unwrap(),
                }
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/pbip_mini");
    copy(&src, proj, &data.to_string_lossy().replace('\\', "/"), true);
    proj.join("Mini.pbip")
}

#[test]
fn pbip_with_external_paths_loads_nothing_until_confirmed() {
    let Some(e) = exe() else {
        eprintln!("SKIP: define BINAM_CONVERT con la ruta de binam-data-convert(.exe) para ejecutar esta prueba");
        return;
    };
    let _g = GLOBAL.lock().unwrap_or_else(|x| x.into_inner());
    std::env::set_var("BINAM_CONVERT", &e);
    pq_m::allow_files(true);
    let (proj, data) = (tmp("proj"), tmp("ext_data"));
    let pbip = mini_with_data_in(&proj.join("p"), &data);
    let mut app = App::new();
    app.local = true;
    app.load_sample();
    let before = call(&mut app, "GET", "/api/project", Value::Null).1;

    // 1) sin confirmar: pendiente, con la lista, sin abrir ni cargar nada (el proyecto de antes sigue intacto)
    let (st, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["status"], "pending_confirmation", "{r}");
    assert_eq!(r["ok"], false);
    let listed: Vec<String> = r["external_paths"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_lowercase().replace('\\', "/")).collect();
    assert!(!listed.is_empty() && listed.iter().all(|p| p.contains(&data.to_string_lossy().to_lowercase().replace('\\', "/"))), "{listed:?}");
    assert_eq!(call(&mut app, "GET", "/api/project", Value::Null).1, before, "no se abrio nada");
    assert!(app.load.is_empty());

    // 2) confirmar otra lista (o vacia) no basta
    for bad in [json!([]), json!(["C:/otra/cosa.csv"])] {
        let (_, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy(), "confirm_paths": bad }));
        assert_eq!(r["status"], "pending_confirmation", "{r}");
    }
    assert_eq!(call(&mut app, "GET", "/api/project", Value::Null).1, before);
    // un `confirm: true` suelto tampoco
    let (_, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy(), "confirm": true }));
    assert_eq!(r["status"], "pending_confirmation", "{r}");

    // 3) con la lista exacta: se abre y se cargan los datos
    let (st, r) = call(&mut app, "POST", "/api/import_pbip", json!({ "path": pbip.to_string_lossy(), "confirm_paths": r["external_paths"].clone() }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["load"]["Sales"], json!({ "status": "ok", "rows": 3 }), "{r}");

    // 4) datos dentro de la carpeta del proyecto: sin aviso (comportamiento de siempre)
    let inner = tmp("inner");
    let ipbip = mini_with_data_in(&inner.join("p"), &inner.join("p"));
    let mut app2 = App::new();
    app2.local = true;
    let (st, r) = call(&mut app2, "POST", "/api/import_pbip", json!({ "path": ipbip.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["load"]["Sales"]["rows"], 3);
    for d in [proj, data, inner] {
        let _ = std::fs::remove_dir_all(d);
    }
}

// ---------------------------------------------------------------- 3. Web.Contents y carpetas elegidas

fn local_server() -> (u16, std::thread::JoinHandle<()>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let t = std::thread::spawn(move || {
        for _ in 0..4 {
            if let Ok((mut s, _)) = l.accept() {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            } else {
                break;
            }
        }
    });
    (port, t)
}

fn web_text(app: &mut App, port: u16) -> (u16, String) {
    let (st, r) = call(app, "POST", "/api/m/run", json!({ "m": format!("Text.FromBinary(Web.Contents(\"http://127.0.0.1:{port}/\"))") }));
    (st, r.to_string())
}

#[test]
fn web_contents_ports_are_limited() {
    let _g = GLOBAL.lock().unwrap_or_else(|x| x.into_inner());
    pq_m::allow_files(true);
    let mut app = App::new();
    app.local = true;
    let (a, _ta) = local_server();
    let (b, _tb) = local_server();
    // por omision cualquier puerto loopback (el servicio local propio del usuario)
    pq_m::set_web_ports(None);
    let (st, r) = web_text(&mut app, a);
    assert!(st == 200 && r.contains("ok"), "{st} {r}");
    // lista explicita: solo esos puertos
    pq_m::set_web_ports(Some(vec![a]));
    assert!(web_text(&mut app, a).1.contains("ok"));
    let (st, r) = web_text(&mut app, b);
    assert_eq!(st, 400, "{r}");
    assert!(r.contains("not allowed"), "{r}");
    // el puerto de la propia aplicacion no se alcanza nunca (ni con lista): hilo unico, se bloquearia a si misma
    let h = binam::serve("127.0.0.1:0", App::new()).unwrap();
    let own = h.addr.port();
    pq_m::set_web_ports(Some(vec![own]));
    let (st, r) = web_text(&mut app, own);
    assert_eq!(st, 400, "{r}");
    assert!(r.contains("not allowed"), "{r}");
    pq_m::set_web_ports(None);
    let (st, r) = web_text(&mut app, own);
    assert_eq!(st, 400, "{r}");
    assert!(r.contains("not allowed"), "{r}");
    h.stop();
}

#[test]
fn exports_write_only_under_folders_the_user_picked() {
    let _g = GLOBAL.lock().unwrap_or_else(|x| x.into_inner());
    let mut app = App::new();
    app.local = true;
    app.load_sample();
    let (picked, other) = (tmp("picked"), tmp("other"));
    // CLI/navegador/pruebas: no se exigen concesiones (la ruta escrita es la eleccion del usuario)
    trust::require_write_grants(false);
    let free = picked.join("libre.pbix");
    let (st, r) = call(&mut app, "POST", "/api/export_pbix", json!({ "path": free.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    std::fs::remove_file(&free).unwrap();

    // escritorio: solo bajo lo elegido en el cuadro nativo
    trust::require_write_grants(true);
    let target = picked.join("a.pbix");
    let (st, r) = call(&mut app, "POST", "/api/export_pbix", json!({ "path": target.to_string_lossy() }));
    assert_eq!(st, 403, "{r}");
    assert!(!target.exists());
    for (u, b) in [("/api/export_pbip", json!({ "dir": picked.to_string_lossy() })), ("/api/export_pbit", json!({ "path": picked.join("a.pbit").to_string_lossy() })), ("/api/export_model", json!({ "kind": "tmdl", "dir": picked.to_string_lossy() }))] {
        let (st, _) = call(&mut app, "POST", u, b);
        assert!(st == 403 || st == 501, "{u} sin concesion: {st}"); // 501: sin convertidor, la comprobacion llega antes en pbip/pbit
    }
    // el usuario elige `picked/a.pbix` en Guardar como: se concede su carpeta
    trust::grant_write(&target, false);
    let (st, r) = call(&mut app, "POST", "/api/export_pbix", json!({ "path": target.to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    assert!(target.exists());
    // ni otra carpeta, ni una ruta relativa, ni salir con `..`
    let escape = format!("{}/../{}/b.pbix", picked.to_string_lossy(), other.file_name().unwrap().to_string_lossy());
    for bad in [other.join("b.pbix").to_string_lossy().into_owned(), "b.pbix".to_string(), escape] {
        let (st, r) = call(&mut app, "POST", "/api/export_pbix", json!({ "path": bad }));
        assert_eq!(st, 403, "{bad}: {r}");
    }
    assert!(!other.join("b.pbix").exists());
    // carpeta elegida con «Buscar carpeta»
    trust::grant_write(&other, true);
    let (st, r) = call(&mut app, "POST", "/api/export_pbix", json!({ "path": other.join("c.pbix").to_string_lossy() }));
    assert_eq!(st, 200, "{r}");
    trust::require_write_grants(false);
    for d in [picked, other] {
        let _ = std::fs::remove_dir_all(d);
    }
}

// ---------------------------------------------------------------- segunda pasada de confianza (trust.rs)

/// Evaluación indirecta, función como valor, `#shared`: el análisis no ve qué ruta alcanza -> todo dinámico.
#[test]
fn indirect_constructors_and_dynamic_names_are_flagged() {
    let root = tmp("ind");
    let cases: Vec<&str> = vec![
        "Expression.Evaluate(\"File.Contents(\"\"C:/secreto.txt\"\")\")",
        "Function.Invoke(File.Contents, {\"C:/secreto.txt\"})",
        "List.Transform({\"C:/secreto.txt\"}, File.Contents)",
        "let f = File.Contents in f(\"C:/secreto.txt\")",
        "let g = Sqlite.Database in g(\"C:/secreto.db\")",
        "#shared Q = 1",
    ];
    for m in cases {
        let r = trust::external_paths(&q(&[("X", m)]), &root);
        assert!(!r.is_empty(), "{m}: no se marco nada");
        assert!(r.iter().all(|e| e["dynamic"] == true), "{m}: {r:?}");
    }
    // lo normal sigue igual: llamada directa con ruta dentro de la carpeta no avisa
    let rs = root.to_string_lossy().replace('\\', "/");
    let ok = format!("let S = Csv.Document(File.Contents(\"{rs}/data/x.csv\")) in S");
    assert!(trust::external_paths(&q(&[("X", &ok)]), &root).is_empty(), "{ok}");
    let _ = std::fs::remove_dir_all(&root);
}

/// `#(xxxx)` se decodifica como en el motor (parser.rs): `#(002E)` = `.`; un escape inválido queda literal y dinámico.
#[test]
fn hash_escapes_are_decoded_like_the_engine() {
    let root = tmp("esc");
    let rs = root.to_string_lossy().replace('\\', "/");
    // root/../fuera.txt escrito como #(002E)#(002E): antes se trataba como ruta interna literal
    let trav = format!("File.Contents(\"{rs}/#(002E)#(002E)/fuera.txt\")");
    let r = trust::external_paths(&q(&[("X", &trav)]), &root);
    assert_eq!(r.len(), 1, "{trav}: {r:?}");
    assert_eq!(r[0]["dynamic"], false);
    let shown = r[0]["path"].as_str().unwrap().replace('\\', "/");
    assert!(shown.ends_with("/fuera.txt") && !shown.contains("#("), "la ruta mostrada debe ir decodificada: {shown}");
    // escapes que no salen de la carpeta: sin aviso
    let inside = format!("File.Contents(\"{rs}/#(0064)ata/x.csv\")"); // #(0064) = 'd'
    assert!(trust::external_paths(&q(&[("X", &inside)]), &root).is_empty(), "{inside}");
    // identificador citado: #"File#(002E)Contents" es File.Contents para el motor
    let other = if cfg!(windows) { "C:/Windows/win.ini" } else { "/etc/hosts" };
    let quoted_id = format!("#\"File#(002E)Contents\"(\"{other}\")");
    let r = trust::external_paths(&q(&[("X", &quoted_id)]), &root);
    assert_eq!(r.len(), 1, "{quoted_id}: {r:?}");
    assert_eq!(r[0]["function"], "File.Contents");
    // escape inválido: queda literal -> no se puede demostrar -> dinámico
    let bad = format!("File.Contents(\"{rs}/#(ZZZZ)/x.txt\")");
    let r = trust::external_paths(&q(&[("X", &bad)]), &root);
    assert_eq!(r.len(), 1, "{bad}: {r:?}");
    assert_eq!(r[0]["dynamic"], true);
    let _ = std::fs::remove_dir_all(&root);
}

/// Un `let` no impone ámbito al análisis: parámetros `(p) =>`, `_` de `each` y nombres ligados dos veces no son constantes.
#[test]
fn bindings_respect_function_scope() {
    let root = tmp("scope");
    let rs = root.to_string_lossy().replace('\\', "/");
    // p esta ligado a una ruta interna, pero es parametro de f: en ejecucion recibe otra cosa
    let m = format!("let p = \"{rs}/data/x.csv\", f = (p) => File.Contents(p), r = f(\"C:/secreto.txt\") in r");
    let r = trust::external_paths(&q(&[("X", &m)]), &root);
    assert_eq!(r.len(), 1, "{m}: {r:?}");
    assert_eq!(r[0]["dynamic"], true, "{r:?}");
    // el mismo nombre ligado dos veces: no se sabe cual vale
    let twice = format!("let p = \"{rs}/a.csv\", p = \"{rs}/b.csv\" in File.Contents(p)");
    let r = trust::external_paths(&q(&[("X", &twice)]), &root);
    assert!(r.iter().any(|e| e["dynamic"] == true), "{twice}: {r:?}");
    // `_` es el parámetro de `each`
    let each = format!("let _ = \"{rs}/data/x.csv\" in List.Transform({{1}}, each File.Contents(_))");
    let r = trust::external_paths(&q(&[("X", &each)]), &root);
    assert!(r.iter().any(|e| e["dynamic"] == true), "{each}: {r:?}");
    // una constante legitima sigue resolviendo
    let ok = format!("let p = \"{rs}/data/x.csv\" in File.Contents(p)");
    assert!(trust::external_paths(&q(&[("X", &ok)]), &root).is_empty(), "{ok}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Documentos .binam por /api/project, Web.Contents/OData.Feed (loopback) y ODBC por DSN piden la misma confirmacion.
#[test]
fn project_documents_and_remote_local_sources_ask_confirmation() {
    let mut app = App::new();
    app.load_sample();
    let other = if cfg!(windows) { "C:/Windows/win.ini" } else { "/etc/hosts" };
    let mut pj = call(&mut app, "GET", "/api/project", Value::Null).1;
    pj["name"] = json!("Docs externas");
    pj["queries"] = json!([{ "name": "Q", "m": format!("File.Contents(\"{other}\")") }]);
    let before = call(&mut app, "GET", "/api/project", Value::Null).1;
    // pendiente: no abre ni carga nada
    let (st, r) = call(&mut app, "POST", "/api/project", pj.clone());
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["status"], "pending_confirmation", "{r}");
    assert_eq!(call(&mut app, "GET", "/api/project", Value::Null).1, before, "no se abrio nada");
    // confirmar otra lista no basta; la exacta abre
    let mut bad = pj.clone();
    bad["confirm_paths"] = json!([]);
    let (_, r) = call(&mut app, "POST", "/api/project", bad);
    assert_eq!(r["status"], "pending_confirmation", "{r}");
    let mut good = pj.clone();
    good["confirm_paths"] = r["external_paths"].clone();
    let (_, r) = call(&mut app, "POST", "/api/project", good);
    assert_ne!(r["status"], "pending_confirmation", "{r}");
    assert_eq!(call(&mut app, "GET", "/api/project", Value::Null).1["name"], json!("Docs externas"));

    // fuentes que no son rutas de archivo tambien piden confirmacion
    let root = tmp("net");
    for (m, f) in [
        ("Web.Contents(\"http://127.0.0.1:9/x\")", "Web.Contents"),
        ("Web.Headers(\"http://localhost:9/h\")", "Web.Headers"),
        ("OData.Feed(\"http://localhost:9/feed\")", "OData.Feed"),
        ("Odbc.DataSource(\"DSN=Origen;Server=equipo\")", "Odbc.DataSource"),
        ("Odbc.Query(\"dsn=Origen\", \"select 1\")", "Odbc.Query"),
    ] {
        let r = trust::external_paths(&q(&[("X", m)]), &root);
        assert_eq!(r.len(), 1, "{m}: {r:?}");
        assert_eq!(r[0]["function"], f, "{m}");
    }
    // OData remoto (lo gobierna la política de red) y ODBC sin DSN no son rutas a confirmar
    assert!(trust::external_paths(&q(&[("X", "OData.Feed(\"https://example.com/feed\")")]), &root).is_empty());
    assert!(trust::external_paths(&q(&[("X", "Odbc.DataSource(\"driver={SQL Server};server=db\")")]), &root).is_empty());
    // ODBC con el origen calculado en ejecucion si pide confirmacion
    let dyn_odbc = trust::external_paths(&q(&[("X", "let c = Text.From(1) in Odbc.DataSource(c)")]), &root);
    assert!(dyn_odbc.iter().any(|e| e["dynamic"] == true), "{dyn_odbc:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Junctions y `..` no pueden esconder una ruta externa (las comparaciones canonicalizan el ancestro existente).
#[test]
#[cfg(windows)]
fn junctions_do_not_hide_external_paths() {
    let _g = GLOBAL.lock().unwrap_or_else(|x| x.into_inner());
    let (g, out) = (tmp("j_g"), tmp("j_out"));
    std::fs::write(out.join("secreto.txt"), b"x").unwrap();
    let link = g.join("enlace");
    let (ls, os) = (link.to_string_lossy().into_owned(), out.to_string_lossy().into_owned());
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J", ls.as_str(), os.as_str()])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !made {
        eprintln!("SKIP: mklink /J no disponible");
        return;
    }
    // lexicalmente dentro de g, realmente en out
    let m = format!("File.Contents(\"{}/enlace/secreto.txt\")", g.to_string_lossy().replace('\\', "/"));
    let r = trust::external_paths(&q(&[("X", &m)]), &g);
    assert_eq!(r.len(), 1, "{m}: {r:?}");
    // y una concesion de escritura sobre g no alcanza a traves del junction
    trust::require_write_grants(true);
    trust::grant_write(&g, true);
    assert!(!trust::write_allowed(&link.join("secreto.txt").to_string_lossy()), "el junction escapo de la concesion");
    trust::require_write_grants(false);
    for d in [g, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}

// ---------------------------------------------------------------- Parquet: exportar y leer con el lector propio

#[test]
fn export_parquet_round_trips_through_the_own_reader() {
    let _g = GLOBAL.lock().unwrap_or_else(|x| x.into_inner());
    pq_m::allow_files(true);
    let mut app = App::new();
    app.local = true;
    let csv = "Nombre,Cant,Precio,Fecha,Activo\nAna,1,1.5,2024-01-02,true\nLuis,2,2.25,2024-03-04,false\nEva,3,0.5,2024-12-31,true\n";
    let r = app.handle("POST", "/api/import/csv?name=T&culture=en-US", csv.as_bytes());
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let r = app.handle("POST", "/api/export_parquet", json!({ "table": "T" }).to_string().as_bytes());
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.ctype, "application/vnd.apache.parquet");
    assert!(r.body.starts_with(b"PAR1") && r.body.ends_with(b"PAR1"));
    let dir = tmp("pq");
    let f = dir.join("t.parquet");
    std::fs::write(&f, &r.body).unwrap();
    let m = format!("Parquet.Document(File.Contents(\"{}\"))", f.to_string_lossy().replace('\\', "/"));
    let (st, _) = call(&mut app, "POST", "/api/queries", json!({ "name": "P", "m": m, "load": true }));
    assert_eq!(st, 200);
    let cells = |app: &mut App, t: &str| call(app, "GET", &format!("/api/table?name={t}&limit=100"), Value::Null).1;
    let (a, b) = (cells(&mut app, "T"), cells(&mut app, "P"));
    assert_eq!(a["rows"].as_array().unwrap().len(), 3);
    assert_eq!(a["rows"], b["rows"], "las celdas leidas son las exportadas\n{a}\n{b}");
    // una tabla que no existe
    let r = app.handle("POST", "/api/export_parquet", br#"{"table":"No"}"#);
    assert_eq!(r.status, 404);
    let _ = std::fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- credenciales de SQL Server (F6e)

#[cfg(windows)]
#[test]
fn sql_credentials_routes_gate_on_network_and_approval_and_never_return_the_password() {
    let _g = GLOBAL.lock().unwrap_or_else(|x| x.into_inner());
    let mut nonce = [0u8; 8];
    getrandom::getrandom(&mut nonce).unwrap();
    let id: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
    let profile = tmp("cred");
    let (old_appdata, old_off) = (std::env::var_os("APPDATA"), std::env::var_os("BINAM_NO_NETWORK"));
    std::env::set_var("APPDATA", &profile);
    std::env::remove_var("BINAM_NO_NETWORK");
    let mut a = App::new();
    a.load_sample();
    let h = binam::serve("127.0.0.1:0", a).unwrap();
    let (port, tok) = (h.addr.port(), h.token.clone());
    let hs = || vec![("X-Binam-Token", tok.clone())];
    let send = |m: &str, p: &str, b: &Value| raw(port, m, p, &hs(), &b.to_string());
    // the server thread has loaded its settings once it answers
    assert_eq!(send("GET", "/api/model", &Value::Null).0, 200);
    match &old_appdata {
        Some(v) => std::env::set_var("APPDATA", v),
        None => std::env::remove_var("APPDATA"),
    }
    let (origin, password) = (format!("tds://cred-{id}.invalid:1433"), format!("Pw-{id}-secreto"));
    let put = json!({ "server": format!("cred-{id}.invalid,1433"), "user": "sa_test", "password": password });
    let del = json!({ "server": &origin });
    let creds = "/api/network/credentials";
    struct Clean<'a>(&'a dyn Fn(&str, &str, &Value) -> (u16, String, String), Value);
    impl Drop for Clean<'_> {
        fn drop(&mut self) {
            let _ = (self.0)("DELETE", "/api/network/credentials", &self.1);
        }
    }
    // without a token: 401
    assert_eq!(raw(port, "PUT", creds, &[], &put.to_string()).0, 401);
    // network off (the default): every verb is refused and nothing is stored
    for (m, b) in [("PUT", &put), ("DELETE", &del), ("GET", &Value::Null)] {
        let (st, _, body) = send(m, creds, b);
        assert_eq!(st, 403, "{m} con la red apagada: {body}");
        assert!(!body.contains(&password));
    }
    let on = send("POST", "/api/settings/network", &json!({ "allow_network": true, "confirmed": true }));
    assert_eq!(on.0, 200, "{}", on.2);
    let _clean = Clean(&send, del.clone());
    // network on, origin not approved: refused, and it is not stored
    for (m, b) in [("PUT", &put), ("DELETE", &del)] {
        let (st, _, body) = send(m, creds, b);
        assert_eq!(st, 403, "{m} con el origen sin aprobar: {body}");
        assert!(!body.contains(&password));
    }
    let (st, _, body) = send("GET", creds, &Value::Null);
    assert_eq!(st, 200, "{body}");
    assert!(!body.contains(&format!("cred-{id}")), "no se guardo nada: {body}");
    // approve the origin, then save
    let ap = send("POST", "/api/settings/network/origin", &json!({ "origin": &origin, "confirmed": true }));
    assert_eq!(ap.0, 200, "{}", ap.2);
    // invalid server / empty user are 400 and never echo the password
    let (st, _, body) = send("PUT", creds, &json!({ "server": "", "user": "u", "password": password }));
    assert_eq!(st, 400);
    assert!(!body.contains(&password));
    let (st, _, body) = send("PUT", creds, &json!({ "server": &origin, "user": "", "password": password }));
    assert_eq!(st, 400);
    assert!(!body.contains(&password));
    let (st, head, body) = send("PUT", creds, &put);
    assert_eq!(st, 200, "{body}");
    assert!(!body.contains(&password) && !head.contains(&password));
    // listing: origin and user only, never the password
    let (st, head, body) = send("GET", creds, &Value::Null);
    assert_eq!(st, 200, "{body}");
    assert!(!body.contains(&password) && !head.contains(&password), "la lista no devuelve la contrasena: {body}");
    let list: Value = serde_json::from_str(&body).unwrap();
    let mine: Vec<&Value> = list["credentials"].as_array().unwrap().iter().filter(|c| c["origin"] == origin.as_str()).collect();
    assert_eq!(mine.len(), 1, "{body}");
    assert_eq!(mine[0]["user"], "sa_test");
    assert_eq!(mine[0].as_object().unwrap().len(), 2, "solo origen y usuario: {body}");
    assert!(list["approved"].as_array().unwrap().iter().any(|o| o == origin.as_str()));
    // nothing about the secret reaches the settings file in the profile
    for e in std::fs::read_dir(profile.join("Binam Data")).into_iter().flatten().flatten() {
        let t = std::fs::read_to_string(e.path()).unwrap_or_default();
        assert!(!t.contains(&password) && !t.contains("sa_test"), "{:?}", e.path());
    }
    // turning the network off refuses again; on again, the approval is gone (session only)
    assert_eq!(send("POST", "/api/settings/network", &json!({ "allow_network": false })).0, 200);
    assert_eq!(send("GET", creds, &Value::Null).0, 403);
    assert_eq!(send("POST", "/api/settings/network", &json!({ "allow_network": true, "confirmed": true })).0, 200);
    assert_eq!(send("DELETE", creds, &del).0, 403, "la aprobacion no sobrevive al apagado");
    assert_eq!(send("POST", "/api/settings/network/origin", &json!({ "origin": &origin, "confirmed": true })).0, 200);
    let (st, _, body) = send("DELETE", creds, &del);
    assert_eq!(st, 200, "{body}");
    let (_, _, body) = send("GET", creds, &Value::Null);
    let after: Value = serde_json::from_str(&body).unwrap();
    assert!(after["credentials"].as_array().unwrap().iter().all(|c| c["origin"] != origin.as_str()), "borrada: {body}");
    drop(_clean);
    match &old_off {
        Some(v) => std::env::set_var("BINAM_NO_NETWORK", v),
        None => {}
    }
    let _ = std::fs::remove_dir_all(profile);
}

/// El instalador no se ejecuta en las pruebas: se comprueba que la carpeta elevada siga fijada en Archivos de programa.
#[test]
fn all_users_installer_only_writes_to_the_protected_folder() {
    let nsi = include_str!("../../../installer/binam.nsi").replace('\r', "");
    let validate = nsi.split("Function ValidateDirectory").nth(1).unwrap().split("FunctionEnd").next().unwrap();
    let fixed = validate.find(r#"StrCmp $INSTDIR "$PROGRAMFILES64\Binam Data" +2"#).expect("carpeta fija");
    let previous = validate.find("StrCmp $INSTDIR $Previous check_space").expect("actualización");
    assert!(fixed < previous, "la actualización no puede saltarse la comprobación");
    assert!(validate.contains("0x400"), "sin redirecciones");
}
