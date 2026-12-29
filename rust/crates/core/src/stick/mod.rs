//! From an ADC reading to the axis value that is sent to the board.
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
/// `convert_adc_to_axis`: -1 to 1 in steps of 0.01.
///
/// This is part of the vehicle control path. The result has the same bits as in the C++ firmware,
/// also for useless calibrations, where it can be NaN. `tests/stick_test.rs` proves it.
pub fn convert_adc_to_axis(adc: i32, cal: &AxisCalibration) -> f32 {
    let mid_lower = cal.mid - cal.deadband;
    let mid_upper = cal.mid + cal.deadband;
    if adc > mid_lower && adc < mid_upper {
        return 0.0;
    }
    // Start at the edge of the deadband, so there is no step.
    let mut axis = if adc > cal.mid {
        (adc - mid_upper) as f32 / (cal.max - mid_upper) as f32
    } else {
        (adc - mid_lower) as f32 / (mid_lower - cal.min) as f32
    };
    if cal.expo > 1.0 {
        axis = powf(axis.abs(), cal.expo).copysign(axis);
    }
    #[allow(clippy::manual_clamp, reason = "the comparisons are those of the C code, also for a NaN")]
    if axis > 1.0 {
        axis = 1.0;
    } else if axis < -1.0 {
        axis = -1.0;
    }
    axis = libm::roundf(axis * 100.0) / 100.0;
    if cal.invert { -axis } else { axis }
}
