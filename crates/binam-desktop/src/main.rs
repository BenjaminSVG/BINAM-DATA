//! Binam Data desktop: a native window (WebView2) around the in-process Binam Data server on a loopback port.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("binam-desktop solo existe para Windows; en otros sistemas usa `binam` (navegador).");
}

#[cfg(windows)]
mod win;
#[cfg(windows)]
fn main() {
    // Uninstaller hook (installer/binam.nsi): wipe every credential Binam Data stored in the Windows credential store.
    if std::env::args().skip(1).any(|a| a == "--forget-credentials") {
        std::process::exit(if binam::forget_credentials().is_ok() { 0 } else { 1 });
    }
    // actualización programada: sin ventana y antes del bloqueo de instancia única
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(codigo) = binam::tarea::cli(&args) {
        std::process::exit(codigo);
    }
    win::run()
}
