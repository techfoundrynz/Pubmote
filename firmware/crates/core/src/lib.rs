//! Pure logic: no waiting, no hardware, no clock. The caller passes the time.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

#[macro_use]
mod c_enum;

pub mod battery;
pub mod button;
pub mod buzzer;
pub mod cformat;
pub mod charge_estimator;
pub mod charge_screen_state;
pub mod command_line;
pub mod control;
pub mod conversion_utils;
pub mod gpio_detection;
pub mod haptic;
pub mod imu;
pub mod input_pins;
pub mod input_types;
pub mod json;
pub mod keypad;
pub mod led;
pub mod line_editor;
pub mod log_ring;
pub mod number_utils;
pub mod pet_player;
pub mod pets;
pub mod protocol;
pub mod stick;
pub mod stick_guard;
pub mod telemetry_types;
pub mod tones;
pub mod transport;
pub mod update;
pub mod vesc_utils;
pub mod wake;
pub mod wifi;
