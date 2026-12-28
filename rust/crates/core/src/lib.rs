//! Pure logic: no waiting, no hardware, no clock. The caller passes the time.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

#[macro_use]
mod c_enum;

pub mod command_line;
pub mod control;
pub mod input_types;
pub mod json;
pub mod line_editor;
pub mod log_ring;
pub mod protocol;
pub mod telemetry_types;
pub mod transport;
pub mod vesc_utils;
