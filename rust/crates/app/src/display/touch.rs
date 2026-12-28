//! Touch controllers on the shared I2C bus: CST816S, FT5x06 (FT3168) and CST9217.
use super::panel::delay;
use core::ffi::CStr;
use pm_hal::{Edge, EspErr, EspResult, Mode, Pull, gpio, i2c};

/// `CONFIG_ESP_LCD_TOUCH_MAX_POINTS`
pub const MAX_POINTS: usize = 5;
/// The C drivers wait without a limit for the bus.
const NO_TIMEOUT: i32 = -1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TouchKind {
    Cst816s,
    Ft5x06,
    Cst9217,
}
impl TouchKind {
    const fn address(self) -> u8 {
        match self {
            TouchKind::Cst816s => 0x15,
            TouchKind::Ft5x06 => 0x38,
            TouchKind::Cst9217 => 0x5A,
        }
    }
    const fn tag(self) -> &'static CStr {
        match self {
            TouchKind::Cst816s => c"CST816S",
            TouchKind::Ft5x06 => c"FT5x06",
            TouchKind::Cst9217 => c"CST9217",
        }
    }
}

/// Up to [`MAX_POINTS`] contacts in panel pixels.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Contacts {
    points: [(u16, u16); MAX_POINTS],
    count: usize,
}
impl Contacts {
    pub fn as_slice(&self) -> &[(u16, u16)] {
        &self.points[..self.count]
    }
}

pub struct Touch {
    kind: TouchKind,
    reset: Option<i32>,
    /// Set only for controllers whose INT pin is used.
    pub interrupt_pin: Option<i32>,
    has_isr: bool,
    contacts: Contacts,
}
impl Touch {
    pub fn new(kind: TouchKind, reset: Option<i32>, interrupt: Option<i32>) -> EspResult<Self> {
        let mut touch = Touch { kind, reset, interrupt_pin: interrupt, has_isr: false, contacts: Contacts::default() };
        let result = touch.start();
        if let Err(e) = result {
            match kind {
                TouchKind::Cst816s => pm_hal::loge!(kind.tag(), "Initialization failed!"),
                TouchKind::Ft5x06 => {
                    pm_hal::loge!(kind.tag(), "Error ({:#x})! Touch controller FT5x06 initialization failed!", e.0)
                }
                TouchKind::Cst9217 => {}
            }
        }
        result.map(|()| touch)
    }
    fn start(&mut self) -> EspResult {
        if let Some(pin) = self.interrupt_pin {
            gpio::config(pin, Mode::Input, Pull::None, Edge::Falling)?;
        }
        if let Some(pin) = self.reset {
            gpio::config(pin, Mode::Output, Pull::None, Edge::None)?;
        }
        match self.kind {
            TouchKind::Cst816s => {
                self.pulse_reset(200, 200);
                let mut id = [0];
                self.read(0xA7, &mut id).inspect_err(|_| self.error("Read ID failed"))?;
                pm_hal::logi!(self.kind.tag(), "IC id: {}", id[0]);
                Ok(())
            }
            TouchKind::Ft5x06 => {
                self.pulse_reset(10, 10);
                self.ft5x06_init().inspect_err(|_| self.error("FT5x06 init failed"))
            }
            TouchKind::Cst9217 => {
                self.pulse_reset(10, 50);
                self.cst9217_read_config().inspect_err(|_| self.error("Read config failed"))
            }
        }
    }
    fn error(&self, text: &str) {
        pm_hal::loge!(self.kind.tag(), "{}", text);
    }
    /// All three controllers reset with a low level.
    fn pulse_reset(&self, low_ms: u32, high_ms: u32) {
        if let Some(pin) = self.reset {
            gpio::set_level(pin, false);
            delay(low_ms);
            gpio::set_level(pin, true);
            delay(high_ms);
        }
    }
    fn read(&self, register: u8, data: &mut [u8]) -> EspResult {
        i2c::transfer_blocking(self.kind.address(), &[register], data, NO_TIMEOUT)
    }
    fn write(&self, bytes: &[u8]) -> EspResult {
        i2c::transfer_blocking(self.kind.address(), bytes, &mut [], NO_TIMEOUT)
    }

