use crate::{ChipVersion, ResetReason};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::Mutex;

static RESET: Mutex<ResetReason> = Mutex::new(ResetReason::PowerOn);
static RESTARTS: AtomicU32 = AtomicU32::new(0);
static CODE: Mutex<(&[u8], bool)> = Mutex::new((&[], false));

/// `esp_restart`. The host fake ends the calling thread with a panic whose
/// payload is [`Restarted`].
pub fn restart() -> ! {
    RESTARTS.fetch_add(1, SeqCst);
    std::panic::panic_any(Restarted)
}
/// Panic payload of [`restart`], so a test can tell it from a real failure.
pub struct Restarted;
pub fn reset_reason() -> ResetReason {
    *RESET.lock().unwrap()
}
/// The code as the processor reads it, from [`code_in_psram`] or from flash. It starts at the same offset in a page
/// of 64 KB as in the image. Empty on the host, until a test sets it.
pub fn program_code() -> &'static [u8] {
    CODE.lock().unwrap().0
}
/// Whether the code runs from PSRAM.
pub fn code_in_psram() -> bool {
    CODE.lock().unwrap().1
}
/// Hardware random number.
pub fn random() -> u32 {
    static STATE: AtomicU32 = AtomicU32::new(0x9E37_79B9);
    STATE.fetch_update(SeqCst, SeqCst, |s| Some(s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223))).unwrap()
}
/// A chip like the one on the boards.
pub fn chip_version() -> ChipVersion {
    ChipVersion { revision: 2, block_revision: 103, ignore_max_revision: false, ignore_max_block_revision: false }
}
pub mod fake {
    use super::*;
    pub fn reset() {
        set_reset_reason(ResetReason::PowerOn);
        RESTARTS.store(0, SeqCst);
        set_program_code(&[], false);
    }
    pub fn set_reset_reason(reason: ResetReason) {
        *RESET.lock().unwrap() = reason;
    }
    pub fn set_program_code(code: &'static [u8], in_psram: bool) {
        *CODE.lock().unwrap() = (code, in_psram);
    }
    pub fn restarts() -> u32 {
        RESTARTS.load(SeqCst)
    }
}
