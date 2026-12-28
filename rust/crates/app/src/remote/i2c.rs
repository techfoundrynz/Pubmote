//! Register access on the shared I2C bus.
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use pm_board as board;
use pm_hal::{EspErr, EspResult, i2c, loge, logi, sync::Mutex};

const TAG: &core::ffi::CStr = c"PUBREMOTE-I2C";
const MAX_DEVICES: usize = 8;

static READY: AtomicBool = AtomicBool::new(false);
/// Addresses used so far. The C++ firmware has a handle for each, and room for eight.
static DEVICES: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn use_device(address: u8) -> EspResult {
    if !READY.load(SeqCst) {
        loge!(TAG, "I2C bus not initialized");
        return Err(EspErr::FAIL);
    }
    let mut devices = DEVICES.lock();
    if !devices.contains(&address) {
        if devices.len() >= MAX_DEVICES {
            loge!(TAG, "Failed to get device handle for address 0x{address:02X}");
            return Err(EspErr::FAIL);
        }
        devices.push(address);
    }
    Ok(())
}
fn write_bytes(register: u8, data: &[u8]) -> EspResult<Vec<u8>> {
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(1 + data.len()).is_err() {
        loge!(TAG, "Failed to allocate write buffer");
        return Err(EspErr::NO_MEM);
    }
    bytes.push(register);
    bytes.extend_from_slice(data);
    Ok(bytes)
}
fn check_read(device: u8, data: &[u8]) -> EspResult {
    if READY.load(SeqCst) && data.is_empty() {
        loge!(TAG, "Invalid read parameters");
        return Err(EspErr::INVALID_ARG);
    }
    use_device(device)
}
fn log_write(error: &EspErr) {
    loge!(TAG, "I2C write failed: {error}");
}
fn log_read(error: &EspErr) {
    loge!(TAG, "I2C read failed: {error}");
}
pub async fn i2c_write(device: u8, register: u8, data: &[u8], timeout_ms: i32) -> EspResult {
    use_device(device)?;
    let bytes = write_bytes(register, data)?;
    i2c::transfer(device, &bytes, &mut [], timeout_ms).await.inspect_err(log_write)
}
pub async fn i2c_read(device: u8, register: u8, data: &mut [u8], timeout_ms: i32) -> EspResult {
    check_read(device, data)?;
    i2c::transfer(device, &[register], data, timeout_ms).await.inspect_err(log_read)
}
/// [`i2c_write`] for early boot, before the executors run.
pub fn i2c_write_blocking(device: u8, register: u8, data: &[u8], timeout_ms: i32) -> EspResult {
    use_device(device)?;
    let bytes = write_bytes(register, data)?;
    i2c::transfer_blocking(device, &bytes, &mut [], timeout_ms).inspect_err(log_write)
}
/// [`i2c_read`] for early boot, before the executors run.
pub fn i2c_read_blocking(device: u8, register: u8, data: &mut [u8], timeout_ms: i32) -> EspResult {
    check_read(device, data)?;
    i2c::transfer_blocking(device, &[register], data, timeout_ms).inspect_err(log_read)
}
pub fn init_i2c() {
    if board::I2C_SDA < 0 || board::I2C_SCL < 0 {
        return;
    }
    logi!(TAG, "Initializing I2C for display touch");
    crate::boot::check(i2c::init(board::I2C_SDA, board::I2C_SCL));
    DEVICES.lock().clear();
    READY.store(true, SeqCst);
}
