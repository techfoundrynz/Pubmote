use alloc::vec::Vec;
pub const DIAGNOSTIC_LOG_CAPACITY: usize = 16 * 1024;
pub struct DiagnosticSnapshot { pub text: Vec<u8>, pub overwritten: u32, pub truncated: u32, pub dropped: u32 }
/// Optional: fails gracefully if PSRAM is unavailable. Keeps the console output.
pub fn diagnostic_log_init() -> bool { todo!() }
pub fn diagnostic_log_snapshot() -> Option<DiagnosticSnapshot> { todo!() }
pub fn diagnostic_log_clear() -> bool { todo!() }
