//! GC9A01 round TFT on a four wire SPI bus, with a PWM backlight.
use super::panel::{InitCmd, delay, pixel_window};
use core::ffi::CStr;
use pm_hal::{
    EspErr, EspResult, gpio,
    lcd::{self, Chunk},
    pwm,
};

const TAG: &CStr = c"gc9a01";
const APP_TAG: &CStr = c"PUBREMOTE-GC9A01";
/// LEDC timer and channel of the backlight.
const BACKLIGHT: u8 = 0;

const MADCTL_MX: u8 = 1 << 6;
const MADCTL_BGR: u8 = 1 << 3;

pub(super) const INIT: &[InitCmd] = &[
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
    reset: Option<i32>,
    madctl: u8,
    gap: (usize, usize),
}
impl Gc9a01 {
    pub fn new(reset: Option<i32>) -> EspResult<Self> {
        if let Some(pin) = reset {
            gpio::config(pin, pm_hal::Mode::Output, pm_hal::Pull::None, pm_hal::Edge::None)?;
        }
        pm_hal::logi!(TAG, "LCD panel create success, version: 2.0.4");
        Ok(Gc9a01 { reset, madctl: MADCTL_BGR, gap: (0, 0) })
    }
    fn tx(&self, cmd: u8, params: &[u8]) -> EspResult {
        lcd::tx_param(cmd, params).inspect_err(|_| pm_hal::loge!(TAG, "send command failed"))
    }
    pub fn reset(&mut self) -> EspResult {
        if let Some(pin) = self.reset {
            gpio::set_level(pin, false);
            delay(10);
            gpio::set_level(pin, true);
            delay(10);
        } else {
            self.tx(0x01, &[])?;
            delay(20); // At least 5 ms before the next command.
        }
        Ok(())
    }
    pub fn init(&mut self) -> EspResult {
        // The panel sleeps with the display off after power on and reset.
        self.tx(0x11, &[])?;
        delay(100);
        self.tx(0x36, &[self.madctl])?;
        self.tx(0x3A, &[0x55])?; // RGB565
        for &(cmd, params, wait) in INIT {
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
        self.madctl = if on { self.madctl | MADCTL_MX } else { self.madctl & !MADCTL_MX };
        self.tx(0x36, &[self.madctl])
    }
    pub fn disp_on_off(&self, on: bool) -> EspResult {
        self.tx(if on { 0x29 } else { 0x28 }, &[])
    }
    /// As `Sh8601::draw_bitmap`, but this driver always sends both window registers.
    pub fn draw_bitmap(
        &mut self,
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
        chunk: Chunk,
    ) -> Result<(), (EspErr, Chunk)> {
        let (columns, rows) = pixel_window(x0, y0, x1, y1, self.gap);
        if let Err(e) = self.tx(0x2A, &columns).and_then(|()| self.tx(0x2B, &rows)) {
            return Err((e, chunk));
        }
        lcd::tx_color(0x2C, chunk, (x1 - x0) * (y1 - y0) * 2).inspect_err(|_| pm_hal::loge!(TAG, "send color failed"))
    }
    pub fn set_brightness(&self, level: u8) -> EspResult {
        pwm::set_duty(BACKLIGHT, level as u32)
    }
    pub fn test_communication(&self) {
        pm_hal::logi!(APP_TAG, "Testing GC9A01 communication");
    }
}
impl Drop for Gc9a01 {
    fn drop(&mut self) {
        if let Some(pin) = self.reset {
            gpio::reset_pin(pin);
        }
    }
}
/// Starts the backlight PWM (1 kHz, 8 bit) at 0.
pub fn preinit(backlight: Option<i32>) {
    pm_hal::logi!(APP_TAG, "Preinit GC9A01 display driver");
    // Errors are ignored, as in the C code: the panel still works without its backlight.
    let _ = pwm::timer_config(BACKLIGHT, 1000, 8);
    if let Some(pin) = backlight {
        let _ = pwm::channel_config(BACKLIGHT, BACKLIGHT, pin, 0, false);
    }
    let _ = pwm::set_duty(BACKLIGHT, 0);
}
