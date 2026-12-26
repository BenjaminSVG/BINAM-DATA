use super::{process, transfer, Language, ScriptPolicy};
use crate::value::{Table, Value};
use std::fs;
use std::io::{self, Read};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub const MAX_VISUAL_ROWS: usize = 150_000;
pub const MAX_VISUAL_DIMENSION: u32 = 4096;
const MAX_PNG_BYTES: u64 = 32 << 20;
const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";

pub struct VisualImage {
    pub png: Vec<u8>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub millis: u64,
}

#[derive(Debug)]
pub struct VisualError {
    pub status: u16,
    pub message: String,
    pub stdout: String,
    pub stderr: String,
}

impl VisualError {
    fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    fn with_output(mut self, output: &process::Output) -> Self {
        self.stdout.clone_from(&output.stdout);
        self.stderr.clone_from(&output.stderr);
        self
    }

    fn io(e: io::Error) -> Self {
        Self::new(500, process::io_error(e).message)
    }
}

impl Language {
    fn visual_wrapper(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
            Self::Python => (
                "wrapper_visual.py",
                include_str!("wrapper_visual.py"),
                &["-I", "-B", "-X", "utf8", "wrapper_visual.py"],
            ),
            Self::R => (
                "wrapper_visual.R",
                include_str!("wrapper_visual.R"),
                &["--vanilla", "wrapper_visual.R"],
            ),
        }
    }

    pub fn visual_policy(self, policy: &ScriptPolicy) -> Result<(), VisualError> {
        if self.interpreter(policy).enabled {
            return Ok(());
        }
        let label = self.label();
        Err(VisualError::new(
            403,
            format!(
                "Scripting de {label} desactivado. Actívalo en Opciones > Scripting de {label}."
            ),
        ))
    }

    fn interpreter(self, policy: &ScriptPolicy) -> &super::Interpreter {
        match self {
            Self::Python => &policy.python,
            Self::R => &policy.r,
        }
    }
}

pub fn run_visual(
    policy: &ScriptPolicy,
    language: Language,
    script: &str,
    dataset: Table,
    width: u32,
    height: u32,
    dpi: u32,
) -> Result<VisualImage, VisualError> {
    language.visual_policy(policy)?;
    if dataset.rows.len() > MAX_VISUAL_ROWS {
        return Err(VisualError::new(400, "El dataset supera 150 000 filas."));
    }
    if !(1..=MAX_VISUAL_DIMENSION).contains(&width)
        || !(1..=MAX_VISUAL_DIMENSION).contains(&height)
        || !(1..=600).contains(&dpi)
    {
        return Err(VisualError::new(
            400,
            "Tamaño o DPI del visual fuera de rango.",
        ));
    }
    let label = language.label();
    let exe = language
        .interpreter(policy)
        .home
        .as_deref()
        .and_then(|home| language.executable(home))
        .ok_or_else(|| {
            VisualError::new(
                400,
                format!(
            "No se encontró el intérprete de {label}: elígelo en Opciones > Scripting de {label}."
        ),
            )
        })?;
    let start = Instant::now();
    let workspace = process::Workspace::new().map_err(VisualError::io)?;
    let dir = workspace.path();
    transfer::write_input(
        dir,
        script,
        &[("dataset".into(), Value::Table(Rc::new(dataset)))],
        false,
    )
    .map_err(|e| VisualError::new(400, e.message))?;
    let (name, wrapper, flags) = language.visual_wrapper();
    fs::write(dir.join(name), [language.input_loader(), wrapper].concat())
        .map_err(VisualError::io)?;
    let dimensions = [width, height, dpi].map(|value| value.to_string());
    let args: Vec<_> = flags
        .iter()
        .copied()
        .chain(dimensions.iter().map(String::as_str))
        .collect();
    let timeout = Duration::from_secs(policy.timeout_seconds.clamp(1, 600));
    let output = process::run_capture(
        &exe,
        &args,
        dir,
        timeout,
        matches!(language, Language::Python),
    )
    .map_err(|e| VisualError::new(500, e.message))?;
    if let Some(failure) = &output.failure {
        return Err(VisualError::new(408, &failure.message).with_output(&output));
    }
    if !output.success {
        let diagnostic = if output.stderr.trim().is_empty() {
            &output.stdout
        } else {
            &output.stderr
        };
        return Err(VisualError::new(
            422,
            format!("{label}: el script salió con error.\n{diagnostic}"),
        )
        .with_output(&output));
    }
    let path = dir.join("visual.png");
    let metadata = match fs::symlink_metadata(&path) {
        Ok(info) => info,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let hint = match language {
                Language::Python => "llama a plt.show()",
                Language::R => "dibuja un gráfico en R",
            };
            return Err(VisualError::new(
                422,
                format!("El script no ha producido ninguna imagen: {hint}."),
            )
            .with_output(&output));
        }
        Err(e) => return Err(VisualError::io(e).with_output(&output)),
    };
    let invalid = || {
        VisualError::new(
            422,
            "PNG inválido, demasiado grande o con dimensiones incorrectas.",
        )
        .with_output(&output)
    };
    if !metadata.is_file() || metadata.len() > MAX_PNG_BYTES {
        return Err(invalid());
    }
    let mut png = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_PNG_BYTES + 1).read_to_end(&mut png))
        .map_err(|e| VisualError::io(e).with_output(&output))?;
    if png.len() as u64 > MAX_PNG_BYTES
        || !png.starts_with(PNG_HEADER)
        || png.get(16..20) != Some(&width.to_be_bytes())
        || png.get(20..24) != Some(&height.to_be_bytes())
        || !png.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
    {
        return Err(invalid());
    }
    Ok(VisualImage {
        png,
        stdout: output.stdout,
        stderr: output.stderr,
        truncated: output.truncated,
        millis: start.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r_visual_wrapper_uses_dataset_and_png_device() {
        let (name, source, flags) = Language::R.visual_wrapper();
        assert_eq!(name, "wrapper_visual.R");
        assert_eq!(flags, ["--vanilla", name]);
        assert!(source.contains("load_inputs(scope)"));
        assert!(source.contains("unique(scope$dataset)"));
        assert!(source.contains("grDevices::png(output, width = size[1L], height = size[2L]"));
        assert!(source.contains("grDevices::dev.off(target)"));
    }
}
