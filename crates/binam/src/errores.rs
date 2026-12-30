//! Informe de errores asistido (docs/PLAN-ERRORES.md). Se anotan los pánicos y los errores de la interfaz en un archivo
//! local de 64 KB (fecha, versión, Windows, tipo y `archivo:línea` del código propio; nunca mensajes ni datos) y se compone
//! el texto y el enlace de una incidencia de GitHub. Nada se envía solo: la aplicación solo abre el navegador.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, Once};

/// Único destino posible del informe.
pub const DESTINO: &str = "https://github.com/BenjaminSVG/BINAM-DATA/issues/new";
const MAX_REGISTRO: usize = 64 << 10;
const MAX_UBICACIONES: usize = 8;
const MAX_ENTRADAS_INFORME: usize = 10;
const MAX_DESCRIPCION: usize = 1500;
const TIPOS: [&str; 4] = ["rust-panic", "js-error", "js-promesa", "cierre-inesperado"];

/// Scripts propios que sirve la aplicación: lo único que puede figurar como ubicación de un error de la interfaz.
const SCRIPTS: &[&str] = &[
    "actualizar.js", "ai.js", "app.js", "calcgroup.js", "charts.js", "chrome.js", "compartir.js", "customvisual.js", "customvisual_frame.js",
    "datapane.js", "dax.js", "daxcat.js", "dialogos.js", "dq.js", "elements.js", "errores.js", "export.js", "fmtval.js", "formats.js",
    "formats_extra.js", "geo.js", "getdata.js", "hier.js", "i18n.js", "icons.js", "icons_fluent.js", "interact.js", "legal.js",
    "m5.js", "maps.js", "meta.js", "model.js", "network.js", "options_script.js", "pagefmt.js", "params.js", "pbfile.js",
    "pq.js", "proteccion.js", "quickmeasure.js", "ribbon3.js", "roles.js", "script_confirm.js", "shell.js", "sitio.js", "spark.js", "start.js",
    "startup.js", "suggest.js", "trust.js", "ui-theme.js", "vcalc.js", "version.js", "viz.js", "vivo.js", "vivo/cifrado.js", "vivo/viewer.js",
    "lang/en-base.js", "lang/en-desktop.js", "lang/en-model.js", "lang/en-server.js", "lang/en-pq.js", "lang/en-visuals.js",
];

static ESCRITURA: Mutex<()> = Mutex::new(());
static CIERRE_PENDIENTE: AtomicBool = AtomicBool::new(false);

fn bloqueo() -> MutexGuard<'static, ()> {
    ESCRITURA.lock().unwrap_or_else(|e| e.into_inner())
}

fn archivo(nombre: &str) -> Option<PathBuf> {
    crate::tarea::carpeta_datos().map(|d| d.join(nombre))
}

/// `archivo:línea` de un script propio o de un fuente de `crates/`; cualquier otra cosa se descarta.
fn ubicacion_valida(u: &str) -> bool {
    let Some((ruta, linea)) = u.rsplit_once(':') else { return false };
    if linea.is_empty() || linea.len() > 6 || !linea.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    SCRIPTS.contains(&ruta)
        || (ruta.starts_with("crates/")
            && ruta.ends_with(".rs")
            && ruta.len() <= 120
            && !ruta.contains("..")
            && ruta.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_/.-".contains(&b)))
}

#[derive(Clone)]
struct Entrada {
    fecha: String,
    version: String,
    windows: String,
    tipo: String,
    ubicaciones: Vec<String>,
}

impl Entrada {
    fn linea(&self) -> String {
        format!("{}|{}|{}|{}|{}\n", self.fecha, self.version, self.windows, self.tipo, self.ubicaciones.join(","))
    }

    /// El archivo es texto no fiable: solo pasa lo que tiene exactamente la forma que se escribe.
    fn leer(linea: &str) -> Option<Entrada> {
        let campos: Vec<&str> = linea.split('|').collect();
        let [fecha, version, windows, tipo, ubicaciones] = campos[..] else { return None };
        let forma = fecha.len() == 17
            && fecha.bytes().zip("dddd-dd-dd dd:ddZ".bytes()).all(|(b, m)| if m == b'd' { b.is_ascii_digit() } else { b == m });
        let numero = |s: &str, max: usize| !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        let ubicaciones: Vec<String> = ubicaciones.split(',').filter(|u| !u.is_empty()).map(str::to_string).collect();
        (forma && numero(version, 16) && numero(windows, 8) && TIPOS.contains(&tipo)
            && ubicaciones.len() <= MAX_UBICACIONES && ubicaciones.iter().all(|u| ubicacion_valida(u)))
        .then(|| Entrada {
            fecha: fecha.into(),
            version: version.into(),
            windows: windows.into(),
            tipo: tipo.into(),
            ubicaciones,
        })
    }
}

fn leer_entradas() -> Vec<Entrada> {
    let Some(ruta) = archivo("errores.log") else { return vec![] };
    if std::fs::metadata(&ruta).map_or(true, |m| !m.is_file() || m.len() > 1 << 20) {
        return vec![];
    }
    let Ok(bytes) = std::fs::read(ruta) else { return vec![] };
    String::from_utf8_lossy(&bytes).lines().filter_map(Entrada::leer).collect()
}

/// Fecha UTC `aaaa-mm-dd hh:mmZ` (calendario civil a partir de los días desde 1970).
fn fecha(segundos: u64) -> String {
    let z = (segundos / 86400) as i64 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let anio = yoe + era * 400 + i64::from(mes <= 2);
    format!("{anio:04}-{mes:02}-{dia:02} {:02}:{:02}Z", segundos % 86400 / 3600, segundos % 3600 / 60)
}

/// Número de compilación de Windows (p. ej. 26200); «0» si no se puede leer.
fn windows_build() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
        let ancho = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let clave = ancho(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let valor = ancho("CurrentBuildNumber");
        let mut buf = [0u16; 16];
        let mut bytes = std::mem::size_of_val(&buf) as u32;
        // SAFETY: punteros válidos durante la llamada; `bytes` indica el tamaño del búfer.
        let estado = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, clave.as_ptr(), valor.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes)
        };
        if estado == 0 {
            let n = String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string();
            if !n.is_empty() && n.len() <= 8 && n.bytes().all(|b| b.is_ascii_digit()) {
                return n;
            }
        }
    }
    "0".into()
}

