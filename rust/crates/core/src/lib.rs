//! Pure logic: no waiting, no hardware, no clock. The caller passes the time.
#![no_std]
#![forbid(unsafe_code)]

#[macro_use]
mod c_enum;

pub mod button;
pub mod buzzer;
pub mod imu;
pub mod input_pins;
pub mod led;
pub mod stick;
pub mod tones;
