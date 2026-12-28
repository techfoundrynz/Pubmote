use crate::modules::settings_types::LedMode;
c_enum! { pub enum LedEffect { None = 0, Pulse = 1, Solid = 2, Rainbow = 3, Charging = 4, } }
c_enum! { pub enum LedChargingState { None = -1, Active = 0, Complete = 1, Powered = 2, } }
pub fn led_init() { todo!() }
pub fn led_deinit() { todo!() }
pub fn led_set_brightness(_brightness: u8) { todo!() }
pub fn led_set_effect_solid(_color: u32) { todo!() }
pub fn led_set_effect_pulse(_color: u32) { todo!() }
pub fn led_set_effect_rainbow() { todo!() }
pub fn led_set_effect_none() { todo!() }
pub fn led_set_effect_charging(_state: LedChargingState) { todo!() }
pub fn led_apply_mode() { todo!() }
pub fn led_mode_label(_mode: LedMode) -> &'static str { todo!() }
pub fn led_is_supported() -> bool { todo!() }
pub fn led_set_alert(_color: u32) { todo!() }
pub fn led_clear_alert() { todo!() }
