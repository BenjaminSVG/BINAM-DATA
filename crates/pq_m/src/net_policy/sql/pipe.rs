//! Named pipes to SQL Server instances on this computer (LocalDB, SQL Express).

use super::*;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};

/// The pipe of a local `SERVER\instance`, when the instance has named pipes enabled.
pub(super) fn local_instance(instance: &str) -> Option<String> {
    let path = format!(r"\\.\pipe\MSSQL${instance}\sql\query");
    std::fs::metadata(&path).is_ok().then_some(path)
}

/// `np:\\.\pipe\LOCALDB#XXXXXXXX\tsql\query` wherever it is in the localized output.
fn pipe_in(output: &str) -> Option<String> {
    let start = output.find(r"np:\\.\pipe\LOCALDB#")? + 3;
    Some(output[start..].lines().next()?.trim().to_owned())
}

/// Ask `SqlLocalDB.exe`, starting the instance when it is stopped.
#[cfg(windows)]
pub(super) fn localdb(instance: &str) -> R<String> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    // Only the installed tool is run, never one found through PATH.
    let tool = std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .and_then(|root| {
            std::fs::read_dir(std::path::Path::new(&root).join("Microsoft SQL Server"))
                .ok()?
                .filter_map(|entry| {
                    let entry = entry.ok()?;
                    let version: u32 = entry.file_name().to_str()?.parse().ok()?;
                    let tool = entry.path().join(r"Tools\Binn\SqlLocalDB.exe");
                    tool.is_file().then_some((version, tool))
                })
                .max()
        })
        .ok_or_else(|| fail("SQL Server LocalDB is not installed."))?
        .1;
    let run = |action: &str| {
        std::process::Command::new(&tool)
            .args([action, instance])
            .creation_flags(NO_WINDOW)
            .output()
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let info = || run("info").as_deref().and_then(pipe_in);
    info()
        .or_else(|| {
            run("start");
            info()
        })
        .ok_or_else(|| fail("The LocalDB instance does not exist or could not be started."))
}

#[cfg(not(windows))]
pub(super) fn localdb(_: &str) -> R<String> {
    Err(fail("SQL Server LocalDB requires Windows."))
}

pub(super) struct PipeStream {
    file: std::fs::File,
    pub(super) deadline: Instant,
    cancel: Option<OutboundCancel>,
}

impl PipeStream {
    pub(super) fn connect(
        path: &str,
        deadline: Instant,
        cancel: Option<OutboundCancel>,
    ) -> R<Self> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // SECURITY_IDENTIFICATION: the server must not act as this user.
            options.security_qos_flags(0x0001_0000);
        }
        loop {
            match options.open(path) {
                Ok(file) => {
                    return Ok(Self {
                        file,
                        deadline,
                        cancel,
                    })
                }
                // ERROR_PIPE_BUSY: every pipe instance is taken for a moment.
                Err(e) if e.raw_os_error() == Some(231) && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => return Err(fail("Could not open the SQL Server named pipe.")),
            }
        }
    }

    fn check(&self) -> io::Result<()> {
        if self.cancel.as_ref().is_some_and(OutboundCancel::cancelled) {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        if Instant::now() >= self.deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }

    /// Block until there is something to read, so the deadline and cancel apply.
    #[cfg(windows)]
    fn wait(&self) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        let mut pause = Duration::ZERO;
        loop {
            self.check()?;
            let mut available = 0;
            // SAFETY: the handle is owned by `file`; only the byte count is requested.
            let ok = unsafe {
                PeekNamedPipe(
                    self.file.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            if available > 0 {
                return Ok(());
            }
            std::thread::sleep(pause);
            pause = (pause + Duration::from_micros(200)).min(Duration::from_millis(10));
        }
    }

    #[cfg(not(windows))]
    fn wait(&self) -> io::Result<()> {
        self.check()
    }
}

impl Read for PipeStream {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        self.wait()?;
        self.file.read(out)
    }
}

impl Write for PipeStream {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.file.write(data)
    }

    // `File::flush` is a no-op; FlushFileBuffers would wait for the server.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Accepts the server certificate of a local pipe; signatures are still checked.
#[derive(Debug)]
pub(super) struct LocalPipeCert(pub(super) Arc<CryptoProvider>);

impl ServerCertVerifier for LocalPipeCert {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.0.signature_verification_algorithms;
        verify_tls12_signature(message, cert, signature, algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.0.signature_verification_algorithms;
        verify_tls13_signature(message, cert, signature, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_and_localized_output() {
        for (server, origin) in [
            (r"(localdb)\MSSQLLocalDB", r"tds://(localdb)\mssqllocaldb"),
            (r"(LocalDB)\v11.0", r"tds://(localdb)\v11.0"),
            (r".\SQLEXPRESS", r"tds://localhost\sqlexpress"),
            (r"SRV.example\Ventas", r"tds://srv.example\ventas"),
            (r"srv\Ventas,1500", "tds://srv:1500"),
        ] {
            assert_eq!(sql_origin(server).unwrap(), origin);
            let again = origin.strip_prefix("tds://").unwrap();
            assert_eq!(sql_origin(again).unwrap(), origin);
        }
        for bad in [r"(localdb)\", r"a\b\c", r"(localdb)\x y", r"h:1\i", r"(localdb)\i,1"] {
            assert!(sql_origin(bad).is_err(), "{bad}");
        }
        let output = "Nombre: x\r\nCanalización: np:\\\\.\\pipe\\LOCALDB#1A\\tsql\\query\r\n";
        assert_eq!(pipe_in(output).as_deref(), Some(r"\\.\pipe\LOCALDB#1A\tsql\query"));
    }
}
