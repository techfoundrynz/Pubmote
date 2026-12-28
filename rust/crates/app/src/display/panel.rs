//! Panel bus, panel and touch controller of this board.
use super::{
    gc9a01::{self, Gc9a01},
    sh8601::{self, Sh8601},
    touch::{Touch, TouchKind},
};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
};
use pm_board as board;
use pm_hal::{
    EspErr, EspResult,
    lcd::{self, Chunk},
    lcd_types::{Bus, Wires},
    sync::{Mutex, MutexGuard},
};

const TAG: &CStr = c"PUBREMOTE-PANEL";
const DRIVER_TAG: &CStr = c"PUBREMOTE-DISPLAY-DRIVER";
/// Longest wait for the panel, except for a frame that is being sent.
const LOCK_MS: u32 = 1000;

/// Command, parameters and the delay after it in ms.
pub(super) type InitCmd = (u8, &'static [u8], u16);

pub(super) fn delay(ms: u32) {
    pm_hal::task::delay_ms(ms);
}
/// Column and row registers (first and last, big endian) for a window.
pub(super) fn pixel_window(x0: usize, y0: usize, x1: usize, y1: usize, gap: (usize, usize)) -> ([u8; 4], [u8; 4]) {
    assert!(x0 < x1 && y0 < y1, "start position must be smaller than end position");
    let range = |start: usize, end: usize| {
        let ([a, b], [c, d]) = ((start as u16).to_be_bytes(), (end as u16 - 1).to_be_bytes());
        [a, b, c, d]
    };
    (range(x0 + gap.0, x1 + gap.0), range(y0 + gap.1, y1 + gap.1))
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
    pub gap: (usize, usize),
}
const fn pin(pin: Option<i32>) -> i32 {
    match pin {
        Some(pin) => pin,
        None => -1,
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
        // The GC9A01 header of the C++ firmware says 20 MHz, but nothing uses that value: every
        // board runs at 80 MHz.
        hz: 80_000_000,
    },
    reset: board::DISP_RST,
    backlight: board::DISP_BL,
    gap: (board::PANEL_X_GAP as usize, board::PANEL_Y_GAP as usize),
};
const _: () = assert!(board::DISP_GC9A01 || board::DISP_SH8601 || board::DISP_CO5300, "no supported panel");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TouchConfig {
    pub kind: TouchKind,
    pub reset: Option<i32>,
    pub interrupt: Option<i32>,
}
pub const TOUCH: Option<TouchConfig> = if board::TP_CST816S {
    Some(TouchConfig { kind: TouchKind::Cst816s, reset: board::TP_RST, interrupt: board::TP_INT })
} else if board::TP_FT3168 {
    Some(TouchConfig { kind: TouchKind::Ft5x06, reset: board::TP_RST, interrupt: board::TP_INT })
} else if board::TP_CST9217 {
    // The C driver never uses the INT pin of this one, so the event loop polls it.
    Some(TouchConfig { kind: TouchKind::Cst9217, reset: board::TP_RST, interrupt: None })
} else {
    None
};

enum Driver {
    Gc9a01(Gc9a01),
    Sh8601(Sh8601),
}
/// A panel that is ready for pixels.
pub struct LcdPanel(Driver);
macro_rules! each {
    ($panel:expr, $p:ident => $call:expr) => {
        match &mut $panel.0 {
            Driver::Gc9a01($p) => $call,
            Driver::Sh8601($p) => $call,
        }
    };
}
impl LcdPanel {
    /// Powers the panel, starts the bus and sends the init sequence.
    pub fn start(config: &PanelConfig) -> EspResult<LcdPanel> {
        pm_hal::logi!(DRIVER_TAG, "Preinit display driver");
        let gc9a01 = config.kind == PanelKind::Gc9a01;
        if gc9a01 {
            gc9a01::preinit(config.backlight)
        } else {
            sh8601::preinit(config.backlight)
        }
        pm_hal::logi!(TAG, "Initialize SPI bus");
        pm_hal::logi!(TAG, "Install panel IO");
        lcd::init(&config.bus)?;
        let mut panel = LcdPanel(if gc9a01 {
            pm_hal::logi!(TAG, "Install GC9A01 panel driver");
            Driver::Gc9a01(Gc9a01::new(config.reset)?)
        } else {
            pm_hal::logi!(TAG, "Install SH8601/CO5300 panel driver");
            Driver::Sh8601(Sh8601::new(config.kind == PanelKind::Sh8601, config.reset)?)
        });
        each!(panel, p => {
            p.reset()?;
            p.init()?;
            if config.gap != (0, 0) {
                p.set_gap(config.gap.0, config.gap.1);
            }
            p.invert_color(gc9a01)?;
            p.mirror_x(gc9a01)?;
            let _ = p.disp_on_off(true);
            pm_hal::logi!(DRIVER_TAG, "Testing display communication");
            p.test_communication();
        });
        Ok(panel)
    }
    /// Sends the pixels of `x0..x1` and `y0..y1`. On success the bus owns the chunk until
    /// `lcd::take_done`; on an error it comes back at once.
    pub fn draw_bitmap(
        &mut self,
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
        chunk: Chunk,
    ) -> Result<(), (EspErr, Chunk)> {
        each!(self, p => p.draw_bitmap(x0, y0, x1, y1, chunk))
    }
    pub fn disp_on_off(&mut self, on: bool) -> EspResult {
        each!(self, p => p.disp_on_off(on))
    }
    fn set_brightness(&mut self, level: u8) {
        pm_hal::logi!(DRIVER_TAG, "Setting display brightness");
        let _ = each!(self, p => p.set_brightness(level));
    }
    fn set_hbm(&mut self, on: bool) {
        if let Driver::Sh8601(p) = &mut self.0 {
            let _ = p.set_hbm(on);
        }
    }
    /// The GC9A01 driver has no sleep command, as in C.
    fn sleep(&mut self) {
        if let Driver::Sh8601(p) = &mut self.0 {
            let _ = p.disp_sleep(true);
        }
    }
}

/// Held for a whole frame, and for each command of another task. The IMU and power tasks set the
/// brightness, HBM and sleep while the UI task sends pixels, and the bus takes one user at a time.
static PANEL_IO: Mutex<Option<LcdPanel>> = Mutex::new(None);
static TOUCH_IO: Mutex<Option<Touch>> = Mutex::new(None);
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static BL_LEVEL: AtomicU8 = AtomicU8::new(0);
static HBM_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Waits up to a second for the panel. The value is `None` while there is no panel.
pub fn panel_io_lock() -> Option<MutexGuard<'static, Option<LcdPanel>>> {
    let guard = PANEL_IO.lock_for(LOCK_MS);
    if guard.is_none() {
        pm_hal::logw!(TAG, "panel IO lock timed out; skipping panel access");
    }
    guard
}
fn with_panel(f: impl FnOnce(&mut LcdPanel)) {
    if let Some(mut guard) = panel_io_lock()
        && let Some(panel) = guard.as_mut()
    {
        f(panel);
    }
}
/// The touch controller, `None` on boards without one. Only the UI task uses it during normal work.
pub fn touch_lock() -> MutexGuard<'static, Option<Touch>> {
    TOUCH_IO.lock()
}
pub fn panel_is_initialized() -> bool {
    INITIALIZED.load(SeqCst)
}

