//! Formats on flash, byte-compatible with ESP-IDF: NVS, LittleFS, partitions, image check and core dump.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;

pub mod image;
pub mod ota;
