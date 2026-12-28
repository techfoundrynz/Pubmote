//! Test controls for the host fakes.
//!
//! Every fake keeps its state in a `static`. Tests in one file share a process,
//! so start each test with [`start`]: it takes a lock and resets every fake.
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

/// Serializes the tests of one binary and resets all fakes. The clock becomes
/// manual and starts at 0. Keep the guard alive for the whole test.
#[must_use]
pub fn start() -> Guard {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    reset();
    Guard(guard)
}
/// Drops the tasks of the test before the next test may start. They can hold a lock or a driver, and the thread
/// itself would drop them only when it ends.
pub struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);
impl Drop for Guard {
    fn drop(&mut self) {
        super::exec::fake::reset();
    }
}

pub fn reset() {
    super::time::fake::reset();
    super::exec::fake::reset();
    super::timer::fake::reset();
    super::flash_io::fake::reset();
    super::gpio::fake::reset();
    super::nvs::fake::reset();
    super::i2c::fake::reset();
    super::adc::fake::reset();
    super::idle::fake::reset();
    super::lcd::fake::reset();
    super::led_strip::fake::reset();
    super::log::fake::reset();
    super::pwm::fake::reset();
    super::system::fake::reset();
    super::task::fake::reset();
    super::sleep::fake::reset();
    super::ulp::fake::reset();
    super::heap::fake::reset();
    super::sync::fake::deny_timed_locks(false);
    super::console::fake::reset();
    super::coredump::fake::reset();
    super::wifi_core::fake::reset();
    super::wifi_sta::fake::reset();
    super::espnow::fake::reset();
    super::ble_port::fake::reset();
}

pub use super::adc::fake as adc;
pub use super::ble_port::fake as ble_port;
pub use super::console::fake as console;
pub use super::coredump::fake as coredump;
pub use super::espnow::fake as espnow;
pub use super::exec::fake as exec;
pub use super::flash_io::fake as flash;
pub use super::gpio::fake as gpio;
pub use super::heap::fake as heap;
pub use super::i2c::fake as i2c;
pub use super::idle::fake as idle;
pub use super::lcd::fake as lcd;
pub use super::led_strip::fake as led_strip;
pub use super::log::fake as log;
pub use super::nvs::fake as nvs;
pub use super::pwm::fake as pwm;
pub use super::sleep::fake as sleep;
pub use super::sync::fake as sync;
pub use super::system::fake as system;
pub use super::task::fake as task;
pub use super::time::fake as time;
pub use super::timer::fake as timer;
pub use super::ulp::fake as ulp;
pub use super::wifi_core::fake as wifi_core;
pub use super::wifi_sta::fake as wifi_sta;
