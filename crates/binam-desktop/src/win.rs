use binam::App;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, Theme, WindowBuilder};
use webview2_com::{take_pwstr, NavigationStartingEventHandler};
use wry::{http::Uri, NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

/// single-instance lock and file-forwarding channel (loopback only)
// distinto del 47831 de OpenBI: ambas aplicaciones pueden estar instaladas a la vez
const LOCK_PORT: u16 = 47832;
const OPEN_PREFIX: &str = "BINAM-OPEN ";
const BRIDGE: &str = include_str!("bridge.js");
const TOKEN_BRIDGE: &str = include_str!("token.js");

fn app_origin(uri: &Uri, port: u16) -> bool {
    uri.scheme_str() == Some("http")
        && uri.authority().is_some_and(|authority| {
            authority.host() == "127.0.0.1" && authority.port_u16() == Some(port)
                && !authority.as_str().contains('@')
        })
}

fn trusted_ipc_source(uri: &Uri, port: u16) -> bool {
    app_origin(uri, port) && matches!(uri.path(), "/" | "/index.html")
}

fn allowed_frame_source(uri: &Uri, port: u16) -> bool {
    app_origin(uri, port)
        && uri.path().strip_prefix("/cv/").and_then(|p| p.strip_suffix("/frame.html"))
            .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// Marcos que pueden navegar: los visuales personalizados y el marco `srcdoc` del visor con el que se
/// calculan las selecciones (web y PowerPoint). `srcdoc` hereda el origen y la CSP de la página.
fn allowed_frame_navigation(uri: &str, port: u16) -> bool {
    uri == "about:srcdoc" || uri.parse::<Uri>().is_ok_and(|uri| allowed_frame_source(&uri, port))
}

enum Ev {
    Js(String),
    Open(PathBuf),
    Print,
    Close,
    Ready,
}

fn dir(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Binam Data")
}

fn interface_theme(preference: &str) -> Option<Theme> {
    match preference {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

fn native_label<'a>(english: bool, es: &'a str, en: &'a str) -> &'a str {
    if english { en } else { es }
}

fn error_box(msg: &str) {
    rfd::MessageDialog::new().set_title("Binam Data").set_description(msg).set_level(rfd::MessageLevel::Error).show();
}

/// Recent files list (metadata only), kept outside the page because each session uses another port.
fn load_recent(file: &Path) -> Value {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(Value::is_array).unwrap_or_else(|| json!([]))
}

fn store_recent(file: &Path, items: &Value) {
    if items.as_array().is_some_and(|a| a.len() <= 20) {
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        let _ = std::fs::write(file, items.to_string());
    }
}

/// Largest project or CSV the window reads (a 50 GB file must not eat the memory).
const MAX_OPEN: u64 = 512 << 20;

/// Files the single-instance channel may ask this window to open: project and data files only (any local process can write to
/// that port, so it must not become "show me any file").
fn power_bi(p: &Path) -> bool {
    p.extension().and_then(|s| s.to_str()).is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "pbix" | "pbit" | "pbip"))
}

#[test]
fn power_bi_arguments() {
    for name in ["a.PBIX", "b.pbit", "c.pbip"] {
        assert!(power_bi(Path::new(name)) && openable(Path::new(name)));
    }
    assert!(!openable(Path::new(r"\\server\a.pbix")));
    assert!(!power_bi(Path::new("a.pbix.json")));
}

fn openable(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    (power_bi(p) || matches!(ext.as_str(), "binam" | "openbi" | "json" | "csv" | "tsv" | "txt")) && !p.to_string_lossy().starts_with("\\\\")
}

fn read_text(p: &Path, english: bool) -> Result<String, String> {
    let text = read_bytes(p, english)?;
    // lo que se entrega a la página es la versión contra la que se comparará al guardar
    remember(p, &text);
    Ok(String::from_utf8_lossy(&text).into_owned())
}

fn read_bytes(p: &Path, english: bool) -> Result<Vec<u8>, String> {
    match std::fs::metadata(p) {
        Ok(m) if m.is_file() && m.len() > MAX_OPEN => return Err(format!("{}: {}", p.display(), native_label(english, "el archivo supera 512 MB", "the file exceeds 512 MB"))),
        Ok(m) if !m.is_file() => return Err(format!("{}: {}", p.display(), native_label(english, "no es un archivo", "not a file"))),
        _ => {}
    }
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

fn user_locale() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, capacity: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    // The API counts UTF-16 units, including the terminating nul.
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 { return None; }
    String::from_utf16(&buf[..n as usize - 1]).ok()
}

/// Opciones propias. Un argumento que no es Unicode válido (un nombre de archivo raro) se ignora en vez de cerrar la app.
fn opciones(args: impl Iterator<Item = std::ffi::OsString>) -> Vec<String> {
    args.filter_map(|a| a.into_string().ok()).filter(|a| a.starts_with("--")).collect()
}

#[test]
fn un_argumento_no_unicode_no_cierra_la_aplicacion() {
    use std::os::windows::ffi::OsStringExt;
    let raro = std::ffi::OsString::from_wide(&[0x43, 0x3a, 0x5c, 0xd800]);
    let args = [raro, "D:/informe.binam".into(), "--recuperar=x".into()];
    assert_eq!(opciones(args.into_iter()), ["--recuperar=x"]);
}

pub fn run() {
    let lang_file = dir("APPDATA").join("ui-lang");
    let lang = match std::fs::read_to_string(&lang_file).unwrap_or_default().as_str() {
        "es" => "es",
        "en" => "en",
        _ => "system",
    };
    let english = match lang {
        "en" => true,
        "es" => false,
        _ => user_locale().is_some_and(|locale| !locale.split('-').next().is_some_and(|lang| lang.eq_ignore_ascii_case("es"))),
    };
    let ui = move |es, en| native_label(english, es, en);
    // El token fijo es para el servidor de pruebas; en la aplicación publicada una variable del entorno no debe elegirlo.
    #[cfg(not(debug_assertions))]
    std::env::remove_var("BINAM_SESSION_TOKEN");
    if let Some(locale) = user_locale() { pq_m::culture::set_host_default(locale); }
    let file = std::env::args_os().skip(1).map(PathBuf::from).find(|p| !p.to_string_lossy().starts_with("--"));
    let args = opciones(std::env::args_os().skip(1));
    let solicitado = args.iter().find_map(|a| a.strip_prefix("--recuperar="));
    let fallo = args.iter().find_map(|a| a.strip_prefix("--actualizacion-fallida=")).and_then(|s| s.parse::<u32>().ok());
    let tomar_puerto = || TcpListener::bind(("127.0.0.1", LOCK_PORT));
    let mut puerto = tomar_puerto();
    if solicitado.is_some() {
        for _ in 0..100 {
            if puerto.is_ok() { break; }
            std::thread::sleep(std::time::Duration::from_millis(100));
            puerto = tomar_puerto();
        }
        if puerto.is_err() { return; }
    }
    // second instance: hand the file to the first one and leave
    let lock = match puerto {
        Ok(l) => l,
        Err(_) => {
            if let Ok(mut s) = TcpStream::connect(("127.0.0.1", LOCK_PORT)) {
                let abs = file.map(|f| std::fs::canonicalize(&f).unwrap_or(f)).unwrap_or_default();
                let _ = writeln!(s, "{OPEN_PREFIX}{}", abs.to_string_lossy().trim_start_matches("\\\\?\\"));
            }
            return;
        }
    };

    binam::errores::instalar_hook();
    binam::errores::iniciar_sesion();
    binam::recuperacion::limpiar_restos_actualizacion();
    let recuperacion = json!({ "id": solicitado.filter(|id| binam::recuperacion::id_valido(id)), "pendientes": binam::recuperacion::existen(), "fallo": fallo });

    if binam::version_nueva::instalacion_actual() == binam::version_nueva::Instalacion::Personal {
        if let Some(carpeta) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
            for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
                let nombre = entrada.file_name();
                let nombre = nombre.to_string_lossy();
                if let Some((original, pid)) = nombre.strip_suffix(".anterior").and_then(|n| n.rsplit_once('.')) {
                    if pid.parse::<u32>().is_ok() && matches!(original, "BinamData.exe" | "WebView2Loader.dll" |
                        "binam-data-convert.exe" | "binam-data-mcp.exe" | "THIRD_PARTY_NOTICES.txt" | "LICENSE.txt" |
                        "BinamData.Project.ico" | "BinamData-ReleaseNotes.txt" | "BinamData-Help.md" | "Uninstall.exe") {
                        if entrada.path().with_file_name(original).is_file() {
                            let _ = std::fs::remove_file(entrada.path());
                        }
                    }
                }
            }
        }
    }

    // Start empty. Loading the example is an explicit action on the start screen.
    pq_m::allow_files(true); // loopback server: File.Contents is safe
    if let Some(p) = &file { approve_save(p); }
    let mut app = App::new();
    let startup = file.as_deref().filter(|p| power_bi(p));
    // protegido: aquí no se puede abrir (no hay contraseña); la ventana la pide
    let protegido = file.as_deref().filter(|_| startup.is_none()).filter(|p| {
        read_bytes(p, english).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|j| binam::proteccion::es_protegido(&j))
    });
    let opened = file.as_deref().filter(|_| startup.is_none() && protegido.is_none()).map(|p| read_text(p, english).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())).and_then(|j| app.open_project_file(&j, p.as_ref())));
    let project = file.as_deref().filter(|_| matches!(opened, Some(Ok(()))));
    match opened {
        Some(Err(e)) => {
            error_box(&format!("{}: {e}", ui("No se pudo abrir el proyecto", "Could not open the project")));
            app.load_sample();
        }
        Some(Ok(())) => {}
        None => {}
    }
    let port = std::env::var("BINAM_DEBUG_PORT").ok().and_then(|p| p.parse::<u16>().ok()).unwrap_or(0);
    let server = match binam::serve_desktop(&format!("127.0.0.1:{port}"), app, archivo_recuperacion) {
        Ok(s) => s,
        Err(e) => return error_box(&e),
    };
    let origin = format!("http://127.0.0.1:{}", server.addr.port());
    let app_port = server.addr.port();
    // session token: injected into the page as a header for this exact origin; no cookie, which other ports of this host would receive
    let start_url = format!("{origin}/");
    let token_script = format!("{}({}, {});", TOKEN_BRIDGE.trim_end(), json!(origin), json!(server.token));
    // export routes write only under folders the user picked in a native dialog
    binam::require_write_grants(true);

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            for c in lock.incoming().flatten() {
                let mut line = String::new();
                let _ = BufReader::new(c.take(4096)).read_line(&mut line);
                if let Some(p) = line.trim().strip_prefix(OPEN_PREFIX) {
                    let _ = proxy.send_event(Ev::Open(PathBuf::from(p)));
                }
            }
        });
    }

    // window state
    let state_file = dir("APPDATA").join("window.json");
    let mut st: Value = std::fs::read_to_string(&state_file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    let num = |k: &str| st[k].as_i64();
    let (w, h) = (num("w").unwrap_or(1440).clamp(800, 10000) as u32, num("h").unwrap_or(900).clamp(500, 10000) as u32);
    let theme_file = dir("APPDATA").join("ui-theme");
    let theme = std::fs::read_to_string(&theme_file).unwrap_or_default();
    let preference = match theme.as_str() {
        "dark" => "dark",
        "light" => "light",
        _ => "system",
    };
    // La ventana nace pequeña, sin bordes y centrada (pantalla de carga); con «ready» toma su tamaño normal.
    let maximized = st["max"].as_bool().unwrap_or(false);
    // only if the saved spot is still on a connected monitor
    let saved = num("x").zip(num("y")).filter(|&(x, y)| {
        event_loop.available_monitors().any(|m| {
            let (p, s) = (m.position(), m.size());
            x + 60 > p.x as i64 && x + 60 < p.x as i64 + s.width as i64 && y >= p.y as i64 && y + 40 < p.y as i64 + s.height as i64
        })
    }).map(|(x, y)| PhysicalPosition::new(x as i32, y as i32));
    let monitor = saved
        .and_then(|p| event_loop.available_monitors().find(|m| {
            let (o, s) = (m.position(), m.size());
            p.x + 60 > o.x && p.x + 60 < o.x + s.width as i32 && p.y >= o.y && p.y < o.y + s.height as i32
        }))
        .or_else(|| event_loop.primary_monitor());
    let centered = |width: u32, height: u32| monitor.as_ref().map(|m| {
        let (p, s) = (m.position(), m.size());
        PhysicalPosition::new(p.x + (s.width as i32 - width as i32).max(0) / 2, p.y + (s.height as i32 - height as i32).max(0) / 2)
    });
    let scale = monitor.as_ref().map_or(1.0, |m| m.scale_factor());
    let splash: PhysicalSize<u32> = LogicalSize::new(460.0, 300.0).to_physical(scale);
    let position = saved.or_else(|| centered(w, h));
    let mut wb = WindowBuilder::new()
        .with_theme(interface_theme(preference))
        .with_visible(false)
        .with_decorations(false)
        .with_title("Binam Data")
        .with_inner_size(splash)
        .with_window_icon(Icon::from_rgba(include_bytes!("../assets/icon64.rgba").to_vec(), 64, 64).ok());
    if let Some(p) = centered(splash.width, splash.height) {
        wb = wb.with_position(p);
    }
    let window = std::sync::Arc::new(wb.build(&event_loop).expect("window"));

    let background = if window.theme() == Theme::Dark {
        (23, 27, 32, 255)
    } else {
        (230, 230, 230, 255)
    };
    let mut ctx = WebContext::new(Some(dir("LOCALAPPDATA").join("webview")));
    let ipc_proxy = proxy.clone();
    let ipc_window = window.clone();
    let privacy_file = dir("APPDATA").join("privacy-accepted");
    let privacy_file2 = privacy_file.clone();
    let recent_file = dir("APPDATA").join("recent.json");
    let recent = load_recent(&recent_file);
    if let Some(path) = project.or(protegido) { allow_project(path); }
    let built = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(&start_url)
        .with_background_color(background)
        .with_initialization_script(format!("if (window === window.top) {{\n{BRIDGE}\n{token_script}\nwindow.__BINAM_NATIVE__.privacy = {}; if (location.origin === {origin_json}) {{ window.__BINAM_NATIVE__.uiTheme = {theme_json}; window.__BINAM_NATIVE__.uiLang = {lang_json}; window.__BINAM_NATIVE__.recuperacion = {recuperacion}; window.__BINAM_NATIVE__.recent = {recent}; window.__BINAM_NATIVE__.project = {project_json}; if (!sessionStorage.getItem('startupConsumed')) {{ window.__BINAM_NATIVE__.startup = {startup_json}; window.__BINAM_NATIVE__.protegido = {protegido_json}; }} }}\n}}", privacy_file.exists(), origin_json = json!(origin), theme_json = json!(preference), lang_json = json!(lang), startup_json = json!(startup), project_json = json!(project), protegido_json = json!(protegido)))
        .with_devtools(cfg!(debug_assertions))
        .with_browser_accelerator_keys(false)
        .with_additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,msEdgeOnRamp --enable-low-end-device-mode --disable-background-networking --disable-sync --no-first-run --force-webrtc-ip-handling-policy=disable_non_proxied_udp")
        .with_navigation_handler(move |u| u == "about:blank" || u.parse::<Uri>().is_ok_and(|uri| app_origin(&uri, app_port)))
        .with_new_window_req_handler(|u, _| {
            // help links (user clicked): default browser; nothing opens inside the app
            if u.starts_with("https://") || u.starts_with("http://") {
                let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &u]).spawn();
            }
            NewWindowResponse::Deny
        })
        .with_ipc_handler(move |req| {
            if !trusted_ipc_source(req.uri(), app_port) {
                return;
            }
            let m: Value = serde_json::from_str(req.body()).unwrap_or_default();
            match m["op"].as_str() {
                Some("uiTheme") => {
                    if let Some(value @ ("light" | "dark" | "system")) = m["value"].as_str() {
                        ipc_window.set_theme(interface_theme(value));
                        let _ = std::fs::create_dir_all(dir("APPDATA"));
                        let _ = std::fs::write(&theme_file, value);
                    }
                }
                Some("ready") => {
                    let _ = ipc_proxy.send_event(Ev::Ready);
                }
                Some("uiLang") => {
                    if let Some(value @ ("es" | "en" | "system")) = m["value"].as_str() {
                        let _ = std::fs::create_dir_all(dir("APPDATA"));
                        let _ = std::fs::write(&lang_file, value);
                    }
                }
                Some("privacy") => {
                    let _ = std::fs::create_dir_all(privacy_file2.parent().unwrap());
                    let _ = std::fs::write(&privacy_file2, "accepted");
                }
                Some("recent") => {
                    if req.body().len() <= 256 * 1024 {
                        store_recent(&recent_file, &m["items"]);
                    }
                }
                Some("closeConfirmed") => {
                    let _ = ipc_proxy.send_event(Ev::Close);
                }
                Some("rutaRecuperada") => {
                    let proxy = ipc_proxy.clone();
                    std::thread::spawn(move || {
                        let id = &m["id"];
                        let coincide = m["copia"].as_str()
                            .and_then(|id| binam::recuperacion::archivo(id).ok().flatten())
                            .is_some_and(|archivo| {
                                let ruta = &archivo.ruta;
                                approve_save(ruta);
                                allow_project(ruta);
                                archivo.huella.is_some_and(|huella| {
                                    let coincide = read_bytes(ruta, false).ok()
                                        .is_some_and(|bytes| binam::actualizar::huella(&bytes) == huella);
                                    remember_hash(ruta, huella);
                                    coincide
                                })
                            });
                        let _ = proxy.send_event(Ev::Js(format!("window.__BINAM_NATIVE__._r({id},{coincide})")));
                    });
                }
                Some("print") => {
                    let _ = ipc_proxy.send_event(Ev::Print);
                }
                Some(op @ ("recordarPbix" | "open" | "save" | "saveCurrent" | "pickfolder" | "recentProject" | "reload")) => {
                    let (proxy, win, id, op) = (ipc_proxy.clone(), ipc_window.clone(), m["id"].clone(), op.to_string());
                    // dialogs block: keep them off the UI thread
                    std::thread::spawn(move || {
                        let r = match op.as_str() { "recordarPbix" => {
                            m["path"].as_str().map(Path::new).filter(|p| APPROVED.lock().unwrap().iter().any(|a| a == p)).and_then(|p| {
                                let bytes = read_bytes(p, false).ok()?;
                                remember(p, &bytes);
                                Some(Value::Null)
                            })
                        }, "recentProject" => m["path"].as_str().and_then(|p| recent_project(Path::new(p))), "open" => native_open(&win, &m, english), "pickfolder" => native_pickfolder(&win, english), "saveCurrent" => save_current(&m, english), "reload" => reload(&m), _ => native_save(&win, &m, english) };
                        if op == "recentProject" && r.is_some() {
                            if let Some(path) = m["path"].as_str() { approve_save(Path::new(path)); }
                        }
                        if matches!(op.as_str(), "open" | "save") {
                            if let Some(path) = r.as_ref().and_then(|v| v["path"].as_str()) { allow_project(Path::new(path)); approve_save(Path::new(path)); }
                        }
                        if matches!(op.as_str(), "save" | "pickfolder") {
                            if let Some(p) = r.as_ref().and_then(|v| v["path"].as_str()) {
                                binam::grant_write(std::path::Path::new(p), op == "pickfolder");
                            }
                        }
                        let _ = proxy.send_event(Ev::Js(format!("window.__BINAM_NATIVE__._r({id},{})", r.unwrap_or(Value::Null))));
                    });
                }
                _ => {}
            }
        })
        .build(&*window);
    let webview = match built {
        Ok(w) => w,
        Err(e) => {
            error_box(&format!("{} https://developer.microsoft.com/microsoft-edge/webview2/\n\n{e}", ui("No se pudo iniciar WebView2 (Microsoft Edge WebView2 Runtime).\nInstálalo desde", "Could not start WebView2 (Microsoft Edge WebView2 Runtime).\nInstall it from")));
            return;
        }
    };

    let mut frame_navigation_token = 0;
    let frame_navigation = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            // WebView2 allocates Uri's string. take_pwstr releases it after copying.
            unsafe {
                let mut uri = Default::default();
                args.SetCancel(true)?;
                args.Uri(&mut uri)?;
                if allowed_frame_navigation(&take_pwstr(uri), app_port) {
                    args.SetCancel(false)?;
                }
            }
        }
        Ok(())
    }));
    // This WebView owns the callback until it closes.
    if let Err(e) = unsafe { webview.webview().add_FrameNavigationStarting(&frame_navigation, &mut frame_navigation_token) } {
        error_box(&format!("{}\n\n{e}", ui("No se pudo proteger la navegación de marcos de WebView2.", "Could not secure WebView2 frame navigation.")));
        return;
    }

    window.set_visible(true);
    // si la página no llegara a avisar, la ventana no se queda pequeña
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(10));
            let _ = proxy.send_event(Ev::Ready);
        });
    }
    let mut expanded = false;
    let mut server = Some(server);
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Ev::Js(js)) => {
                let _ = webview.evaluate_script(&js);
            }
            Event::UserEvent(Ev::Ready) if !expanded => {
                expanded = true;
                window.set_decorations(true);
                window.set_min_inner_size(Some(LogicalSize::new(900, 600)));
                window.set_inner_size(PhysicalSize::new(w, h));
                if let Some(p) = position {
                    window.set_outer_position(p);
                }
                if maximized {
                    window.set_maximized(true);
                }
            }
            Event::UserEvent(Ev::Print) => {
                let _ = webview.print();
            }
            Event::UserEvent(Ev::Open(p)) => {
                window.set_minimized(false);
                window.set_focus();
                if p.as_os_str().is_empty() {
                    return;
                }
                if !openable(&p) {
                    error_box(&format!("{}: {}", p.display(), ui("solo se pueden abrir proyectos .pbix/.pbit/.pbip/.binam/.openbi/.json y datos .csv/.tsv/.txt desde otra instancia", "another instance can only open .pbix/.pbit/.pbip/.binam/.openbi/.json projects and .csv/.tsv/.txt data")));
                    return;
                }
                approve_save(&p);
                if power_bi(&p) {
                    let _ = webview.evaluate_script(&format!("window.importPbip&&importPbip({})", json!(p)));
                    return;
                }
                match read_text(&p, english) {
                    Ok(t) => {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let _ = webview.evaluate_script(&format!("window.openFileText&&openFileText({},{})", json!(if p.extension().is_some_and(|x| (x.eq_ignore_ascii_case("binam") || x.eq_ignore_ascii_case("openbi"))) { allow_project(&p); p.to_string_lossy().into_owned() } else { name }), json!(t)));
                    }
                    Err(e) => error_box(&e),
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                let _ = webview.evaluate_script("window.requestNativeClose ? window.requestNativeClose() : window.ipc.postMessage(JSON.stringify({op:'closeConfirmed'}))");
            }
            Event::UserEvent(Ev::Close) => {
                if expanded && !window.is_maximized() && !window.is_minimized() {
                    if let Ok(p) = window.outer_position() {
                        let s = window.inner_size();
                        st = json!({ "x": p.x, "y": p.y, "w": s.width, "h": s.height });
                    }
                }
                if expanded {
                    st["max"] = json!(window.is_maximized());
                }
                let _ = std::fs::create_dir_all(state_file.parent().unwrap());
                let _ = std::fs::write(&state_file, st.to_string());
                if let Some(s) = server.take() {
                    s.stop();
                }
                binam::errores::cerrar_sesion();
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod source_tests {
    use super::*;

    #[test]
    fn uninstaller_clears_the_profile_only_when_asked() {
        let nsi = include_str!("../../../installer/binam.nsi");
        let clear = nsi.split("Function un.ClearProfile").nth(1).unwrap().split("FunctionEnd").next().unwrap();
        for f in ["settings.json", "window.json", "privacy-accepted", "recent.json", "project-paths.json"] {
            assert!(clear.contains(&format!(r#"Delete "$APPDATA\Binam Data\{f}""#)), "{f}");
        }
        assert_eq!(nsi.matches("Call un.ClearProfile").count(), 1);
        let call = nsi.find("Call un.ClearProfile").unwrap();
        assert!(nsi[..call].trim_end().ends_with("${If} $RemoveData == ${BST_CHECKED}"));
        // el enlace del escritorio solo se borra si es de esta instalación
        assert!(nsi.contains(r#"${If} $0 == "owned""#));
        assert!(nsi.find("--quitar-tareas").unwrap() < nsi.find(r#"Delete /REBOOTOK "$INSTDIR\BinamData.exe""#).unwrap());
    }

    #[test]
    fn session_token_travels_as_a_header_not_a_cookie() {
        let code = include_str!("win.rs");
        assert!(!code.contains(concat!("/?t", "=")));
        assert!(TOKEN_BRIDGE.contains("location.origin !== origin") && !TOKEN_BRIDGE.contains("document.cookie"));
    }

    #[test]
    fn recent_files_survive_a_restart() {
        let base = std::env::temp_dir().join(format!("binam_recent_{}", std::process::id()));
        let file = base.join("Binam Data").join("recent.json");
        assert_eq!(load_recent(&file), json!([]));
        let items = json!([{ "name": "Libro.pbix", "kind": "project", "path": "C:/informes/Libro.pbix", "loc": "C:/informes", "t": 1 }]);
        store_recent(&file, &items);
        assert_eq!(load_recent(&file), items);
        // neither an oversized list nor another shape replaces the stored one
        store_recent(&file, &json!(vec![items[0].clone(); 21]));
        store_recent(&file, &json!({ "name": "x" }));
        assert_eq!(load_recent(&file), items);
        std::fs::write(&file, "{roto").unwrap();
        assert_eq!(load_recent(&file), json!([]));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn embedded_visuals_and_native_ipc_have_separate_sources() {
        let port = 4177;
        let frame = format!("http://127.0.0.1:{port}/cv/{}/frame.html", "a".repeat(64));
        let app: Uri = format!("http://127.0.0.1:{port}/?start=1").parse().unwrap();
        let frame: Uri = frame.parse().unwrap();
        assert!(trusted_ipc_source(&app, port));
        assert!(!allowed_frame_source(&app, port));
        assert!(allowed_frame_source(&frame, port));
        assert!(!trusted_ipc_source(&frame, port));
        for source in [
            "http://127.0.0.1:41770/", "http://127.0.0.1:4177@example.test/",
            "https://127.0.0.1:4177/", "http://example.test:4177/", "about:blank",
        ] {
            assert!(!source.parse::<Uri>().is_ok_and(|uri| trusted_ipc_source(&uri, port)));
            assert!(!source.parse::<Uri>().is_ok_and(|uri| allowed_frame_source(&uri, port)));
            assert!(!allowed_frame_navigation(source, port));
        }
        assert!(allowed_frame_navigation("about:srcdoc", port));
        assert!(!allowed_frame_navigation("data:text/html,x", port));
    }
}

/// File-type filters sent by the page: `types: [{ label, exts: [..] }]` (first = default). `None` when absent or empty.
fn type_filters(m: &Value, english: bool) -> Option<Vec<(String, Vec<String>)>> {
    let v: Vec<(String, Vec<String>)> = m["types"]
        .as_array()?
        .iter()
        .filter_map(|t| {
            let exts: Vec<String> = t["exts"].as_array()?.iter().filter_map(|e| e.as_str().map(|s| s.trim_start_matches('.').to_lowercase())).filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric())).collect();
            (!exts.is_empty()).then(|| (t["label"].as_str().unwrap_or(native_label(english, "Archivos", "Files")).to_string(), exts))
        })
        .collect();
    (!v.is_empty()).then_some(v)
}

fn native_open(win: &tao::window::Window, m: &Value, english: bool) -> Option<Value> {
    let ui = |es, en| native_label(english, es, en);
    let d = rfd::FileDialog::new().set_parent(win);
    // Open dialog with the page's file types (Power BI files and Binam Data projects/data): project containers travel as a path
    // (the server reads them through binam-data-convert), text files travel with their text
    if m["kind"].as_str() == Some("all") {
        let mut d = d;
        for (label, exts) in type_filters(m, english).unwrap_or_default() {
            let e: Vec<&str> = exts.iter().map(String::as_str).collect();
            d = d.add_filter(label, &e);
        }
        let p = d.pick_file()?;
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let name = p.file_name()?.to_string_lossy().into_owned();
        if matches!(ext.as_str(), "pbip" | "pbit" | "pbix" | "bim") {
            return Some(json!({ "path": p.to_string_lossy(), "name": name }));
        }
        return match read_text(&p, english) {
            Ok(text) => Some(json!({ "path": p.to_string_lossy(), "name": name, "text": text })),
            Err(e) => {
                error_box(&e);
                None
            }
        };
    }
    // Data source (Excel, CSV, JSON, XML, Parquet...): only the path travels, so that Refresh reads the file again
    if m["kind"].as_str() == Some("datafile") {
        let mut d = d;
        for (label, exts) in type_filters(m, english).unwrap_or_default() {
            let e: Vec<&str> = exts.iter().map(String::as_str).collect();
            d = d.add_filter(label, &e);
        }
        let p = d.pick_file()?;
        return Some(json!({ "path": p.to_string_lossy(), "name": p.file_name()?.to_string_lossy() }));
    }
    // SQLite database: only the path travels (the server opens the file)
    if m["kind"].as_str() == Some("sqlite") {
        let p = d.add_filter(ui("Base de datos SQLite", "SQLite database"), &["db", "sqlite", "sqlite3", "db3"]).pick_file()?;
        return Some(json!({ "path": p.to_string_lossy(), "name": p.file_name()?.to_string_lossy() }));
    }
    // Power BI project: only the path travels (the server reads it through binam-data-convert)
    if m["kind"].as_str() == Some("pbip") {
        let p = d.add_filter(ui("Proyecto de informe", "Report project"), &["pbip", "bim"]).pick_file()?;
        return Some(json!({ "path": p.to_string_lossy(), "name": p.file_name()?.to_string_lossy() }));
    }
    let d = match m["kind"].as_str() {
        Some("csv") => d.add_filter(ui("Datos CSV", "CSV data"), &["csv", "tsv", "txt"]),
        _ => d.add_filter(ui("Proyecto Binam Data", "Binam Data project"), &["binam", "openbi", "json"]).add_filter(ui("Datos CSV", "CSV data"), &["csv", "tsv", "txt"]),
    };
    let p = d.pick_file()?;
    match read_text(&p, english) {
        Ok(text) => Some(json!({ "path": p.to_string_lossy(), "name": p.file_name()?.to_string_lossy(), "text": text })),
        Err(e) => {
            error_box(&e);
            None
        }
    }
}

// R89: Guardar escribe en el archivo activo sin cuadro. Solo en rutas .binam/.pbix que salieron de un cuadro nativo,
// de Recientes aprobados o del argumento de arranque; una ruta inventada por la página no vale.
static APPROVED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Huella del archivo tal como la ventana lo abrió o lo guardó por última vez.
static SEEN: std::sync::Mutex<Vec<(PathBuf, String)>> = std::sync::Mutex::new(Vec::new());
/// Versión que provocó el aviso de «ha cambiado»: es la única que «Guardar encima» puede sustituir.
static CONFLICT: std::sync::Mutex<Vec<(PathBuf, Option<String>)>> = std::sync::Mutex::new(Vec::new());

/// Huella de los mismos bytes que recibe o publica la ventana, nunca de una segunda lectura.
fn remember(p: &Path, bytes: &[u8]) {
    remember_hash(p, binam::actualizar::huella(bytes));
}

fn remember_hash(p: &Path, huella: String) {
    let mut seen = SEEN.lock().unwrap();
    seen.retain(|s| s.0 != p);
    seen.push((p.to_path_buf(), huella));
}

fn archivo_recuperacion(ruta: &Path) -> Option<binam::recuperacion::Archivo> {
    APPROVED.lock().unwrap().iter().any(|p| p == ruta).then(|| binam::recuperacion::Archivo {
        ruta: ruta.to_path_buf(),
        huella: seen(ruta),
    })
}

#[test]
fn recuperacion_solo_registra_rutas_aprobadas() {
    let ruta = Path::new("D:/prueba-aprobacion-recuperacion.pbix");
    remember(ruta, "versión conocida".as_bytes());
    assert!(archivo_recuperacion(ruta).is_none());
    approve_save(ruta);
    let archivo = archivo_recuperacion(ruta).unwrap();
    assert_eq!(archivo.ruta, ruta);
    assert_eq!(archivo.huella, seen(ruta));
}

fn seen(p: &Path) -> Option<String> {
    SEEN.lock().unwrap().iter().find(|s| s.0 == p).map(|s| s.1.clone())
}

/// Relee un archivo ya aprobado (botón «Recargar»).
fn reload(m: &Value) -> Option<Value> {
    let p = Path::new(m["path"].as_str()?);
    if !APPROVED.lock().unwrap().iter().any(|a| a == p) {
        return None;
    }
    let text = read_text(p, false).ok()?;
    Some(json!({ "text": text }))
}

fn approve_save(p: &Path) {
    if p.extension().is_some_and(|x| (x.eq_ignore_ascii_case("binam") || x.eq_ignore_ascii_case("openbi")) || x.eq_ignore_ascii_case("pbix")) {
        APPROVED.lock().unwrap().push(p.to_path_buf());
    }
}

/// `None` si la ruta no está aprobada (la página abre Guardar como). Un `.pbix` lo escribe el servidor: vuelve con `written: false`.
fn save_current(m: &Value, english: bool) -> Option<Value> {
    let p = Path::new(m["path"].as_str()?);
    if !APPROVED.lock().unwrap().iter().any(|a| a == p) {
        return None;
    }
    let confirmed = {
        let mut list = CONFLICT.lock().unwrap();
        let found = list.iter().position(|c| c.0 == p).map(|i| list.remove(i).1);
        found.filter(|_| m["force"] == true)
    };
    let expected = confirmed.unwrap_or_else(|| seen(p));
    if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pbix")) {
        let actual = match read_bytes(p, english) {
            Ok(bytes) => Some(binam::actualizar::huella(&bytes)),
            Err(_) if !p.exists() => None,
            Err(e) => {
                error_box(&e);
                return Some(json!({ "failed": true }));
            }
        };
        if expected != actual {
            CONFLICT.lock().unwrap().push((p.to_path_buf(), actual));
            return Some(json!({ "changed": true }));
        }
        binam::grant_write(p, false);
        return Some(json!({ "path": p.to_string_lossy(), "written": false }));
    }
    let bytes = m["text"].as_str()?.as_bytes();
    match binam::actualizar::publicar_si_igual(p, expected.as_deref(), bytes) {
        Ok(()) => {
            remember(p, bytes);
            Some(json!({ "path": p.to_string_lossy() }))
        }
        Err(binam::actualizar::Publicacion::Cambiado(actual)) => {
            CONFLICT.lock().unwrap().push((p.to_path_buf(), actual));
            Some(json!({ "changed": true }))
        }
        Err(binam::actualizar::Publicacion::Error(e)) => {
            error_box(&format!("{}: {e}", p.display()));
            Some(json!({ "failed": true }))
        }
    }
}

#[test]
fn guardar_solo_escribe_en_rutas_aprobadas() {
    let dir = std::env::temp_dir().join(format!("binam-r89-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.binam"), dir.join("b.binam"));
    std::fs::write(&b, "intacto").unwrap();
    approve_save(&a);
    let call = |p: &Path| save_current(&json!({ "path": p.to_string_lossy(), "text": "{}" }), false);
    assert!(call(&b).is_none());
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "intacto");
    assert_eq!(call(&a).unwrap()["path"], json!(a.to_string_lossy()));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "{}");
    // una actualización programada cambia el archivo abierto: no se pisa sin preguntar
    std::fs::write(&a, "datos nuevos").unwrap();
    assert_eq!(call(&a).unwrap()["changed"], json!(true));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "datos nuevos");
    // «Guardar encima» solo sustituye la versión del aviso; un cambio posterior vuelve a preguntar
    std::fs::write(&a, "todavía más nuevos").unwrap();
    let force = |p: &Path| save_current(&json!({ "path": p.to_string_lossy(), "text": "{}", "force": true }), false);
    assert_eq!(force(&a).unwrap()["changed"], json!(true));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "todavía más nuevos");
    std::fs::write(&a, "datos nuevos").unwrap();
    assert_eq!(call(&a).unwrap()["changed"], json!(true));
    // un archivo desaparecido es un conflicto, no «sin cambios»
    std::fs::remove_file(&a).unwrap();
    assert_eq!(call(&a).unwrap()["changed"], json!(true));
    std::fs::write(&a, "datos nuevos").unwrap();
    assert_eq!(reload(&json!({ "path": a.to_string_lossy() })).unwrap()["text"], json!("datos nuevos"));
    assert_eq!(call(&a).unwrap()["path"], json!(a.to_string_lossy()));
    std::fs::remove_dir_all(dir).unwrap();
}

// Folder picker for Obtener datos > Carpeta (Desktop: native ui("Buscar carpeta", "Browse for folder") dialog); only the path travels
fn native_pickfolder(win: &tao::window::Window, english: bool) -> Option<Value> {
    let ui = |es, en| native_label(english, es, en);
    let p = rfd::FileDialog::new().set_parent(win).set_title(ui("Buscar carpeta", "Browse for folder")).pick_folder()?;
    Some(json!({ "path": p.to_string_lossy() }))
}

// Only native pickers and command-line opens can authorize a project. The
// renderer's recent.json is display metadata, never a file-read capability.
fn project_history() -> PathBuf { dir("APPDATA").join("project-paths.json") }

fn project_paths() -> Vec<PathBuf> {
    std::fs::read(project_history()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn allow_project(path: &Path) {
    if !path.extension().is_some_and(|x| (x.eq_ignore_ascii_case("binam") || x.eq_ignore_ascii_case("openbi"))) { return; }
    let Ok(path) = path.canonicalize() else { return };
    let mut paths = project_paths();
    paths.retain(|p| p != &path);
    paths.insert(0, path);
    paths.truncate(20);
    let file = project_history();
    let _ = std::fs::create_dir_all(file.parent().unwrap());
    let _ = std::fs::write(file, json!(paths).to_string());
}

#[test]
fn recent_paths_require_native_approval() {
    assert!(recent_project(Path::new(file!())).is_none());
}

fn recent_project(path: &Path) -> Option<Value> {
    let p = path.canonicalize().ok()?;
    if !project_paths().contains(&p) { return None; }
    let text = read_text(path, false).ok()?;
    Some(json!({"text":text}))
}

/// Tipo que muestra el cuadro Guardar según la extensión propuesta.
fn etiqueta_tipo(ext: &str, english: bool) -> &'static str {
    let ui = |es, en| native_label(english, es, en);
    match ext.to_ascii_lowercase().as_str() {
        "csv" => ui("Datos CSV", "CSV data"),
        "xlsx" => ui("Libro de Excel", "Excel workbook"),
        "pdf" => ui("Documento PDF", "PDF document"),
        "pptx" => ui("Presentación de PowerPoint", "PowerPoint presentation"),
        "png" => ui("Imagen PNG", "PNG image"),
        "bim" => ui("Modelo semántico (model.bim)", "Semantic model (model.bim)"),
        "zip" => ui("Archivo ZIP", "ZIP file"),
        "binam" | "openbi" | "json" => ui("Proyecto Binam Data", "Binam Data project"),
        _ => ui("Archivos", "Files"),
    }
}

#[test]
fn guardar_muestra_el_tipo_de_cada_extension() {
    assert_eq!(etiqueta_tipo("pdf", false), "Documento PDF");
    assert_eq!(etiqueta_tipo("PPTX", false), "Presentación de PowerPoint");
    assert_eq!(etiqueta_tipo("png", true), "PNG image");
    assert_eq!(etiqueta_tipo("binam", false), "Proyecto Binam Data");
}

fn native_save(win: &tao::window::Window, m: &Value, english: bool) -> Option<Value> {
    let ui = |es, en| native_label(english, es, en);
    let name = m["name"].as_str().unwrap_or("proyecto.binam");
    let ext = name.rsplit('.').next().unwrap_or("binam");
    let label = etiqueta_tipo(ext, english);
    let mut d = rfd::FileDialog::new().set_parent(win).set_file_name(name);
    let types = type_filters(m, english);
    match &types {
        Some(v) => {
            for (l, exts) in v {
                let e: Vec<&str> = exts.iter().map(String::as_str).collect();
                d = d.add_filter(l.clone(), &e);
            }
        }
        None => d = d.add_filter(label, &[ext]),
    }
    let mut p = d.save_file()?;
    if let Some(v) = &types {
        // the dialog does not say which type was picked: a name without a listed extension gets the first type's
        let cur = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !v.iter().any(|(_, ex)| ex.contains(&cur)) {
            let mut s = p.into_os_string();
            s.push(format!(".{}", v[0].1[0]));
            p = s.into();
        }
    }
    // Power BI formats (.pbit, .pbip, .pbix) are written by the server from the project: only the chosen path comes back.
    // `writeExts` lists the extensions whose text the page sends along (the Binam Data project).
    if let Some(we) = m["writeExts"].as_array() {
        let cur = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !we.iter().any(|e| e.as_str() == Some(cur.as_str())) {
            return Some(json!({ "path": p.to_string_lossy(), "written": false }));
        }
    }
    // binary payloads (xlsx, pptx, png, zip) travel as hex text; everything else is plain text
    let bytes: Vec<u8> = match m["hex"].as_str() {
        Some(h) => (0..h.len() / 2).filter_map(|i| u8::from_str_radix(h.get(2 * i..2 * i + 2)?, 16).ok()).collect(),
        None => m["text"].as_str().unwrap_or("").as_bytes().to_vec(),
    };
    // atómico: un fallo a medias nunca deja roto el archivo anterior
    match binam::guardar_atomico(&p, &bytes) {
        Ok(()) => {
            remember(&p, &bytes);
            Some(json!({ "path": p.to_string_lossy() }))
        }
        Err(e) => {
            error_box(&format!("{}: {e}", p.display()));
            None
        }
    }
}
