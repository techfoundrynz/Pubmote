//! The vehicle control path: stick and buttons, transmitter, receiver, connection, pairing, ESP-NOW and BLE.
//!
//! This part controls a vehicle. Its values, order and timing are checked against the recordings in
//! `firmware/tests/golden`. It does not know the UI or the services; it reports to them through [`events`].
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

pub mod adc;
pub mod bms;
pub mod boards;
pub mod commands;
pub mod comms;
pub mod comms_ble;
pub mod connection;
pub mod espnow;
pub mod events;
pub mod input_router;
pub mod lights;
pub mod link;
pub mod lock;
pub mod pairing;
pub mod receiver;
pub mod remoteinputs;
pub mod service;
pub mod stats;
pub mod test_mode;
pub mod transmitter;
