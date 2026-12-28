//! SH8601 and CO5300 AMOLED panels on a QSPI bus.
use super::panel::{InitCmd, delay, pixel_window};
use core::ffi::CStr;
use pm_hal::{
    EspErr, EspResult, gpio,
    lcd::{self, Chunk},
};

const TAG: &CStr = c"sh8601";
const APP_TAG: &CStr = c"PUBREMOTE-SH8601";

const SLPOUT_DELAY: u16 = 120;
/// Command, parameters, delay after it in ms.
pub(super) const SH8601_INIT: &[InitCmd] = &[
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
pub(super) const CO5300_INIT: &[InitCmd] = &[
    (0x11, &[], 80),
    (0xC4, &[0x80], 0), // SPI mode control
    (0x53, &[0x20], 1),
    (0x63, &[0xFF], 1),
    (0x51, &[0x00], 1),
    (0x29, &[], 10),
    // The UI restores brightness after the first complete frame reaches the panel.
    (0x51, &[0x00], 0),
];

pub struct Sh8601 {
    /// SH8601: 10-bit brightness and its own HBM bits. Otherwise a CO5300.
    is_sh8601: bool,
    reset: Option<i32>,
    madctl: u8,
    gap: (usize, usize),
    /// Last column and row window. The controller keeps both registers, so an unchanged one is
    /// not sent again: chunks of one flush usually share the columns.
    last: (Option<[u8; 4]>, Option<[u8; 4]>),
}
impl Sh8601 {
    pub fn new(is_sh8601: bool, reset: Option<i32>) -> EspResult<Self> {
        if let Some(pin) = reset {
            gpio::config(pin, pm_hal::Mode::Output, pm_hal::Pull::None, pm_hal::Edge::None)?;
        }
        pm_hal::logi!(TAG, "LCD panel create success, version: 2.0.1");
        Ok(Sh8601 { is_sh8601, reset, madctl: 0, gap: (0, 0), last: (None, None) })
    }
    fn tx(&self, cmd: u8, params: &[u8]) -> EspResult {
        lcd::tx_param(cmd, params).inspect_err(|_| pm_hal::loge!(TAG, "send command failed"))
    }
    pub fn reset(&mut self) -> EspResult {
        if let Some(pin) = self.reset {
            gpio::set_level(pin, false);
            delay(10);
            gpio::set_level(pin, true);
            delay(150);
        } else {
            self.tx(0x01, &[])?;
            delay(80);
        }
        // The reset clears the window registers of the controller.
        self.last = (None, None);
        Ok(())
    }
    pub fn init(&mut self) -> EspResult {
        self.tx(0x36, &[self.madctl])?;
        self.tx(0x3A, &[0x55])?; // RGB565
        for &(cmd, params, wait) in if self.is_sh8601 { SH8601_INIT } else { CO5300_INIT } {
            if cmd == 0x3A {
                pm_hal::logw!(
                    TAG,
                    "The {:02X}h command has been used and will be overwritten by external initialization sequence",
                    cmd
                );
            }
            self.tx(cmd, params)?;
            delay(wait as u32);
        }
        Ok(())
    }
    pub fn set_gap(&mut self, x: usize, y: usize) {
        self.gap = (x, y);
    }
    pub fn invert_color(&self, on: bool) -> EspResult {
        self.tx(if on { 0x21 } else { 0x20 }, &[])
    }
    pub fn mirror_x(&mut self, on: bool) -> EspResult {
        self.madctl = if on { self.madctl | 1 << 6 } else { self.madctl & !(1 << 6) };
        self.tx(0x36, &[self.madctl])
    }
    pub fn disp_on_off(&self, on: bool) -> EspResult {
        self.tx(if on { 0x29 } else { 0x28 }, &[])
    }
    pub fn disp_sleep(&self, sleep: bool) -> EspResult {
        self.tx(if sleep { 0x10 } else { 0x11 }, &[])
    }
    /// Sends the pixels of `x0..x1` and `y0..y1`. On success the bus owns the chunk until
    /// `lcd::take_done`; on an error it comes back at once and no completion follows.
    pub fn draw_bitmap(
        &mut self,
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
        chunk: Chunk,
    ) -> Result<(), (EspErr, Chunk)> {
        let (columns, rows) = pixel_window(x0, y0, x1, y1, self.gap);
        if self.last.0 != Some(columns) {
            if let Err(e) = self.tx(0x2A, &columns) {
                return Err((e, chunk));
            }
            self.last.0 = Some(columns);
        }
        if self.last.1 != Some(rows) {
            if let Err(e) = self.tx(0x2B, &rows) {
                return Err((e, chunk));
            }
            self.last.1 = Some(rows);
        }
        lcd::tx_color(0x2C, chunk, (x1 - x0) * (y1 - y0) * 2)
            .inspect_err(|_| pm_hal::loge!(TAG, "send color data failed"))
    }
    pub fn set_brightness(&self, level: u8) -> EspResult {
        // The SH8601 has 10 bits. The upper two stay 0: the module defines the brightness curve,
        // and 0x0FF is the reset value.
        let bytes = [level, 0];
        lcd::tx_param(0x51, if self.is_sh8601 { &bytes } else { &bytes[..1] })
    }
    pub fn set_hbm(&self, on: bool) -> EspResult {
        // SH8601: HBM_EN is bit 1, and bit 4 is the reset value of the mode. CO5300: only HBM_EN.
        let value = match (self.is_sh8601, on) {
            (true, true) => 0x12,
            (true, false) => 0x10,
            (false, true) => 0xFF,
            (false, false) => 0x00,
        };
        lcd::tx_param(0x66, &[value])
    }
    /// Reads the panel ID for the log. A failure is not an error.
    pub fn test_communication(&self) {
        pm_hal::logi!(APP_TAG, "Testing SH8601Z communication");
        // Not zeros, to tell a read that did nothing from a panel that answered zeros.
        let mut id = [0xA5; 3];
        let result = lcd::rx_param(0x04, &mut id);
        let name = result.err().map_or("ESP_OK", |e| e.name());
        pm_hal::logi!(APP_TAG, "Display ID: {:02X} {:02X} {:02X} ({}; 0xA5 = untouched)", id[0], id[1], id[2], name);
    }
}
impl Drop for Sh8601 {
    fn drop(&mut self) {
        if let Some(pin) = self.reset {
            gpio::reset_pin(pin);
        }
    }
}
/// The panel power (LCD_EN) comes on before the bus starts.
pub fn preinit(power: Option<i32>) {
    pm_hal::logi!(APP_TAG, "Preinit SH8601 display driver");
    if let Some(pin) = power {
        gpio::reset_pin(pin);
        gpio::set_mode(pin, pm_hal::Mode::Output);
        gpio::set_level(pin, true);
    }
}
