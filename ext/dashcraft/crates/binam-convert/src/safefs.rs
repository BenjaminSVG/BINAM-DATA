//! Bounded, symlink-refusing file access. Every read of the converter goes through [`Guard`].

use crate::error::{ConvError, Res};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Largest single file read (16 MiB).
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Largest total of bytes read in one run (64 MiB).
pub const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
/// Deepest directory nesting below the root.
pub const MAX_DEPTH: usize = 16;
/// Most files/directories visited in one run (same figure as TMDL's own file limit).
pub const MAX_ENTRIES: usize = pbi_tmdl::MAX_FILES;

/// One directory entry (never a symbolic link).
#[derive(Debug, Clone)]
pub struct Entry {
    /// File name.
    pub name: String,
    /// Full path.
    pub path: PathBuf,
    /// Directory or regular file.
    pub is_dir: bool,
}

/// Access limits for one run.
#[derive(Debug)]
pub struct Guard {
    root: PathBuf,
    /// `root` normalised lexically (no `.`/`..`), used for containment checks
    nroot: PathBuf,
    total: u64,
    visited: usize,
}

/// Lexically normalises a path (resolves `.` and `..` without touching the disk).
fn normalize(p: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

impl Guard {
    /// `root` is the directory every path must stay inside.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            nroot: normalize(root).unwrap_or_else(|| root.to_path_buf()),
            total: 0,
            visited: 0,
        }
    }

    /// The root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Path relative to the root, `/`-separated.
    pub fn rel(&self, p: &Path) -> String {
        let np = normalize(p).unwrap_or_else(|| p.to_path_buf());
        let r = np.strip_prefix(&self.nroot).unwrap_or(&np);
        r.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Resolves `rel` (may contain `..`) against `base`; the result must stay inside the root,
    /// be relative, and none of its components below the root may be a symbolic link.
    pub fn resolve(&self, base: &Path, rel: &str) -> Res<PathBuf> {
        let rp = Path::new(rel);
        if rp.is_absolute() || rp.has_root() || rp.components().any(|c| matches!(c, Component::Prefix(_))) {
            return Err(ConvError::limit(format!("absolute reference rejected: {rel}")));
        }
        let joined = normalize(&base.join(rp))
            .ok_or_else(|| ConvError::limit(format!("reference escapes the root: {rel}")))?;
        if !joined.starts_with(&self.nroot) {
            return Err(ConvError::limit(format!("reference escapes the project root: {rel}")));
        }
        self.no_links_below_root(&joined)?;
        Ok(joined)
    }

    fn no_links_below_root(&self, p: &Path) -> Res<()> {
        let tail = p.strip_prefix(&self.nroot).unwrap_or(p);
        let mut cur = self.nroot.clone();
        for c in tail.components() {
            cur.push(c.as_os_str());
            match fs::symlink_metadata(&cur) {
                Ok(m) if m.file_type().is_symlink() => {
                    return Err(ConvError::limit(format!("symbolic link not followed: {}", self.rel(&cur))));
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        Ok(())
    }

    fn visit(&mut self) -> Res<()> {
        self.visited += 1;
        if self.visited > MAX_ENTRIES {
            return Err(ConvError::limit(format!("more than {MAX_ENTRIES} files/directories")));
        }
        Ok(())
    }

    /// Refuses a symbolic link at `p` (the input path itself or an entry).
    pub fn refuse_link(&self, p: &Path) -> Res<fs::Metadata> {
        let m = fs::symlink_metadata(p).map_err(|e| io_err(p, &e))?;
        if m.file_type().is_symlink() {
            return Err(ConvError::limit(format!("symbolic link not followed: {}", p.display())));
        }
        Ok(m)
    }

    /// Reads a file within the per-file and total limits.
    pub fn read(&mut self, p: &Path) -> Res<Vec<u8>> {
        self.visit()?;
        let m = self.refuse_link(p)?;
        if !m.is_file() {
            return Err(ConvError::io(format!("not a regular file: {}", self.rel(p))));
        }
        if m.len() > MAX_FILE_BYTES {
            return Err(ConvError::limit(format!("{} is {} bytes, over the {MAX_FILE_BYTES} byte file limit", self.rel(p), m.len())));
        }
        if self.total + m.len() > MAX_TOTAL_BYTES {
            return Err(ConvError::limit(format!("total input over {MAX_TOTAL_BYTES} bytes")));
        }
        let bytes = fs::read(p).map_err(|e| io_err(p, &e))?;
        // the file may have grown since the metadata call
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(ConvError::limit(format!("{} is over the file limit", self.rel(p))));
        }
        self.total += bytes.len() as u64;
        Ok(bytes)
    }

    /// Lists a directory (sorted by name). A symbolic link inside is an error (code 5).
    pub fn list(&mut self, dir: &Path) -> Res<Vec<Entry>> {
        self.visit()?;
        self.refuse_link(dir)?;
        let mut out = Vec::new();
        for e in fs::read_dir(dir).map_err(|e| io_err(dir, &e))? {
            let e = e.map_err(|e| io_err(dir, &e))?;
            let ft = e.file_type().map_err(|e| io_err(dir, &e))?;
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_symlink() {
                return Err(ConvError::limit(format!("symbolic link not followed: {}", self.rel(&e.path()))));
            }
            out.push(Entry { name, path: e.path(), is_dir: ft.is_dir() });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        self.visited += out.len();
        if self.visited > MAX_ENTRIES {
            return Err(ConvError::limit(format!("more than {MAX_ENTRIES} files/directories")));
        }
        Ok(out)
    }

    /// Every regular file below `dir` (recursive, sorted), depth-limited.
    pub fn walk(&mut self, dir: &Path) -> Res<Vec<PathBuf>> {
        let mut out = Vec::new();
        self.walk_in(dir, 0, &mut out)?;
        Ok(out)
    }

    fn walk_in(&mut self, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Res<()> {
        if depth > MAX_DEPTH {
            return Err(ConvError::limit(format!("directories nested deeper than {MAX_DEPTH} levels at {}", self.rel(dir))));
        }
        for e in self.list(dir)? {
            if e.is_dir {
                self.walk_in(&e.path, depth + 1, out)?;
            } else {
                out.push(e.path);
            }
        }
        Ok(())
    }
}

/// Maps an I/O error to exit code 6 (or 3 when the path simply does not exist is the caller's call).
pub fn io_err(p: &Path, e: &std::io::Error) -> ConvError {
    ConvError::io(format!("{}: {e}", p.display()))
}
