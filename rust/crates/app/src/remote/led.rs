use super::startup::register_startup_cb;
use crate::modules::{settings_state::settings_get_device, settings_types::LedMode};
use core::ffi::CStr;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex, signal::Signal};
use pm_board::{LED_COUNT, LED_DATA, LED_ENABLED};
use pm_core::led::{FRAME_MS, Led, Rgb};
use pm_hal::{EspResult, led_strip::LedStrip, loge, logi, sync::Mutex, time};

pub use pm_core::led::{LedChargingState, LedEffect};

const TAG: &CStr = c"PUBREMOTE-LED";
const STARTUP_EFFECT_US: i64 = 3_000_000;

struct State {
    led: Led,
    /// The startup effect ends then.
    startup_end_us: Option<i64>,
}
static STATE: Mutex<State> = Mutex::new(State { led: Led::new(), startup_end_us: None });
/// Empty before `led_init` and after `led_deinit`.
static STRIP: mutex::Mutex<CriticalSectionRawMutex, Option<LedStrip>> = mutex::Mutex::new(None);
static START: Signal<CriticalSectionRawMutex, ()> = Signal::new();

fn with_led(f: impl FnOnce(&mut Led, i64)) {
    if LED_ENABLED {
        f(&mut STATE.lock().led, time::now_us());
    }
}
/// The resting colour. "Alerts" rests dark and is lit only by [`led_set_alert`].
fn solid_color() -> Option<u32> {
    let device = settings_get_device();
    (device.led_mode == LedMode::Solid).then_some(device.theme_color)
}
async fn show(strip: &mut LedStrip, color: Rgb) -> EspResult {
    strip.write(&[[color.g, color.r, color.b]; LED_COUNT as usize]).await
}
/// Permanent, on `System`. One frame every 10 ms from `led_init` to `led_deinit`.
pub async fn led_task() {
    loop {
        let mut slot = STRIP.lock().await;
        let running = slot.is_some();
        if let Some(strip) = slot.as_mut() {
            let _ = show(strip, next_frame()).await;
        }
        drop(slot);
        if running {
            time::delay_ticks(FRAME_MS).await;
        } else {
            START.wait().await;
        }
    }
}
fn next_frame() -> Rgb {
    let now = time::now_us();
    let mode = settings_get_device().led_mode;
    let mut state = STATE.lock();
    if state.startup_end_us.is_some_and(|end| now >= end) {
        state.startup_end_us = None;
        state.led.apply_mode(solid_color(), now);
    }
    state.led.frame(now, mode == LedMode::Off)
}
fn play_startup_effect() {
    STATE.lock().startup_end_us = Some(time::now_us() + STARTUP_EFFECT_US);
    led_set_effect_pulse(settings_get_device().theme_color);
}

/// Shows at the next frame.
pub fn led_set_brightness(brightness: u8) {
    with_led(|led, now| led.set_brightness(brightness, now));
}
pub fn led_set_effect_solid(color: u32) {
    with_led(|led, now| led.set_solid(color, now));
}
pub fn led_set_effect_pulse(color: u32) {
    with_led(|led, now| led.set_pulse(color, now));
}
pub fn led_set_effect_rainbow() {
    with_led(|led, now| led.set_rainbow(now));
}
pub fn led_set_effect_none() {
    with_led(|led, now| led.set_none(now));
}
/// Covers the effect of the user's mode until [`LedChargingState::None`]. "Off" stays dark.
pub fn led_set_effect_charging(state: LedChargingState) {
    with_led(|led, now| led.set_charging(state, now));
}
/// Back to the resting state of the user's mode, after pairing or a colour preview. Waits for the end of an alert.
pub fn led_apply_mode() {
    let solid = solid_color();
    with_led(|led, now| led.apply_mode(solid, now));
}
pub fn led_mode_label(mode: LedMode) -> &'static str {
    match mode {
        LedMode::Off => "Off",
        LedMode::Solid => "Solid",
        LedMode::Alerts => "Alerts",
    }
}
pub fn led_is_supported() -> bool {
    LED_ENABLED
}
/// Covers the user's mode, except "Off", until [`led_clear_alert`].
pub fn led_set_alert(color: u32) {
    if settings_get_device().led_mode != LedMode::Off {
        with_led(|led, now| led.set_alert(color, now));
    }
}
pub fn led_clear_alert() {
    let solid = solid_color();
    with_led(|led, now| led.clear_alert(solid, now));
}

pub async fn led_init() {
    let Some(pin) = LED_DATA.filter(|_| LED_ENABLED) else { return };
    logi!(TAG, "Initializing LED strip");
    let strip = crate::boot::check(LedStrip::new(pin));
    logi!(TAG, "Created LED strip object with RMT backend");
    *STRIP.lock().await = Some(strip);
    START.signal(());
    register_startup_cb(play_startup_effect);
}
/// Also frees the pin, which must be latched low for deep sleep.
pub async fn led_deinit() {
    if !LED_ENABLED {
        return;
    }
    // Waits for the end of a frame on its way to the LEDs.
    if let Some(mut strip) = STRIP.lock().await.take() {
        if let Err(e) = show(&mut strip, Rgb::default()).await {
            loge!(TAG, "Failed to refresh LED strip: {}", e.name());
        }
        time::delay_ticks(10).await; // Allow time for LEDs to turn off
    }
    logi!(TAG, "LED strip deinitialized");
}