pub fn display_get_bl_level() -> u8 {
    BL_LEVEL.load(SeqCst)
}
pub fn display_get_hbm() -> bool {
    HBM_ACTIVE.load(SeqCst)
}
pub fn display_supports_hbm() -> bool {
    PANEL.kind != PanelKind::Gc9a01
}
pub fn display_set_hbm(active: bool) {
    if active && !display_supports_hbm() {
        return;
    }
    HBM_ACTIVE.store(active, SeqCst);
    if panel_is_initialized() {
        with_panel(|panel| {
            panel.set_hbm(active);
            panel.set_brightness(if active { 0 } else { display_get_bl_level() });
        });
    }
}
pub fn display_set_bl_level(level: u8) {
    let initialized = panel_is_initialized();
    pm_hal::logi!(TAG, "display_set_bl_level: {} (is_initialized: {})", level, initialized as i32);
    if initialized {
        BL_LEVEL.store(level, SeqCst);
        if !display_get_hbm() {
            with_panel(|panel| panel.set_brightness(level));
        }
    }
}
pub fn display_off() {
    pm_hal::logi!(TAG, "Display sleep");
    with_panel(|panel| {
        let _ = panel.disp_on_off(false);
        panel.sleep();
    });
    if let Some(touch) = touch_lock().as_ref() {
        touch.enter_sleep();
    }
}

/// Starts the panel and the touch controller. Needs the I2C bus.
pub fn panel_init() -> EspResult {
    panel_init_with(&PANEL, TOUCH)
}
pub fn panel_init_with(config: &PanelConfig, touch: Option<TouchConfig>) -> EspResult {
    *PANEL_IO.lock() = Some(LcdPanel::start(config)?);
    if let Some(TouchConfig { kind, reset, interrupt }) = touch {
        let name = match kind {
            TouchKind::Cst816s => "CST816S",
            TouchKind::Ft5x06 => "FT3168",
            TouchKind::Cst9217 => "CST9217",
        };
        pm_hal::logi!(TAG, "Initialize touch controller {}", name);
        *TOUCH_IO.lock() = Some(Touch::new(kind, reset, interrupt)?);
    }
    INITIALIZED.store(true, SeqCst);
    Ok(())
}
pub fn panel_deinit() {
    *TOUCH_IO.lock() = None;
    // Goes on without the lock after a second, as in C: the caller powers off next.
    let guard = panel_io_lock();
    if let Some(mut panel) = guard {
        *panel = None;
    }
    lcd::deinit();
    INITIALIZED.store(false, SeqCst);
}
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    /// Forgets the panel of the last test.
    pub fn reset() {
        *TOUCH_IO.lock() = None;
        *PANEL_IO.lock() = None;
        INITIALIZED.store(false, SeqCst);
        BL_LEVEL.store(0, SeqCst);
        HBM_ACTIVE.store(false, SeqCst);
    }
}
