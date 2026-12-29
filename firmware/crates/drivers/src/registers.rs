//! 8-bit register access for the IMU and the haptic driver.
use embedded_hal_async::i2c::I2c;

pub struct Registers<I> {
    i2c: I,
    pub addr: u8,
}
impl<I: I2c> Registers<I> {
    pub const fn new(i2c: I, addr: u8) -> Self {
        Registers { i2c, addr }
    }
    /// False if the device did not answer.
    pub async fn write(&mut self, reg: u8, value: u8) -> bool {
        self.i2c.write(self.addr, &[reg, value]).await.is_ok()
    }
    pub async fn read_buf(&mut self, reg: u8, data: &mut [u8]) -> bool {
        self.i2c.write_read(self.addr, &[reg], data).await.is_ok()
    }
    pub async fn read(&mut self, reg: u8) -> Option<u8> {
        let mut value = [0];
        self.read_buf(reg, &mut value).await.then_some(value[0])
    }
    /// Replaces the bits in `mask`. Nothing is written when the read fails.
    pub async fn update(&mut self, reg: u8, mask: u8, value: u8) -> bool {
        match self.read(reg).await {
            Some(old) => self.write(reg, (old & !mask) | (value & mask)).await,
            None => false,
        }
    }
    pub async fn set_bit(&mut self, reg: u8, bit: u8) -> bool {
        self.update(reg, 1 << bit, 1 << bit).await
    }
    pub async fn clear_bit(&mut self, reg: u8, bit: u8) -> bool {
        self.update(reg, 1 << bit, 0).await
    }
}
