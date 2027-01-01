//! From an ADC reading to the axis value that is sent to the board.
pub mod calibration;
mod powf;

/// The range of the ADC, and what an axis uses before its first calibration.
pub const STICK_MAX_VAL: i32 = 4095;
pub const STICK_MID_VAL: i32 = STICK_MAX_VAL / 2 - 1;
pub const STICK_MIN_VAL: i32 = 0;
pub const STICK_DEADBAND: i32 = 10;
pub const STICK_DEADBAND_MAX: i32 = STICK_MAX_VAL / 8;
pub const STICK_EXPO: f32 = 1.0;
pub use powf::powf;

/// Calibration of one axis, in ADC counts.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AxisCalibration {
    pub min: i32,
    pub mid: i32,
    pub max: i32,
    pub deadband: i32,
    pub expo: f32,
    pub invert: bool,
}
/// The value of an axis: -1 to 1 in steps of 0.01.
///
/// This is part of the vehicle control path. The same reading and calibration must give the same value in every
/// version of the firmware; `tests/stick_test.rs` compares the bits.
///
/// A calibration can leave no way between the end of the deadband and the end of the stick. That side then gives
/// neutral. Without this check a division by zero or by a negative number would give full speed, the wrong
/// direction or NaN.
pub fn convert_adc_to_axis(adc: i32, cal: &AxisCalibration) -> f32 {
    let mid_lower = cal.mid - cal.deadband;
    let mid_upper = cal.mid + cal.deadband;
    if adc > mid_lower && adc < mid_upper {
        return 0.0;
    }
    // Start at the edge of the deadband, so there is no step.
    let (way, range) =
        if adc > cal.mid { (adc - mid_upper, cal.max - mid_upper) } else { (adc - mid_lower, mid_lower - cal.min) };
    if range <= 0 {
        return 0.0;
    }
    let mut axis = way as f32 / range as f32;
    if cal.expo > 1.0 {
        axis = powf(axis.abs(), cal.expo).copysign(axis);
    }
    #[allow(clippy::manual_clamp, reason = "a NaN must stay a NaN")]
    if axis > 1.0 {
        axis = 1.0;
    } else if axis < -1.0 {
        axis = -1.0;
    }
    axis = libm::roundf(axis * 100.0) / 100.0;
    if cal.invert { -axis } else { axis }
}
