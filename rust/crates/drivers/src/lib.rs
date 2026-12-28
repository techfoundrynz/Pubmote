//! Drivers for the chips on the boards, one module per chip, over the `embedded-hal-async` traits.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;

pub mod cst816s;
pub mod cst9217;
pub mod drv2605;
pub mod ft5x06;
pub mod gc9a01;
pub mod panel;
pub mod qmi8658;
pub mod registers;
pub mod sh8601;
pub mod touch;
