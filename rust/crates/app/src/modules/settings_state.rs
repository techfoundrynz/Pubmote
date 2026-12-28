use super::settings_types::*;
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SettingsSnapshot {
    pub device: DeviceSettings,
    pub pins: InputPinSettings,
    pub calibration: CalibrationSettings,
    pub imu: ImuCalibrationSettings,
    pub pairing: PairingSettings,
}
pub fn settings_snapshot() -> SettingsSnapshot { todo!() }
pub fn settings_get_device() -> DeviceSettings { todo!() }
pub fn settings_get_pins() -> InputPinSettings { todo!() }
pub fn settings_get_calibration() -> CalibrationSettings { todo!() }
pub fn settings_get_imu() -> ImuCalibrationSettings { todo!() }
pub fn settings_get_pairing() -> PairingSettings { todo!() }
/// Boot composition only: publish loaded records before starting workers.
pub fn settings_state_init(_initial: &SettingsSnapshot) { todo!() }
pub const SETTINGS_DEVICE_BL_LEVEL: u32 = 1 << 0;
pub const SETTINGS_DEVICE_SCREEN_ROTATION: u32 = 1 << 1;
pub const SETTINGS_DEVICE_AUTO_OFF_TIME: u32 = 1 << 2;
pub const SETTINGS_DEVICE_TEMP_UNITS: u32 = 1 << 3;
pub const SETTINGS_DEVICE_DISTANCE_UNITS: u32 = 1 << 4;
pub const SETTINGS_DEVICE_STARTUP_SOUND: u32 = 1 << 5;
pub const SETTINGS_DEVICE_THEME_COLOR: u32 = 1 << 6;
pub const SETTINGS_DEVICE_BATTERY_DISPLAY: u32 = 1 << 7;
pub const SETTINGS_DEVICE_SECONDARY_STAT_DISPLAY: u32 = 1 << 8;
pub const SETTINGS_DEVICE_POCKET_MODE: u32 = 1 << 9;
pub const SETTINGS_DEVICE_DOUBLE_PRESS_ACTION: u32 = 1 << 10;
pub const SETTINGS_DEVICE_DIMMING_MODE: u32 = 1 << 11;
pub const SETTINGS_DEVICE_LED_MODE: u32 = 1 << 12;
/// Masked updates preserve preferences changed by another task.
pub fn settings_update_device(_patch: &DeviceSettings, _mask: u32) -> bool { todo!() }
pub fn settings_set_calibration(_calibration: &CalibrationSettings) -> bool { todo!() }
pub fn settings_set_imu(_imu: &ImuCalibrationSettings) -> bool { todo!() }
pub fn settings_publish_input(_pins: &InputPinSettings, _calibration: &CalibrationSettings) { todo!() }
pub fn settings_publish_pairing(_pairing: &PairingSettings) -> bool { todo!() }
pub fn settings_select_device(_index: i8) -> bool { todo!() }
pub fn settings_remove_device(_index: u8) -> bool { todo!() }
pub fn settings_remember_active_peer() { todo!() }
pub fn settings_set_peer(_mac: &Mac, _channel: u8) { todo!() }
pub fn settings_set_channel(_channel: u8) { todo!() }
pub fn settings_set_pairing_secret(_secret: u32) { todo!() }
pub fn settings_set_saved_secret(_secret: u32) -> bool { todo!() }
pub fn settings_set_saved_vehicle(_mac: &Mac, _vehicle: u8) -> bool { todo!() }
pub fn settings_set_bl_level(_value: u8) -> bool { todo!() }
pub fn settings_set_screen_rotation(_value: ScreenRotation) -> bool { todo!() }
pub fn settings_set_auto_off_time(_value: AutoOff) -> bool { todo!() }
pub fn settings_set_temp_units(_value: TempUnits) -> bool { todo!() }
pub fn settings_set_distance_units(_value: DistanceUnits) -> bool { todo!() }
pub fn settings_set_startup_sound(_value: StartupSound) -> bool { todo!() }
pub fn settings_set_theme_color(_value: u32) -> bool { todo!() }
pub fn settings_set_battery_display(_value: BatteryDisplay) -> bool { todo!() }
pub fn settings_set_secondary_stat_display(_value: SecondaryStat) -> bool { todo!() }
pub fn settings_set_pocket_mode(_value: PocketMode) -> bool { todo!() }
pub fn settings_set_double_press_action(_value: DoublePressAction) -> bool { todo!() }
pub fn settings_set_dimming_mode(_value: DimmingMode) -> bool { todo!() }
pub fn settings_set_led_mode(_value: LedMode) -> bool { todo!() }
