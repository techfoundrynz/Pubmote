use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

static RUNS: AtomicU32 = AtomicU32::new(1);
/// How often the current core was idle so far. `None` if the hook is not installed.
pub fn runs() -> Option<u32> {
    Some(RUNS.load(SeqCst)).filter(|runs| *runs != 0)
}
pub mod fake {
    use super::*;
    pub fn reset() {
        RUNS.store(1, SeqCst);
    }
    /// 0 means that there is no idle hook.
    pub fn set_runs(runs: u32) {
        RUNS.store(runs, SeqCst);
    }
}
