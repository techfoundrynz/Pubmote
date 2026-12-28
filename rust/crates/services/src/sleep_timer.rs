//! Turns the remote off after a time without input.
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Instant, Timer};
use pm_hal::{sync::Critical, time};
use pm_settings::records::get_auto_off_ms;

const TAG: &core::ffi::CStr = c"PUBREMOTE-SLEEP_TIMER";

/// 0 when the timer is off.
static DEADLINE_US: Critical<i64> = Critical::new(0);
/// The task must wake before the time it waits for now.
static EARLIER: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Set by `sleep_timer_init`; the timer does nothing before.
static ON_EXPIRE: Critical<Option<fn()>> = Critical::new(None);

fn auto_off_ms() -> u64 {
    #[cfg(not(target_os = "none"))]
    if let Some(ms) = fake::AUTO_OFF_MS.get() {
        return ms;
    }
    get_auto_off_ms()
}

/// The task for the `System` executor, from the start on.
pub async fn sleep_timer_task() {
    loop {
        let deadline = DEADLINE_US.get();
        if deadline == 0 {
            EARLIER.wait().await;
            continue;
        }
        let expiry = Timer::at(Instant::from_micros(deadline as u64));
        if let Either::Second(()) = select(EARLIER.wait(), expiry).await {
            expire();
        }
    }
}
fn expire() {
    let enabled = auto_off_ms() != 0;
    let now = time::now_us();
    // The timer may have been cancelled or rearmed since the task went to sleep.
    let expired = DEADLINE_US.with(|deadline| {
        let expired = *deadline != 0 && now >= *deadline;
        // Also with auto-off switched off meanwhile. The task would find the old deadline again and never wait.
        if expired {
            *deadline = 0;
        }
        expired && enabled
    });
    if let (true, Some(on_expire)) = (expired, ON_EXPIRE.get()) {
        on_expire();
    }
}

pub fn sleep_timer_init(on_expire: fn()) {
    ON_EXPIRE.set(Some(on_expire));
}
pub fn reset_sleep_timer() {
    if ON_EXPIRE.get().is_none() {
        return;
    }
    let duration_ms = auto_off_ms();
    let deadline = if duration_ms == 0 { 0 } else { time::now_us() + duration_ms as i64 * 1000 };
    let before = DEADLINE_US.with(|d| core::mem::replace(d, deadline));
    if deadline == 0 {
        return;
    }
    // This runs for every input. When the time only moves back, the task finds
    // the new deadline at the end of the old one, which saves a task switch here.
    if before == 0 || deadline < before {
        EARLIER.signal(());
    }
    pm_hal::logd!(TAG, "Auto-off timer updated: {duration_ms} ms");
}
/// Test controls.
#[cfg(not(target_os = "none"))]
pub mod fake {
    /// Replaces the setting.
    pub static AUTO_OFF_MS: pm_hal::sync::Critical<Option<u64>> = pm_hal::sync::Critical::new(None);
    /// The end of a wait for an old deadline.
    pub fn queued_callback() {
        super::expire();
    }
    pub fn deadline_us() -> i64 {
        super::DEADLINE_US.get()
    }
    pub fn is_active() -> bool {
        deadline_us() != 0
    }
}
