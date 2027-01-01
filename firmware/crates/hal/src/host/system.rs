use crate::{ChipVersion, ResetReason};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::Mutex;

static RESET: Mutex<ResetReason> = Mutex::new(ResetReason::PowerOn);
static RESTARTS: AtomicU32 = AtomicU32::new(0);
static RTC_FRESH: AtomicBool = AtomicBool::new(true);
static NOTE: Mutex<Option<u32>> = Mutex::new(None);
static TEMPERATURE: Mutex<Option<i32>> = Mutex::new(None);
static CODE: Mutex<(&[u8], bool)> = Mutex::new((&[], false));

/// The host fake ends the calling thread with a panic whose
/// payload is [`Restarted`].
pub fn restart() -> ! {
    RESTARTS.fetch_add(1, SeqCst);
    std::panic::panic_any(Restarted)
}
/// Leaves a note for the start after the next [`restart`].
pub fn set_restart_note(note: u32) {
    *NOTE.lock().unwrap() = Some(note);
}
/// The note, if this start follows a [`restart`]. The next call gives nothing, also after a crash.
pub fn take_restart_note() -> Option<u32> {
    NOTE.lock().unwrap().take().filter(|_| reset_reason() == ResetReason::Software)
}
/// As [`restart`]. The next start then finds the reset reason of the watchdog.
pub fn reset_rtc_domain() -> ! {
    fake::set_reset_reason(ResetReason::Wdt);
    fake::set_rtc_domain_is_fresh(true);
    restart()
}
/// Whether the last reset cleared the registers of the RTC domain, as a power-on does.
pub fn rtc_domain_is_fresh() -> bool {
    RTC_FRESH.load(SeqCst)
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
/// The temperature of the chip in °C. Only known while a radio is on.
pub fn temperature() -> Option<i32> {
    *TEMPERATURE.lock().unwrap()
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
        set_rtc_domain_is_fresh(true);
        RESTARTS.store(0, SeqCst);
        *NOTE.lock().unwrap() = None;
        set_program_code(&[], false);
        set_temperature(None);
    }
    pub fn set_reset_reason(reason: ResetReason) {
        *RESET.lock().unwrap() = reason;
    }
    pub fn set_rtc_domain_is_fresh(fresh: bool) {
        RTC_FRESH.store(fresh, SeqCst);
    }
    pub fn set_program_code(code: &'static [u8], in_psram: bool) {
        *CODE.lock().unwrap() = (code, in_psram);
    }
    pub fn set_temperature(celsius: Option<i32>) {
        *TEMPERATURE.lock().unwrap() = celsius;
    }
    pub fn restarts() -> u32 {
        RESTARTS.load(SeqCst)
    }
}
