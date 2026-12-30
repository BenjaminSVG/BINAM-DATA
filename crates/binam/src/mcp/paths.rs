//! Rutas que puede tocar el conector: absolutas, canonicas y dentro de las carpetas permitidas.

use std::path::{Path, PathBuf};

pub(crate) const READ_EXT: &[&str] = &["xlsx", "csv", "tsv", "binam", "openbi", "pbix", "pbit"];
pub(crate) const WRITE_EXT: &[&str] = &["binam", "pbix"];

#[derive(Debug)]
pub(crate) enum Refused {
    /// Sintaxis o extension no admitida.
    Invalid(String),
    Outside,
    Missing,
}

pub(crate) fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Sin UNC, dispositivos, flujos alternativos (`archivo:otro`), `..` ni nombres reservados.
fn check_syntax(text: &str, exts: &[&str]) -> Result<PathBuf, Refused> {
    let bad = |why: &str| Refused::Invalid(why.to_string());
    if text.chars().any(char::is_control) || text.starts_with(r"\\") || text.starts_with("//") {
        return Err(bad("No se admiten rutas de red ni de dispositivo."));
    }
    let path = PathBuf::from(text);
    if !path.is_absolute() {
        return Err(bad("La ruta debe ser absoluta."));
    }
    let after_drive = if text.as_bytes().get(1) == Some(&b':') { &text[2..] } else { text };
    if cfg!(windows) && after_drive.contains(':') {
        return Err(bad("No se admiten flujos alternativos (:)."));
    }
    for part in after_drive.split(['/', '\\']).filter(|p| !p.is_empty()) {
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
        if part == ".." || part == "." || part.ends_with('.') || part.ends_with(' ') || device {
            return Err(bad("La ruta contiene un componente no admitido."));
        }
    }
    if !exts.contains(&extension(&path).as_str()) {
        return Err(Refused::Invalid(format!("Extensión no admitida. Usa: .{}", exts.join(", ."))));
    }
    Ok(path)
}

/// Una carpeta autorizada: la ruta que se ofrece (ya sin enlaces) y a donde apuntaba al arrancar.
#[derive(Clone)]
pub(crate) struct Root {
    pub shown: PathBuf,
    real: PathBuf,
}

/// Fija las raices una sola vez. La que aun no existe (la de trabajo) se fija desde su carpeta padre.
pub(crate) fn fix(folders: Vec<PathBuf>) -> Vec<Root> {
    folders
        .into_iter()
        .filter_map(|shown| {
            let real = shown.canonicalize().ok().or_else(|| Some(shown.parent()?.canonicalize().ok()?.join(shown.file_name()?)))?;
            // si se escribio a traves de un enlace, desde ahora solo vale la ruta real (salvo red: `inside` la rechaza)
            let shown = if real.to_string_lossy().starts_with(r"\\?\UNC") { shown } else { plain(real.clone()) };
            Some(Root { shown, real })
        })
        .collect()
}

/// Politica de puntos de reanalisis: en ningun tramo, tampoco en las carpetas autorizadas, se admiten enlaces
/// simbolicos ni uniones (pueden llevar a la red o fuera). Los marcadores de OneDrive no son enlaces y pasan.
/// Se mira cada tramo antes de resolverlo.
fn no_links(path: &Path) -> Result<(), Refused> {
    let mut prefixes: Vec<&Path> = path.ancestors().collect();
    prefixes.reverse();
    for prefix in prefixes {
        if std::fs::symlink_metadata(prefix).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(Refused::Outside);
        }
    }
    Ok(())
}

/// Abre un archivo o carpeta ya validado. En Windows, mientras viva, ni el ni sus carpetas se pueden borrar ni
/// renombrar (no se comparte FILE_SHARE_DELETE); quien lo use debe volver a validar despues de abrirlo.
pub(crate) fn hold(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_WRITE; FILE_FLAG_BACKUP_SEMANTICS para poder abrir carpetas
        options.share_mode(3).custom_flags(0x0200_0000);
    }
    options.open(path)
}

fn inside(canonical: &Path, folders: &[Root]) -> bool {
    // una unidad de red mapeada se resuelve a `\\?\UNC\...`: fuera
    !canonical.to_string_lossy().starts_with(r"\\?\UNC") && folders.iter().any(|f| canonical.starts_with(&f.real))
}

/// Ruta canonica sin el prefijo `\\?\` (la entienden el motor M y el convertidor).
fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => path,
    }
}

pub(super) fn new_work_file(path: &Path, folders: &[Root]) -> Result<PathBuf, Refused> {
    let path = check_syntax(&path.to_string_lossy(), WRITE_EXT)?;
    no_links(&path)?;
    let dir = path.parent().ok_or(Refused::Missing)?;
    let parent = dir.parent().ok_or(Refused::Missing)?.canonicalize().map_err(|_| Refused::Missing)?;
    let target = parent.join(dir.file_name().ok_or(Refused::Missing)?).join(path.file_name().ok_or(Refused::Missing)?);
    if !inside(&target, folders) {
        return Err(Refused::Outside);
    }
    Ok(plain(target))
}

pub(super) fn local_folder(text: &str, write: bool) -> Result<Root, Refused> {
    let path = check_syntax(text, if write { WRITE_EXT } else { READ_EXT })?;
    no_links(&path)?;
    let dir = path.parent().ok_or(Refused::Missing)?;
    let real = dir.canonicalize().map_err(|_| Refused::Missing)?;
    let root = Root { shown: plain(real.clone()), real };
    if !inside(&root.real, std::slice::from_ref(&root)) {
        return Err(Refused::Outside);
    }
    Ok(root)
}

