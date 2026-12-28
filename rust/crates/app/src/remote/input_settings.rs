use crate::modules::settings_types::{CalibrationSettings, InputPinSettings};
use pm_hal::EspResult;
pub fn settings_store_input_state(_pins: &InputPinSettings, _calibration: &CalibrationSettings) -> EspResult { todo!() }
pub fn settings_load_input_state() -> EspResult<(InputPinSettings, CalibrationSettings)> { todo!() }
pub fn settings_reset_calibration(_calibration: &mut CalibrationSettings, _reset_x: bool, _reset_y: bool) { todo!() }
pub fn settings_calibration_needed(_pins: &InputPinSettings, _calibration: &CalibrationSettings) -> bool { todo!() }
