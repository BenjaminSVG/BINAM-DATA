//! Informe de errores (docs/PLAN-ERRORES.md, «Seguridad»): una prueba por punto. Binario propio: la carpeta de datos y el
//! interruptor del navegador son variables de proceso.

use binam::errores as e;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Mutex, MutexGuard, Once};

fn preparar() -> (MutexGuard<'static, ()>, std::path::PathBuf) {
    static TURNO: Mutex<()> = Mutex::new(());
    static UNA: Once = Once::new();
    let turno = TURNO.lock().unwrap_or_else(|x| x.into_inner());
    let dir = std::env::temp_dir().join(format!("binam-errores-{}", std::process::id()));
    UNA.call_once(|| {
        std::env::set_var("BINAM_DATA_DIR", &dir);
        std::env::set_var("BINAM_NO_BROWSER", "1");
    });
    std::fs::create_dir_all(&dir).unwrap();
    e::borrar();
    (turno, dir)
}

fn decodificar(s: &str) -> String {
    let b = s.as_bytes();
    let (mut i, mut v) = (0, Vec::new());
    while i < b.len() {
        if b[i] == b'%' {
            v.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            v.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(v).unwrap()
}

#[test]
fn destino_fijo() {
    let _g = preparar();
    for descripcion in ["", "https://evil.example/?a=1&labels=x", "&assignees=@admin#"] {
        let (_, url) = e::componer(descripcion, "es");
        let resto = url.strip_prefix("https://github.com/BenjaminSVG/BINAM-DATA/issues/new?").unwrap();
        let claves: Vec<&str> = resto.split('&').map(|p| p.split_once('=').unwrap().0).collect();
        assert_eq!(claves, ["title"], "{descripcion}: el enlace no lleva el informe");
        assert!(!resto.contains('#'));
    }
    let base = format!("{}?title=a", e::DESTINO);
    for malo in [
        "file:///C:/Windows/win.ini", "javascript:alert(1)", "binam://x", "ms-settings:", "http://github.com/BenjaminSVG/BINAM-DATA/issues/new?title=a",
        "https://evil.example/?title=a", "https://github.com/BenjaminSVG/BINAM-DATA/issues/new", "https://github.com/BenjaminSVG/BINAM-DATA/issues/new.evil?title=a",
        "https://github.com/BenjaminSVG/BINAM-DATA/issues/new?title=a\" --flag", "https://github.com/BenjaminSVG/BINAM-DATA/issues/new?title=a\nb",
        "https://github.com/BenjaminSVG/BINAM-DATA/issues/new?title=a&body=secreto",
    ] {
        assert!(e::abrir_con(malo, |_| panic!("no debía abrirse {malo}")).is_err(), "{malo}");
    }
    assert!(e::abrir_con(&base, |_| Ok(())).is_ok());
}

#[test]
fn contenido_codificado_sin_menciones_y_acotado() {
    let _g = preparar();
    let hostil = "@octocat \"x\" 'y' & z=1\r\n```\n<script>alert(1)</script>\n````` fin \u{0} 100%";
    let (texto, url) = e::componer(hostil, "es");
    let (_, consulta) = url.split_once('?').unwrap();
    assert!(consulta.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~%=".contains(&b)), "{consulta}");
    assert_eq!(decodificar(consulta), "title=Error en Binam Data ".to_string() + env!("CARGO_PKG_VERSION"));
    // bloque de código: la valla es más larga que cualquier racha del contenido, así que «@octocat» no avisa a nadie
    let valla = "``````";
    assert!(texto.starts_with(&format!("{valla}text\n")) && texto.ends_with(&format!("\n{valla}")), "{texto}");
    assert_eq!(texto.matches(valla).count(), 2);
    assert!(!texto.contains('\r') && !texto.contains('\0'));
    for largo in ["ñ".repeat(100_000), "`".repeat(100_000), "😀".repeat(100_000)] {
        let (t, u) = e::componer(&largo, "en");
        assert!(u.len() < 200, "{}", u.len());
        assert!(t.chars().count() < 6000);
    }
}

#[test]
fn navegador_sin_interprete() {
    let (_g, _) = preparar();
    let (_, url) = e::componer("a & calc.exe | echo %PATH% ^ \"", "es");
    let mut recibido = String::new();
    e::abrir_con(&url, |u| {
        recibido = u.into();
        Ok(())
    })
    .unwrap();
    assert_eq!(recibido, url, "el enlace se entrega entero, como un solo argumento");
    let fuente = include_str!("../src/errores.rs");
    for prohibido in ["cmd.exe", "\"cmd\"", "powershell", "rundll32", "\"/C\"", "\"-c\""] {
        assert!(!fuente.contains(prohibido), "{prohibido}");
    }
    assert!(fuente.contains("ShellExecuteW"));
}

#[test]
fn no_se_lee_nada_de_github() {
    let fuente = include_str!("../src/errores.rs");
    for prohibido in ["TcpStream", "http_get", "WinHttp", "reqwest", "ureq", "version_red", "pq_m::"] {
        assert!(!fuente.contains(prohibido), "{prohibido}");
    }
    let js = include_str!("../web/errores.js");
    assert!(!js.contains("github.com") && !js.contains("window.open") && !js.contains("location.href"));
}

fn pedir(port: u16, method: &str, path: &str, headers: &[(&str, String)], body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0), body.to_string())
}

#[test]
fn rutas_con_token_mismo_origen_y_sin_rutas_de_archivo() {
    let (_g, dir) = preparar();
    let h = binam::serve("127.0.0.1:0", binam::App::new()).unwrap();
    let p = h.addr.port();
    let token = vec![("X-Binam-Token", h.token.clone())];
    let rutas = [
        ("GET", "/api/errores"), ("POST", "/api/errores/js"), ("POST", "/api/errores/informe"),
        ("POST", "/api/errores/abrir"), ("POST", "/api/errores/borrar"), ("POST", "/api/errores/visto"),
    ];
    for (m, r) in rutas {
        assert_eq!(pedir(p, m, r, &[], "{}").0, 401, "{r} sin token");
        assert_eq!(pedir(p, m, r, &[("X-Binam-Token", "a".repeat(64))], "{}").0, 401, "{r} token falso");
        let ajeno = [token[0].clone(), ("Origin", "http://evil.example".to_string())];
        assert_eq!(pedir(p, m, r, &ajeno, "{}").0, 403, "{r} otro origen");
    }
    let cebo = dir.join("cebo.txt");
    std::fs::write(&cebo, "2026-01-01 00:00Z|0.1.0|1|js-error|app.js:424242\n").unwrap();
    let cuerpo = json!({ "ruta": cebo, "archivo": cebo, "file": cebo, "descripcion": "x" }).to_string();
    let (st, r) = pedir(p, "POST", "/api/errores/informe", &token, &cuerpo);
    assert_eq!(st, 200);
    assert!(!r.contains("424242"), "{r}");
    assert_eq!(pedir(p, "POST", "/api/errores/borrar", &token, &cuerpo).0, 200);
    assert!(cebo.exists());
    assert_eq!(pedir(p, "POST", "/api/errores/informe", &token, &"x".repeat(40_000)).0, 413);
    // abrir no admite nada de la página: ni destino ni texto
    let (st, r) = pedir(p, "POST", "/api/errores/abrir", &token, &json!({ "descripcion": "secreto", "texto": "secreto", "url": "file:///C:/x" }).to_string());
    assert_eq!(st, 200, "{r}");
    assert!(r.contains(e::DESTINO) && !r.contains("file:") && !r.contains("secreto") && !r.contains("body="), "{r}");
    // el tope corta antes de leer el cuerpo, incluso si solo se declara
    let mut s = TcpStream::connect(("127.0.0.1", p)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    write!(s, "POST /api/errores/informe HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nX-Binam-Token: {}\r\nConnection: close\r\nContent-Length: 500000000\r\n\r\n", h.token).unwrap();
    let mut inicio = [0u8; 12];
    s.read_exact(&mut inicio).unwrap();
    assert_eq!(&inicio[9..], b"413");
    drop(s); // el servidor descarta el cuerpo pendiente: con la conexión abierta se quedaría esperándolo
    assert_eq!(pedir(p, "POST", "/api/errores/js", &token, r#"{"tipo":"rust-panic","ubicaciones":[]}"#).0, 400);
    h.stop();
}

#[test]
fn registro_no_fiable_y_acotado() {
    let (_g, dir) = preparar();
    let hostil = [
        "<img src=x onerror=alert(1)>",
        "2026-01-01 00:00Z|0.1.0|1|js-error|<script>:1",
        "2026-01-01 00:00Z|0.1.0|1|js-error|C:/Users/ana/secreto.js:1",
        "2026-01-01 00:00Z|0.1.0|1|js-error|secreto.js:1",
        "2026-01-01 00:00Z|0.1.0|1|js-error|crates/../../x.rs:1",
        "2026-01-01 00:00Z|0.1.0|1|<b>|app.js:1",
        "secreto|0.1.0|1|js-error|app.js:1",
        "2026-01-01 00:00Z|0.1.0|1|js-error|app.js:1|extra",
        "2026-01-01 00:00Z|0.1.0|1|js-error|app.js:7",
    ]
    .join("\n");
    std::fs::write(dir.join("errores.log"), hostil).unwrap();
    assert_eq!(e::cuantas(), 1);
    let (texto, _) = e::componer("", "es");
    for no in ["<", "secreto", "ana", "extra"] {
        assert!(!texto.contains(no), "{no}: {texto}");
    }
    assert!(texto.contains("app.js:7"));
    for i in 0..2000 {
        e::registrar("js-error", &[format!("app.js:{i}"), "crates/binam/src/lib.rs:1".into()]);
    }
    let tam = std::fs::metadata(dir.join("errores.log")).unwrap().len();
    assert!(tam <= 64 << 10, "{tam}");
    let (texto, url) = e::componer("", "es");
    assert!(url.len() < 200 && texto.contains("app.js:1999"));
    e::borrar();
    assert!(!dir.join("errores.log").exists());
}

#[test]
fn datos_hostiles_no_llegan_al_informe() {
    let (_g, dir) = preparar();
    e::instalar_hook();
    let secreto = "Password=hunter2 Ventas_Secretas C:\\Users\\ana\\nominas.xlsx =SUM(Sueldos[Importe])";
    let _ = std::panic::catch_unwind(|| panic!("{secreto}"));
    e::registrar("js-error", &[secreto.to_string(), format!("{secreto}:1"), "app.js:3".into()]);
    let registro = std::fs::read_to_string(dir.join("errores.log")).unwrap();
    let (texto, url) = e::componer("", "es");
    for no in ["hunter2", "Ventas_Secretas", "nominas", "Sueldos", "ana", "Users", "errores-"] {
        assert!(!registro.contains(no) && !texto.contains(no) && !url.contains(no), "{no}: {registro}{texto}");
    }
    assert!(registro.contains("rust-panic") && registro.contains("crates/binam/tests/errores.rs:"), "{registro}");
}

#[test]
fn cierre_inesperado_se_ofrece_una_vez() {
    let (_g, dir) = preparar();
    let _ = std::fs::remove_file(dir.join("sesion.abierta"));
    e::iniciar_sesion();
    assert!(!e::cierre_pendiente());
    e::cerrar_sesion();
    e::iniciar_sesion();
    assert!(!e::cierre_pendiente(), "un cierre ordenado no cuenta");
    e::iniciar_sesion();
    assert!(e::cierre_pendiente());
    assert_eq!(e::cuantas(), 1);
    e::marcar_visto();
    assert!(!e::cierre_pendiente());
    e::cerrar_sesion();
}

#[test]
fn todo_script_de_la_pagina_puede_anotarse() {
    let (_g, _) = preparar();
    let html = include_str!("../web/index.html");
    let scripts: Vec<&str> = html.split("<script src=\"/").skip(1).map(|s| s.split('"').next().unwrap()).collect();
    for s in &scripts {
        e::registrar("js-error", &[format!("{s}:1")]);
        assert!(e::componer("", "es").0.contains(&format!("{s}:1")), "{s} falta en SCRIPTS");
        e::borrar();
    }
    assert!(scripts.len() > 20);
}
