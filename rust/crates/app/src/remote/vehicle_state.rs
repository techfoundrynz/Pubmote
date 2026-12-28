//! Alerts the rider when duty cycle or current get close to their limits.
use super::{buzzer::*, haptic::*, led::*, worker::Worker};
use crate::{
    haptic::haptic_patterns::HapticFeedbackPattern,
    modules::stats::{stats_snapshot, stats_utilization},
};
use core::ffi::CStr;
use pm_hal::{
    EspErr, logd, logi, logw,
    task::{self, PsramStack, TaskConfig},
};

const TAG: &CStr = c"PUBREMOTE-VEHICLE_STATE";
const VEHICLE_STATE_LOOP_TIME_MS: u32 = 100;
const NOTE_CRITICAL: u16 = 523;

c_enum! { pub enum UtilizationStatus { None = 0, Caution = 1, Warning = 2, Critical = 3, } }

pub fn get_utilization_status(utilization: u8) -> UtilizationStatus {
    match utilization {
        90.. => UtilizationStatus::Critical,
        80.. => UtilizationStatus::Warning,
        70.. => UtilizationStatus::Caution,
        _ => UtilizationStatus::None,
    }
}
/// `0xRRGGBB`.
pub fn get_utilization_color(status: UtilizationStatus) -> u32 {
    match status {
        UtilizationStatus::Caution => 0xFFD000,
        UtilizationStatus::Warning => 0xFF5000,
        UtilizationStatus::Critical => 0xFF0000,
        UtilizationStatus::None => 0,
    }
}
fn haptic_pattern(status: UtilizationStatus) -> HapticFeedbackPattern {
    match status {
        UtilizationStatus::Caution => HapticFeedbackPattern::SoftBuzz,
        UtilizationStatus::Warning => HapticFeedbackPattern::Alert750ms,
        UtilizationStatus::Critical => HapticFeedbackPattern::Alert1000ms,
        UtilizationStatus::None => HapticFeedbackPattern::None,
    }
}

/// What a change of the status causes. Public for the tests.
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reaction {
    /// `vibrate` only when the status got worse, `tone` (Hz, ms) only then and
    /// for the worst one.
    Alert {
        color: u32,
        vibrate: Option<HapticFeedbackPattern>,
        tone: Option<(u16, i32)>,
    },
    Clear,
}
#[doc(hidden)]
pub fn react(last: UtilizationStatus, now: UtilizationStatus) -> Option<Reaction> {
    if now == last {
        return None;
    }
    if now == UtilizationStatus::None {
        return Some(Reaction::Clear);
    }
    let worse = now > last;
    Some(Reaction::Alert {
        color: get_utilization_color(now),
        vibrate: worse.then(|| haptic_pattern(now)),
        tone: (worse && now == UtilizationStatus::Critical).then_some((NOTE_CRITICAL, 200 * now as i32)),
    })
}

static TASK: Worker = Worker::new();
static STACK: PsramStack = PsramStack::new();

fn monitor_task() {
    let mut last = UtilizationStatus::None;
    while !TASK.should_exit() {
        let utilization = stats_utilization(&stats_snapshot());
        let now = get_utilization_status(utilization);
        match react(last, now) {
            // After a change the C code looks again at once, too.
            None => task::delay_ms(VEHICLE_STATE_LOOP_TIME_MS),
            Some(Reaction::Clear) => {
                logd!(TAG, "Utilization normal: {utilization}%");
                led_clear_alert();
                haptic_stop_vibration();
                buzzer_stop();
            }
            Some(Reaction::Alert { color, vibrate, tone }) => {
                logw!(TAG, "Utilization alert: {utilization}%");
                led_set_alert(color);
                if let Some(pattern) = vibrate {
                    haptic_vibrate(pattern);
                }
                if let Some((frequency, duration)) = tone {
                    buzzer_set_tone(frequency, duration);
                }
            }
        }
        last = now;
    }
}
pub fn vehicle_monitor_init() {
    let config = TaskConfig { name: c"monitor_task", stack: 4096, priority: 5, core: None };
    crate::boot::check(TASK.start_on(&STACK, config, monitor_task).map_err(|_| EspErr::FAIL));
    logi!(c"VEHICLE_STATE", "Vehicle state monitor initialized");
}
/// Ends the task at its next pass.
pub fn vehicle_monitor_deinit() {
    let _ = TASK.stop();
}
