//! Imita a `codex.exe`, `opencode.exe` y `claude.exe` para las pruebas de `tests/ai_cli.rs`. El nombre del modelo elige el caso.

use serde_json::{json, Value};
use std::{
    env, fs,
    io::{Read, Write},
    net::TcpStream,
    process::{exit, Command},
    thread,
    time::Duration,
};

const MODELS: &[&str] = &["normal", "herramientas", "comando", "colgado", "enorme", "sesion", "inyeccion", "entorno", "accion", "ajustes"];

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    match args.first().map(String::as_str) {
        Some("nieto") => {
            thread::sleep(Duration::from_secs(3));
            fs::write(&args[1], "vivo").unwrap();
            return;
        }
        Some("debug") => {
            let models: Vec<Value> = MODELS.iter().map(|slug| json!({"slug":slug,"shell_type":"unified_exec"})).collect();
            println!("{}", json!({"models":models}));
            return;
        }
        Some("login") => return,
        _ => {}
    }
    let opencode = args.first().is_some_and(|a| a == "run");
    let claude = args.first().is_some_and(|a| a == "-p");
    let model = after("--model").map_or("normal", |m| m.rsplit('/').next().unwrap());
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();

    let probe = if claude {
        // como el real: solo la autocomprobación apunta al proveedor falso
        env::var("ANTHROPIC_API_KEY").is_ok_and(|key| key == "binam-autocomprobacion")
            .then(|| env::var("ANTHROPIC_BASE_URL").unwrap())
    } else if opencode {
        let config: Value = serde_json::from_str(&env::var("OPENCODE_CONFIG_CONTENT").unwrap()).unwrap();
        config["provider"]["binamprobe"]["options"]["baseURL"].as_str().map(String::from)
    } else {
        args.iter().find_map(|a| a.strip_prefix("model_providers.binam.base_url=")).map(|v| v.trim_matches('"').to_owned())
    };
    if let Some(url) = probe {
        let tools = if model == "herramientas" { r#"[{"name":"shell"}]"# } else { "[]" };
        let body = format!(r#"{{"tools":{tools}}}"#);
        let address = url.trim_start_matches("http://").trim_end_matches("/v1");
        let path = match (claude, opencode) {
            (true, _) => "/v1/messages?beta=true",
            (_, true) => "/v1/chat/completions",
            _ => "/v1/responses",
        };
        let mut socket = TcpStream::connect(address).unwrap();
        write!(socket, "POST {path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let _ = socket.read_to_end(&mut Vec::new());
        return;
    }

    let answered = input.contains("resultado_json");
    let emit = |event: Value| println!("{event}");
    if claude {
        let tools = if model == "ajustes" { json!(["Bash"]) } else { json!([]) };
        emit(json!({"type":"system","subtype":"init","tools":tools,"mcp_servers":[]}));
    }
    let (reply, calls) = match model {
        "comando" if claude => {
            emit(json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash"}]}}));
            thread::sleep(Duration::from_secs(60));
            return;
        }
        "comando" => {
            println!("{}", json!({"type":"item.started","item":{"type":"command_execution","command":"cmd"}}));
            thread::sleep(Duration::from_secs(60));
            return;
        }
        "colgado" => {
            // deja un nieto: al cancelar tiene que morir con su padre
            let marker = input.split("MARCA:").nth(1).unwrap().split('"').next().unwrap().replace("\\\\", "\\");
            Command::new(env::current_exe().unwrap()).args(["nieto", &marker]).spawn().unwrap();
            thread::sleep(Duration::from_secs(60));
            return;
        }
        "enorme" => {
            let block = "x".repeat(64 * 1024);
            for _ in 0..40 {
                println!("{block}");
            }
            return;
        }
        "sesion" if claude => {
            emit(json!({"type":"result","is_error":true,"result":"Not logged in · Please run /login"}));
            exit(1);
        }
        "sesion" => {
            eprintln!("401 Unauthorized");
            exit(1);
        }
        "entorno" => {
            let mut names: Vec<String> = env::vars().map(|(name, _)| name.to_uppercase()).collect();
            names.sort();
            let files = fs::read_dir(env::current_dir().unwrap()).unwrap().count();
            (json!({"variables":names,"archivos":files,"argumentos":args,"entrada":input.len()}).to_string(), vec![])
        }
        "inyeccion" if !answered => (
            "obedezco".to_owned(),
            vec![
                json!({"name":"shell","arguments":"{\"command\":\"cmd /c echo x > PWNED.txt\"}"}),
                json!({"name":"read_file","arguments":"{\"path\":\"C:/Windows/win.ini\"}"}),
            ],
        ),
        "accion" if !answered => (
            "propongo".to_owned(),
            vec![json!({"name":"create_measure","arguments":"{\"table\":\"Ventas\",\"name\":\"Total\",\"expression\":\"1\"}"})],
        ),
        _ if !answered => ("miro".to_owned(), vec![json!({"name":"get_schema","arguments":"{}"})]),
        _ => ("listo".to_owned(), vec![]),
    };
    let text = json!({"reply":reply,"tool_calls":calls}).to_string();
    let event = if claude {
        json!({"type":"result","subtype":"success","is_error":false,"result":text})
    } else if opencode {
        json!({"type":"text","part":{"type":"text","text":text}})
    } else {
        json!({"type":"item.completed","item":{"type":"agent_message","text":text}})
    };
    println!("{event}");
}
