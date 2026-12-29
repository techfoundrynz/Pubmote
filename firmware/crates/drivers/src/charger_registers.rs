//! Byte-wide register access of the charger drivers: a failed read is -1. Some callers use that value as if it
//! was read, as XPowersLib does. That is kept, so that the bytes on the bus stay those of a tested driver.
use embassy_time::{Duration, with_timeout};
use embedded_hal_async::i2c::I2c;

const TIMEOUT_MS: u64 = 500;

pub(crate) struct Registers<I> {
    i2c: I,
    address: u8,
}
impl<I: I2c> Registers<I> {
    pub const fn new(i2c: I, address: u8) -> Self {
        Registers { i2c, address }
    }
    /// -1 when the read failed.
    pub async fn read(&mut self, register: u8) -> i32 {
        self.read_within(register, TIMEOUT_MS).await
    }
    pub async fn read_within(&mut self, register: u8, timeout_ms: u64) -> i32 {
        let mut value = [0];
        let write = [register];
        let read = self.i2c.write_read(self.address, &write, &mut value);
        match with_timeout(Duration::from_millis(timeout_ms), read).await {
            Ok(Ok(())) => value[0] as i32,
            _ => -1,
        }
    }
    /// Writes the low byte.
    pub async fn write(&mut self, register: u8, value: i32) -> bool {
        let bytes = [register, value as u8];
        let write = self.i2c.write(self.address, &bytes);
        matches!(with_timeout(Duration::from_millis(TIMEOUT_MS), write).await, Ok(Ok(())))
    }
    /// Read, change, write. No write after a failed read.
    pub async fn update(&mut self, register: u8, change: impl FnOnce(i32) -> i32) -> bool {
        match self.read(register).await {
            -1 => false,
            value => self.write(register, change(value)).await,
        }
    }
    /// The same, but it also writes after a failed read, as if -1 was read.
    pub async fn update_unchecked(&mut self, register: u8, change: impl FnOnce(i32) -> i32) -> bool {
        let value = self.read(register).await;
        self.write(register, change(value)).await
    }
    pub async fn set_bit(&mut self, register: u8, bit: u8) -> bool {
        self.update(register, |v| v | 1 << bit).await
    }
    pub async fn clear_bit(&mut self, register: u8, bit: u8) -> bool {
        self.update(register, |v| v & !(1 << bit)).await
    }
    /// False after a failed read.
    pub async fn bit(&mut self, register: u8, bit: u8) -> bool {
        match self.read(register).await {
            -1 => false,
            value => value & 1 << bit != 0,
        }
    }
}
