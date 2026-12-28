//! Drivers for the chips on the boards, one module per chip, over the `embedded-hal-async` traits.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;

pub mod drv2605;
pub mod qmi8658;
pub mod registers;
