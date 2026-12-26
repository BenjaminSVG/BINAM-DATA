use super::failure;
use crate::value::{MError, R};
use zeroize::Zeroizing;

#[cfg(windows)]
mod windows;

// The TDS SSPI token uses a 16-bit byte count.
pub(super) const MAX_TOKEN: usize = u16::MAX as usize - 1;

pub(super) struct Step {
    pub token: Zeroizing<Vec<u8>>,
    pub complete: bool,
}

pub(super) trait Context {
    fn step(&mut self, challenge: Option<&mut [u8]>) -> R<Step>;
}

pub(super) fn failed() -> MError {
    failure("SQL Server Windows integrated authentication failed.")
}

#[cfg(test)]
type TestProvider = fn(&str) -> Box<dyn Context>;

#[cfg(test)]
thread_local! {
    pub(super) static TEST_PROVIDER: std::cell::Cell<Option<TestProvider>> =
        const { std::cell::Cell::new(None) };
}

pub(super) fn acquire(target: &str) -> R<Box<dyn Context>> {
    #[cfg(test)]
    if let Some(provider) = TEST_PROVIDER.with(std::cell::Cell::get) {
        return Ok(provider(target));
    }
    #[cfg(windows)]
    return Ok(Box::new(windows::Negotiate::acquire(target)?));
    #[cfg(not(windows))]
    {
        let _ = target;
        Err(failure(
            "SQL Server Windows integrated authentication requires Windows.",
        ))
    }
}
