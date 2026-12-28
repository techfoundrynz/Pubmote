//! Keeps the newest connectivity log lines in PSRAM, for the `diagnostics`
//! console command.
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use pm_core::log_ring::{Capture, Record};
use pm_hal::{
    Pool,
    heap::Buffer,
    log::{self, Output},
    sync::{Critical, Mutex},
};

pub const DIAGNOSTIC_LOG_CAPACITY: usize = 16 * 1024;

static CAPTURE: Mutex<Option<Capture<Buffer>>> = Mutex::new(None);
static DROPPED: AtomicU32 = AtomicU32::new(0);
static GENERATION: AtomicU32 = AtomicU32::new(0);
static PREVIOUS: Critical<Option<Output>> = Critical::new(None);

/// Oldest line first. `text` holds `length` bytes of log.
pub struct DiagnosticSnapshot {
    buffer: Buffer,
    length: usize,
    pub overwritten: u32,
    pub truncated: u32,
    pub dropped: u32,
}
impl DiagnosticSnapshot {
    pub fn text(&self) -> &[u8] {
        &self.buffer[..self.length]
    }
}

/// The log output while capturing. Runs in the task that logs.
fn capture(line: &[u8]) {
    let started = GENERATION.load(SeqCst);
    if let Some(output) = PREVIOUS.get() {
        output(line);
    }
    let Some(record) = Record::new(line) else {
        return;
    };
    let Some(mut guard) = CAPTURE.try_lock() else {
        DROPPED.fetch_add(1, SeqCst);
        return;
    };
    // A clear while the line was printed also covers this line.
    if let (Some(capture), true) = (guard.as_mut(), started == GENERATION.load(SeqCst)) {
        capture.add(&record);
    }
}

/// Optional: fails gracefully if PSRAM is unavailable. Keeps the console output.
pub fn diagnostic_log_init() -> bool {
    let mut guard = CAPTURE.lock();
    if guard.is_some() {
        return true;
    }
    let Some(storage) = Buffer::new(DIAGNOSTIC_LOG_CAPACITY, Pool::Psram) else {
        return false;
    };
    *guard = Some(Capture::new(storage));
    drop(guard);
    PREVIOUS.set(Some(log::set_output(capture)));
    true
}

pub fn diagnostic_log_snapshot() -> Option<DiagnosticSnapshot> {
    let mut buffer = Buffer::new(DIAGNOSTIC_LOG_CAPACITY, Pool::Psram)?;
    let guard = CAPTURE.lock_for(100)?;
    let capture = guard.as_ref()?;
    capture.ring.copy(&mut buffer);
    Some(DiagnosticSnapshot {
        buffer,
        length: capture.ring.length,
        overwritten: capture.ring.overwritten,
        truncated: capture.truncated,
        dropped: DROPPED.load(SeqCst),
    })
}

pub fn diagnostic_log_clear() -> bool {
    let Some(mut guard) = CAPTURE.lock_for(100) else {
        return false;
    };
    let Some(capture) = guard.as_mut() else {
        return false;
    };
    GENERATION.fetch_add(1, SeqCst);
    capture.clear();
    DROPPED.store(0, SeqCst);
    true
}
