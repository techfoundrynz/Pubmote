//! Lua 5.5.0 as the C++ firmware runs it: the original C interpreter with 32-bit
//! numbers, behind a small safe interface.
//!
//! The interpreter is C (see `build.rs`); everything it needs from a C library
//! is Rust, so a PC and the remote behave the same.
#![no_std]
#![cfg_attr(target_arch = "xtensa", feature(asm_experimental_arch))]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;

pub mod cformat;
#[cfg(target_arch = "xtensa")]
mod jump;
pub mod libc;
mod vm;

pub use vm::{Arg, Args, Config, Failure, Function, Type, Vm};
