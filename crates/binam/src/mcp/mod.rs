//! Conector MCP (docs/PLAN-MCP.md): un proceso, un proyecto abierto, sin puertos ni red.

mod config;
mod cleanup;
mod paths;
mod edit;
mod excel;
mod idioma;
mod protocol;
mod report;
mod save;
pub(crate) mod tools;
pub(crate) mod window;

use config::Config;
use std::io::BufReader;

const HELP: &str = "binam-data-mcp: conector MCP de Binam Data por stdio.

  binam-data-mcp [--carpeta <ruta>]... [--solo-esquema] [--ocultar \"Tabla[Columna]\"]...
  binam-data-mcp --configurar      muestra cómo conectarlo a Claude (no cambia nada)
  binam-data-mcp --instalar-skill  copia la skill «binam-data» a la carpeta de Claude

El esquema y los resultados de las consultas llegan a la IA conectada y a su proveedor.";

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{}", idioma::t(HELP));
        return;
    }
    if args == ["--configurar"] {
        match std::env::current_exe() {
            Ok(exe) => println!("{}", idioma::t(&setup_text(&exe.to_string_lossy()))),
            Err(e) => eprintln!("binam-data-mcp: {e}"),
        }
        return;
    }
    if args == ["--instalar-skill"] {
        match install_skill() {
            Ok(message) => println!("{}", idioma::t(&message)),
            Err(e) => {
                eprintln!("binam-data-mcp: {}", idioma::t(&e));
                std::process::exit(1);
            }
        }
        return;
    }
    // para las pruebas: los pozos que conoce el conector (se comparan con web/charts.js)
    if args.iter().any(|a| a == "--pozos") {
        println!("{}", report::wells_json());
        return;
    }
    let config = match Config::from_args(&args) {
        Ok(config) => config,
        Err(e) => {
            eprintln!("binam-data-mcp: {}", idioma::t(&e));
            std::process::exit(2);
        }
    };
    crate::pbip::pin_convert();
    // el evaluador DAX es recursivo: la misma pila que `serve`
    let worker = std::thread::Builder::new().stack_size(256 << 20).spawn(move || {
        pq_m::allow_files(true); // sin puertos: File.Contents solo lee lo que piden el usuario y sus consultas
        pq_m::with_network_policy(&pq_m::NetworkPolicy::default(), || {
            let mut server = tools::Project::new(config);
            let input = BufReader::new(std::io::stdin());
            protocol::run(&mut server, input, std::io::stdout().lock());
        })
    });
    if worker.map(|w| w.join()).is_err() {
        std::process::exit(1);
    }
}

const SKILL: &str = include_str!("../../../../skills/binam-data/SKILL.md");

fn setup_text(exe: &str) -> String {
    let desktop = serde_json::json!({"mcpServers": {"binam-data": {"command": exe, "args": []}}});
    format!(
        "Claude Code (PowerShell):\n\n  claude mcp add --scope user binam-data -- \"{exe}\"\n\n\
         Claude Desktop (%APPDATA%\\Claude\\claude_desktop_config.json; añade solo la entrada «binam-data» y reinicia):\n\n{}",
        serde_json::to_string_pretty(&desktop).unwrap_or_default()
    )
}

/// `$CLAUDE_CONFIG_DIR\skills\binam-data\SKILL.md` o `~\.claude\...`; nunca pisa una skill modificada.
fn install_skill() -> Result<String, String> {
    let home = || std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(|h| std::path::PathBuf::from(h).join(".claude"));
    let root = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()).map(std::path::PathBuf::from)
        .or_else(home)
        .ok_or("no se encontró la carpeta de Claude")?;
    let file = root.join("skills").join("binam-data").join("SKILL.md");
    match std::fs::read_to_string(&file) {
        Ok(old) if old.replace("\r\n", "\n") == SKILL.replace("\r\n", "\n") => return Ok(format!("Ya estaba instalada: {}", file.display())),
        Ok(_) => return Err(format!("ya existe una skill distinta y no se reemplaza: {}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    std::fs::create_dir_all(file.parent().expect("tiene carpeta")).map_err(|e| e.to_string())?;
    // creacion exclusiva: si otro la escribio entre tanto, no se trunca
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&file) {
        Ok(mut f) => std::io::Write::write_all(&mut f, SKILL.as_bytes()).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return match std::fs::read_to_string(&file) {
                Ok(old) if old.replace("\r\n", "\n") == SKILL.replace("\r\n", "\n") => Ok(format!("Ya estaba instalada: {}", file.display())),
                _ => Err(format!("ya existe una skill distinta y no se reemplaza: {}", file.display())),
            };
        }
        Err(e) => return Err(e.to_string()),
    }
    Ok(format!("Skill instalada: {}", file.display()))
}
