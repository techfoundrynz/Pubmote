//! FT5x06 family, here the FT3168: up to five fingers.
use crate::touch::{Contacts, InitFailed, MAX_POINTS, coordinate, pulse_reset};
use core::ffi::CStr;
use embedded_hal::digital::OutputPin;
use embedded_hal_async::i2c::I2c;

const TAG: &CStr = c"FT5x06";
const ADDRESS: u8 = 0x38;
const POINT_BYTES: usize = 6;

const CHIP_ID: u8 = 0xA3;
const SETUP: [(u8, u8); 9] = [
    (0x80, 70), // Valid touching detect threshold
    (0x81, 60), // Valid touching peak detect threshold
    (0x82, 16), // Touch focus threshold
    (0x83, 60), // Threshold when there is surface water
    (0x84, 10), // Threshold of temperature compensation
    (0x85, 20), // Touch difference threshold
    (0x87, 2),  // Delay to enter 'Monitor' status (s)
    (0x88, 12), // Period of 'Active' status (ms)
    (0x89, 40), // Timer to enter 'idle' when in 'Monitor' (ms)
];

pub struct Ft5x06<I, P> {
    i2c: I,
    reset: Option<P>,
}
impl<I: I2c, P: OutputPin> Ft5x06<I, P> {
    pub fn new(i2c: I, reset: Option<P>) -> Self {
        Ft5x06 { i2c, reset }
    }
    async fn register(&mut self, register: u8, data: &mut [u8]) -> Result<(), I::Error> {
        self.i2c.write_read(ADDRESS, &[register], data).await.inspect_err(|_| pm_hal::loge!(TAG, "I2C read error!"))
    }
    /// Resets the chip and sets it up.
    pub async fn init(&mut self) -> Result<(), InitFailed> {
        pulse_reset(&mut self.reset, 10, 10).await;
        // Every register is written, also after a failure.
        let mut result = Ok(());
        for (register, value) in SETUP {
            result = result.and(self.i2c.write(ADDRESS, &[register, value]).await);
        }
        if let Err(e) = &result {
            pm_hal::loge!(TAG, "FT5x06 init failed");
            pm_hal::loge!(TAG, "Error ({:?})! Touch controller FT5x06 initialization failed!", e);
        }
        result.map_err(|_| InitFailed)
    }
    /// Starts the chip again if it hangs: every register is then 0, and it reports no touch. A sleeping chip does not
    /// answer, which is fine. Returns whether it was started again.
    pub async fn check(&mut self) -> bool {
        let mut id = [0];
        let hangs = self.i2c.write_read(ADDRESS, &[CHIP_ID], &mut id).await.is_ok() && id[0] == 0;
        if hangs {
            let _ = self.init().await;
        }
        hangs
    }
    /// Asks for the contacts. An error is logged.
    pub async fn read(&mut self) -> Contacts {
        let mut count = [0];
        let _ = self.register(0x02, &mut count).await; // Leaves 0 after an error.
        let count = count[0] as usize;
        if count == 0 || count > MAX_POINTS {
            return Contacts::default();
        }
        let mut d = [0; POINT_BYTES * MAX_POINTS];
        let d = &mut d[..POINT_BYTES * count];
        if self.register(0x03, d).await.is_err() {
            return Contacts::default();
        }
        let mut points = [(0, 0); MAX_POINTS];
        for (point, d) in points.iter_mut().zip(d.chunks(POINT_BYTES)) {
            *point = (coordinate(d[0], d[1]), coordinate(d[2], d[3]));
        }
        Contacts::from_slice(&points[..count])
    }
}
