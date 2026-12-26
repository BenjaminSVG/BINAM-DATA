//! Las decisiones del usuario sobre el conector (docs/PLAN-MCP.md §10, confirmadas el 2026-12-24) viven SOLO aqui.
//! Para endurecerlas basta cambiar las constantes.

use super::paths::Root;
use std::path::PathBuf;

/// Decision 1: carpetas de lectura (mas estricto: `&[]`, solo la carpeta de trabajo `Documentos\Binam Data`).
const READ_FOLDERS: &[Folder] = &[Folder::Documents, Folder::Desktop, Folder::Downloads];
/// Decision 2: `true` = solo esquema (sin `run_dax` ni valores de ejemplo).
const SCHEMA_ONLY: bool = false;
/// Decision 3: la IA puede pedir abrir Binam Data al guardar (`save` con `open: true`).
const ALLOW_OPEN: bool = true;

#[derive(Clone, Copy)]
enum Folder {
    Documents,
    Desktop,
    Downloads,
}

pub(crate) struct Config {
    pub read: Vec<Root>,
    pub write: Vec<Root>,
    /// Destino de `save` sin ruta.
    pub work: PathBuf,
    pub schema_only: bool,
    pub allow_open: bool,
    /// `--ocultar Tabla[Columna]`: se tratan como columnas sensibles.
    pub hidden: Vec<String>,
}

impl Config {
    /// `--carpeta <ruta>` (lectura y escritura; la primera pasa a ser la de trabajo), `--solo-esquema`, `--ocultar <ref>`.
    pub fn from_args(args: &[String]) -> Result<Self, String> {
        let mut extra = Vec::new();
        let mut hidden = Vec::new();
        let mut schema_only = SCHEMA_ONLY;
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--solo-esquema" => schema_only = true,
                "--carpeta" => {
                    let dir = PathBuf::from(it.next().ok_or("--carpeta necesita una ruta")?);
                    if !dir.is_absolute() || !dir.is_dir() {
                        return Err(format!("--carpeta: no es una carpeta absoluta existente: {}", dir.display()));
                    }
                    extra.push(dir);
                }
                "--ocultar" => hidden.push(it.next().ok_or("--ocultar necesita Tabla[Columna]")?.clone()),
                other => return Err(format!("opción desconocida: {other}")),
            }
        }
        let documents = known(Folder::Documents);
        let own = documents.as_ref().map(|d| d.join("Binam Data"));
        let work = extra.first().cloned().or_else(|| own.clone()).ok_or("no se encontró la carpeta Documentos; usa --carpeta")?;
        let mut read: Vec<PathBuf> = READ_FOLDERS.iter().filter_map(|f| known(*f)).collect();
        read.extend(own.clone());
        read.extend(extra.clone());
        let mut write = extra;
        write.extend(own);
        // las raices se fijan aqui: si despues una se convierte en un enlace a otra carpeta, no la sigue
        let read = super::paths::fix(read);
        let write = super::paths::fix(write);
        // la de trabajo se usa por su ruta real: ningun recorrido puede pasar por un enlace
        let work = super::paths::fix(vec![work.clone()]).pop().map_or(work, |r| r.shown);
        Ok(Config { read, write, work, schema_only, allow_open: ALLOW_OPEN, hidden })
    }
}

#[cfg(windows)]
fn known(folder: Folder) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, SHGetKnownFolderPath};
    let id = match folder {
        Folder::Documents => &FOLDERID_Documents,
        Folder::Desktop => &FOLDERID_Desktop,
        Folder::Downloads => &FOLDERID_Downloads,
    };
    let mut raw = std::ptr::null_mut();
    // SAFETY: `raw` recibe una cadena terminada en cero que se libera con CoTaskMemFree.
    unsafe {
        let hr = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw);
        let path = (hr >= 0 && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(raw, len)))
        });
        CoTaskMemFree(raw.cast());
        path
    }
}

#[cfg(not(windows))]
fn known(folder: Folder) -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join(match folder {
        Folder::Documents => "Documents",
        Folder::Desktop => "Desktop",
        Folder::Downloads => "Downloads",
    }))
}
