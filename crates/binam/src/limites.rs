//! Memory, time and cancellation limits for one request. The process memory is watched instead of counting rows in every
//! function, so rows, texts, keys and copies are all covered. A huge single allocation can still get ahead of the watcher.
//! All limits are proposals: not measured yet.

use std::sync::{atomic::Ordering, mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const GIB: u64 = 1 << 30;
/// DAX of the assistant and MCP.
pub(crate) const DAX_MEMORY: u64 = 2 * GIB;
/// File loads of MCP.
pub(crate) const LOAD_MEMORY: u64 = 4 * GIB;
pub(crate) const LOAD_TIMEOUT: Duration = Duration::from_secs(120);
pub(crate) const COLUMN_TIMEOUT: Duration = Duration::from_secs(20);
pub(crate) const MEMORY_MESSAGE: &str = "La consulta necesita demasiada memoria. Agrupa por menos columnas o filtra antes.";
const PERIOD: Duration = Duration::from_millis(50);

/// (private bytes of this process, available physical memory); None = unknown, no limit.
type Reader = Arc<dyn Fn() -> Option<(u64, u64)> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Presupuesto {
    reader: Reader,
    /// Private bytes above which the budget is spent.
    limit: u64,
}

impl Presupuesto {
    /// `tope` bytes above the current usage, never more than half of the available memory.
    pub(crate) fn nuevo(tope: u64) -> Self {
        Self::con_lector(tope, Arc::new(process_memory))
    }

    fn con_lector(tope: u64, reader: Reader) -> Self {
        let limit = reader().map_or(u64::MAX, |(used, free)| used.saturating_add(tope.min(free / 2)));
        Self { reader, limit }
    }

    pub(crate) fn agotado(&self) -> bool {
        (self.reader)().is_some_and(|(used, _)| used > self.limit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Motivo {
    Memoria,
    Plazo,
    Cancelado,
}

/// Runs `f` on this thread while another one watches; DAX, M and DirectQuery see the cancellation.
/// With a reason the result is discarded even if `f` returned: some loaders turn a table's error into a warning.
pub(crate) fn vigilar<T>(
    presupuesto: Presupuesto,
    plazo: Option<Duration>,
    cancelado: &(dyn Fn() -> bool + Sync),
    f: impl FnOnce() -> T,
) -> Result<T, Motivo> {
    let cancel = pq_m::OutboundCancel::default();
    let motive = Mutex::new(None);
    let deadline = plazo.map(|p| Instant::now() + p);
    let check = || {
        let now = if cancelado() {
            Motivo::Cancelado
        } else if deadline.is_some_and(|d| Instant::now() >= d) {
            Motivo::Plazo
        } else if presupuesto.agotado() {
            Motivo::Memoria
        } else {
            return;
        };
        motive.lock().unwrap().get_or_insert(now);
        cancel.cancel();
    };
    let result = std::thread::scope(|scope| {
        // dropping `done` (also on panic) stops the watcher at once
        let (done, stop) = mpsc::channel::<()>();
        let check = &check;
        scope.spawn(move || {
            while stop.recv_timeout(PERIOD) == Err(mpsc::RecvTimeoutError::Timeout) {
                check();
            }
        });
        check();
        let flag = cancel.flag();
        let result = pq_m::with_cancel(&cancel, || {
            dax_eval::with_eval_interrupt(
                move || flag.load(Ordering::Relaxed),
                || crate::dq::with_request_cancel(cancel.clone(), f),
            )
        });
        drop(done);
        result
    });
    check();
    let reason = *motive.lock().unwrap();
    match reason {
        Some(m) => Err(m),
        None => Ok(result),
    }
}

#[cfg(windows)]
fn process_memory() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::{ProcessStatus::*, SystemInformation::*, Threading::GetCurrentProcess};
    // SAFETY: both structures are plain data, sized as declared, and outlive the calls.
    unsafe {
        let mut process: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mut system: MEMORYSTATUSEX = std::mem::zeroed();
        system.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), (&mut process as *mut PROCESS_MEMORY_COUNTERS_EX).cast(), size) == 0
            || GlobalMemoryStatusEx(&mut system) == 0
        {
            return None;
        }
        Some((process.PrivateUsage as u64, system.ullAvailPhys))
    }
}

#[cfg(not(windows))]
fn process_memory() -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    fn fake(used: &Arc<AtomicU64>, tope: u64) -> Presupuesto {
        let used = used.clone();
        Presupuesto::con_lector(tope, Arc::new(move || Some((used.load(Ordering::Relaxed), 1000))))
    }

    fn until(done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn budget_is_growth_capped_at_half_of_the_free_memory() {
        let used = Arc::new(AtomicU64::new(100));
        let budget = fake(&used, 10_000);
        used.store(600, Ordering::Relaxed);
        assert!(!budget.agotado());
        used.store(601, Ordering::Relaxed);
        assert!(budget.agotado());
    }

    #[test]
    fn every_reason_discards_the_result_and_the_next_call_works() {
        let used = Arc::new(AtomicU64::new(0));
        let never = || false;
        let budget = fake(&used, 100);
        let memory = vigilar(budget, None, &never, || {
            used.store(500, Ordering::Relaxed);
            "ok"
        });
        assert_eq!(memory, Err(Motivo::Memoria));
        used.store(0, Ordering::Relaxed);
        let late = vigilar(fake(&used, 100), Some(Duration::ZERO), &never, || "ok");
        assert_eq!(late, Err(Motivo::Plazo));
        let cancelled = vigilar(fake(&used, 100), None, &|| true, || "ok");
        assert_eq!(cancelled, Err(Motivo::Cancelado));
        assert_eq!(vigilar(fake(&used, 100), None, &never, || "ok"), Ok("ok"));
    }

    #[test]
    fn the_watcher_cancels_m_while_it_runs() {
        let used = Arc::new(AtomicU64::new(0));
        let grow = used.clone();
        let result = vigilar(fake(&used, 100), None, &|| false, move || {
            grow.store(500, Ordering::Relaxed);
            until(|| pq_m::eval_str("1").is_err());
        });
        assert_eq!(result, Err(Motivo::Memoria));
    }
}
