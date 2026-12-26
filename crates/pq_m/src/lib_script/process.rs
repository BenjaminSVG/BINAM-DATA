#[cfg(windows)]
#[path = "process_windows.rs"]
mod windows;

use super::error;
use crate::value::{MError, R};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LOG_BYTES: usize = 16 * 1024;

pub(super) struct Workspace(PathBuf);

impl Workspace {
    pub(super) fn new() -> io::Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!("binam-script-{}-{id}", std::process::id()));
            #[cfg(not(windows))]
            let created = {
                #[allow(unused_mut)]
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(&path)
            };
            #[cfg(windows)]
            let created = windows::create_private_dir(&path);
            match created {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn io_error(e: io::Error) -> MError {
    error(format!("Error de E/S al ejecutar el intérprete: {e}"))
}

pub(super) struct Output {
    pub(super) success: bool,
    pub(super) stdout: String,
    pub(super) stderr: String,
    pub(super) truncated: bool,
    pub(super) failure: Option<MError>,
}

#[derive(Default)]
struct Log {
    bytes: Vec<u8>,
    truncated: bool,
}

impl Log {
    fn text(&self) -> String {
        let mut text = String::from_utf8_lossy(&self.bytes).into_owned();
        if self.truncated {
            text.push_str("\n[registro truncado]\n");
        }
        text
    }
}

fn capture(
    mut pipe: impl Read + Send + 'static,
) -> io::Result<(Arc<Mutex<Log>>, std::thread::JoinHandle<()>)> {
    let log = Arc::new(Mutex::new(Log::default()));
    let target = log.clone();
    let thread = std::thread::Builder::new()
        .name("binam-script-log".into())
        .spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n @ 1..) = pipe.read(&mut buffer) {
                let mut log = target.lock().unwrap();
                let keep = n.min(LOG_BYTES - log.bytes.len());
                log.bytes.extend_from_slice(&buffer[..keep]);
                log.truncated |= n > keep;
            }
        })?;
    Ok((log, thread))
}

#[cfg(unix)]
struct ProcessGroup(i32);

#[cfg(unix)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        unsafe {
            kill(-self.0, 9);
        }
    }
}

pub(super) fn run(exe: &Path, flags: &[&str], dir: &Path, timeout: Duration) -> R<Output> {
    let mut output = run_capture(exe, flags, dir, timeout, false)?;
    match output.failure.take() {
        Some(error) => Err(error),
        None => Ok(output),
    }
}

pub(super) fn run_capture(
    exe: &Path,
    flags: &[&str],
    dir: &Path,
    timeout: Duration,
    use_agg: bool,
) -> R<Output> {
    crate::eval::check_cancel()?;
    let mut command = Command::new(exe);
    command
        .args(flags)
        .current_dir(dir)
        .env_clear()
        .env("TEMP", dir)
        .env("TMP", dir)
        .env("TMPDIR", dir)
        .env("MPLCONFIGDIR", dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if use_agg {
        command.env("MPLBACKEND", "Agg");
    }
    // These Windows paths are needed by the loader and Python virtual environments.
    for name in ["SystemRoot", "WINDIR"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000004); // CREATE_NO_WINDOW | CREATE_SUSPENDED
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(io_error)?;
    #[cfg(windows)]
    let job = match windows::Job::attach_and_resume(&child) {
        Ok(job) => job,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io_error(e));
        }
    };
    #[cfg(unix)]
    let group = ProcessGroup(child.id() as i32);
    let deadline = Instant::now() + timeout;
    let result = (|| {
        let (stdout, out_reader) = capture(child.stdout.take().unwrap()).map_err(io_error)?;
        let (stderr, err_reader) = capture(child.stderr.take().unwrap()).map_err(io_error)?;
        let status = loop {
            if let Err(cancelled) = crate::eval::check_cancel() {
                break (false, Some(cancelled));
            }
            if let Some(status) = child.try_wait().map_err(io_error)? {
                break (status.success(), None);
            }
            if Instant::now() >= deadline {
                break (
                    false,
                    Some(error(format!(
                        "El script superó el tiempo límite ({} s).",
                        timeout.as_secs()
                    ))),
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        #[cfg(windows)]
        drop(job);
        #[cfg(unix)]
        drop(group);
        let (success, mut failure) = status;
        if failure.is_some() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // Give the readers a bounded interval to drain the closed pipes after a timeout.
        let drain_deadline = if failure.is_some() {
            Instant::now() + Duration::from_millis(100)
        } else {
            deadline
        };
        while !(out_reader.is_finished() && err_reader.is_finished())
            && Instant::now() < drain_deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        if failure.is_none() && !(out_reader.is_finished() && err_reader.is_finished()) {
            failure = Some(error(
                "El intérprete dejó abiertos los canales de salida hasta el tiempo límite.",
            ));
        }
        let stdout = stdout.lock().unwrap();
        let stderr = stderr.lock().unwrap();
        Ok(Output {
            success,
            stdout: stdout.text(),
            stderr: stderr.text(),
            truncated: stdout.truncated || stderr.truncated,
            failure,
        })
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
