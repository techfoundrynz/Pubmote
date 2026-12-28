//! The device backend, on `esp-hal` and `esp-rtos`.
pub mod adc;
pub mod boot;
pub mod gpio;
pub mod heap;
pub mod i2c;
pub mod log;
pub mod nvs;
mod phy_cal;
pub mod pwm;
pub mod sleep;
pub mod sync;
pub mod system;
pub mod task;
pub mod time;
pub mod timer;
pub mod ulp;
pub mod wifi_core;