pub(crate) fn readable(text: &str, folders: &[Root]) -> Result<PathBuf, Refused> {
    let path = check_syntax(text, READ_EXT)?;
    no_links(&path)?;
    let canonical = path.canonicalize().map_err(|_| Refused::Missing)?;
    if !inside(&canonical, folders) {
        return Err(Refused::Outside);
    }
    // un enlace puede apuntar a otro tipo de archivo
    if !READ_EXT.contains(&extension(&canonical).as_str()) || !canonical.is_file() {
        return Err(Refused::Invalid("No es un archivo admitido.".into()));
    }
    Ok(plain(canonical))
}

/// Destino de escritura. La carpeta debe existir (salvo `create`, la de trabajo) y quedar dentro de las permitidas.
pub(crate) fn writable(text: &str, folders: &[Root], create: Option<&Path>) -> Result<PathBuf, Refused> {
    let path = check_syntax(text, WRITE_EXT)?;
    no_links(&path)?;
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Refused::Invalid("Falta el nombre del archivo.".into()));
    };
    if create.is_some_and(|c| c == dir) && !dir.exists() {
        // un solo nivel, y solo si desde el padre sigue cayendo en una raiz autorizada
        let real = dir.parent().and_then(|p| p.canonicalize().ok()).zip(dir.file_name()).map(|(p, n)| p.join(n));
        if !real.is_some_and(|r| inside(&r, folders)) {
            return Err(Refused::Outside);
        }
        std::fs::create_dir(dir).map_err(|_| Refused::Missing)?;
    }
    let dir = dir.canonicalize().map_err(|_| Refused::Missing)?;
    let mut target = dir.join(name);
    if let Ok(meta) = std::fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(Refused::Invalid("El destino no es un archivo normal.".into()));
        }
        target = target.canonicalize().map_err(|_| Refused::Missing)?;
    }
    if !inside(&target, folders) {
        return Err(Refused::Outside);
    }
    Ok(plain(target))
}

/// `nombre (2).ext`, `nombre (3).ext`... el primero libre.
pub(crate) fn free_name(path: &Path) -> PathBuf {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("informe").to_string();
    let ext = extension(path);
    (2..)
        .map(|i| path.with_file_name(format!("{stem} ({i}).{ext}")))
        .find(|p| !p.exists())
        .expect("siempre hay un nombre libre")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_paths_are_refused() {
        let dir = std::env::temp_dir().join(format!("binam_mcp_paths_{}", std::process::id()));
        let (inner, outer) = (dir.join("dentro"), dir.join("fuera"));
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir_all(&outer).unwrap();
        // en macOS la carpeta temporal pasa por un enlace
        #[cfg(unix)]
        let (dir, inner, outer) = {
            let dir = dir.canonicalize().unwrap();
            (dir.clone(), dir.join("dentro"), dir.join("fuera"))
        };
        std::fs::write(inner.join("a.csv"), "x\n1\n").unwrap();
        std::fs::write(outer.join("b.csv"), "x\n1\n").unwrap();
        let allow = fix(vec![inner.clone()]);
        let at = |p: PathBuf| p.to_string_lossy().into_owned();
        assert!(readable(&at(inner.join("a.csv")), &allow).is_ok());
        assert!(matches!(readable(&at(outer.join("b.csv")), &allow), Err(Refused::Outside)));
        for bad in [
            at(inner.join("..").join("fuera").join("b.csv")),
            r"\\servidor\recurso\a.csv".into(),
            r"\\.\PhysicalDrive0".into(),
            "//servidor/a.csv".into(),
            "a.csv".into(),
            format!("{}:oculto.csv", at(inner.join("a.csv"))),
            at(inner.join("CON.csv")),
            at(inner.join("a.txt")),
        ] {
            assert!(matches!(readable(&bad, &allow), Err(Refused::Invalid(_))), "{bad}");
        }
        assert!(writable(&at(inner.join("n.binam")), &allow, None).is_ok());
        assert!(matches!(writable(&at(outer.join("n.binam")), &allow, None), Err(Refused::Outside)));
        assert!(matches!(writable(&at(inner.join("n.csv")), &allow, None), Err(Refused::Invalid(_))));
        // union (junction) que sale de la carpeta: no necesita privilegios
        #[cfg(windows)]
        {
            let link = inner.join("salida");
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&link)
                .arg(&outer)
                .output()
                .is_ok_and(|o| o.status.success());
            if made {
                assert!(matches!(readable(&at(link.join("b.csv")), &allow), Err(Refused::Outside)));
                assert!(matches!(writable(&at(link.join("n.binam")), &allow, None), Err(Refused::Outside)));
                std::fs::remove_dir(&link).unwrap();
                // la raiz autorizada pasa a ser una union a otra carpeta: ya no vale
                std::fs::rename(&inner, dir.join("antes")).unwrap();
                let swapped = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&inner).arg(&outer)
                    .output().is_ok_and(|o| o.status.success());
                if swapped {
                    assert!(matches!(readable(&at(inner.join("b.csv")), &allow), Err(Refused::Outside)));
                    assert!(matches!(writable(&at(inner.join("n.binam")), &allow, None), Err(Refused::Outside)));
                    std::fs::remove_dir(&inner).unwrap();
                }
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
