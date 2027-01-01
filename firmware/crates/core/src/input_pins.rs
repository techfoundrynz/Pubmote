//! Which GPIOs the stick axes and the button may use on this board.
use core::fmt;
use pm_board as board;

pub const DISABLED: i8 = -1;
const GPIO_COUNT: i8 = 49;
/// GPIO 22 to 25 do not exist.
const VALID: u64 = 0x1_FFFF_FFFF_FFFF & !(0xF << 22);
/// GPIO 1 to 10 are ADC1, 11 to 20 are ADC2.
const ADC1: u64 = 0x3FF << 1;
const ADC2: u64 = 0x3FF << 11;
const RTC: u64 = 0x3F_FFFF;
/// SPI flash and PSRAM (GPIO 26 to 32), and the GPIOs that do not exist. Octal PSRAM also uses 33 to 37. They are
/// not listed here, because they can be neither an axis nor the button.
const MEMORY: u64 = !VALID | 0x7F << 26;

fn is_valid(gpio: i8) -> bool {
    in_mask(gpio, VALID)
}
fn in_mask(gpio: i8, mask: u64) -> bool {
    (0..64).contains(&gpio) && mask >> gpio & 1 != 0
}
pub fn adc_capable_mask() -> u64 {
    ADC1 | ADC2
}
/// Pins that belong to the board.
pub fn reserved_mask() -> u64 {
    let mut mask = MEMORY;
    // USB D- and D+, which carry the console.
    if !board::CONSOLE_UART {
        mask |= 1 << 19 | 1 << 20;
    }
    let battery = board::BAT_ADC.filter(|channel| (0..10).contains(channel)).map(|channel| channel + 1);
    let pins = [
        Some(board::I2C_SDA),
        Some(board::I2C_SCL),
        board::DISP_BL,
        board::DISP_MOSI,
        board::DISP_CLK,
        board::DISP_CS,
        board::DISP_DC,
        board::DISP_RST,
        board::DISP_SDIO0,
        board::DISP_SDIO1,
        board::DISP_SDIO2,
        board::DISP_SDIO3,
        board::DISP_TE,
        board::TP_INT,
        board::TP_RST,
        board::IMU_INT,
        board::PMU_INT,
        board::BUZZER_PWM,
        board::HAPTIC_EN,
        board::LED_DATA,
        board::ACC1_POWER,
        board::ACC2_POWER,
        battery,
    ];
    let buttons = board::EXTRA_BUTTONS.into_iter().flatten().map(|button| button.pin);
    pins.into_iter().flatten().chain(buttons).filter(|&pin| pin >= 0).fold(mask, |mask, pin| mask | 1 << pin)
}
pub fn assignable_mask() -> u64 {
    VALID & !reserved_mask()
}
/// Deep sleep can only be left with a button on an RTC pin.
pub fn button_capable_mask() -> u64 {
    RTC & assignable_mask()
}

/// Pins for the inputs. [`DISABLED`] means that the input is not there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pins {
    pub x: i8,
    pub y: i8,
    pub button: i8,
    pub button_level: u8,
}
/// Why pins cannot be used. The text is shown to the user.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PinError {
    ButtonLevel,
    NotAPin { name: &'static str, gpio: i8 },
    DoesNotExist { name: &'static str, gpio: i8 },
    UsedByBoard { name: &'static str, gpio: i8 },
    UsedTwice { gpio: i8, names: [&'static str; 2] },
    NoAdc { name: &'static str, gpio: i8 },
    NoRtc { gpio: i8 },
}
impl fmt::Display for PinError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        use PinError::*;
        match self {
            ButtonLevel => f.write_str("btn1_level must be 0 or 1"),
            NotAPin { name, gpio } => write!(f, "{name}: {gpio} is not a valid pin (use -1 to disable)"),
            DoesNotExist { name, gpio } => write!(f, "{name}: GPIO {gpio} does not exist on this chip"),
            UsedByBoard { name, gpio } => write!(f, "{name}: GPIO {gpio} is already used by this board"),
            UsedTwice { gpio, names: [a, b] } => write!(f, "GPIO {gpio} cannot be both {a} and {b}"),
            NoAdc { name, gpio } => {
                write!(f, "{name}: GPIO {gpio} has no ADC channel - pick an analog capable pin")
            }
            NoRtc { gpio } => {
                write!(f, "btn1_gpio: GPIO {gpio} is not an RTC pin, so it could not wake the remote")
            }
        }
    }
}
/// Reports the first problem. The order of the checks decides which text the user sees.
pub fn validate(pins: &Pins) -> Result<(), PinError> {
    if pins.button_level > 1 {
        return Err(PinError::ButtonLevel);
    }
    let named = [("js_x_gpio", pins.x), ("js_y_gpio", pins.y), ("btn1_gpio", pins.button)];
    let reserved = reserved_mask();
    for (i, &(name, gpio)) in named.iter().enumerate() {
        if gpio == DISABLED {
            continue;
        }
        if gpio < DISABLED {
            return Err(PinError::NotAPin { name, gpio });
        }
        if gpio >= GPIO_COUNT || !is_valid(gpio) {
            return Err(PinError::DoesNotExist { name, gpio });
        }
        if in_mask(gpio, reserved) {
            return Err(PinError::UsedByBoard { name, gpio });
        }
        if let Some(other) = named[i + 1..].iter().find(|other| other.1 == gpio) {
            return Err(PinError::UsedTwice { gpio, names: [name, other.0] });
        }
    }
    for (name, gpio) in &named[..2] {
        if *gpio > DISABLED && !in_mask(*gpio, adc_capable_mask()) {
            return Err(PinError::NoAdc { name, gpio: *gpio });
        }
    }
    if pins.button > DISABLED && !in_mask(pins.button, RTC) {
        return Err(PinError::NoRtc { gpio: pins.button });
    }
    Ok(())
}
/// Notes about allowed pins. The text is empty if there are none.
pub struct Warnings<'a>(pub &'a Pins);
impl fmt::Display for Warnings<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut space = "";
        if self.0.button <= DISABLED {
            f.write_str("No primary button: the remote cannot be powered off or woken from sleep by button.")?;
            space = " ";
        }
        for (name, gpio) in [("js_x", self.0.x), ("js_y", self.0.y)] {
            if in_mask(gpio, ADC2) {
                write!(f, "{space}{name} GPIO {gpio} uses ADC2, which can fail while Wi-Fi is active.")?;
                space = " ";
            }
        }
        Ok(())
    }
}
