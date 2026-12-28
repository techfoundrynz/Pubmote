//! Pure logic of the firmware: no hardware, no waiting, no clock and no UI.
#![no_std]
extern crate alloc;

pub mod command_line;
pub mod json;
pub mod line_editor;
pub mod log_ring;
