//! Alerts the rider when duty cycle or current get close to their limits, and when the connection changes.
use crate::{board_alarm::BoardAlarm, buzzer::*, connection_alerts::ConnectionAlerter, haptic::*, led::*};
use core::ffi::CStr;
use embassy_futures::select::select;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use pm_control::stats::{stats_snapshot, stats_utilization};
use pm_core::control::utilization::{Reaction, react};
pub use pm_core::control::utilization::{UtilizationStatus, get_utilization_color, get_utilization_status};
use pm_core::haptic::HapticFeedbackPattern;
use pm_hal::{logd, logi, logw, time::delay_ticks};

const TAG: &CStr = c"PUBMOTE-VEHICLE_STATE";
const VEHICLE_STATE_LOOP_TIME_MS: u32 = 100;
const NOTE_CRITICAL: u16 = 523;
/// The longest vibration and the tone have ended then.
const ALERT_MS: i64 = 1000;
static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Looks at once, because the connection has changed.
pub fn vehicle_monitor_wake() {
    WAKE.signal(());
}

fn haptic_pattern(status: UtilizationStatus) -> HapticFeedbackPattern {
    match status {
        UtilizationStatus::Caution => HapticFeedbackPattern::SoftBuzz,
        UtilizationStatus::Warning => HapticFeedbackPattern::Alert750ms,
        UtilizationStatus::Critical => HapticFeedbackPattern::Alert1000ms,
        UtilizationStatus::None => HapticFeedbackPattern::None,
    }
}
fn alert(now: UtilizationStatus, worse: bool) {
    led_set_alert(get_utilization_color(now));
    if worse {
        haptic_alert(haptic_pattern(now));
        // Only the worst status has a tone.
        if now == UtilizationStatus::Critical {
            buzzer_set_tone(NOTE_CRITICAL, 200 * now as i32);
        }
    }
}
/// Permanent, on `System`.
pub async fn vehicle_monitor_task() {
    logi!(c"VEHICLE_STATE", "Vehicle state monitor initialized");
    let mut last = UtilizationStatus::None;
    let mut connection = ConnectionAlerter::new();
    let mut board_alarm = BoardAlarm::default();
    loop {
        let utilization = stats_utilization(&stats_snapshot());
        let now = get_utilization_status(utilization);
        let reaction = react(last, now);
        last = now;
        match reaction {
            None => {}
            Some(Reaction::Clear) => {
                logd!(TAG, "Utilization normal: {utilization}%");
                led_clear_alert();
                haptic_stop_vibration();
                buzzer_stop();
            }
            Some(Reaction::Alert { now, worse }) => {
                logw!(TAG, "Utilization alert: {utilization}%");
                alert(now, worse);
                if worse {
                    connection.wait(ALERT_MS);
                }
            }
        }
        connection.check(); // After the riding alert of the same moment, and after its end, which stops all sound.
        board_alarm.check();
        // After a change it looks again at once.
        if reaction.is_none() {
            select(delay_ticks(VEHICLE_STATE_LOOP_TIME_MS), WAKE.wait()).await;
        }
    }
}
