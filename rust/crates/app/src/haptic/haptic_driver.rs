use super::{drv2605, haptic_patterns::HapticFeedbackPattern};
use core::ffi::CStr;
use pm_board::HAPTIC_DRV2605;
use pm_hal::{EspErr, EspResult, loge, logi};

const TAG: &CStr = c"PUBREMOTE-HAPTIC";

pub fn haptic_driver_init() -> EspResult {
    if HAPTIC_DRV2605 {
        logi!(TAG, "Initializing DRV2605 haptic driver");
        return drv2605::drv2605_haptic_driver_init();
    }
    loge!(TAG, "No haptic driver defined");
    Err(EspErr::NOT_SUPPORTED)
}
pub fn haptic_driver_deinit() {
    if HAPTIC_DRV2605 {
        logi!(TAG, "Deinitializing DRV2605 haptic driver");
        drv2605::drv2605_haptic_driver_deinit();
    }
}
pub fn haptic_driver_play_vibration(pattern: HapticFeedbackPattern) {
    if HAPTIC_DRV2605 {
        logi!(TAG, "Playing vibration pattern: {}", pattern as i32);
        drv2605::drv2605_haptic_play_vibration(pattern);
    }
}
pub fn haptic_driver_stop_vibration() {
    if HAPTIC_DRV2605 {
        logi!(TAG, "Stopping vibration");
        drv2605::drv2605_haptic_stop();
    }
}
