//! Pure logic of the firmware: no waiting, no hardware, no time source. Everything here is tested on the host.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;

#[macro_use]
mod c_enum;

pub mod button;
pub mod buzzer;
pub mod command_line;
pub mod haptic;
pub mod imu;
pub mod input_pins;
pub mod json;
pub mod led;
pub mod line_editor;
pub mod log_ring;
pub mod stick;
pub mod tones;
