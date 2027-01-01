//! The touch controller of a board, whichever it is.
use crate::{cst816s::Cst816s, cst9217::Cst9217, ft5x06::Ft5x06};
use core::ffi::CStr;
use embedded_hal::digital::OutputPin;
use pm_board as board;
use pm_hal::{
    Edge, Mode, Pull,
    bus::{I2cBus, Output},
    gpio,
    time::delay_ticks,
};

const TAG: &CStr = c"PUBMOTE-PANEL";
/// A report with more fingers than this is not valid.
pub const MAX_POINTS: usize = 5;
/// A transfer waits for the bus without a limit.
const NO_TIMEOUT: i32 = -1;

/// Up to [`MAX_POINTS`] fingers, in panel pixels.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Contacts {
    points: [(u16, u16); MAX_POINTS],
    count: usize,
}
impl Contacts {
    pub fn from_slice(points: &[(u16, u16)]) -> Self {
        let mut contacts = Contacts { count: points.len().min(MAX_POINTS), ..Default::default() };
        contacts.points[..contacts.count].copy_from_slice(&points[..contacts.count]);
        contacts
    }
    pub fn as_slice(&self) -> &[(u16, u16)] {
        &self.points[..self.count]
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

/// The controller did not answer. The driver has logged where.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InitFailed;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TouchKind {
    Cst816s,
    Ft5x06,
    Cst9217,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TouchConfig {
    pub kind: TouchKind,
    pub reset: Option<i32>,
    /// Only for controllers whose INT pin is used.
    pub interrupt: Option<i32>,
}
/// The touch controller of this build.
pub const TOUCH: Option<TouchConfig> = if board::TP_CST816S {
    Some(TouchConfig { kind: TouchKind::Cst816s, reset: board::TP_RST, interrupt: board::TP_INT })
} else if board::TP_FT3168 {
    Some(TouchConfig { kind: TouchKind::Ft5x06, reset: board::TP_RST, interrupt: board::TP_INT })
} else if board::TP_CST9217 {
    // This driver does not use the INT pin, so the chip is polled.
    Some(TouchConfig { kind: TouchKind::Cst9217, reset: board::TP_RST, interrupt: None })
} else {
    None
};

/// A touch controller that is ready.
pub enum Touch {
    Cst816s(Cst816s<I2cBus, Output>),
    Ft5x06(Ft5x06<I2cBus, Output>),
    Cst9217(Cst9217<I2cBus, Output>),
}
impl Touch {
    /// Configures the pins, resets the controller and sets it up. Needs the I2C bus.
    pub async fn start(config: &TouchConfig) -> Result<Touch, InitFailed> {
        let name = match config.kind {
            TouchKind::Cst816s => "CST816S",
            TouchKind::Ft5x06 => "FT3168",
            TouchKind::Cst9217 => "CST9217",
        };
        pm_hal::logi!(TAG, "Initialize touch controller {}", name);
        if let Some(pin) = config.interrupt {
            gpio::config(pin, Mode::Input, Pull::None, Edge::Falling).map_err(|_| InitFailed)?;
        }
        let reset = config.reset.map(Output::new).transpose().map_err(|_| InitFailed)?;
        let i2c = I2cBus { timeout_ms: NO_TIMEOUT };
        Ok(match config.kind {
            TouchKind::Cst816s => {
                let mut chip = Cst816s::new(i2c, reset);
                chip.init().await?;
                Touch::Cst816s(chip)
            }
            TouchKind::Ft5x06 => {
                let mut chip = Ft5x06::new(i2c, reset);
                chip.init().await?;
                Touch::Ft5x06(chip)
            }
            TouchKind::Cst9217 => {
                let mut chip = Cst9217::new(i2c, reset);
                chip.init().await?;
                Touch::Cst9217(chip)
            }
        })
    }
    /// Starts a controller that hangs again. Returns whether it did. Call it now and then while there is no finger.
    pub async fn check(&mut self) -> bool {
        match self {
            Touch::Ft5x06(chip) => chip.check().await,
            _ => false,
        }
    }
    /// Asks for the contacts. After an error the result is empty, or for the CST9217 the last contact.
    pub async fn read(&mut self) -> Contacts {
        match self {
            Touch::Cst816s(chip) => chip.read().await,
            Touch::Ft5x06(chip) => chip.read().await,
            Touch::Cst9217(chip) => chip.read().await,
        }
    }
}

/// All three controllers reset with a low level.
pub(crate) async fn pulse_reset<P: OutputPin>(pin: &mut Option<P>, low_ms: u32, high_ms: u32) {
    if let Some(pin) = pin {
        // Pins of the ESP32 cannot fail.
        let _ = pin.set_low();
        delay_ticks(low_ms).await;
        let _ = pin.set_high();
        delay_ticks(high_ms).await;
    }
}
/// A 12-bit coordinate. The upper nibble of `high` has other information.
pub(crate) fn coordinate(high: u8, low: u8) -> u16 {
    ((high & 0x0F) as u16) << 8 | low as u16
}
