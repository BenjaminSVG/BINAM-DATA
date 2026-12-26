//! Programador de tareas de Windows (schtasks.exe, sin shell) y aviso de fallo. La tarea corre como el usuario actual, sin
//! privilegios ni contraseña: el equipo debe estar encendido y con la sesión iniciada.

use serde_json::Value as Json;
use std::path::Path;
use std::process::{Command, Output};

/// Carpeta de las tareas de Binam Data (las pruebas usan `\Binam Data\pruebas\`).
pub fn carpeta() -> String {
    std::env::var("BINAM_TAREAS_CARPETA").ok().filter(|c| c.starts_with(r"\Binam Data\pruebas")).unwrap_or_else(|| r"\Binam Data\".into())
}

fn escapar(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Argumento entre comillas para una línea de órdenes de Windows: las barras finales se duplican para que no escapen la comilla.
pub fn entrecomillar(t: &str) -> String {
    let barras = t.len() - t.trim_end_matches('\\').len();
    format!("\"{t}{}\"", "\\".repeat(barras))
}

/// `horario`: `{tipo: "diario"|"laborables"|"horas", hora: "07:00", cada: n}`.
pub fn disparador(horario: &Json) -> Result<String, String> {
    let hora = horario["hora"].as_str().unwrap_or("07:00");
    let valida = hora.split_once(':').is_some_and(|(h, m)| {
        h.len() == 2 && m.len() == 2 && h.parse::<u8>().is_ok_and(|h| h < 24) && m.parse::<u8>().is_ok_and(|m| m < 60)
    });
    if !valida {
        return Err("La hora debe tener el formato HH:MM.".into());
    }
    let (repeticion, calendario) = match horario["tipo"].as_str() {
        Some("diario") => (String::new(), "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>"),
        Some("laborables") => (
            String::new(),
            "<ScheduleByWeek><WeeksInterval>1</WeeksInterval><DaysOfWeek><Monday/><Tuesday/><Wednesday/><Thursday/><Friday/></DaysOfWeek></ScheduleByWeek>",
        ),
        Some("horas") => {
            let n = horario["cada"].as_u64().filter(|n| (1..=23).contains(n)).ok_or("Indica cada cuántas horas (de 1 a 23).")?;
            (format!("<Repetition><Interval>PT{n}H</Interval><Duration>P1D</Duration></Repetition>"), "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>")
        }
        _ => return Err("Elige cuándo actualizar.".into()),
    };
    Ok(format!("<CalendarTrigger>{repeticion}<StartBoundary>2026-01-01T{hora}:00</StartBoundary><Enabled>true</Enabled>{calendario}</CalendarTrigger>"))
}

fn usuario() -> String {
    let v = |n: &str| std::env::var(n).unwrap_or_default();
    format!("{}\\{}", v("USERDOMAIN"), v("USERNAME"))
}

pub fn xml(horario: &Json, exe: &Path, argumentos: &str) -> Result<String, String> {
    let (disparador, usuario) = (disparador(horario)?, escapar(&usuario()));
    let (exe, argumentos) = (escapar(&exe.to_string_lossy()), escapar(argumentos));
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Binam Data: actualización programada de un informe</Description></RegistrationInfo>
<Triggers>{disparador}</Triggers>
<Principals><Principal id="Author"><UserId>{usuario}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><Enabled>true</Enabled><ExecutionTimeLimit>PT1H</ExecutionTimeLimit></Settings>
<Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>{argumentos}</Arguments></Exec></Actions>
</Task>"#
    ))
}

fn schtasks(args: &[&str]) -> Result<Output, String> {
    let raiz = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut c = Command::new(Path::new(&raiz).join("System32").join("schtasks.exe"));
    c.args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // CREATE_NO_WINDOW
    c.output().map_err(|_| "No se pudo usar el Programador de tareas de Windows.".to_string())
}

fn exigir(args: &[&str], error: &str) -> Result<(), String> {
    if schtasks(args)?.status.success() {
        Ok(())
    } else {
        Err(error.to_string())
    }
}

pub fn crear(carpeta: &str, id: &str, xml: &str, temporal: &Path) -> Result<(), String> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::create_dir_all(temporal).map_err(|_| "No se pudo preparar la tarea.".to_string())?;
    let fichero = temporal.join(format!("tarea-{id}.xml"));
    std::fs::write(&fichero, bytes).map_err(|_| "No se pudo preparar la tarea.".to_string())?;
    let nombre = format!("{carpeta}{id}");
    if estado(carpeta, id)? == Estado::Ajena {
        return Err("Ya hay en Windows otra tarea con ese nombre que no creó Binam Data. No se ha tocado.".into());
    }
    let r = exigir(&["/Create", "/TN", &nombre, "/XML", &fichero.to_string_lossy(), "/F"], "Windows no permitió crear la tarea programada.");
    let _ = std::fs::remove_file(fichero);
    r
}

