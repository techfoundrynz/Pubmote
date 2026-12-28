//! The device backend, on `esp-hal` and `esp-rtos`.
pub mod adc;
pub mod boot;
mod code_ram;
pub mod coredump;
pub mod gpio;
pub mod heap;
pub mod i2c;
pub mod log;
pub mod nvs;
mod panic;
mod phy_cal;
pub mod sync;
pub mod system;
pub mod task;
pub mod time;
pub mod timer;
pub mod wifi_core;
mod wdt;
