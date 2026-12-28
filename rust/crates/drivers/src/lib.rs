//! Drivers for the chips on the boards, one module per chip, over the `embedded-hal-async` traits.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;

pub mod axp2101;
mod registers;
pub mod sy6970;

/// Why a charger did not do what it was asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChargerError {
    /// A failed transfer, or another chip answered.
    NoAnswer,
    /// Refused, because USB power is present.
    UsbConnected,
}