/// Fecha de la próxima ejecución tal como la escribe Windows; `None` si la tarea no existe.
pub fn proxima(carpeta: &str, id: &str) -> Option<String> {
    let o = schtasks(&["/Query", "/TN", &format!("{carpeta}{id}"), "/FO", "CSV", "/NH"]).ok()?;
    if !o.status.success() {
        return None;
    }
    let linea = String::from_utf8_lossy(&o.stdout);
    Some(linea.lines().next()?.split("\",\"").nth(1)?.to_string())
}

pub fn pausar(carpeta: &str, id: &str, pausar: bool) -> Result<(), String> {
    let modo = if pausar { "/DISABLE" } else { "/ENABLE" };
    exigir(&["/Change", "/TN", &format!("{carpeta}{id}"), modo], "No se pudo cambiar la tarea programada.")
}

pub fn lanzar(carpeta: &str, id: &str) -> Result<(), String> {
    exigir(&["/Run", "/TN", &format!("{carpeta}{id}")], "No se pudo ejecutar la tarea programada.")
}

#[derive(Debug, PartialEq, Eq)]
pub enum Estado {
    NoExiste,
    Propia,
    Ajena,
}

/// Distingue una tarea que no existe de un fallo al preguntar a Windows, y comprueba que la acción sea la de Binam Data.
pub fn estado(carpeta: &str, id: &str) -> Result<Estado, String> {
    let nombre = format!("{carpeta}{id}");
    let o = schtasks(&["/Query", "/TN", &nombre, "/XML"])?;
    if o.status.success() {
        // ASCII en lo que interesa; se quitan los ceros por si la salida es UTF-16
        let xml: Vec<u8> = o.stdout.into_iter().filter(|b| *b != 0).collect();
        let propia = String::from_utf8_lossy(&xml).contains(&format!("--actualizar-tarea {id}"));
        return Ok(if propia { Estado::Propia } else { Estado::Ajena });
    }
    let todas = schtasks(&["/Query", "/FO", "CSV", "/NH"])?;
    let lista = String::from_utf8_lossy(&todas.stdout);
    if todas.status.success() && !lista.to_lowercase().contains(&format!("\"{}\"", nombre.to_lowercase())) {
        Ok(Estado::NoExiste)
    } else {
        Err("No se pudo consultar el Programador de tareas de Windows.".into())
    }
}

/// Quitar una tarea que no existe no es un error; una que no es de Binam Data se deja.
pub fn quitar(carpeta: &str, id: &str) -> Result<(), String> {
    if estado(carpeta, id)? != Estado::Propia {
        return Ok(());
    }
    exigir(&["/Delete", "/TN", &format!("{carpeta}{id}"), "/F"], "No se pudo quitar la tarea programada.")
}

/// Aviso de fallo en el área de notificación; permanece unos segundos y se retira.
#[cfg(windows)]
pub fn avisar(titulo: &str, texto: &str) {
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, LoadIconW, HWND_MESSAGE, IDI_WARNING};
    fn copiar(destino: &mut [u16], texto: &str) {
        let n = destino.len() - 1;
        for (d, c) in destino.iter_mut().zip(texto.encode_utf16().take(n)) {
            *d = c;
        }
    }
    let clase: Vec<u16> = "STATIC\0".encode_utf16().collect();
    // SAFETY: a message-only window of a system class; the icon data lives on this stack until NIM_DELETE.
    unsafe {
        let ventana = CreateWindowExW(0, clase.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
        if ventana.is_null() {
            return;
        }
        let mut n: NOTIFYICONDATAW = std::mem::zeroed();
        n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = ventana;
        n.uID = 1;
        n.uFlags = NIF_ICON | NIF_INFO;
        n.hIcon = LoadIconW(std::ptr::null_mut(), IDI_WARNING);
        n.dwInfoFlags = NIIF_WARNING;
        copiar(&mut n.szInfoTitle, titulo);
        copiar(&mut n.szInfo, texto);
        if Shell_NotifyIconW(NIM_ADD, &n) != 0 {
            std::thread::sleep(std::time::Duration::from_secs(8));
            Shell_NotifyIconW(NIM_DELETE, &n);
        }
        DestroyWindow(ventana);
    }
}

#[cfg(not(windows))]
pub fn avisar(_titulo: &str, _texto: &str) {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn xml_escapa_rutas_y_valida_el_horario() {
        let x = xml(&json!({"tipo": "horas", "hora": "07:30", "cada": 2}), Path::new(r"C:\Año & más\BinamData.exe"), r#"--datos "C:\a b""#).unwrap();
        assert!(x.contains(r"C:\Año &amp; más\BinamData.exe") && x.contains("--datos &quot;C:\\a b&quot;") && x.contains("PT2H"), "{x}");
        assert_eq!(entrecomillar(r"D:\"), r#""D:\\""#);
        assert_eq!(entrecomillar(r"C:\a b"), r#""C:\a b""#);
        assert!(x.contains("InteractiveToken") && x.contains("LeastPrivilege") && x.contains("IgnoreNew") && x.contains("StartWhenAvailable"));
        for malo in [json!({"tipo": "diario", "hora": "25:00"}), json!({"tipo": "horas", "cada": 0}), json!({"tipo": "x"})] {
            assert!(disparador(&malo).is_err(), "{malo}");
        }
    }
}
