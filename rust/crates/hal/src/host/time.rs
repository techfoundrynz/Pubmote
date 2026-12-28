use std::{sync::Mutex, time::Instant};

enum Clock {
    Real(Instant),
    Manual(u64),
}
static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);

/// Microseconds since boot.
pub fn now_us() -> i64 {
    match CLOCK.lock().unwrap().get_or_insert_with(|| Clock::Real(Instant::now())) {
        Clock::Real(start) => start.elapsed().as_micros() as i64,
        Clock::Manual(us) => *us as i64,
    }
}
pub fn now_ms() -> i64 {
    now_us() / 1000
}
/// Busy wait.
pub fn delay_us(us: u32) {
    if !fake::advance_us(us as u64) {
        std::thread::sleep(std::time::Duration::from_micros(us as u64));
    }
}
pub mod fake {
    use super::*;
    pub fn use_manual_clock() {
        *CLOCK.lock().unwrap() = Some(Clock::Manual(0));
    }
    /// The default, used by the simulator.
    pub fn use_real_clock() {
        *CLOCK.lock().unwrap() = Some(Clock::Real(Instant::now()));
    }
    pub fn is_manual() -> bool {
        matches!(*CLOCK.lock().unwrap(), Some(Clock::Manual(_)))
    }
    /// Moves a manual clock forward and runs due timers in order, on the calling
    /// thread. Returns false when the real clock is in use.
    pub fn advance_us(us: u64) -> bool {
        if !is_manual() {
            return false;
        }
        let end = now_us() + us as i64;
        while let Some((at, run)) = crate::host::timer::next_due(end) {
            set_us(at.max(now_us()) as u64);
            run();
        }
        set_us(end.max(now_us()) as u64);
        true
    }
    pub fn advance_ms(ms: u64) -> bool {
        advance_us(ms * 1000)
    }
    /// Sets a manual clock without running timers.
    pub fn set_us(us: u64) {
        *CLOCK.lock().unwrap() = Some(Clock::Manual(us));
    }
}
