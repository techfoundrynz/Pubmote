//! Counts how often each core had time for its idle context, for the frame pacing of the UI.
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use esp_hal::system::Cpu;

/// Starts at 0, which also means that nobody calls [`count`].
static RUNS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// For `boot`, whenever a core has nothing else to run: every lower task has had its turn then.
#[inline(always)] // The idle hook runs from RAM.
pub(super) fn count() {
    // Only this core writes its counter, so a load and a store are enough.
    let runs = &RUNS[Cpu::current() as usize];
    runs.store(runs.load(Relaxed).wrapping_add(1).max(1), Relaxed);
}
/// How often the current core was idle so far. `None` if nobody counts.
pub fn runs() -> Option<u32> {
    Some(RUNS[Cpu::current() as usize].load(Relaxed)).filter(|runs| *runs != 0)
}
