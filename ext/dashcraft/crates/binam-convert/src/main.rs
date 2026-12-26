//! `binam-data-convert` binary: one JSON line on stdout, logs on stderr, exit code per failure kind.

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        eprintln!("{}", binam_convert::USAGE);
        println!("{}", serde_json::json!({ "ok": true, "usage": binam_convert::USAGE }));
        return ExitCode::SUCCESS;
    }
    let (value, code) = match binam_convert::run(&args) {
        Ok(v) => (v, 0u8),
        Err(e) => {
            eprintln!("binam-data-convert: {e}");
            if e.code == binam_convert::error::EXIT_USAGE {
                eprintln!("{}", binam_convert::USAGE);
            }
            (e.to_json(), e.code)
        }
    };
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{value}").is_err() || out.flush().is_err() {
        return ExitCode::from(binam_convert::error::EXIT_IO);
    }
    ExitCode::from(code)
}
