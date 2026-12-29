//! CST9217: one finger, 16-bit registers. It is polled, its INT pin is not used.
use crate::touch::{Contacts, InitFailed, pulse_reset};
use core::ffi::CStr;
use embedded_hal::digital::OutputPin;
use embedded_hal_async::i2c::I2c;
use pm_hal::time::delay_ticks;

const TAG: &CStr = c"CST9217";
const ADDRESS: u8 = 0x5A;
const RETRIES: usize = 5;
const ACK: u8 = 0xAB;
const PRESSED: u8 = 0x06;

/// All tries failed.
struct NoAnswer;
pub struct Cst9217<I, P> {
    i2c: I,
    reset: Option<P>,
    /// The contact stays until the next good read, also after it was delivered.
    contacts: Contacts,
}
impl<I: I2c, P: OutputPin> Cst9217<I, P> {
    pub fn new(i2c: I, reset: Option<P>) -> Self {
        Cst9217 { i2c, reset, contacts: Contacts::default() }
    }
    /// Starts to read a register. The controller needs a stop and 2 ms before the data.
    async fn select(&mut self, register: u16) -> Result<(), I::Error> {
        self.i2c.write(ADDRESS, &register.to_be_bytes()).await?;
        delay_ticks(2).await;
        Ok(())
    }
    /// Reads a register, with five tries.
    async fn register(&mut self, register: u16, data: &mut [u8]) -> Result<(), NoAnswer> {
        for _ in 0..RETRIES {
            if self.select(register).await.is_ok() && self.i2c.read(ADDRESS, data).await.is_ok() {
                return Ok(());
            }
            delay_ticks(3).await;
        }
        if self.reset.is_some() {
            pm_hal::logw!(TAG, "Trigger hardware reset");
            pulse_reset(&mut self.reset, 10, 100).await;
        }
        Err(NoAnswer)
    }
    async fn enter_command_mode(&mut self) -> Result<(), NoAnswer> {
        for _ in 0..RETRIES {
            if self.select(0xD101).await.is_ok() && self.i2c.write(ADDRESS, &[0xD1, 0x01]).await.is_ok() {
                return Ok(());
            }
            delay_ticks(3).await;
        }
        Err(NoAnswer)
    }
    /// `read_config`: only for the log, but a failure means that there is no controller.
    async fn read_config(&mut self) -> Result<(), NoAnswer> {
        self.enter_command_mode().await.inspect_err(|_| pm_hal::loge!(TAG, "Enter command mode failed"))?;
        delay_ticks(10).await;
        let mut d = [0; 4];
        let words = |d: [u8; 4]| (u16::from_le_bytes([d[0], d[1]]), u16::from_le_bytes([d[2], d[3]]));
        self.register(0xD1FC, &mut d).await.inspect_err(|_| pm_hal::loge!(TAG, "Read checkcode failed"))?;
        pm_hal::logi!(TAG, "Checkcode: 0x{:02X}{:02X}{:02X}{:02X}", d[0], d[1], d[2], d[3]);
        self.register(0xD1F8, &mut d).await.inspect_err(|_| pm_hal::loge!(TAG, "Read resolution failed"))?;
        let (x, y) = words(d);
        pm_hal::logi!(TAG, "Resolution X: {}, Y: {}", x, y);
        self.register(0xD204, &mut d).await.inspect_err(|_| pm_hal::loge!(TAG, "Read project ID failed"))?;
        let (project, chip) = words(d);
        pm_hal::logi!(TAG, "Chip Type: 0x{:04X}, ProjectID: 0x{:04X}", chip, project);
        Ok(())
    }
    /// Resets the chip and checks that it answers.
    pub async fn init(&mut self) -> Result<(), InitFailed> {
        pulse_reset(&mut self.reset, 10, 50).await;
        self.read_config().await.map_err(|NoAnswer| {
            pm_hal::loge!(TAG, "Read config failed");
            InitFailed
        })
    }
    /// Asks for the contacts. An error is logged.
    pub async fn read(&mut self) -> Contacts {
        let mut d = [0; 10];
        if self.register(0xD000, &mut d).await.is_err() {
            pm_hal::loge!(TAG, "Read data failed");
            pulse_reset(&mut self.reset, 10, 50).await;
        } else if d[6] == ACK {
            let pressed = d[5] & 0x7F > 0 && d[0] & 0x0F == PRESSED;
            let x = (d[1] as u16) << 4 | (d[3] >> 4) as u16;
            let y = (d[2] as u16) << 4 | (d[3] & 0x0F) as u16;
            self.contacts = Contacts::from_slice(&[(x, y)][..pressed as usize]);
        }
        self.contacts
    }
}
