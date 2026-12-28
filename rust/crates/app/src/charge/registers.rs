//! Byte-wide register access as XPowersLib does it: a failed read is -1, and
//! some of its functions use that value as if it was read. The callers keep
//! such cases, so the bytes on the bus stay the same.
use crate::remote::i2c::{i2c_read, i2c_write};

const TIMEOUT_MS: i32 = 500;

pub(super) struct Registers(pub u8);
impl Registers {
    /// -1 when the read failed.
    pub async fn read(&self, register: u8) -> i32 {
        self.read_within(register, TIMEOUT_MS).await
    }
    pub async fn read_within(&self, register: u8, timeout_ms: i32) -> i32 {
        let mut value = [0];
        match i2c_read(self.0, register, &mut value, timeout_ms).await {
            Ok(()) => value[0] as i32,
            Err(_) => -1,
        }
    }
    /// Writes the low byte.
    pub async fn write(&self, register: u8, value: i32) -> bool {
        i2c_write(self.0, register, &[value as u8], TIMEOUT_MS).await.is_ok()
    }
    /// Read, change, write. No write after a failed read.
    pub async fn update(&self, register: u8, change: impl FnOnce(i32) -> i32) -> bool {
        match self.read(register).await {
            -1 => false,
            value => self.write(register, change(value)).await,
        }
    }
    /// The same, but XPowersLib does not check the read here.
    pub async fn update_unchecked(&self, register: u8, change: impl FnOnce(i32) -> i32) -> bool {
        let value = self.read(register).await;
        self.write(register, change(value)).await
    }
    pub async fn set_bit(&self, register: u8, bit: u8) -> bool {
        self.update(register, |v| v | 1 << bit).await
    }
    pub async fn clear_bit(&self, register: u8, bit: u8) -> bool {
        self.update(register, |v| v & !(1 << bit)).await
    }
    /// False after a failed read.
    pub async fn bit(&self, register: u8, bit: u8) -> bool {
        match self.read(register).await {
            -1 => false,
            value => value & 1 << bit != 0,
        }
    }
}
