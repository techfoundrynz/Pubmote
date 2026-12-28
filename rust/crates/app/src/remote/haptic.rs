use super::startup::register_startup_cb;
use crate::haptic::{haptic_driver, haptic_patterns::HapticFeedbackPattern};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_board::HAPTIC_ENABLED;
use pm_hal::{logi, task::delay_ms};

const TAG: &CStr = c"PUBREMOTE-HAPTIC";

/// What this module does to the driver, so tests can count the calls.
pub struct Driver {
    pub init: fn() -> bool,
    pub deinit: fn(),
    pub play: fn(HapticFeedbackPattern),
    pub stop: fn(),
}
/// Lets calls through only between a successful start and the end.
pub struct Haptic {
    driver: Driver,
    initialized: AtomicBool,
}
impl Haptic {
    pub const fn new(driver: Driver) -> Self {
        Haptic { driver, initialized: AtomicBool::new(false) }
    }
    pub fn vibrate(&self, pattern: HapticFeedbackPattern) {
        if !self.initialized.load(SeqCst) {
            return;
        }
        logi!(TAG, "Vibrating with pattern: {}", pattern as i32);
        (self.driver.play)(pattern);
    }
    pub fn stop_vibration(&self) {
        if !self.initialized.load(SeqCst) {
            return;
        }
        logi!(TAG, "Stopping vibration");
        (self.driver.stop)();
    }
    /// True if the driver was started by this call.
    pub fn init(&self) -> bool {
        if self.initialized.load(SeqCst) || !(self.driver.init)() {
            return false;
        }
        self.initialized.store(true, SeqCst);
        true
    }
    pub fn deinit(&self) {
        if !self.initialized.swap(false, SeqCst) {
            return;
        }
        (self.driver.stop)();
        delay_ms(10); // Small delay to ensure stop command is processed
        (self.driver.deinit)();
    }
}

static HAPTIC: Haptic = Haptic::new(Driver {
    init: || haptic_driver::haptic_driver_init().is_ok(),
    deinit: haptic_driver::haptic_driver_deinit,
    play: haptic_driver::haptic_driver_play_vibration,
    stop: haptic_driver::haptic_driver_stop_vibration,
});

pub fn haptic_vibrate(pattern: HapticFeedbackPattern) {
    if HAPTIC_ENABLED {
        HAPTIC.vibrate(pattern);
    }
}
pub fn haptic_stop_vibration() {
    if HAPTIC_ENABLED {
        HAPTIC.stop_vibration();
    }
}
fn haptic_play_startup_effect() {
    haptic_vibrate(HapticFeedbackPattern::Alert750ms);
}
pub fn haptic_init() {
    if HAPTIC_ENABLED && HAPTIC.init() {
        register_startup_cb(haptic_play_startup_effect);
    }
}
pub fn haptic_deinit() {
    if HAPTIC_ENABLED {
        HAPTIC.deinit();
    }
}
