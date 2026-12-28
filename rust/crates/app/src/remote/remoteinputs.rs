use crate::modules::{input_types::RemoteData, settings_types::InputPinSettings};
use alloc::string::String;
use pm_hal::EspErr;
c_enum! { pub enum ButtonEvent { Down = 0, Up = 1, LongPressHold = 2, } }
/// Returns true to unregister, as in C.
pub type ButtonCallback = fn() -> bool;
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct JoystickData { pub x: u16, pub y: u16 }
/// Latest values sent to the board (`remote_data` in C).
pub fn remote_data() -> RemoteData { todo!() }
/// Latest raw ADC values (`joystick_data` in C).
pub fn joystick_data() -> JoystickData { todo!() }
pub fn thumbstick_init() { todo!() }
pub fn buttons_init() { todo!() }
pub fn buttons_deinit() { todo!() }
pub fn register_primary_button_cb(_event: ButtonEvent, _cb: ButtonCallback) { todo!() }
pub fn unregister_primary_button_cb(_event: ButtonEvent) { todo!() }
#[allow(clippy::too_many_arguments)]
pub fn convert_adc_to_axis(
    _adc: i32, _min: i32, _mid: i32, _max: i32, _deadband: i32, _expo: f32, _invert: bool,
) -> f32 { todo!() }
pub fn input_pins_x_enabled() -> bool { todo!() }
pub fn input_pins_y_enabled() -> bool { todo!() }
pub fn input_pins_joystick_enabled() -> bool { todo!() }
pub fn input_pins_button_enabled() -> bool { todo!() }
/// The error text is shown to the user.
pub fn input_pins_validate(_pins: &InputPinSettings) -> Result<(), (EspErr, String)> { todo!() }
/// Non-fatal notes about an assignment; empty if none.
pub fn input_pins_warnings(_pins: &InputPinSettings) -> String { todo!() }
/// Validates, saves and applies live.
pub fn input_pins_apply(_pins: &InputPinSettings) -> Result<(), (EspErr, String)> { todo!() }
pub fn input_pins_adc_capable_mask() -> u64 { todo!() }
pub fn input_pins_reserved_mask() -> u64 { todo!() }
pub fn input_pins_assignable_mask() -> u64 { todo!() }
pub fn input_pins_button_capable_mask() -> u64 { todo!() }
