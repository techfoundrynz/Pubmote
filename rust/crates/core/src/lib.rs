//! Pure logic of the firmware: no waiting, no hardware, no time source. Everything here is tested on the host.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;

pub mod command_line;
pub mod json;
pub mod line_editor;
pub mod log_ring;
