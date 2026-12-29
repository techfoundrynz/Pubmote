//! The UI loop, navigation, screens and games. They show state and send commands; how something is done is the
//! job of the other crates.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

pub mod display;
pub mod screens;
pub mod ui;
pub mod ui_operation;
