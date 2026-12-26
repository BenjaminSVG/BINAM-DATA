//! Opt-in execution of user scripts in local interpreter processes.
mod cache;
mod process;
mod transfer;
mod visual;

pub use cache::ScriptCache;
pub use visual::{run_visual, VisualError, VisualImage, MAX_VISUAL_DIMENSION, MAX_VISUAL_ROWS};

use crate::value::{MError, Value, R};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[doc(hidden)]
pub fn probe_output(exe: &Path, flags: &[&str]) -> Option<String> {
    if !exe.is_absolute() || crate::lib_data::local_path(exe.to_str()?).is_err() {
        return None;
    }
    let workspace = process::Workspace::new().ok()?;
    let out = process::run(exe, flags, workspace.path(), Duration::from_secs(2)).ok()?;
    out.success.then_some(out.stdout)
}

pub(crate) const NAMES: &[&str] = &["Python.Execute", "R.Execute"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Python,
    R,
}

impl Language {
    fn input_loader(self) -> &'static str {
        match self {
            Self::Python => include_str!("lib_script/input.py"),
            Self::R => include_str!("lib_script/input.R"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Python => "Python",
            Self::R => "R",
        }
    }

    pub fn executable(self, home: &Path) -> Option<PathBuf> {
        if !home.is_absolute() || crate::lib_data::local_path(home.to_str()?).is_err() {
            return None;
        }
        let candidates: &[&str] = match (cfg!(windows), self) {
            (true, Self::Python) => &["python.exe", "Scripts/python.exe"],
            // bin/Rscript.exe is a launcher that needs PATH or COMSPEC, absent in the clean environment.
            (true, Self::R) => &["Rscript.exe", "bin/x64/Rscript.exe", "bin/Rscript.exe"],
            (false, Self::Python) => &["python3", "python", "bin/python3", "bin/python"],
            (false, Self::R) => &["Rscript", "bin/Rscript"],
        };
        candidates
            .iter()
            .map(|name| home.join(name))
            .find(|path| path.is_file())
    }

    pub fn version(self, home: &Path) -> Option<String> {
        let exe = self.executable(home)?;
        let dir = process::Workspace::new().ok()?;
        let run = process::run(&exe, &["--version"], dir.path(), Duration::from_secs(2)).ok()?;
        if !run.success {
            return None;
        }
        let text = if run.stdout.trim().is_empty() {
            run.stderr
        } else {
            run.stdout
        };
        let line = text.lines().next()?.trim();
        let prefix = match self {
            Self::Python => "Python ",
            Self::R => "Rscript",
        };
        line.starts_with(prefix)
            .then(|| line.chars().take(200).collect())
    }

