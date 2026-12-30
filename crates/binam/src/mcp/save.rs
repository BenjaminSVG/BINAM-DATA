//! `save`: `.binam` o `.pbix`, sin sobrescribir por accidente.

use super::paths::{self, Refused};
use super::tools::{arg, Fail, Outcome, Project};
use serde_json::{json, Value as Json};
use std::collections::hash_map::DefaultHasher;
use std::fs::File;
use std::hash::Hasher;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Identidad del archivo, tamaño y resumen del contenido: otro archivo que ocupe despues el mismo nombre, o el
/// mismo archivo cambiado, no es «el de esta sesion».
pub(crate) type Stamp = ((u64, u64), u64, u64);

/// Volumen e indice del archivo abierto.
#[cfg(windows)]
fn identity(file: &File) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    // SAFETY: estructura de enteros que rellena la llamada; el handle vive mientras `file`.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) };
    let index = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    (ok != 0).then(|| (u64::from(info.dwVolumeSerialNumber), index))
}

#[cfg(not(windows))]
fn identity(file: &File) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    file.metadata().ok().map(|m| (m.dev(), m.ino()))
}

fn stamp_of(file: &mut File) -> Option<Stamp> {
    let id = identity(file)?;
    let mut hash = DefaultHasher::new();
    let (mut buf, mut len) = (vec![0; 64 << 10], 0u64);
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            return Some((id, len, hash.finish()));
        }
        hash.write(&buf[..n]);
        len += n as u64;
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    stamp_of(&mut File::open(path).ok()?)
}

pub(super) type FileVersion = ((u64, u64), u64, std::time::SystemTime);

fn version(file: &File) -> Option<FileVersion> {
    let meta = file.metadata().ok()?;
    Some((identity(file)?, meta.len(), meta.modified().ok()?))
}

pub(super) fn file_version(path: &Path) -> Option<FileVersion> {
    version(&paths::hold(path).ok()?)
}

pub(super) fn file_stem(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    if clean.is_empty() { "informe".into() } else { clean.chars().take(80).collect() }
}

/// Lanza la ventana instalada junto al conector, sin shell y solo con la ruta recien guardada.
fn open_window(path: &Path) -> bool {
    let Some(exe) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("BinamData.exe"))) else {
        return false;
    };
    exe.is_file()
        && std::process::Command::new(exe).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
}

impl Project {
    pub(super) fn target(&self, args: &Json) -> Result<PathBuf, Fail> {
        let text = if args.is_object() && args.get("path").is_none() {
            self.config.work.join(format!("{}.binam", file_stem(&self.app.name))).to_string_lossy().into_owned()
        } else {
            arg(args, "path")?.to_string()
        };
        paths::writable(&text, &self.config.write, Some(&self.config.work)).map_err(|refused| match refused {
            Refused::Invalid(why) => Fail::new(why, "Guarda como .binam o .pbix con ruta absoluta."),
            Refused::Outside => Fail::new(format!("No se puede escribir en {text}."), "Guarda en una de estas carpetas.")
                .options(self.config.write.iter().map(|p| p.shown.display().to_string()).collect()),
            Refused::Missing => Fail::new(format!("La carpeta de {text} no existe."), "Usa una carpeta existente."),
        })
    }

