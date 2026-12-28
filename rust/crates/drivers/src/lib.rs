//! Drivers for the chips on the boards, one module per chip, over the `embedded-hal-async` traits.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;

pub mod axp2101;
mod charger_registers;
pub mod cst816s;
pub mod cst9217;
pub mod drv2605;
pub mod ft5x06;
pub mod gc9a01;
pub mod panel;
pub mod qmi8658;
pub mod registers;
pub mod sh8601;
pub mod sy6970;
pub mod touch;

/// Why a charger did not do what it was asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChargerError {
    /// A failed transfer, or another chip answered.
    NoAnswer,
    /// Refused, because USB power is present.
    UsbConnected,
}
