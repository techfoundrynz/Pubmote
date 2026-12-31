use crate::startup::register_startup_cb;
use core::ffi::CStr;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use pm_board::{BUZZER_ENABLED, BUZZER_LEVEL, BUZZER_PWM};
use pm_core::{
    buzzer::{Buzzer, Tone},
    tones::NOTE_C5,
};
use pm_hal::{logi, logw, pwm, sync::Mutex, time::delay_ticks};
use pm_settings::{state::settings_get_device, types::StartupSound};

pub use pm_core::buzzer::{BuzzerNote, BuzzerPattern, MAX_NOTES};

const TAG: &CStr = c"PUBMOTE-BUZZER";
const CHANNEL: u8 = 1;
const TIMER: u8 = 1;
const RESOLUTION_BITS: u8 = 10;

struct Pwm;
impl Tone for Pwm {
    fn set_frequency(&mut self, hz: u32) {
        let _ = pwm::timer_config(TIMER, hz, RESOLUTION_BITS); // The HAL logs errors.
    }
    fn set_duty(&mut self, duty: u32) {
        let _ = pwm::set_duty(CHANNEL, duty);
    }
}
struct State {
    buzzer: Buzzer<Pwm>,
    running: bool,
}
static STATE: Mutex<State> = Mutex::new(State { buzzer: Buzzer::new(Pwm, BUZZER_LEVEL != 0), running: false });
static START: Signal<CriticalSectionRawMutex, ()> = Signal::new();

fn with_buzzer(f: impl FnOnce(&mut Buzzer<Pwm>)) {
    if BUZZER_ENABLED {
        f(&mut STATE.lock().buzzer);
    }
}
pub fn buzzer_stop() {
    with_buzzer(|b| b.stop());
}
/// Copies the notes, at most [`MAX_NOTES`]. The first one starts at once.
pub fn buzzer_play_sequence(notes: &[BuzzerNote], repeat: bool) {
    with_buzzer(|b| {
        b.forget_frequency(); // Or the next riding alert could have the pitch of the last note.
        b.play_sequence(notes, repeat);
    });
}
pub fn buzzer_sequence_playing() -> bool {
    BUZZER_ENABLED && STATE.lock().buzzer.is_sequence_playing()
}
pub fn buzzer_is_busy() -> bool {
    BUZZER_ENABLED && STATE.lock().buzzer.is_busy()
}
pub fn buzzer_set_pattern(pattern: BuzzerPattern) {
    if !BUZZER_ENABLED {
        return;
    }
    logi!(TAG, "Setting buzzer pattern to {}", pattern as i32);
    with_buzzer(|b| b.set_pattern(pattern));
    match pattern {
        BuzzerPattern::Melody => logi!(TAG, "Buzzer pattern set to MELODY"),
        BuzzerPattern::Solid => logi!(TAG, "Buzzer pattern set to SOLID"),
        BuzzerPattern::None => {}
    }
}
/// A tone for `duration` ms. It starts at the next round of the task, up to 50 ms later.
pub fn buzzer_set_tone(frequency: u16, duration: i32) {
    if !BUZZER_ENABLED {
        return;
    }
    if frequency == 0 || duration == 0 {
        logw!(TAG, "Invalid frequency or duration for buzzer tone");
        buzzer_set_pattern(BuzzerPattern::None);
        return;
    }
    with_buzzer(|b| b.set_tone(frequency, duration));
}
fn play_startup_effect() {
    match settings_get_device().startup_sound {
        StartupSound::Melody => buzzer_set_pattern(BuzzerPattern::Melody),
        StartupSound::Beep => buzzer_set_tone(NOTE_C5, 500),
        StartupSound::Disabled => {}
    }
}
/// Permanent, on `System`. Plays from `buzzer_init` to `buzzer_deinit`.
pub async fn buzzer_task() {
    loop {
        let wait_ms = {
            let mut state = STATE.lock();
            state.running.then(|| state.buzzer.tick())
        };
        match wait_ms {
            Some(ms) => delay_ticks(ms).await,
            None => START.wait().await,
        }
    }
}
pub fn buzzer_init() {
    let Some(pin) = BUZZER_PWM.filter(|_| BUZZER_ENABLED) else { return };
    let mut state = STATE.lock();
    let _ = pwm::channel_config(CHANNEL, TIMER, pin, state.buzzer.off_duty(), false);
    state.running = true;
    drop(state);
    START.signal(());
    register_startup_cb(play_startup_effect);
}
/// Async like its neighbours in the shutdown, but it never waits.
pub async fn buzzer_deinit() {
    with_buzzer(|b| b.stop());
    STATE.lock().running = false;
}
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    /// The state after a start of the remote. The last frequency would otherwise stay from another test.
    pub fn reset() {
        *STATE.lock() = State { buzzer: Buzzer::new(Pwm, BUZZER_LEVEL != 0), running: false };
        START.reset();
    }
}
