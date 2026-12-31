//! A sound and a vibration when the connection comes up, goes stale or ends.
use crate::{
    buzzer::{BuzzerNote, buzzer_is_busy, buzzer_play_sequence},
    haptic::haptic_alert,
    powermanagement::power_management_is_shutting_down,
};
use core::ffi::CStr;
use pm_control::connection::{ConnectionState, connection_get_state};
use pm_core::{
    haptic::HapticFeedbackPattern,
    tones::{NOTE_A5, NOTE_C6, NOTE_G6},
};
use pm_hal::{logi, time::now_ms};
use pm_settings::{state::settings_get_device, types::ConnectionAlerts};

const TAG: &CStr = c"PUBMOTE-CONNECTION_ALERTS";
/// A poor link may change several times a second.
const GAP_MS: i64 = 1500;
/// Longer than the melody at the start. The warning of an empty battery and the music of a game go on and on.
const SOUND_WAIT_MS: i64 = 1000;

const fn note(frequency: u16, duration_ms: u16) -> BuzzerNote {
    BuzzerNote { frequency, duration_ms }
}
/// Up, down, or the same note twice. No vibration of a riding alert.
fn play(state: ConnectionState, with_sound: bool) {
    use HapticFeedbackPattern::*;
    let (notes, pattern) = match state {
        ConnectionState::Connecting => return,
        ConnectionState::Connected => ([note(NOTE_C6, 100), note(NOTE_G6, 160)], DoubleClick),
        ConnectionState::Reconnecting => ([note(NOTE_A5, 80), note(NOTE_A5, 80)], SoftBump),
        ConnectionState::Disconnected => ([note(NOTE_G6, 100), note(NOTE_C6, 160)], StrongBuzz),
    };
    logi!(TAG, "Connection alert: {}", state.name());
    if with_sound {
        buzzer_play_sequence(&notes, false);
    }
    haptic_alert(pattern);
}

/// Belongs to `vehicle_monitor_task`, so that a riding alert always comes first.
pub(crate) struct ConnectionAlerter {
    /// What the user knows.
    told: ConnectionState,
    not_before_ms: i64,
    /// Since when only another sound holds up the alert.
    held_up_ms: Option<i64>,
}
impl ConnectionAlerter {
    pub fn new() -> Self {
        ConnectionAlerter { told: ConnectionState::Disconnected, not_before_ms: 0, held_up_ms: None }
    }
    pub fn wait(&mut self, ms: i64) {
        self.not_before_ms = self.not_before_ms.max(now_ms() + ms);
    }
    /// Looks at the state itself and not at each change, so the last alert always tells how things are.
    pub fn check(&mut self) {
        let state = connection_get_state();
        // A try to connect is no news.
        if state == self.told || state == ConnectionState::Connecting {
            self.held_up_ms = None;
            return;
        }
        let wanted = settings_get_device().connection_alerts == ConnectionAlerts::On;
        if wanted && !power_management_is_shutting_down() {
            let now = now_ms();
            if now < self.not_before_ms {
                return; // Later, if it is still true then.
            }
            let busy = buzzer_is_busy();
            if busy && now - *self.held_up_ms.get_or_insert(now) < SOUND_WAIT_MS {
                return;
            }
            play(state, !busy);
            self.wait(GAP_MS);
        }
        self.held_up_ms = None;
        self.told = state;
    }
}
