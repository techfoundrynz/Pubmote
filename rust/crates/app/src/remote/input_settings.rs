//! Input pins and stick calibration in NVS.
use crate::modules::{
    settings_store::{nvs_read_blob, nvs_write_blob},
    settings_types::*,
};
use pm_core::stick::{STICK_DEADBAND, STICK_MAX_VAL, STICK_MID_VAL, STICK_MIN_VAL};
use pm_hal::{EspErr, EspResult};

/// Minimum, maximum and center of an axis that was never calibrated.
const DEFAULT_RANGE: (u16, u16, u16) = (STICK_MIN_VAL as u16, STICK_MAX_VAL as u16, STICK_MID_VAL as u16);
/// One blob, so a pin remap and its calibration reset are saved together. Change the version when the layout
/// changes. All values are little-endian:
///
/// | offset | |
/// |---|---|
/// | 0 | version, u32 |
/// | 4 | X, Y and button GPIO, i8, and the active button level, u8 |
/// | 8 | x_min, x_max, y_min, y_max, x_center, y_center, deadband, u16 |
/// | 22 | invert_y, invert_x, u8 |
/// | 24 | expo, f32 |
/// | 28 | [`COMPLETE`], u32 |
const RECORD_SIZE: usize = 32;
const RECORD_VERSION: u32 = 1;
const COMPLETE: u32 = 0x4950_4e31;

pub fn settings_reset_calibration(calibration: &mut CalibrationSettings, reset_x: bool, reset_y: bool) {
    if reset_x {
        (calibration.x_min, calibration.x_max, calibration.x_center) = DEFAULT_RANGE;
    }
    if reset_y {
        (calibration.y_min, calibration.y_max, calibration.y_center) = DEFAULT_RANGE;
    }
    if reset_x || reset_y {
        calibration.deadband = STICK_DEADBAND as u16;
    }
}
/// An enabled axis still on the built-in range has never been calibrated.
pub fn settings_calibration_needed(pins: &InputPinSettings, calibration: &CalibrationSettings) -> bool {
    let x_default = (calibration.x_min, calibration.x_max, calibration.x_center) == DEFAULT_RANGE;
    let y_default = (calibration.y_min, calibration.y_max, calibration.y_center) == DEFAULT_RANGE;
    (pins.js_x_gpio > INPUT_PIN_DISABLED && x_default) || (pins.js_y_gpio > INPUT_PIN_DISABLED && y_default)
}

pub fn settings_store_input_state(pins: &InputPinSettings, calibration: &CalibrationSettings) -> EspResult {
    let c = calibration;
    let mut record = [0; RECORD_SIZE];
    record[0..4].copy_from_slice(&RECORD_VERSION.to_le_bytes());
    let levels = [pins.js_x_gpio as u8, pins.js_y_gpio as u8, pins.btn1_gpio as u8, pins.btn1_active_level];
    record[4..8].copy_from_slice(&levels);
    let words = [c.x_min, c.x_max, c.y_min, c.y_max, c.x_center, c.y_center, c.deadband];
    for (out, word) in record[8..22].chunks_exact_mut(2).zip(words) {
        out.copy_from_slice(&word.to_le_bytes());
    }
    record[22] = c.invert_y as u8;
    record[23] = c.invert_x as u8;
    record[24..28].copy_from_slice(&c.expo.to_le_bytes());
    record[28..32].copy_from_slice(&COMPLETE.to_le_bytes());
    nvs_write_blob("input_state", &record)
}
pub fn settings_load_input_state() -> EspResult<(InputPinSettings, CalibrationSettings)> {
    let stored = nvs_read_blob("input_state", RECORD_SIZE)?;
    // The end of a shorter blob counts as zero, so the check of the last word rejects it.
    let mut record = [0; RECORD_SIZE];
    record[..stored.len()].copy_from_slice(&stored);
    let u32_at = |at: usize| u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]]);
    let u16_at = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
    if u32_at(0) != RECORD_VERSION || u32_at(28) != COMPLETE {
        return Err(EspErr::INVALID_ARG);
    }
    let pins = InputPinSettings {
        js_x_gpio: record[4] as i8,
        js_y_gpio: record[5] as i8,
        btn1_gpio: record[6] as i8,
        btn1_active_level: record[7],
    };
    let calibration = CalibrationSettings {
        x_min: u16_at(8),
        x_max: u16_at(10),
        y_min: u16_at(12),
        y_max: u16_at(14),
        x_center: u16_at(16),
        y_center: u16_at(18),
        deadband: u16_at(20),
        invert_y: record[22] != 0,
        invert_x: record[23] != 0,
        expo: f32::from_bits(u32_at(24)),
    };
    Ok((pins, calibration))
}
