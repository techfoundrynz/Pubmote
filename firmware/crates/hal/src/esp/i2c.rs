//! The shared I2C bus on I2C0.
use crate::{EspErr, EspResult};
use alloc::boxed::Box;
use core::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex};
use embassy_time::{Duration, with_timeout};
use esp_hal::{
    Async,
    gpio::AnyPin,
    i2c::master::{BusTimeout, Config, I2c, Operation, SoftwareTimeout},
    peripherals::I2C0,
    time::{self, Rate},
};

struct Bus(I2c<'static, Async>);
// SAFETY: `esp-hal` marks the driver as not `Send`, because its interrupt stays on the core that
// created it. That is fine here: the interrupt only wakes the waiting task, on whichever core.
unsafe impl Send for Bus {}
/// A transfer that may move to another thread between two polls.
struct SendFuture<F>(F);
// SAFETY: as for `Bus`: the interrupt only wakes the waiting task, and the transfer has exclusive use of the bus.
unsafe impl<F> Send for SendFuture<F> {}
impl<F: Future> Future for SendFuture<F> {
    type Output = F::Output;
    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<F::Output> {
        // SAFETY: the inner future is never moved out of the pinned wrapper.
        unsafe { self.map_unchecked_mut(|s| &mut s.0) }.poll(context)
    }
}
static BUS: Mutex<CriticalSectionRawMutex, Option<Bus>> = Mutex::new(None);

/// Creates the shared 100 kHz bus. The board has the pull-ups.
pub fn init(sda: i32, scl: i32) -> EspResult {
    let mut bus = BUS.try_lock().map_err(|_| EspErr::INVALID_STATE)?;
    if bus.is_some() {
        return Err(EspErr::INVALID_STATE);
    }
    if !super::gpio::is_valid(sda) || !super::gpio::is_valid(scl) {
        return Err(EspErr::INVALID_ARG);
    }
    let config = Config::default()
        .with_frequency(Rate::from_khz(100))
        .with_timeout(BusTimeout::BusCycles(200))
        // A byte takes 0.1 ms. Without this limit the driver polls for ever, and starves the idle context, when the
        // hardware reports the end of a transfer but a command is still open.
        .with_software_timeout(SoftwareTimeout::PerByte(time::Duration::from_millis(10)));
    // SAFETY: only this module uses I2C0 and the two pins, and `bus` was empty.
    let (port, sda, scl) = unsafe { (I2C0::steal(), AnyPin::steal(sda as u8), AnyPin::steal(scl as u8)) };
    let driver = I2c::new(port, config).map_err(|_| EspErr::INVALID_ARG)?;
    *bus = Some(Bus(driver.with_sda(sda).with_scl(scl).into_async()));
    Ok(())
}

/// `None` after the time is over. A negative time means forever, as in ESP-IDF.
async fn within<R>(timeout_ms: i32, wait: impl Future<Output = R>) -> Option<R> {
    match u64::try_from(timeout_ms) {
        Ok(ms) => with_timeout(Duration::from_millis(ms), wait).await.ok(),
        Err(_) => Some(wait.await),
    }
}
/// Writes `write`, then reads into `read` with a repeated start. Either may be empty. A device that does
/// not answer gives `INVALID_RESPONSE`, a busy bus `TIMEOUT`.
///
/// It may be dropped: that stops the hardware, and the next transfer frees the bus first.
pub async fn transfer(addr: u8, write: &[u8], read: &mut [u8], timeout_ms: i32) -> EspResult {
    let mut bus = within(timeout_ms, BUS.lock()).await.ok_or(EspErr::TIMEOUT)?;
    let bus = bus.as_mut().ok_or(EspErr::INVALID_STATE)?;
    let (no_write, no_read) = (write.is_empty(), read.is_empty());
    let mut both = [Operation::Write(write), Operation::Read(read)];
    let operations = match (no_write, no_read) {
        (_, true) => &mut both[..1],
        (true, false) => &mut both[1..],
        (false, false) => &mut both[..],
    };
    // On the heap: each `async fn` between here and the task keeps a copy of what it waits for, and its poll function
    // up to two more on the stack. The 350 bytes of the driver's future became 1.8 KB of stack for each layer.
    let transfer = Box::pin(SendFuture(async { bus.0.transaction_async(addr, operations).await }));
    match within(timeout_ms, transfer).await {
        Some(Ok(())) => Ok(()),
        // ESP-IDF 6.1 reports every failed transfer this way, also one that took too long.
        _ => Err(EspErr::INVALID_RESPONSE),
    }
}
/// [`transfer`] for early boot and other threads that may block. Never call it on an executor.
pub fn transfer_blocking(addr: u8, write: &[u8], read: &mut [u8], timeout_ms: i32) -> EspResult {
    super::exec::block_on(transfer(addr, write, read, timeout_ms))
}
