//! The compiled `.slint` UI and the Slint crate that built it.
#![no_std]
extern crate alloc;
pub use slint;
slint::include_modules!();
