//! The Pubmote remote firmware: everything except hardware access (`pm-hal`)
//! and the `.slint` UI (`pm-ui`).
//!
//! The module layout and the function names follow the C++ firmware in
//! `firmware/`, so the two can be compared side by side.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

#[macro_use]
mod c_enum;
pub mod boot;
pub mod charge;
pub mod display;
pub mod haptic;
pub mod imu;
pub mod modules;
pub mod remote;
pub mod screens;
pub mod selftest;
pub mod tasks;
pub mod ui;
pub mod utilities;