    pub(crate) fn save(&mut self, args: &Json) -> Outcome {
        self.need_open()?;
        let mut path = self.target(args)?;
        let replace = args["replace"].as_bool() == Some(true);
        if replace && args["path"].as_str().is_none() {
            return Err(Fail::new("Para reemplazar hay que indicar el archivo.", "Envía path junto con replace, o quita replace."));
        }
        // sin ruta nunca se pisa nada: se usa un nombre libre
        if args.get("path").is_none() && path.exists() {
            path = paths::free_name(&path);
        }
        let shown = path.to_string_lossy().into_owned();
        let exists = path.exists();
        let pbix = paths::extension(&path) == "pbix";
        if pbix && self.app.proteccion.is_some() {
            return Err(Fail::new("El informe está protegido con contraseña y un .pbix saldría sin cifrar.", "Guarda como .binam."));
        }
        // la carpeta validada queda sujeta hasta terminar; se vuelve a validar ya con ella abierta
        let _folder = path.parent().and_then(|d| paths::hold(d).ok())
            .filter(|_| paths::writable(&shown, &self.config.write, None).ok().as_deref() == Some(path.as_path()))
            .ok_or_else(|| Fail::new("La carpeta de destino ha cambiado o está en uso.", "Vuelve a intentarlo o usa otra carpeta."))?;
        let confirmed = self.chat_replace.is_some() && self.chat_replace == file_version(&path);
        if self.chat_file && (exists != self.chat_replace.is_some() || (exists && !confirmed)) {
            return Err(Fail::new("El informe o el archivo cambió desde la propuesta.", "Pide una nueva propuesta."));
        }
        let before = if exists { stamp(&path) } else { None };
        if confirmed && self.chat_replace != file_version(&path) {
            return Err(Fail::new("El informe o el archivo cambió desde la propuesta.", "Pide una nueva propuesta."));
        }
        let own = before.is_some() && self.created.iter().any(|(p, s)| *p == path && *s == before);
        // `replace` lo escribe la IA y no basta: un archivo ajeno solo con el permiso que el usuario da en Binam Data
        if exists && !(replace && (confirmed || own || (!pbix && crate::network::NetworkSettings::mcp_replace_files()))) {
            let (why, fix) = if !replace {
                ("El archivo ya existe.", "Guarda con este otro nombre.")
            } else if pbix {
                ("Un .pbix que no creó esta sesión no se reemplaza.", "Guarda con este otro nombre.")
            } else {
                (
                    "No se reemplaza: el archivo no lo creó esta sesión y el usuario no lo ha permitido.",
                    "Guarda con este otro nombre. Si el usuario quiere sustituirlo, debe activar en Binam Data Archivo > Opciones > Seguridad > «Permitir que el conector MCP reemplace archivos». No puedes activarlo tú.",
                )
            };
            return Err(Fail::new(why, fix).options(vec![paths::free_name(&path).display().to_string()]));
        }
        // el archivo se guarda entero: si hay columnas sensibles, hace falta pedirlo a propósito
        let sensitive = !self.sensitive_columns().is_empty();
        // el permiso lo da el usuario en Binam Data; `include_sensitive` solo lo pide la IA y no basta
        if sensitive && !self.chat_sensitive && !crate::network::NetworkSettings::mcp_save_sensitive() {
            return Err(Fail::new(
                "No se guarda: el archivo incluiría datos marcados como sensibles y el usuario no lo ha permitido.",
                "Pide al usuario que, si quiere, active en Binam Data Archivo > Opciones > Seguridad > «Permitir que el conector MCP guarde datos sensibles». No puedes activarlo tú.",
            ));
        }
        if sensitive && args["include_sensitive"].as_bool() != Some(true) {
            return Err(Fail::new("El archivo incluiría datos marcados como sensibles.", "Pregunta al usuario y, si lo autoriza, repite con include_sensitive: true."));
        }
        let mut published = None;
        if pbix {
            let still_confirmed = || {
                paths::writable(&shown, &self.config.write, None).ok().as_deref() == Some(path.as_path())
                    && if exists { stamp(&path) == before } else { !path.exists() }
            };
            self.app.export_pbix_checked(&shown, exists, "", self.chat_file.then_some(&still_confirmed as &dyn Fn() -> bool))
                .map_err(|(status, _)| if self.chat_file && status == 409 {
                    Fail::new("El informe o el archivo cambió desde la propuesta.", "Pide una nueva propuesta.")
                } else {
                    Fail::new("No se pudo guardar como .pbix.", "Guarda como .binam, que conserva todo.")
                })?;
            published = stamp(&path);
        } else {
            let fail = |e: String| Fail::new(e, "Cierra el archivo o usa otro nombre.");
            let changed = "El archivo cambió mientras se guardaba; no se reemplaza.";
            if exists {
                // copia exclusiva y por bloques, desde el mismo archivo abierto que se comprueba
                let mut old = paths::hold(&path).map_err(|e| fail(e.to_string()))?;
                if before.is_none() || stamp_of(&mut old) != before {
                    return Err(fail(changed.into()));
                }
                old.rewind().map_err(|e| fail(e.to_string()))?;
                let mut backup = PathBuf::from(format!("{shown}.bak"));
                if std::fs::symlink_metadata(&backup).is_ok() {
                    backup = paths::free_name(&backup);
                }
                crate::pbix::publish_with(&backup.to_string_lossy(), false, |f| {
                    std::io::copy(&mut old, f).map(drop).map_err(|e| (500, e.to_string()))
                })
                .map_err(|(_, e)| fail(e))?;
            }
            let bytes = self.app.handle("GET", "/api/project", b"").body;
            crate::pbix::publish_with(&shown, exists, |f| {
                f.write_all(&bytes).map_err(|e| (500, e.to_string()))?;
                // ultima comprobacion, justo antes de renombrar encima
                if exists && stamp(&path) != before {
                    return Err((409, changed.to_string()));
                }
                // la identidad se toma del archivo escrito, no del nombre ya publicado
                let mut hash = DefaultHasher::new();
                hash.write(&bytes);
                published = identity(f).map(|id| (id, bytes.len() as u64, hash.finish()));
                Ok(())
            })
            .map_err(|(_, e)| fail(e))?;
        }
        self.created.retain(|(p, _)| *p != path);
        self.created.push((path.clone(), published));
        self.dirty = false;
        let mut out = json!({"path": shown, "como_abrirlo": "Ábrelo con Binam Data (Archivo > Abrir)."});
        if sensitive {
            out["aviso"] = json!("El archivo guardado sí contiene los datos marcados como sensibles.");
        }
        if args["open"].as_bool() == Some(true) {
            out["abierto"] = json!(self.config.allow_open && open_window(&path));
        }
        Ok(out)
    }
}
