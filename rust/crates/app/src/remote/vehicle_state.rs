//! Alerts the rider when duty cycle or current get close to their limits.
use super::{buzzer::*, haptic::*, led::*};
use crate::{
    haptic::haptic_patterns::HapticFeedbackPattern,
    modules::stats::{stats_snapshot, stats_utilization},
};
use core::ffi::CStr;
use pm_core::control::utilization::{Reaction, react};
pub use pm_core::control::utilization::{UtilizationStatus, get_utilization_color, get_utilization_status};
use pm_hal::{logd, logi, logw, time::delay_ticks};

const TAG: &CStr = c"PUBREMOTE-VEHICLE_STATE";
const VEHICLE_STATE_LOOP_TIME_MS: u32 = 100;
const NOTE_CRITICAL: u16 = 523;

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
        haptic_vibrate(haptic_pattern(now));
        // Only the worst status has a tone.
        if now == UtilizationStatus::Critical {
            buzzer_set_tone(NOTE_CRITICAL, 200 * now as i32);
        }
    }
}
/// `monitor_task` in C. Runs on `System` for good.
pub async fn vehicle_monitor_task() {
    logi!(c"VEHICLE_STATE", "Vehicle state monitor initialized");
    let mut last = UtilizationStatus::None;
    loop {
        let utilization = stats_utilization(&stats_snapshot());
        let now = get_utilization_status(utilization);
        match react(last, now) {
            // After a change it looks again at once, as in C.
            None => delay_ticks(VEHICLE_STATE_LOOP_TIME_MS).await,
            Some(Reaction::Clear) => {
                logd!(TAG, "Utilization normal: {utilization}%");
                led_clear_alert();
                haptic_stop_vibration();
                buzzer_stop();
            }
            Some(Reaction::Alert { now, worse }) => {
                logw!(TAG, "Utilization alert: {utilization}%");
                alert(now, worse);
            }
        }
        last = now;
    }
}
