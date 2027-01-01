//! The display panel of a board, whichever controller it has.
use crate::{
    gc9a01::Gc9a01,
    sh8601::{Model, Sh8601},
};
use core::ffi::CStr;
use pm_board as board;
use pm_hal::{
    EspErr, EspResult, Mode,
    bus::Output,
    gpio,
    lcd::{Chunk, Lcd},
    lcd_types::{Bus, Wires},
    pwm,
};

const TAG: &CStr = c"PUBMOTE-PANEL";
const DRIVER_TAG: &CStr = c"PUBMOTE-DISPLAY-DRIVER";
const GC9A01_TAG: &CStr = c"PUBMOTE-GC9A01";
const SH8601_TAG: &CStr = c"PUBMOTE-SH8601";
/// LEDC timer and channel of the GC9A01 backlight.
const BACKLIGHT: u8 = 0;

/// Command, parameters and the delay after it in ms.
pub(crate) type InitCmd = (u8, &'static [u8], u32);

/// A part of the panel, without the last column and row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Window {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}
impl Window {
    /// Bytes of its RGB565 pixels.
    pub fn bytes(&self) -> usize {
        (self.x1 - self.x0) * (self.y1 - self.y0) * 2
    }
    /// Column and row registers: first and last, big endian.
    pub(crate) fn registers(&self, gap: (usize, usize)) -> ([u8; 4], [u8; 4]) {
        assert!(self.x0 < self.x1 && self.y0 < self.y1, "start position must be smaller than end position");
        let range = |start: usize, end: usize| {
            let ([a, b], [c, d]) = ((start as u16).to_be_bytes(), (end as u16 - 1).to_be_bytes());
            [a, b, c, d]
        };
        (range(self.x0 + gap.0, self.x1 + gap.0), range(self.y0 + gap.1, self.y1 + gap.1))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelKind {
    Gc9a01,
    Sh8601,
    Co5300,
}
/// What the build flags say about the display of a board.
#[derive(Clone, Copy, Debug)]
pub struct PanelConfig {
    pub kind: PanelKind,
    pub bus: Bus,
    pub reset: Option<i32>,
    /// Backlight PWM (GC9A01) or panel power (AMOLED).
    pub backlight: Option<i32>,
    /// A low level turns the light (or the power of an AMOLED) on.
    pub backlight_inverted: bool,
    /// Column and row of the first visible pixel.
    pub gap: (usize, usize),
}
const fn pin(pin: Option<i32>) -> i32 {
    match pin {
        Some(pin) => pin,
        None => -1,
    }
}
/// The panel of this build.
impl PanelConfig {
    /// The AMOLED controllers have a high brightness mode, the LCD of the Avaspark does not.
    pub const fn supports_hbm(&self) -> bool {
        !matches!(self.kind, PanelKind::Gc9a01)
    }
}
pub const PANEL: PanelConfig = PanelConfig {
    kind: if board::DISP_GC9A01 {
        PanelKind::Gc9a01
    } else if board::DISP_SH8601 {
        PanelKind::Sh8601
    } else {
        PanelKind::Co5300
    },
    bus: Bus {
        clk: pin(board::DISP_CLK),
        cs: pin(board::DISP_CS),
        wires: if board::DISP_GC9A01 {
            Wires::Spi { mosi: pin(board::DISP_MOSI), dc: pin(board::DISP_DC) }
        } else {
            Wires::Quad {
                data: [pin(board::DISP_SDIO0), pin(board::DISP_SDIO1), pin(board::DISP_SDIO2), pin(board::DISP_SDIO3)],
            }
        },
        // Every panel runs at 80 MHz.
        hz: 80_000_000,
    },
    reset: board::DISP_RST,
    backlight: board::DISP_BL,
    backlight_inverted: board::DISP_BL_HIGH_LEVEL == 0,
    gap: (board::PANEL_X_GAP as usize, board::PANEL_Y_GAP as usize),
};
const _: () = assert!(board::DISP_GC9A01 || board::DISP_SH8601 || board::DISP_CO5300, "no supported panel");

enum Controller {
    Gc9a01(Gc9a01),
    Sh8601(Sh8601),
}
/// A panel that is ready for pixels.
pub struct LcdPanel(Controller);
macro_rules! each {
    ($panel:expr, $p:ident => $call:expr) => {
        match &mut $panel.0 {
            Controller::Gc9a01($p) => $call,
            Controller::Sh8601($p) => $call,
        }
    };
}
impl LcdPanel {
    /// Powers the panel, starts the bus and sends the init sequence.
    pub async fn start(config: &PanelConfig) -> EspResult<LcdPanel> {
        pm_hal::logi!(DRIVER_TAG, "Preinit display driver");
        let gc9a01 = config.kind == PanelKind::Gc9a01;
        if gc9a01 {
            start_backlight(config.backlight, config.backlight_inverted)
        } else {
            power_on(config.backlight, config.backlight_inverted)
        }
        pm_hal::logi!(TAG, "Initialize SPI bus");
        pm_hal::logi!(TAG, "Install panel IO");
        let bus = Lcd::new(&config.bus)?;
        if gc9a01 {
            pm_hal::logi!(TAG, "Install GC9A01 panel driver");
        } else {
            pm_hal::logi!(TAG, "Install SH8601/CO5300 panel driver");
        }
        let reset = config.reset.map(Output::new).transpose()?;
        let mut panel = LcdPanel(match config.kind {
            PanelKind::Gc9a01 => Controller::Gc9a01(Gc9a01::new(bus, reset, config.gap)),
            PanelKind::Sh8601 => Controller::Sh8601(Sh8601::new(bus, Model::Sh8601, reset, config.gap)),
            PanelKind::Co5300 => Controller::Sh8601(Sh8601::new(bus, Model::Co5300, reset, config.gap)),
        });
        each!(panel, p => {
            p.reset().await?;
            p.init().await?;
            p.invert_color(gc9a01)?;
            p.mirror_x(gc9a01)?;
            let _ = p.disp_on_off(true);
        });
        panel.test_communication();
        Ok(panel)
    }
    fn test_communication(&mut self) {
        pm_hal::logi!(DRIVER_TAG, "Testing display communication");
        match &mut self.0 {
            Controller::Gc9a01(_) => pm_hal::logi!(GC9A01_TAG, "Testing GC9A01 communication"),
            // Reads the panel ID for the log. A failure is not an error.
            Controller::Sh8601(p) => {
                pm_hal::logi!(SH8601_TAG, "Testing SH8601Z communication");
                // Not zeros, to tell a read that did nothing from a panel that answered zeros.
                let mut id = [0xA5; 3];
                let name = p.read_id(&mut id).err().map_or("ESP_OK", |e| e.name());
                pm_hal::logi!(
                    SH8601_TAG,
                    "Display ID: {:02X} {:02X} {:02X} ({}; 0xA5 = untouched)",
                    id[0],
                    id[1],
                    id[2],
                    name
                );
            }
        }
    }
    /// Starts to send the pixels of a window. On success the bus owns the chunk until
    /// [`take_done`](Self::take_done); on an error it comes back at once.
    pub fn draw(&mut self, window: Window, chunk: Chunk) -> Result<(), (EspErr, Chunk)> {
        each!(self, p => p.draw(window, chunk))
    }
    /// Waits for the end of the transfer that [`draw`](Self::draw) started. See [`Lcd::take_done`].
    pub fn take_done(&mut self, timeout_ms: u32) -> Option<(Chunk, bool)> {
        each!(self, p => p.bus.take_done(timeout_ms))
    }
    /// Switches the TE output on. It is high while the panel shows no lines, between two pictures.
    pub fn enable_te(&mut self) -> EspResult {
        each!(self, p => p.bus.tx_param(0x35, &[0]))
    }
    pub fn disp_on_off(&mut self, on: bool) -> EspResult {
        each!(self, p => p.disp_on_off(on))
    }
    pub fn set_brightness(&mut self, level: u8) {
        pm_hal::logi!(DRIVER_TAG, "Setting display brightness");
        let _ = match &mut self.0 {
            Controller::Gc9a01(_) => pwm::set_duty(BACKLIGHT, level as u32),
            Controller::Sh8601(p) => p.set_brightness(level),
        };
    }
    /// The high brightness mode of AMOLED panels.
    pub fn set_hbm(&mut self, on: bool) {
        if let Controller::Sh8601(p) = &mut self.0 {
            let _ = p.set_hbm(on);
        }
    }
    /// Does nothing for the GC9A01, whose driver has no sleep command.
    pub fn sleep(&mut self) {
        if let Controller::Sh8601(p) = &mut self.0 {
            let _ = p.disp_sleep(true);
        }
    }
}
/// Starts the backlight PWM (1 kHz, 8 bit) at 0.
fn start_backlight(pin: Option<i32>, inverted: bool) {
    pm_hal::logi!(GC9A01_TAG, "Preinit GC9A01 display driver");
    // Errors are ignored: the panel still works without its backlight.
    let _ = pwm::timer_config(BACKLIGHT, 1000, 8);
    if let Some(pin) = pin {
        let _ = pwm::channel_config(BACKLIGHT, BACKLIGHT, pin, 0, inverted);
    }
    let _ = pwm::set_duty(BACKLIGHT, 0);
}
/// The panel power (LCD_EN) comes on before the bus starts.
fn power_on(pin: Option<i32>, inverted: bool) {
    pm_hal::logi!(SH8601_TAG, "Preinit SH8601 display driver");
    if let Some(pin) = pin {
        gpio::reset_pin(pin);
        gpio::set_mode(pin, Mode::Output);
        gpio::set_level(pin, !inverted);
    }
}
