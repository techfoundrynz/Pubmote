//! Sounds and vibrates while the alarm of a locked board is on, until the user reacts.
use crate::{
    buzzer::{BuzzerNote, buzzer_play_sequence},
    haptic::haptic_vibrate,
    powermanagement::power_management_is_shutting_down,
};
use pm_control::lock::{lock_is_ringing, lock_take_warned};
use pm_core::{
    haptic::HapticFeedbackPattern,
    tones::{NOTE_A5, NOTE_C6},
};
use pm_hal::{logi, time::now_ms};
use pm_settings::{state::settings_get_device, types::ConnectionAlerts};

const REPEAT_MS: i64 = 1500;
const NOTES: [BuzzerNote; 4] = {
    const HIGH: BuzzerNote = BuzzerNote { frequency: NOTE_C6, duration_ms: 180 };
    const LOW: BuzzerNote = BuzzerNote { frequency: NOTE_A5, duration_ms: 180 };
    [HIGH, LOW, HIGH, LOW]
};

/// Belongs to `vehicle_monitor_task`, as the connection alerts.
#[derive(Default)]
pub(crate) struct BoardAlarm {
    next_ms: i64,
}
impl BoardAlarm {
    pub fn check(&mut self) {
        let (warned, ringing, now) = (lock_take_warned(), lock_is_ringing(), now_ms());
        if power_management_is_shutting_down() {
            return;
        }
        if warned {
            haptic_vibrate(HapticFeedbackPattern::TripleClick);
        }
        if ringing && now >= self.next_ms {
            logi!(c"PUBMOTE-BOARD_ALARM", "The alarm of the board is on");
            self.next_ms = now + REPEAT_MS;
            if settings_get_device().connection_alerts == ConnectionAlerts::On {
                buzzer_play_sequence(&NOTES, false);
            }
            haptic_vibrate(HapticFeedbackPattern::Alert750ms);
        }
    }
}
