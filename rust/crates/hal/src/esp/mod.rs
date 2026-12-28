//! The device backend, on `esp-hal` and `esp-rtos`.
pub mod adc;
pub use crate::ble_host as ble;
pub mod ble_port;
pub mod boot;
<<<<<<< HEAD
pub mod espnow;
=======
pub mod exec;
>>>>>>> feat/rust-port
pub mod gpio;
pub mod heap;
pub mod i2c;
pub mod log;
pub mod nvs;
mod phy_cal;
pub mod sync;
pub mod system;
pub mod task;
pub mod time;
pub mod timer;
pub mod wifi_core;
