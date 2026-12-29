//! CST816S: one finger.
use crate::touch::{Contacts, InitFailed, coordinate, pulse_reset};
use core::ffi::CStr;
use embedded_hal::digital::OutputPin;
use embedded_hal_async::i2c::I2c;

const TAG: &CStr = c"CST816S";
const ADDRESS: u8 = 0x15;

pub struct Cst816s<I, P> {
    i2c: I,
    reset: Option<P>,
}
impl<I: I2c, P: OutputPin> Cst816s<I, P> {
    pub fn new(i2c: I, reset: Option<P>) -> Self {
        Cst816s { i2c, reset }
    }
    async fn register(&mut self, register: u8, data: &mut [u8]) -> Result<(), I::Error> {
        self.i2c.write_read(ADDRESS, &[register], data).await
    }
    /// Resets the chip and checks that it answers.
    pub async fn init(&mut self) -> Result<(), InitFailed> {
        pulse_reset(&mut self.reset, 200, 200).await;
        let mut id = [0];
        if self.register(0xA7, &mut id).await.is_err() {
            pm_hal::loge!(TAG, "Read ID failed");
            pm_hal::loge!(TAG, "Initialization failed!");
            return Err(InitFailed);
        }
        pm_hal::logi!(TAG, "IC id: {}", id[0]);
        Ok(())
    }
    /// Asks for the contacts. An error is logged.
    pub async fn read(&mut self) -> Contacts {
        let mut d = [0; 5];
        if self.register(0x02, &mut d).await.is_err() {
            pm_hal::loge!(TAG, "I2C read failed");
            return Contacts::default();
        }
        let point = (coordinate(d[1], d[2]), coordinate(d[3], d[4]));
        Contacts::from_slice(&[point][..d[0].min(1) as usize])
    }
}
