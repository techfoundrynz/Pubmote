//! SH8601 and CO5300 AMOLED panels on a QSPI bus.
use crate::panel::{InitCmd, Window};
use core::ffi::CStr;
use embedded_hal::digital::OutputPin;
use pm_hal::{
    EspErr, EspResult,
    bus::Output,
    lcd::{Chunk, Lcd},
    time::delay_ticks,
};

const TAG: &CStr = c"sh8601";
const SLPOUT_DELAY: u32 = 120;
/// Command, parameters, delay after it in ms.
const SH8601_INIT: &[InitCmd] = &[
    (0x11, &[], SLPOUT_DELAY), // Sleep out
    (0x13, &[], 0),            // Normal display mode
    (0x20, &[], 0),            // Inversion off
    (0x3A, &[0x05], 0),        // Interface pixel format 16 bit/pixel
    (0x29, &[], 0),            // Display on
    (0x53, &[0x28], 0),        // Brightness control on and display dimming on
    (0x63, &[0xFF, 0x03], 0),  // HBM brightness at full scale
    (0x51, &[0x00, 0x00], 0),  // Brightness adjustment
    (0x58, &[0x00], 10),       // High contrast mode (sunlight readability enhancement)
];
const CO5300_INIT: &[InitCmd] = &[
    (0x11, &[], 80),
    (0xC4, &[0x80], 0), // SPI mode control
    (0x53, &[0x20], 1),
    (0x63, &[0xFF], 1),
    (0x51, &[0x00], 1),
    (0x29, &[], 10),
    // The UI restores brightness after the first complete frame reaches the panel.
    (0x51, &[0x00], 0),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Model {
    /// 10-bit brightness and its own bits for the high brightness mode.
    Sh8601,
    Co5300,
}
pub struct Sh8601 {
    pub bus: Lcd,
    model: Model,
    reset: Option<Output>,
    madctl: u8,
    gap: (usize, usize),
    /// Last column and row window. The controller keeps both registers, so an unchanged one is
    /// not sent again: chunks of one flush usually share the columns.
    last: (Option<[u8; 4]>, Option<[u8; 4]>),
}
impl Sh8601 {
    /// `gap` is the column and row of the first visible pixel.
    pub fn new(bus: Lcd, model: Model, reset: Option<Output>, gap: (usize, usize)) -> Self {
        pm_hal::logi!(TAG, "LCD panel create success, version: 2.0.1");
        Sh8601 { bus, model, reset, madctl: 0, gap, last: (None, None) }
    }
    fn tx(&mut self, cmd: u8, params: &[u8]) -> EspResult {
        self.bus.tx_param(cmd, params).inspect_err(|_| pm_hal::loge!(TAG, "send command failed"))
    }
    /// `panel_sh8601_reset`
    pub async fn reset(&mut self) -> EspResult {
        if let Some(pin) = &mut self.reset {
            // Pins of the ESP32 cannot fail.
            let _ = pin.set_low();
            delay_ticks(10).await;
            let _ = pin.set_high();
            delay_ticks(150).await;
        } else {
            self.tx(0x01, &[])?;
            delay_ticks(80).await;
        }
        // The reset clears the window registers of the controller.
        self.last = (None, None);
        Ok(())
    }
    /// `panel_sh8601_init`
    pub async fn init(&mut self) -> EspResult {
        self.tx(0x36, &[self.madctl])?;
        self.tx(0x3A, &[0x55])?; // RGB565
        for &(cmd, params, wait) in if self.model == Model::Sh8601 { SH8601_INIT } else { CO5300_INIT } {
            if cmd == 0x3A {
                pm_hal::logw!(
                    TAG,
                    "The {:02X}h command has been used and will be overwritten by external initialization sequence",
                    cmd
                );
            }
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
        self.madctl = if on { self.madctl | 1 << 6 } else { self.madctl & !(1 << 6) };
        self.tx(0x36, &[self.madctl])
    }
    pub fn disp_on_off(&mut self, on: bool) -> EspResult {
        self.tx(if on { 0x29 } else { 0x28 }, &[])
    }
    pub fn disp_sleep(&mut self, sleep: bool) -> EspResult {
        self.tx(if sleep { 0x10 } else { 0x11 }, &[])
    }
    /// Starts to send the pixels of a window. On success the bus owns the chunk until
    /// [`Lcd::take_done`]; on an error it comes back at once.
    pub fn draw(&mut self, window: Window, pixels: Chunk) -> Result<(), (EspErr, Chunk)> {
        let (columns, rows) = window.registers(self.gap);
        if self.last.0 != Some(columns) {
            if let Err(e) = self.tx(0x2A, &columns) {
                return Err((e, pixels));
            }
            self.last.0 = Some(columns);
        }
        if self.last.1 != Some(rows) {
            if let Err(e) = self.tx(0x2B, &rows) {
                return Err((e, pixels));
            }
            self.last.1 = Some(rows);
        }
        self.bus
            .tx_color(0x2C, pixels, window.bytes())
            .inspect_err(|_| pm_hal::loge!(TAG, "send color data failed"))
    }
    pub fn set_brightness(&mut self, level: u8) -> EspResult {
        // The SH8601 has 10 bits. The upper two stay 0: the module defines the brightness curve,
        // and 0x0FF is the reset value.
        let bytes = [level, 0];
        self.bus.tx_param(0x51, if self.model == Model::Sh8601 { &bytes } else { &bytes[..1] })
    }
    /// The high brightness mode.
    pub fn set_hbm(&mut self, on: bool) -> EspResult {
        // SH8601: HBM_EN is bit 1, and bit 4 is the reset value of the mode. CO5300: only HBM_EN.
        let value = match (self.model, on) {
            (Model::Sh8601, true) => 0x12,
            (Model::Sh8601, false) => 0x10,
            (Model::Co5300, true) => 0xFF,
            (Model::Co5300, false) => 0x00,
        };
        self.bus.tx_param(0x66, &[value])
    }
    /// Reads the three bytes of the panel ID. After an error `id` keeps what it had.
    pub fn read_id(&mut self, id: &mut [u8; 3]) -> EspResult {
        self.bus.rx_param(0x04, id)
    }
}