    fn ft5x06_init(&self) -> EspResult {
        const REGISTERS: [(u8, u8); 9] = [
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
        // Every register is written, also after a failure. The C code combines the errors with OR.
        let code = REGISTERS
            .iter()
            .fold(0, |code, &(register, value)| code | self.write(&[register, value]).err().map_or(0, |e| e.0));
        EspErr::check(code)
    }

    /// Starts to read a 16-bit register. The controller needs a stop and 2 ms before the data.
    fn cst9217_select(&self, register: u16) -> EspResult {
        self.write(&register.to_be_bytes())?;
        delay(2);
        Ok(())
    }
    fn cst9217_retry(&self, mut transfer: impl FnMut() -> EspResult) -> EspResult {
        for _ in 0..5 {
            if transfer().is_ok() {
                return Ok(());
            }
            delay(3);
        }
        Err(EspErr::FAIL)
    }
    fn cst9217_read(&self, register: u16, data: &mut [u8]) -> EspResult {
        self.cst9217_retry(|| {
            self.cst9217_select(register)?;
            i2c::transfer_blocking(self.kind.address(), &[], data, NO_TIMEOUT)
        })
        .inspect_err(|_| {
            if self.reset.is_some() {
                pm_hal::logw!(self.kind.tag(), "Trigger hardware reset");
                self.pulse_reset(10, 100);
            }
        })
    }
    fn cst9217_read_config(&self) -> EspResult {
        self.cst9217_retry(|| {
            self.cst9217_select(0xD101)?;
            self.write(&[0xD1, 0x01])
        })
        .inspect_err(|_| self.error("Enter command mode failed"))?;
        delay(10);
        let mut data = [0; 4];
        self.cst9217_read(0xD1FC, &mut data).inspect_err(|_| self.error("Read checkcode failed"))?;
        pm_hal::logi!(self.kind.tag(), "Checkcode: 0x{:02X}{:02X}{:02X}{:02X}", data[0], data[1], data[2], data[3]);
        let words = |d: [u8; 4]| (u16::from_le_bytes([d[0], d[1]]), u16::from_le_bytes([d[2], d[3]]));
        self.cst9217_read(0xD1F8, &mut data).inspect_err(|_| self.error("Read resolution failed"))?;
        let (x, y) = words(data);
        pm_hal::logi!(self.kind.tag(), "Resolution X: {}, Y: {}", x, y);
        self.cst9217_read(0xD204, &mut data).inspect_err(|_| self.error("Read project ID failed"))?;
        let (project, chip) = words(data);
        pm_hal::logi!(self.kind.tag(), "Chip Type: 0x{:04X}, ProjectID: 0x{:04X}", chip, project);
        Ok(())
    }

    /// Asks the controller for the contacts. On an error the last ones stay.
    pub fn read_data(&mut self) -> EspResult {
        match self.kind {
            TouchKind::Cst816s => {
                let mut d = [0; 5];
                self.read(0x02, &mut d).inspect_err(|_| self.error("I2C read failed"))?;
                self.contacts.count = d[0].min(1) as usize;
                if self.contacts.count > 0 {
                    self.contacts.points[0] = (high_nibble_first(d[1], d[2]), high_nibble_first(d[3], d[4]));
                }
            }
            TouchKind::Ft5x06 => {
                let mut count = [0];
                self.read(0x02, &mut count).inspect_err(|_| self.error("I2C read error!"))?;
                let count = count[0] as usize;
                if count == 0 || count > MAX_POINTS {
                    return Ok(());
                }
                let mut d = [0; 6 * MAX_POINTS];
                let d = &mut d[..6 * count];
                self.read(0x03, d).inspect_err(|_| self.error("I2C read error!"))?;
                self.contacts.count = count;
                for (point, d) in self.contacts.points.iter_mut().zip(d.chunks(6)) {
                    *point = (high_nibble_first(d[0], d[1]), high_nibble_first(d[2], d[3]));
                }
            }
            TouchKind::Cst9217 => {
                let mut d = [0; 10];
                if self.cst9217_read(0xD000, &mut d).is_err() {
                    self.error("Read data failed");
                    self.pulse_reset(10, 50);
                    return Err(EspErr::FAIL);
                }
                if d[6] != 0xAB {
                    return Err(EspErr::INVALID_RESPONSE);
                }
                self.contacts.count = 0;
                if d[5] & 0x7F > 0 && d[0] & 0x0F == 0x06 {
                    let x = (d[1] as u16) << 4 | (d[3] >> 4) as u16;
                    let y = (d[2] as u16) << 4 | (d[3] & 0x0F) as u16;
                    self.contacts.points[0] = (x, y);
                    self.contacts.count = 1;
                }
            }
        }
        Ok(())
    }
    /// The contacts of the last read.
    pub fn take_contacts(&mut self) -> Contacts {
        let contacts = self.contacts;
        // As in C, the CST9217 driver keeps its contact until the next good read.
        if self.kind != TouchKind::Cst9217 {
            self.contacts.count = 0;
        }
        contacts
    }

    /// Calls `handler` in the interrupt at each falling edge of the INT pin.
    pub fn on_interrupt(&mut self, handler: impl Fn() + Send + Sync + 'static) -> EspResult {
        let pin = self.interrupt_pin.ok_or(EspErr::INVALID_ARG)?;
        match gpio::install_isr_service() {
            // Somebody else may have installed it before.
            Ok(()) | Err(EspErr::INVALID_STATE) => {}
            Err(e) => {
                pm_hal::loge!(c"TP", "GPIO ISR install failed");
                return Err(e);
            }
        }
        gpio::intr_enable(pin, true);
        gpio::isr_add(pin, handler)?;
        self.has_isr = true;
        Ok(())
    }
    /// None of the C drivers implements sleep, so this only logs the error that they log.
    pub fn enter_sleep(&self) {
        pm_hal::loge!(c"TP", "Sleep mode not supported!");
    }
}
fn high_nibble_first(high: u8, low: u8) -> u16 {
    ((high & 0x0F) as u16) << 8 | low as u16
}
impl Drop for Touch {
    fn drop(&mut self) {
        if let Some(pin) = self.interrupt_pin {
            gpio::reset_pin(pin);
            if self.has_isr {
                gpio::isr_remove(pin);
            }
        }
        if let Some(pin) = self.reset {
            gpio::reset_pin(pin);
        }
    }
}