    fn wrapper(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
            Self::Python => (
                "wrapper.py",
                include_str!("lib_script/wrapper.py"),
                &["-I", "-B", "wrapper.py"],
            ),
            Self::R => (
                "wrapper.R",
                include_str!("lib_script/wrapper.R"),
                &["--vanilla", "wrapper.R"],
            ),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Interpreter {
    pub enabled: bool,
    pub home: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptPolicy {
    pub python: Interpreter,
    pub r: Interpreter,
    pub timeout_seconds: u64,
    pub cache_ttl_seconds: u64,
}

impl Default for ScriptPolicy {
    fn default() -> Self {
        Self {
            python: Interpreter::default(),
            r: Interpreter::default(),
            timeout_seconds: 30,
            cache_ttl_seconds: 60,
        }
    }
}

thread_local! {
    static POLICY: RefCell<ScriptPolicy> = RefCell::new(ScriptPolicy::default());
    static CACHE: RefCell<Option<(ScriptCache, bool)>> = const { RefCell::new(None) };
    static PREVIEW: RefCell<Option<Preview>> = const { RefCell::new(None) };
}

struct Preview {
    confirmed: bool,
    inspect: bool,
    blocked: bool,
}

/// Apply an explicit, request-scoped grant. The flag also reports blocked calls
/// whose M error was caught by the query or embedded in a cell.
pub fn with_script_preview<T>(
    confirmed: bool,
    inspect: bool,
    run: impl FnOnce() -> T,
) -> (T, bool) {
    struct Restore(Option<Preview>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PREVIEW.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(PREVIEW.with(|slot| {
        slot.replace(Some(Preview {
            confirmed,
            inspect,
            blocked: false,
        }))
    }));
    let result = run();
    let blocked = PREVIEW.with(|slot| slot.borrow().as_ref().unwrap().blocked);
    (result, blocked)
}

/// Enable caching only inside explicitly allowed session evaluations.
pub fn with_script_cache<T>(
    cache: &ScriptCache,
    policy: &ScriptPolicy,
    revision: u64,
    refresh: bool,
    run: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<(ScriptCache, bool)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CACHE.with(|slot| slot.replace(self.0.take()));
        }
    }
    cache.prepare(policy, revision, refresh);
    let _restore = Restore(CACHE.with(|slot| slot.replace(Some((cache.clone(), refresh)))));
    with_script_policy(policy, run)
}

pub fn with_script_policy<T>(policy: &ScriptPolicy, run: impl FnOnce() -> T) -> T {
    struct Restore(ScriptPolicy);
    impl Drop for Restore {
        fn drop(&mut self) {
            POLICY.with(|slot| slot.replace(std::mem::take(&mut self.0)));
        }
    }
    let _restore = Restore(POLICY.with(|slot| slot.replace(policy.clone())));
    run()
}

fn error(message: impl Into<String>) -> MError {
    MError::new("Expression.Error", message)
}

pub(crate) fn call(name: &str, args: &[Value]) -> Option<R<Value>> {
    let language = match name {
        "Python.Execute" => Language::Python,
        "R.Execute" => Language::R,
        _ => return None,
    };
    Some(execute(language, args))
}

fn execute(language: Language, args: &[Value]) -> R<Value> {
    let policy = POLICY.with(|slot| slot.borrow().clone());
    let settings = match language {
        Language::Python => policy.python,
        Language::R => policy.r,
    };
    let label = language.label();
    let blocked = PREVIEW.with(|slot| {
        let mut preview = slot.borrow_mut();
        let Some(preview) = preview.as_mut() else {
            return false;
        };
        let blocked = if settings.enabled {
            !preview.confirmed
        } else {
            preview.inspect
        };
        preview.blocked |= blocked;
        blocked
    });
    if blocked {
        return Err(error("No evaluado: confirma la ejecución de scripts"));
    }
    if !settings.enabled {
        return Err(error(format!(
            "La ejecución de scripts de {label} está desactivada: actívala en Opciones > Scripting de {label}"
        )));
    }
    crate::lib_remote::arity(args.len(), 1, 2)?;
    let script = args[0].as_text()?;
    if script.is_empty() {
        return Err(error(
            "Esta consulta de base de datos nativa no se admite actualmente.",
        ));
    }
    let exe = settings.home.as_deref().and_then(|home| language.executable(home)).ok_or_else(|| {
        error(format!("No se encontró el intérprete de {label}: elígelo en Opciones > Scripting de {label}"))
    })?;
    let inputs = crate::lib_remote::record_opt(args, 1)?;
    let workspace = process::Workspace::new().map_err(process::io_error)?;
    let dir = workspace.path();
    transfer::write_input(
        dir,
        script,
        inputs.unwrap_or_default(),
        matches!(language, Language::Python),
    )?;
    let cache = CACHE.with(|slot| slot.borrow().clone());
    let ttl = Duration::from_secs(policy.cache_ttl_seconds.clamp(0, 600));
    let key = if cache.is_some() && !ttl.is_zero() {
        let budget = cache::ENTRY_BYTES.saturating_sub(script.len() + exe.as_os_str().len());
        transfer::read_small(&dir.join("input.tsv"), budget)?.map(|inputs| cache::Key {
            language,
            exe: exe.clone(),
            script: script.to_owned(),
            inputs,
        })
    } else {
        None
    };
    if crate::eval::time_left().is_some_and(|remaining| remaining.is_zero()) {
        return crate::eval::timeout_err(crate::eval::timeout_secs());
    }
    if let (Some((cache, false)), Some(key)) = (&cache, &key) {
        if let Some(output) = cache.get(key) {
            return transfer::decode_output(std::io::Cursor::new(output));
        }
    }
    let (wrapper_name, wrapper, flags) = language.wrapper();
    std::fs::write(
        dir.join(wrapper_name),
        [language.input_loader(), wrapper].concat(),
    )
    .map_err(process::io_error)?;
    let configured = Duration::from_secs(policy.timeout_seconds.clamp(1, 600));
    let timeout =
        crate::eval::time_left().map_or(configured, |remaining| remaining.min(configured));
    if timeout.is_zero() {
        return crate::eval::timeout_err(crate::eval::timeout_secs());
    }
    let output = process::run(&exe, flags, dir, timeout);
    if crate::eval::time_left().is_some_and(|remaining| remaining.is_zero()) {
        return crate::eval::timeout_err(crate::eval::timeout_secs());
    }
    let output = output?;
    if !output.success {
        let diagnostics = if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        };
        let truncated = if output.truncated && !diagnostics.contains("[registro truncado]") {
            "\n[registro truncado]"
        } else {
            ""
        };
        return Err(MError::new(
            "DataSource.Error",
            format!(
                "ADO.NET: {label} script error.\n<pi>{}{truncated}\n</pi>",
                diagnostics
                    .trim_end_matches(['\r', '\n'])
                    .replace("\r\n", "\n")
            ),
        ));
    }
    let buffer_limit = key.as_ref().map(|key| cache::ENTRY_BYTES - key.bytes());
    let (result, output) = transfer::read_output(dir, buffer_limit)?;
    if let (Some((cache, _)), Some(key), Some(output)) = (cache, key, output) {
        cache.insert(key, output, ttl);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::Language;

    #[test]
    fn r_wrapper_receives_user_source_as_a_separate_file() {
        let (name, source, args) = Language::R.wrapper();
        assert_eq!(name, "wrapper.R");
        assert_eq!(args, ["--vanilla", "wrapper.R"]);
        assert!(source.contains("new.env("));
        assert!(source.contains("parse(\"user-script.txt\", encoding = \"UTF-8\")"));
        assert!(source.contains("is.data.frame(frame)"));
        assert!(source.contains("ls(scope, all.names = TRUE, sorted = FALSE)"));
    }
}
