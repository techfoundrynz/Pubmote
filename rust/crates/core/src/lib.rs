//! Pure logic: no waiting, no hardware, no clock. The caller passes the time.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

#[macro_use]
mod c_enum;

pub mod battery;
pub mod charge_estimator;
pub mod charge_screen_state;
pub mod control;
pub mod input_types;
pub mod protocol;
pub mod telemetry_types;
pub mod transport;
pub mod vesc_utils;
