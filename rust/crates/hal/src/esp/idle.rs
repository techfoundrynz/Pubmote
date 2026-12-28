//! Counts how often each core runs out of work, for the frame pacing of the UI.
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use esp_hal::system::Cpu;

/// Starts at 0, which also means that [`hook`] is not in use.
static RUNS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// The idle hook for `esp_rtos::start_with_idle_hook`. The scheduler enters it from the start each
/// time a core has nothing to run.
#[esp_hal::ram]
pub extern "C" fn hook() -> ! {
    // Only this core writes its counter, so a load and a store are enough.
    let runs = &RUNS[Cpu::current() as usize];
    runs.store(runs.load(Relaxed).wrapping_add(1).max(1), Relaxed);
    loop {
        esp_hal::interrupt::wait_for_interrupt();
    }
}
/// How often the current core was idle so far. `None` if the hook is not installed.
pub fn runs() -> Option<u32> {
    Some(RUNS[Cpu::current() as usize].load(Relaxed)).filter(|runs| *runs != 0)
}
