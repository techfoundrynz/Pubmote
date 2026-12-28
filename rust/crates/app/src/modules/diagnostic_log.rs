//! Keeps the newest connectivity log lines in PSRAM, for the `diagnostics`
//! console command.
use super::log_ring::LogRing;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use pm_hal::{
    Pool,
    heap::Buffer,
    log::{self, Output},
    sync::{Critical, Mutex},
};

pub const DIAGNOSTIC_LOG_CAPACITY: usize = 16 * 1024;
const RECORD_CAPACITY: usize = 384;
const TRUNCATED: &[u8] = b" [truncated]";

/// Capture known connectivity tags only; settings/console logs may contain secrets.
const TAGS: [&[u8]; 10] = [
    b"PUBREMOTE-BLE-DRV:",
    b"PUBMOTE-WIFI:",
    b"PUBMOTE-OTA:",
    b"PUBREMOTE-UPDATE_SCREEN:",
    b"PUBREMOTE-CONNECTION:",
    b"PUBREMOTE-TRANSMITTER:",
    b"PUBREMOTE-RECEIVER:",
    b"PUBREMOTE-MEM:",
    b"PUBREMOTE-CHARGE_DRIVER_SY6970:",
    b"PUBREMOTE-POWERMANAGEMENT:",
];

struct Capture {
    ring: LogRing<Buffer>,
    truncated: u32,
}
static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);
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

fn capture_tag(line: &[u8]) -> bool {
    let Some(end) = line.iter().position(|b| *b == b')') else {
        return false;
    };
    let tag = line[end + 1..].trim_ascii_start();
    TAGS.iter().any(|known| tag.starts_with(known))
}

/// Removes colours and control characters and appends `\n`. Returns the length.
fn clean(line: &[u8], truncated: bool, record: &mut [u8; RECORD_CAPACITY]) -> usize {
    let mut length = 0;
    let mut i = 0;
    while i < line.len() && length < RECORD_CAPACITY - 2 {
        // Remove ANSI colours and keep every record on one line.
        if line[i] == 0x1b && line.get(i + 1) == Some(&b'[') {
            i += 2;
            while i < line.len() && !(b'@'..=b'~').contains(&line[i]) {
                i += 1;
            }
            i += 1;
            continue;
        }
        record[length] = match line[i] {
            b'\r' | b'\n' => b' ',
            b'\t' => b'\t',
            0..=0x1f => b'.',
            byte => byte,
        };
        length += 1;
        i += 1;
    }
    while length > 0 && record[length - 1] == b' ' {
        length -= 1;
    }
    if truncated {
        length = length.min(RECORD_CAPACITY - TRUNCATED.len() - 2);
        record[length..length + TRUNCATED.len()].copy_from_slice(TRUNCATED);
        length += TRUNCATED.len();
    }
    record[length] = b'\n';
    length + 1
}

/// The log output while capturing. Runs in the task that logs.
fn capture(line: &[u8]) {
    let started = GENERATION.load(SeqCst);
    if let Some(output) = PREVIOUS.get() {
        output(line);
    }
    // The C version kept 383 characters of a line and called it truncated from
    // that length on.
    let kept = &line[..line.len().min(RECORD_CAPACITY - 1)];
    if !capture_tag(kept) {
        return;
    }
    let truncated = line.len() >= RECORD_CAPACITY - 1;
    let mut record = [0; RECORD_CAPACITY];
    let length = clean(kept, truncated, &mut record);
    let Some(mut guard) = CAPTURE.try_lock() else {
        DROPPED.fetch_add(1, SeqCst);
        return;
    };
    // A clear while the line was printed also covers this line.
    if let (Some(capture), true) = (guard.as_mut(), started == GENERATION.load(SeqCst)) {
        capture.truncated += truncated as u32;
        capture.ring.append(&record[..length]);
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
    *guard = Some(Capture { ring: LogRing::new(storage), truncated: 0 });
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
    capture.ring.clear();
    capture.truncated = 0;
    DROPPED.store(0, SeqCst);
    true
}
