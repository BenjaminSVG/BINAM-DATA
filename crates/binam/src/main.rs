use binam::App;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |flag: &str, default: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| default.to_string());
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Binam Data - herramienta de BI de código abierto\n\nUSO: binam [--host 127.0.0.1] [--port 8787] [--open proyecto.binam.json | --empty]

Sin opciones carga el proyecto de ejemplo.\n\nAbre http://HOST:PORT en el navegador.");
        return;
    }
    // Uninstaller hook: wipe every credential Binam Data stored in the Windows credential store and exit.
    #[cfg(windows)]
    if args.iter().any(|a| a == "--forget-credentials") {
        match binam::forget_credentials() {
            Ok(n) => println!("Credenciales de Binam Data borradas: {n}"),
            Err(e) => {
                eprintln!("No se pudieron borrar las credenciales: {e}");
                std::process::exit(1)
            }
        }
        return;
    }
    if let Some(codigo) = binam::tarea::cli(&args) {
        std::process::exit(codigo);
    }
    let (host, port) = (get("--host", "127.0.0.1"), get("--port", "8787"));
    // File.Contents in M reads local files: only when the server is not reachable from the network
    pq_m::allow_files(matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1"));
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        eprintln!("AVISO: --host {host} expone Binam Data en la red por HTTP sin cifrar; quien vea el tráfico puede leer el token y los datos.");
    }
    let mut app = App::new();
    if let Some(path) = args.iter().position(|a| a == "--open").and_then(|i| args.get(i + 1)) {
        let j = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| {
            eprintln!("No se pudo leer el proyecto {path}");
            std::process::exit(1)
        });
        if let Err(e) = app.open_project_file(&j, std::path::Path::new(path)) {
            eprintln!("{e}");
            std::process::exit(1);
        }
    } else if !args.iter().any(|a| a == "--empty") {
        app.load_sample();
        app.startup_sample = true;
    }
    let addr = format!("{host}:{port}");
    let handle = binam::serve(&addr, app).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    // the API needs the session token: this URL stores it in a cookie of the browser (and then redirects to a URL without it)
    println!("Binam Data v{} escuchando en http://{addr}/?t={}  (Ctrl+C para salir; el enlace lleva el token de esta sesión, no lo compartas)", env!("CARGO_PKG_VERSION"), handle.token);
    handle.join();
}
