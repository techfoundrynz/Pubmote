//! GC9A01 round TFT on a four wire SPI bus.
use crate::panel::{InitCmd, Window};
use core::ffi::CStr;
use embedded_hal::digital::OutputPin;
use pm_hal::{
    EspErr, EspResult,
    bus::Output,
    lcd::{Chunk, Lcd},
    time::delay_ticks,
};

const TAG: &CStr = c"gc9a01";

const MADCTL_MX: u8 = 1 << 6;
const MADCTL_BGR: u8 = 1 << 3;

const INIT: &[InitCmd] = &[
    // Enable inter register
    (0xFE, &[], 0),
    (0xEF, &[], 0),
    (0xEB, &[0x14], 0),
    (0x84, &[0x60], 0),
    (0x85, &[0xFF], 0),
    (0x86, &[0xFF], 0),
    (0x87, &[0xFF], 0),
    (0x8E, &[0xFF], 0),
    (0x8F, &[0xFF], 0),
    (0x88, &[0x0A], 0),
    (0x89, &[0x23], 0),
    (0x8A, &[0x00], 0),
    (0x8B, &[0x80], 0),
    (0x8C, &[0x01], 0),
    (0x8D, &[0x03], 0),
    (0x90, &[0x08, 0x08, 0x08, 0x08], 0),
    (0xFF, &[0x60, 0x01, 0x04], 0),
    (0xC3, &[0x13], 0),
    (0xC4, &[0x13], 0),
    (0xC9, &[0x30], 0),
    (0xBE, &[0x11], 0),
    (0xE1, &[0x10, 0x0E], 0),
    (0xDF, &[0x21, 0x0C, 0x02], 0),
    // Gamma
    (0xF0, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A], 0),
    (0xF1, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F], 0),
    (0xF2, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A], 0),
    (0xF3, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F], 0),
    (0xED, &[0x1B, 0x0B], 0),
    (0xAE, &[0x77], 0),
    (0xCD, &[0x63], 0),
    (0x70, &[0x07, 0x07, 0x04, 0x0E, 0x0F, 0x09, 0x07, 0x08, 0x03], 0),
    (0xE8, &[0x34], 0), // 4 dot inversion
    (0x60, &[0x38, 0x0B, 0x6D, 0x6D, 0x39, 0xF0, 0x6D, 0x6D], 0),
    (0x61, &[0x38, 0xF4, 0x6D, 0x6D, 0x38, 0xF7, 0x6D, 0x6D], 0),
    (0x62, &[0x38, 0x0D, 0x71, 0xED, 0x70, 0x70, 0x38, 0x0F, 0x71, 0xEF, 0x70, 0x70], 0),
    (0x63, &[0x38, 0x11, 0x71, 0xF1, 0x70, 0x70, 0x38, 0x13, 0x71, 0xF3, 0x70, 0x70], 0),
    (0x64, &[0x28, 0x29, 0xF1, 0x01, 0xF1, 0x00, 0x07], 0),
    (0x66, &[0x3C, 0x00, 0xCD, 0x67, 0x45, 0x45, 0x10, 0x00, 0x00, 0x00], 0),
    (0x67, &[0x00, 0x3C, 0x00, 0x00, 0x00, 0x01, 0x54, 0x10, 0x32, 0x98], 0),
    (0x74, &[0x10, 0x45, 0x80, 0x00, 0x00, 0x4E, 0x00], 0),
    (0x98, &[0x3E, 0x07], 0),
    (0x99, &[0x3E, 0x07], 0),
];

pub struct Gc9a01 {
    pub bus: Lcd,
    reset: Option<Output>,
    madctl: u8,
    gap: (usize, usize),
}
impl Gc9a01 {
    /// `gap` is the column and row of the first visible pixel.
    pub fn new(bus: Lcd, reset: Option<Output>, gap: (usize, usize)) -> Self {
        pm_hal::logi!(TAG, "LCD panel create success, version: 2.0.4");
        Gc9a01 { bus, reset, madctl: MADCTL_BGR, gap }
    }
    fn tx(&mut self, cmd: u8, params: &[u8]) -> EspResult {
        self.bus.tx_param(cmd, params).inspect_err(|_| pm_hal::loge!(TAG, "send command failed"))
    }
    /// `panel_gc9a01_reset`
    pub async fn reset(&mut self) -> EspResult {
        if let Some(pin) = &mut self.reset {
            // Pins of the ESP32 cannot fail.
            let _ = pin.set_low();
            delay_ticks(10).await;
            let _ = pin.set_high();
            delay_ticks(10).await;
        } else {
            self.tx(0x01, &[])?;
            delay_ticks(20).await; // At least 5 ms before the next command.
        }
        Ok(())
    }
    /// `panel_gc9a01_init`
    pub async fn init(&mut self) -> EspResult {
        // The panel sleeps with the display off after power on and reset.
        self.tx(0x11, &[])?;
        delay_ticks(100).await;
        self.tx(0x36, &[self.madctl])?;
        self.tx(0x3A, &[0x55])?; // RGB565
        for &(cmd, params, wait) in INIT {
            self.tx(cmd, params)?;
            if wait > 0 {
                delay_ticks(wait).await;
            }
        }
        Ok(())
    }
    pub fn invert_color(&mut self, on: bool) -> EspResult {
        self.tx(if on { 0x21 } else { 0x20 }, &[])
    }
    pub fn mirror_x(&mut self, on: bool) -> EspResult {
        self.madctl = if on { self.madctl | MADCTL_MX } else { self.madctl & !MADCTL_MX };
        self.tx(0x36, &[self.madctl])
    }
    pub fn disp_on_off(&mut self, on: bool) -> EspResult {
        self.tx(if on { 0x29 } else { 0x28 }, &[])
    }
    /// Starts to send the pixels of a window. On success the bus owns the chunk until
    /// [`Lcd::take_done`]; on an error it comes back at once. Unlike the SH8601 driver, this
    /// one always sends both window registers.
    pub fn draw(&mut self, window: Window, pixels: Chunk) -> Result<(), (EspErr, Chunk)> {
        let (columns, rows) = window.registers(self.gap);
        if let Err(e) = self.tx(0x2A, &columns).and_then(|()| self.tx(0x2B, &rows)) {
            return Err((e, pixels));
        }
        self.bus
            .tx_color(0x2C, pixels, window.bytes())
            .inspect_err(|_| pm_hal::loge!(TAG, "send color failed"))
    }
}
