//! Stick ADC limits. The hardware side is `pm_hal::adc`.
use pm_board as board;
use pm_hal::{AdcUnit, adc, logi, logw};

const TAG: &core::ffi::CStr = c"PUBREMOTE-ADC";
pub use pm_core::stick::{
    STICK_DEADBAND, STICK_DEADBAND_MAX, STICK_EXPO, STICK_MAX_VAL, STICK_MID_VAL, STICK_MIN_VAL,
};
pub const INVERT_Y_AXIS: bool = board::INVERT_Y_AXIS;
pub const INVERT_X_AXIS: bool = board::INVERT_X_AXIS;
pub fn init_adcs() {
    pm_hal::check(adc::init());
    for unit in [AdcUnit::One, AdcUnit::Two] {
        logi!(TAG, "calibration scheme version is Curve Fitting");
        if adc::raw_to_mv(unit, 0).is_ok() {
            logi!(TAG, "Calibration Success");
        } else {
            logw!(TAG, "eFuse not burnt, skip software calibration");
        }
    }
}