/// Anota un error. Las ubicaciones que no sean del código propio se descartan. Nunca entra en pánico.
pub fn registrar(tipo: &str, ubicaciones: &[String]) {
    let Some(ruta) = archivo("errores.log") else { return };
    if !TIPOS.contains(&tipo) {
        return;
    }
    let _guarda = bloqueo();
    let nueva = Entrada {
        fecha: fecha(crate::tarea::ahora()),
        version: env!("CARGO_PKG_VERSION").into(),
        windows: windows_build(),
        tipo: tipo.into(),
        ubicaciones: ubicaciones.iter().filter(|u| ubicacion_valida(u)).take(MAX_UBICACIONES).cloned().collect(),
    };
    let mut lineas: Vec<String> = leer_entradas().iter().map(Entrada::linea).collect();
    lineas.push(nueva.linea());
    let mut total: usize = lineas.iter().map(String::len).sum();
    let mut primera = 0;
    while total > MAX_REGISTRO {
        total -= lineas[primera].len();
        primera += 1;
    }
    // nombre propio de este proceso y creado de cero: nunca se escribe sobre un archivo que ya estuviera ahí
    let temporal = ruta.with_extension(format!("{}.tmp", std::process::id()));
    if let Some(dir) = ruta.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::remove_file(&temporal);
    let escrito = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporal)
        .and_then(|mut f| f.write_all(lineas[primera..].concat().as_bytes()));
    if escrito.is_ok() && std::fs::rename(&temporal, ruta).is_err() {
        let _ = std::fs::remove_file(temporal);
    }
}

/// Anota los pánicos (solo la ubicación; el mensaje se ignora) y sigue con el comportamiento anterior.
pub fn instalar_hook() {
    static UNA_VEZ: Once = Once::new();
    UNA_VEZ.call_once(|| {
        let anterior = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let sitio: Vec<String> = info.location().map(|l| format!("{}:{}", l.file().replace('\\', "/"), l.line())).into_iter().collect();
            registrar("rust-panic", &sitio);
            anterior(info);
        }));
    });
}

/// Al arrancar la ventana: si quedó la marca de la sesión anterior, se cerró sin avisar.
pub fn iniciar_sesion() {
    let Some(marca) = archivo("sesion.abierta") else { return };
    if marca.exists() {
        registrar("cierre-inesperado", &[]);
        CIERRE_PENDIENTE.store(true, Ordering::Release);
    }
    if let Some(dir) = marca.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(marca, "");
}

/// Cierre ordenado de la ventana.
pub fn cerrar_sesion() {
    if let Some(marca) = archivo("sesion.abierta") {
        let _ = std::fs::remove_file(marca);
    }
}

pub fn cierre_pendiente() -> bool {
    CIERRE_PENDIENTE.load(Ordering::Acquire)
}

pub fn marcar_visto() {
    CIERRE_PENDIENTE.store(false, Ordering::Release);
}

pub fn borrar() {
    let _guarda = bloqueo();
    if let Some(ruta) = archivo("errores.log") {
        let _ = std::fs::remove_file(ruta);
    }
    marcar_visto();
}

pub fn cuantas() -> usize {
    leer_entradas().len()
}

fn codificar(s: &str) -> String {
    let mut salida = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            salida.push(b as char);
        } else {
            salida.push_str(&format!("%{b:02X}"));
        }
    }
    salida
}

