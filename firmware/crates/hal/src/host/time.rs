use std::{
    sync::{Condvar, Mutex},
    task::Waker,
    time::{Duration, Instant},
    vec::Vec,
};

pub use crate::ticks::{Periodic, delay_ticks};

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

/// Drives `embassy-time` with the same clock.
struct Driver;
embassy_time_driver::time_driver_impl!(static DRIVER: Driver = Driver);
static WAKES: Mutex<Vec<(i64, Waker)>> = Mutex::new(Vec::new());
static WAKES_CHANGED: Condvar = Condvar::new();

impl embassy_time_driver::Driver for Driver {
    fn now(&self) -> u64 {
        now_us() as u64
    }
    fn schedule_wake(&self, at: u64, waker: &Waker) {
        let at = i64::try_from(at).unwrap_or(i64::MAX);
        WAKES.lock().unwrap().push((at, waker.clone()));
        if !fake::is_manual() {
            static THREAD: std::sync::Once = std::sync::Once::new();
            THREAD.call_once(|| {
                std::thread::spawn(real_wakes);
            });
            WAKES_CHANGED.notify_all();
        }
    }
}
fn next_wake() -> Option<i64> {
    WAKES.lock().unwrap().iter().map(|w| w.0).min()
}
fn wake_due() {
    let now = now_us();
    let due: Vec<_> = WAKES.lock().unwrap().extract_if(.., |w| w.0 <= now).collect();
    due.into_iter().for_each(|w| w.1.wake());
}
fn real_wakes() {
    loop {
        wake_due();
        let wakes = WAKES.lock().unwrap();
        let left = wakes.iter().map(|w| w.0).min().map_or(1_000_000, |at| (at - now_us()).max(0));
        drop(WAKES_CHANGED.wait_timeout(wakes, Duration::from_micros(left as u64)).unwrap());
    }
}

pub mod fake {
    use super::*;
    pub fn reset() {
        WAKES.lock().unwrap().clear();
        use_manual_clock();
    }
    /// Moves a manual clock to the next timer or wait that is due at or before `end`, and runs it.
    /// Returns false if there is none.
    pub(crate) fn advance_to_next(end: i64) -> bool {
        let timer = crate::host::timer::next_due_at();
        let Some(at) = timer.into_iter().chain(next_wake()).min().filter(|at| *at <= end) else { return false };
        advance_us((at - now_us()).max(0) as u64)
    }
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
    /// thread. Tasks that become ready are not polled. Returns false when the real clock is in use.
    pub fn advance_us(us: u64) -> bool {
        if !is_manual() {
            return false;
        }
        let end = now_us() + us as i64;
        loop {
            let wake = next_wake().unwrap_or(i64::MAX);
            if let Some((at, run)) = crate::host::timer::next_due(end.min(wake)) {
                set_us(at.max(now_us()) as u64);
                run();
            } else if wake <= end {
                set_us(wake.max(now_us()) as u64);
                wake_due();
            } else {
                break;
            }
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
