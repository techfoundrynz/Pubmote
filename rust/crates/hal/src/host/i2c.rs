use crate::{EspErr, EspResult};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
use core::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::sync::Mutex;

/// A fake device: gets the written bytes and fills `read` (may be empty).
pub type Device = Box<dyn FnMut(&[u8], &mut [u8]) -> EspResult + Send>;
static DEVICES: Mutex<BTreeMap<u8, Device>> = Mutex::new(BTreeMap::new());
static TIMEOUT_MS: AtomicI32 = AtomicI32::new(0);
static WRITES: Mutex<Vec<(u8, Vec<u8>)>> = Mutex::new(Vec::new());

/// Creates the shared 100 kHz bus.
pub fn init(_sda: i32, _scl: i32) -> EspResult {
    Ok(())
}
/// Deletes the bus and all cached devices.
pub fn deinit() {}
/// Writes `write`, then reads into `read` with a repeated start. Either may be empty. Finishes at once.
pub async fn transfer(addr: u8, write: &[u8], read: &mut [u8], timeout_ms: i32) -> EspResult {
    transfer_blocking(addr, write, read, timeout_ms)
}
/// [`transfer`] for early boot and other threads that may block.
pub fn transfer_blocking(addr: u8, write: &[u8], read: &mut [u8], timeout_ms: i32) -> EspResult {
    TIMEOUT_MS.store(timeout_ms, SeqCst);
    if read.is_empty() {
        WRITES.lock().unwrap().push((addr, write.to_vec()));
    }
    match DEVICES.lock().unwrap().get_mut(&addr) {
        Some(device) => device(write, read),
        None => Err(EspErr::INVALID_RESPONSE), // The error of IDF 6.1 for every failed transfer.
    }
}
pub mod fake {
    use super::*;
    pub fn reset() {
        DEVICES.lock().unwrap().clear();
        WRITES.lock().unwrap().clear();
    }
    pub fn attach(addr: u8, device: Device) {
        DEVICES.lock().unwrap().insert(addr, device);
    }
    /// The timeout of the transfer that the fake device is handling.
    pub fn timeout_ms() -> i32 {
        TIMEOUT_MS.load(SeqCst)
    }
    /// All write-only transfers: address and bytes (register first).
    pub fn writes() -> Vec<(u8, Vec<u8>)> {
        WRITES.lock().unwrap().clone()
    }
}
