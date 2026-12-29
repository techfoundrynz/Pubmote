//! Settings and pairing data: types, defaults, limits, storage and migrations. The values in use are in [`state`].
//! Knows nothing about the UI, the radio and the services.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

pub mod dimming;
pub mod input_pins;
pub mod input_state;
pub mod records;
pub mod schema;
pub mod state;
pub mod store;
pub mod types;
