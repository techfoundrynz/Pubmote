use crate::modules::{comms::CommsType, settings_types::*};
use alloc::string::String;
use pm_hal::EspResult;
pub fn settings_init() -> EspResult { todo!() }
pub fn save_device_settings() -> EspResult { todo!() }
pub fn save_input_calibration() -> EspResult { todo!() }
pub fn reset_axis_calibration(_reset_x: bool, _reset_y: bool) { todo!() }
pub fn save_imu_calibration() -> EspResult { todo!() }
pub fn save_pairing_data() -> EspResult { todo!() }
pub fn save_wifi_ssid(_ssid: &str) -> EspResult { todo!() }
pub fn save_wifi_password(_password: &str) -> EspResult { todo!() }
pub fn get_wifi_ssid() -> String { todo!() }
pub fn get_wifi_password() -> String { todo!() }
/// The assignment baked in at build time.
pub fn input_pins_load_defaults() -> InputPinSettings { todo!() }
pub fn get_auto_off_ms() -> u64 { todo!() }
pub fn is_pocket_mode_enabled() -> bool { todo!() }
pub fn settings_double_press_options() -> SettingOptions { todo!() }
pub fn settings_rotation_options() -> SettingOptions { todo!() }
pub fn settings_auto_off_options() -> SettingOptions { todo!() }
pub fn settings_temp_units_options() -> SettingOptions { todo!() }
pub fn settings_distance_units_options() -> SettingOptions { todo!() }
pub fn settings_startup_sound_options() -> SettingOptions { todo!() }
pub fn settings_apply_imu_calibration(_imu: &ImuCalibrationSettings) { todo!() }
pub fn settings_replace_pairing(_devices: &[PairedDevice], _default_index: i8) -> EspResult { todo!() }
pub fn is_paired_mac(_mac: &Mac) -> bool { todo!() }
pub fn set_default_device_index(_index: i8) { todo!() }
pub fn delete_paired_device_index(_index: u8) -> bool { todo!() }
pub fn get_paired_device_count() -> u8 { todo!() }
pub fn get_default_device_index() -> i8 { todo!() }
pub fn get_paired_device(_index: u8) -> Option<PairedDevice> { todo!() }
pub fn set_active_paired_device(_index: u8) -> bool { todo!() }
pub fn set_current_default_device_secret(_secret: u32) -> bool { todo!() }
pub fn settings_get_board_comms_mode(_index: i8) -> CommsType { todo!() }
pub fn settings_get_active_comms_mode() -> CommsType { todo!() }
