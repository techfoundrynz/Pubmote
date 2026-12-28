//! Turns the remote off after a time without input.
use super::settings::get_auto_off_ms;
use pm_hal::{
    sync::{Critical, Mutex},
    time,
    timer::Timer,
};

const TAG: &core::ffi::CStr = c"PUBREMOTE-SLEEP_TIMER";

struct SleepTimer {
    timer: Option<Timer>,
    /// 0 when the timer is off.
    deadline_us: i64,
}
static STATE: Mutex<SleepTimer> = Mutex::new(SleepTimer { timer: None, deadline_us: 0 });
/// Set by `sleep_timer_init`; the timer does nothing before.
static ON_EXPIRE: Critical<Option<fn()>> = Critical::new(None);

fn auto_off_ms() -> u64 {
    #[cfg(not(target_os = "none"))]
    if let Some(ms) = fake::AUTO_OFF_MS.get() {
        return ms;
    }
    get_auto_off_ms()
}

fn sleep_timer_callback() {
    let mut state = STATE.lock();
    // A callback may already be queued when the timer is cancelled/rearmed.
    if state.deadline_us != 0 && auto_off_ms() != 0 && time::now_us() >= state.deadline_us {
        state.deadline_us = 0;
        if let Some(expired) = ON_EXPIRE.get() {
            expired();
        }
    }
}
pub fn sleep_timer_init(on_expire: fn()) {
    ON_EXPIRE.set(Some(on_expire));
}
pub fn reset_sleep_timer() {
    if ON_EXPIRE.get().is_none() {
        return;
    }
    let mut state = STATE.lock();
    let duration_ms = auto_off_ms();
    state.deadline_us = 0;
    // Stop can race expiry; deadline_us guards the queued callback.
    if let Some(timer) = &state.timer {
        timer.stop();
    }
    if duration_ms == 0 {
        return;
    }
    if state.timer.is_none() {
        state.timer = Some(Timer::new(c"SleepTimer", sleep_timer_callback).expect("sleep timer"));
    }
    state.deadline_us = time::now_us() + duration_ms as i64 * 1000;
    if let Some(timer) = &state.timer {
        timer.start_once(duration_ms * 1000).expect("sleep timer start");
    }
    pm_hal::logd!(TAG, "Auto-off timer updated: {duration_ms} ms");
}
/// Test controls.
#[cfg(not(target_os = "none"))]
pub mod fake {
    /// Replaces the setting.
    pub static AUTO_OFF_MS: super::Critical<Option<u64>> = super::Critical::new(None);
    /// Runs the timer callback as if it was queued before a cancel.
    pub fn queued_callback() {
        super::sleep_timer_callback();
    }
    pub fn is_active() -> bool {
        super::STATE.lock().timer.as_ref().is_some_and(|t| t.is_active())
    }
    pub fn deadline_us() -> i64 {
        super::STATE.lock().deadline_us
    }
}
