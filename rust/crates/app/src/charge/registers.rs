//! Byte-wide register access as XPowersLib does it: a failed read is -1, and
//! some of its functions use that value as if it was read. The callers keep
//! such cases, so the bytes on the bus stay the same.
use crate::remote::i2c::{i2c_read, i2c_write};

const TIMEOUT_MS: i32 = 500;

pub(super) struct Registers(pub u8);
impl Registers {
    /// -1 when the read failed.
    pub fn read(&self, register: u8) -> i32 {
        self.read_within(register, TIMEOUT_MS)
    }
    pub fn read_within(&self, register: u8, timeout_ms: i32) -> i32 {
        let mut value = [0];
        match i2c_read(self.0, register, &mut value, timeout_ms) {
            Ok(()) => value[0] as i32,
            Err(_) => -1,
        }
    }
    /// Writes the low byte.
    pub fn write(&self, register: u8, value: i32) -> bool {
        i2c_write(self.0, register, &[value as u8], TIMEOUT_MS).is_ok()
    }
    /// Read, change, write. No write after a failed read.
    pub fn update(&self, register: u8, change: impl FnOnce(i32) -> i32) -> bool {
        match self.read(register) {
            -1 => false,
            value => self.write(register, change(value)),
        }
    }
    /// The same, but XPowersLib does not check the read here.
    pub fn update_unchecked(&self, register: u8, change: impl FnOnce(i32) -> i32) -> bool {
        self.write(register, change(self.read(register)))
    }
    pub fn set_bit(&self, register: u8, bit: u8) -> bool {
        self.update(register, |v| v | 1 << bit)
    }
    pub fn clear_bit(&self, register: u8, bit: u8) -> bool {
        self.update(register, |v| v & !(1 << bit))
    }
    /// False after a failed read.
    pub fn bit(&self, register: u8, bit: u8) -> bool {
        match self.read(register) {
            -1 => false,
            value => value & 1 << bit != 0,
        }
    }
}
