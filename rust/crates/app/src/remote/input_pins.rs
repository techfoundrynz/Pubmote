//! Which pins the inputs may use, and saving an assignment.
use crate::{
    modules::{settings_state::settings_snapshot, settings_state::SettingsSnapshot, settings_types::InputPinSettings},
    remote::input_settings::{settings_reset_calibration, settings_store_input_state},
};
use alloc::string::{String, ToString};
use pm_core::input_pins::{self, Pins, Warnings};
pub use pm_core::input_pins::{
    adc_capable_mask as input_pins_adc_capable_mask, assignable_mask as input_pins_assignable_mask,
    button_capable_mask as input_pins_button_capable_mask, reserved_mask as input_pins_reserved_mask,
};
use pm_hal::{EspErr, EspResult};

fn core_pins(pins: &InputPinSettings) -> Pins {
    Pins { x: pins.js_x_gpio, y: pins.js_y_gpio, button: pins.btn1_gpio, button_level: pins.btn1_active_level }
}
/// The error text is shown to the user.
pub fn input_pins_validate(pins: &InputPinSettings) -> Result<(), (EspErr, String)> {
    input_pins::validate(&core_pins(pins)).map_err(|e| (EspErr::INVALID_ARG, e.to_string()))
}
/// Non-fatal notes about an assignment; empty if there are none.
pub fn input_pins_warnings(pins: &InputPinSettings) -> String {
    Warnings(&core_pins(pins)).to_string()
}
/// Saves the pins. Axes that moved to another pin lose their calibration.
pub fn settings_save_input_pins(pins: &InputPinSettings) -> EspResult {
    if input_pins_validate(pins).is_err() {
        return Err(EspErr::INVALID_ARG);
    }
    store_input_pins(pins)
}
#[doc(hidden)]
pub fn store_input_pins(pins: &InputPinSettings) -> EspResult {
    let SettingsSnapshot { pins: old, mut calibration, .. } = settings_snapshot();
    let (x_moved, y_moved) = (pins.js_x_gpio != old.js_x_gpio, pins.js_y_gpio != old.js_y_gpio);
    settings_reset_calibration(&mut calibration, x_moved, y_moved);
    settings_store_input_state(pins, &calibration)
}