/// El cuerpo va entero en un bloque de código con una valla más larga que cualquiera de dentro: así GitHub no
/// interpreta nada (ni menciones `@`, ni HTML, ni Markdown).
fn cercar(contenido: &str) -> String {
    let (mut mayor, mut racha) = (0, 0);
    for c in contenido.chars() {
        racha = if c == '`' { racha + 1 } else { 0 };
        mayor = mayor.max(racha);
    }
    let valla = "`".repeat((mayor + 1).max(3));
    format!("{valla}text\n{contenido}\n{valla}")
}

/// Texto de la incidencia y el enlace que la abre. El enlace lleva solo el título: el texto no sale del equipo hasta que
/// el usuario lo pega y publica. `idioma` es «en» o cualquier otra cosa (español).
pub fn componer(descripcion: &str, idioma: &str) -> (String, String) {
    let en = idioma == "en";
    let limpia: String = descripcion
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect();
    let limpia: String = limpia.trim().chars().take(MAX_DESCRIPCION).collect();
    let mut entradas = leer_entradas();
    entradas.drain(..entradas.len().saturating_sub(MAX_ENTRADAS_INFORME));
    let titulo = format!("{} Binam Data {}", if en { "Error in" } else { "Error en" }, env!("CARGO_PKG_VERSION"));
    let mut contenido = String::new();
    if !limpia.is_empty() {
        contenido += if en { "Description:\n" } else { "Descripción:\n" };
        contenido += &limpia;
        contenido += "\n\n";
    }
    contenido += &format!("Binam Data {}\nWindows build {}\n\n", env!("CARGO_PKG_VERSION"), windows_build());
    if entradas.is_empty() {
        contenido += if en { "No errors recorded." } else { "No hay errores anotados." };
    } else {
        contenido += if en { "Recorded errors:" } else { "Errores anotados:" };
        for e in &entradas {
            contenido += &format!("\n- {} · {} · {} · {}", e.fecha, e.version, e.tipo, e.ubicaciones.join(", "));
        }
    }
    (cercar(&contenido), format!("{DESTINO}?title={}", codificar(&titulo)))
}

/// Entrega al sistema un enlace a `DESTINO`, sin pasar por ningún intérprete de comandos.
pub fn abrir_con(url: &str, lanzar: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    let permitido = url.strip_prefix(DESTINO).is_some_and(|resto| resto.starts_with("?title=") && !resto.contains('&'))
        && url.bytes().all(|b| b.is_ascii_graphic() && !b"\"'`<>\\^|".contains(&b));
    if !permitido {
        return Err("Enlace no permitido.".into());
    }
    lanzar(url)
}

/// Navegador predeterminado. `BINAM_NO_BROWSER=1` lo impide (pruebas).
pub fn lanzar_navegador(url: &str) -> Result<(), String> {
    if std::env::var_os("BINAM_NO_BROWSER").is_some_and(|v| v == "1") {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let ancho = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verbo, url) = (ancho("open"), ancho(url));
        // SAFETY: cadenas terminadas en cero y vivas durante la llamada.
        let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verbo.as_ptr(), url.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
        if r as isize > 32 {
            Ok(())
        } else {
            Err("No se pudo abrir el navegador.".into())
        }
    }
    #[cfg(not(windows))]
    std::process::Command::new("xdg-open").arg(url).spawn().map(|_| ()).map_err(|_| "No se pudo abrir el navegador.".into())
}

/// Rutas `/api/errores*`. Solo aceptan tipo, ubicaciones, descripción, idioma y el texto ya visto: nunca rutas de archivo.
pub(crate) fn ruta(method: &str, path: &str, body: &[u8]) -> Option<crate::Resp> {
    let accion = path.strip_prefix("/api/errores")?;
    if body.len() > 32 << 10 {
        return Some(crate::fail(413, "Solicitud demasiado grande."));
    }
    let datos: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let cadena = |k: &str| datos[k].as_str().unwrap_or("");
    Some(match (method, accion) {
        ("GET", "") => crate::ok(serde_json::json!({ "entradas": cuantas(), "cierre": cierre_pendiente() })),
        ("POST", "/js") => {
            let tipo = cadena("tipo");
            if tipo != "js-error" && tipo != "js-promesa" {
                return Some(crate::fail(400, "Tipo de error no válido."));
            }
            let sitios: Vec<String> = datos["ubicaciones"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_string))
                .filter(|u| !u.starts_with("crates/"))
                .collect();
            registrar(tipo, &sitios);
            crate::ok(serde_json::json!({}))
        }
        ("POST", "/informe") => crate::ok(serde_json::json!({ "texto": componer(cadena("descripcion"), cadena("idioma")).0 })),
        ("POST", "/abrir") => {
            let url = componer("", cadena("idioma")).1;
            match abrir_con(&url, lanzar_navegador) {
                Ok(()) => crate::ok(serde_json::json!({ "url": url })),
                Err(e) => crate::fail(500, e),
            }
        }
        ("POST", "/borrar") => {
            borrar();
            crate::ok(serde_json::json!({}))
        }
        ("POST", "/visto") => {
            marcar_visto();
            crate::ok(serde_json::json!({}))
        }
        _ => crate::fail(404, "no existe"),
    })
}
