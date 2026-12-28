//! Start-up order, tasks and the connections between the crates. No details of any feature.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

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
