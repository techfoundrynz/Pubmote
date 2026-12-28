//! The shared I2C bus on I2C0.
use super::sync::{Mutex, Semaphore};
use crate::{EspErr, EspResult};
use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};
use esp_hal::{
    Async,
    gpio::AnyPin,
    i2c::master::{BusTimeout, Config, I2c, Operation},
    peripherals::I2C0,
    time::Rate,
};

struct Bus(I2c<'static, Async>);
// SAFETY: `esp-hal` marks the driver as not `Send`, because its interrupt stays on the core that
// created it. That is fine here: the interrupt only wakes the waiting task, on whichever core.
unsafe impl Send for Bus {}
static BUS: Mutex<Option<Bus>> = Mutex::new(None);

/// Creates the shared 100 kHz bus. The board has the pull-ups.
pub fn init(sda: i32, scl: i32) -> EspResult {
    let mut bus = BUS.lock();
    if bus.is_some() {
        return Err(EspErr::INVALID_STATE);
    }
    if !super::gpio::is_valid(sda) || !super::gpio::is_valid(scl) {
        return Err(EspErr::INVALID_ARG);
    }
    let config = Config::default().with_frequency(Rate::from_khz(100)).with_timeout(BusTimeout::BusCycles(200));
    // SAFETY: only this module uses I2C0 and the two pins, and `bus` was empty.
    let (port, sda, scl) = unsafe { (I2C0::steal(), AnyPin::steal(sda as u8), AnyPin::steal(scl as u8)) };
    let driver = I2c::new(port, config).map_err(|_| EspErr::INVALID_ARG)?;
    *bus = Some(Bus(driver.with_sda(sda).with_scl(scl).into_async()));
    Ok(())
}
/// Deletes the bus and all cached devices.
pub fn deinit() {
    *BUS.lock() = None;
}
/// Writes `write`, then reads into `read` with a repeated start. Either may be
/// empty. A device that does not answer gives `INVALID_RESPONSE`, a busy bus `TIMEOUT`.
pub fn transfer(addr: u8, write: &[u8], read: &mut [u8], timeout_ms: i32) -> EspResult {
    // A negative time means forever, as in ESP-IDF.
    let timeout = u32::try_from(timeout_ms).unwrap_or(crate::FOREVER);
    let mut bus = BUS.lock_for(timeout).ok_or(EspErr::TIMEOUT)?;
    let Bus(bus) = bus.as_mut().ok_or(EspErr::INVALID_STATE)?;
    let result = match (write.is_empty(), read.is_empty()) {
        (_, true) => wait_for(timeout, bus.transaction_async(addr, &mut [Operation::Write(write)])),
        (true, false) => wait_for(timeout, bus.transaction_async(addr, &mut [Operation::Read(read)])),
        (false, false) => {
            wait_for(timeout, bus.transaction_async(addr, &mut [Operation::Write(write), Operation::Read(read)]))
        }
    };
    match result {
        Some(Ok(())) => Ok(()),
        // ESP-IDF 6.1 reports every failed transfer this way, also one that took too long.
        _ => Err(EspErr::INVALID_RESPONSE),
    }
}

/// Given by the I2C interrupt. Only the task that owns `BUS` waits for it.
static WAKE: Semaphore = Semaphore::new();
static WAKER: RawWakerVTable = RawWakerVTable::new(|_| WAKER_DATA, |_| WAKE.give(), |_| WAKE.give(), |_| {});
const WAKER_DATA: RawWaker = RawWaker::new(core::ptr::null(), &WAKER);

/// Runs a transfer. Dropping it after the timeout stops the hardware and frees the bus.
fn wait_for<R>(timeout_ms: u32, transfer: impl Future<Output = R>) -> Option<R> {
    WAKE.take(0);
    // SAFETY: the functions of the table use no data.
    let waker = unsafe { Waker::from_raw(WAKER_DATA) };
    let mut context = Context::from_waker(&waker);
    let mut transfer = pin!(transfer);
    let end = super::time::now_ms().saturating_add(timeout_ms as i64);
    loop {
        if let Poll::Ready(result) = transfer.as_mut().poll(&mut context) {
            return Some(result);
        }
        let left =
            if timeout_ms == crate::FOREVER { crate::FOREVER } else { (end - super::time::now_ms()).max(0) as u32 };
        if left == 0 || !WAKE.take(left) {
            return None;
        }
    }
}
