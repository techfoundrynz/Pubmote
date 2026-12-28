//! Stick ADC limits. The hardware side is `pm_hal::adc`.
use pm_board as board;
pub const STICK_MAX_VAL: i32 = 4095;
pub const STICK_MID_VAL: i32 = STICK_MAX_VAL / 2 - 1;
pub const STICK_MIN_VAL: i32 = 0;
pub const STICK_DEADBAND: i32 = 10;
pub const STICK_DEADBAND_MAX: i32 = STICK_MAX_VAL / 8;
pub const STICK_EXPO: f32 = 1.0;
pub const INVERT_Y_AXIS: bool = board::INVERT_Y_AXIS;
pub const INVERT_X_AXIS: bool = board::INVERT_X_AXIS;
pub fn init_adcs() { todo!() }
