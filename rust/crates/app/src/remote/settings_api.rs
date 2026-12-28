use crate::modules::{json::Json, settings_types::InputPinSettings};
use alloc::string::String;
use pm_hal::EspResult;
pub fn settings_describe_json() -> Option<Json> { todo!() }
/// The error text is shown to the user.
pub fn settings_apply_json(_json: &str) -> Result<(), String> { todo!() }
pub fn settings_save_device_preferences() -> EspResult { todo!() }
pub fn settings_save_string(_key: &str, _value: &str) -> EspResult { todo!() }
pub fn settings_save_input_pins(_pins: &InputPinSettings) -> EspResult { todo!() }
