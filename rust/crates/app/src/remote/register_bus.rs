//! Register access for the sensor drivers, so tests can run them on a simulated bus.
use pm_hal::i2c::transfer_blocking;

const TIMEOUT_MS: i32 = 500;

pub trait RegisterBus: Sync {
    /// False if the device did not answer.
    fn write(&self, addr: u8, reg: u8, value: u8, timeout_ms: i32) -> bool;
    fn read(&self, addr: u8, reg: u8, data: &mut [u8], timeout_ms: i32) -> bool;
}
// Blocks, until the haptic and IMU tasks use the async drivers of `pm-drivers`.
/// The I2C bus that all chips on the board share.
pub struct SharedI2c;
impl RegisterBus for SharedI2c {
    fn write(&self, addr: u8, reg: u8, value: u8, timeout_ms: i32) -> bool {
        transfer_blocking(addr, &[reg, value], &mut [], timeout_ms).is_ok()
    }
    fn read(&self, addr: u8, reg: u8, data: &mut [u8], timeout_ms: i32) -> bool {
        transfer_blocking(addr, &[reg], data, timeout_ms).is_ok()
    }
}

/// One device on the bus, with the helpers of SensorLib.
pub struct Device<'a, B> {
    pub bus: &'a B,
    pub addr: u8,
}
impl<B: RegisterBus> Device<'_, B> {
    pub fn write(&self, reg: u8, value: u8) -> bool {
        self.bus.write(self.addr, reg, value, TIMEOUT_MS)
    }
    pub fn read_buf(&self, reg: u8, data: &mut [u8]) -> bool {
        self.bus.read(self.addr, reg, data, TIMEOUT_MS)
    }
    pub fn read(&self, reg: u8) -> Option<u8> {
        let mut value = [0];
        self.read_buf(reg, &mut value).then_some(value[0])
    }
    /// Replaces the bits in `mask`. Nothing is written when the read fails.
    pub fn update(&self, reg: u8, mask: u8, value: u8) -> bool {
        match self.read(reg) {
            Some(old) => self.write(reg, (old & !mask) | (value & mask)),
            None => false,
        }
    }
    pub fn set_bit(&self, reg: u8, bit: u8) -> bool {
        self.update(reg, 1 << bit, 1 << bit)
    }
    pub fn clear_bit(&self, reg: u8, bit: u8) -> bool {
        self.update(reg, 1 << bit, 0)
    }
}
