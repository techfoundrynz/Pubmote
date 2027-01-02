//! Reads `firmware/boards/<board>.toml` and turns it into Rust constants. Used by the build script and its tests.
//! A file can extend one of `firmware/boards/base`. An unknown, missing or impossible entry is an error, so that a typing mistake cannot reach a remote.
use serde::Deserialize;
use toml::{Table, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub description: String,
    /// Part of the releases and nightly builds.
    pub release: bool,
    module: Module,
    i2c: I2c,
    display: Display,
    touch: Option<Touch>,
    power: Power,
    input: Input,
    button2: Option<ExtraButton>,
    button3: Option<ExtraButton>,
    imu: Option<Imu>,
    haptic: Option<Haptic>,
    buzzer: Option<Buzzer>,
    leds: Option<Leds>,
    acc1: Option<Accessory>,
    acc2: Option<DimmableAccessory>,
}
/// The ESP32-S3 module. Always 16 MB of flash and 8 MB of PSRAM.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Module {
    flash: Flash,
    psram: Psram,
    /// 80 or 120. 120 is experimental, and only for octal PSRAM.
    psram_mhz: Option<i32>,
    /// Runs the program from PSRAM, which is faster. Only useful with octal PSRAM.
    code_in_psram: bool,
    console: Console,
}
#[derive(Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Flash {
    Dio,
    Qio,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Psram {
    Quad,
    Octal,
}
#[derive(Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Console {
    Usb,
    Uart,
}
/// Touch, charger, motion sensor and haptic driver share this bus.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct I2c {
    sda: i32,
    scl: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Display {
    driver: Panel,
    shape: Shape,
    width: i32,
    height: i32,
    /// First visible column and row in the memory of the panel.
    #[serde(default)]
    x_gap: i32,
    #[serde(default)]
    y_gap: i32,
    clock: i32,
    select: i32,
    reset: Option<i32>,
    /// Output of the panel that marks the start of a new picture (tearing effect). Only used with `framebuffer`.
    te: Option<i32>,
    /// Draws whole pictures in PSRAM before they are sent.
    #[serde(default)]
    framebuffer: bool,
    /// The four wires of an AMOLED.
    data: Option<[i32; 4]>,
    /// Data and command wires of an LCD.
    mosi: Option<i32>,
    dc: Option<i32>,
    /// Backlight of an LCD, power of an AMOLED.
    backlight: Option<i32>,
    #[serde(default = "high")]
    backlight_on_level: i32,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Panel {
    Gc9a01,
    Sh8601,
    Co5300,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Round,
    Square,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Touch {
    driver: TouchDriver,
    interrupt: Option<i32>,
    reset: Option<i32>,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum TouchDriver {
    Cst816s,
    Ft3168,
    Cst9217,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Power {
    driver: Charger,
    interrupt: Option<i32>,
    /// GPIO with the battery voltage behind a voltage divider.
    battery: Option<i32>,
    /// Battery voltage divided by the voltage at the pin.
    battery_divider: Option<i32>,
    /// SY6970: finds out with D+ and D- what the USB source can deliver.
    #[serde(default = "yes")]
    input_detection: bool,
    #[serde(default = "ir_compensation_mohm")]
    ir_compensation_mohm: i32,
    #[serde(default = "ir_compensation_max_mv")]
    ir_compensation_max_mv: i32,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Charger {
    Sy6970,
    Axp2101,
    /// No charger chip that the firmware can talk to: only the voltage of the battery.
    Adc,
}
/// The user can change these pins on the remote. These are the ones of a new remote.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    button: Option<i32>,
    /// Level of a pressed button.
    #[serde(default)]
    button_level: i32,
    joystick_x: Option<i32>,
    joystick_y: Option<i32>,
    #[serde(default)]
    invert_x: bool,
    #[serde(default)]
    invert_y: bool,
    /// What a double press of the button does on the stats page of a new remote.
    #[serde(default = "menu")]
    double_press: DoublePress,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum DoublePress {
    None,
    Menu,
}
/// A button next to the one of `input`. It cannot wake the remote or turn it off.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtraButton {
    pin: i32,
    /// Level of a pressed button.
    #[serde(default)]
    on_level: i32,
    /// The user sees it in the settings.
    name: String,
    press: Role,
    #[serde(default)]
    double_press: Role,
    #[serde(default)]
    double_hold: Role,
    #[serde(default)]
    long_press: Role,
}
/// What a press does on a new remote. The numbers are those of `ButtonRole` in `pm-settings`.
#[derive(Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
enum Role {
    #[default]
    None = 0,
    Menu = 1,
    NextStat = 2,
    ButtonZ = 3,
    Select = 4,
    ButtonC = 5,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Imu {
    #[allow(dead_code, reason = "there is only one, but the file should name it")]
    driver: ImuDriver,
    #[serde(default = "qmi8658_address")]
    address: i32,
    interrupt: Option<i32>,
    #[serde(default)]
    swap_xy: bool,
    #[serde(default)]
    invert_x: bool,
    #[serde(default)]
    invert_y: bool,
    #[serde(default)]
    invert_z: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ImuDriver {
    Qmi8658,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Haptic {
    #[allow(dead_code, reason = "there is only one, but the file should name it")]
    driver: HapticDriver,
    enable: Option<i32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum HapticDriver {
    Drv2605,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Buzzer {
    pin: i32,
    #[serde(default = "high")]
    on_level: i32,
}
/// WS2812 LEDs in a row.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Leds {
    pin: i32,
    #[serde(default = "one")]
    count: i32,
}
/// A power switch that is on while the remote is on.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Accessory {
    pin: i32,
    #[serde(default = "high")]
    on_level: i32,
}
/// A power switch with adjustable brightness.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DimmableAccessory {
    pin: i32,
    #[serde(default = "high")]
    on_level: i32,
    /// Brightness of a new remote in percent.
    #[serde(default = "acc2_brightness")]
    brightness: i32,
}
fn high() -> i32 {
    1
}
fn one() -> i32 {
    1
}
fn yes() -> bool {
    true
}
fn menu() -> DoublePress {
    DoublePress::Menu
}
fn qmi8658_address() -> i32 {
    0x6A
}
fn ir_compensation_mohm() -> i32 {
    80
}
fn ir_compensation_max_mv() -> i32 {
    128
}
fn acc2_brightness() -> i32 {
    20
}

/// Puts the entries of a board over those of its base. `<section> = false` leaves out a section of the base.
fn extend(mut base: Table, board: Table) -> Result<Table, String> {
    if let Some((name, _)) = base.iter().find(|(_, value)| !value.is_table()) {
        return Err(format!("{name}: a base only has sections"));
    }
    for (name, value) in board {
        match (base.get_mut(&name), value) {
            (Some(Value::Table(section)), Value::Table(entries)) => section.extend(entries),
            (Some(_), Value::Boolean(false)) => drop(base.remove(&name)),
            (_, value) => drop(base.insert(name, value)),
        }
    }
    Ok(base)
}

impl Board {
    /// `base` gets the name after `extends` and gives the text of that file.
    pub fn parse(text: &str, base: impl FnOnce(&str) -> Result<String, String>) -> Result<Board, String> {
        let read = |text: &str| text.parse::<Table>().map_err(|e| e.to_string());
        let mut table = read(text)?;
        let board: Board = match table.remove("extends") {
            // Straight from the text, because these messages show the line.
            None => toml::from_str(text).map_err(|e| e.to_string())?,
            Some(Value::String(name)) => {
                let of_base = |error: String| format!("base/{name}.toml: {error}");
                let base = base(&name).and_then(|text| read(&text)).map_err(of_base)?;
                extend(base, table).map_err(of_base)?.try_into().map_err(|e| e.to_string())?
            }
            Some(_) => return Err("extends: must be the name of a file in `boards/base`".into()),
        };
        board.check()?;
        Ok(board)
    }
    /// The file in `firmware/bootloader`. A remote gets it with the first installation over USB.
    pub fn bootloader(&self) -> &'static str {
        match (self.module.flash, self.module.console) {
            (Flash::Dio, Console::Uart) => "dio-uart.bin",
            (Flash::Dio, Console::Usb) => "dio-usb.bin",
            (Flash::Qio, Console::Uart) => "qio-uart.bin",
            (Flash::Qio, Console::Usb) => "qio-usb.bin",
        }
    }
    /// Every pin with the name of its entry.
    fn pins(&self) -> Vec<(&'static str, i32)> {
        let (d, i) = (&self.display, &self.input);
        let data = d.data.map(|data| data.map(Some)).unwrap_or_default();
        let touch = self.touch.as_ref();
        let all = [
            ("i2c.sda", Some(self.i2c.sda)),
            ("i2c.scl", Some(self.i2c.scl)),
            ("display.clock", Some(d.clock)),
            ("display.select", Some(d.select)),
            ("display.reset", d.reset),
            ("display.te", d.te),
            ("display.data[0]", data[0]),
            ("display.data[1]", data[1]),
            ("display.data[2]", data[2]),
            ("display.data[3]", data[3]),
            ("display.mosi", d.mosi),
            ("display.dc", d.dc),
            ("display.backlight", d.backlight),
            ("touch.interrupt", touch.and_then(|t| t.interrupt)),
            ("touch.reset", touch.and_then(|t| t.reset)),
            ("power.interrupt", self.power.interrupt),
            ("power.battery", self.power.battery),
            ("input.button", i.button),
            ("input.joystick_x", i.joystick_x),
            ("input.joystick_y", i.joystick_y),
            ("button2.pin", self.button2.as_ref().map(|b| b.pin)),
            ("button3.pin", self.button3.as_ref().map(|b| b.pin)),
            ("imu.interrupt", self.imu.as_ref().and_then(|i| i.interrupt)),
            ("haptic.enable", self.haptic.as_ref().and_then(|h| h.enable)),
            ("buzzer.pin", self.buzzer.as_ref().map(|b| b.pin)),
            ("leds.pin", self.leds.as_ref().map(|l| l.pin)),
            ("acc1.pin", self.acc1.as_ref().map(|a| a.pin)),
            ("acc2.pin", self.acc2.as_ref().map(|a| a.pin)),
        ];
        all.into_iter().filter_map(|(name, pin)| Some((name, pin?))).collect()
    }
    fn check(&self) -> Result<(), String> {
        let (d, m, p) = (&self.display, &self.module, &self.power);
        let fail = |text: &str| Err(text.to_string());
        if d.driver == Panel::Gc9a01 {
            if d.mosi.is_none() || d.dc.is_none() || d.data.is_some() {
                return fail("this display driver needs `mosi` and `dc`, and no `data`");
            }
        } else if d.data.is_none() || d.mosi.is_some() || d.dc.is_some() {
            return fail("this display driver needs `data` with four pins, and no `mosi` or `dc`");
        }
        if d.width <= 0 || d.height <= 0 || d.width % 2 != 0 || d.height % 2 != 0 {
            return fail("display: `width` and `height` must be even numbers");
        }
        match m.psram_mhz {
            None | Some(80) => {}
            Some(120) if m.psram == Psram::Octal => {}
            _ => return fail("module: `psram_mhz` must be 80, or 120 with octal PSRAM"),
        }
        if p.battery.is_some() != p.battery_divider.is_some() {
            return fail("power: `battery` and `battery_divider` belong together");
        }
        if p.driver == Charger::Adc && p.battery.is_none() {
            return fail("power: the driver \"adc\" needs `battery`");
        }
        for button in [&self.button2, &self.button3].into_iter().flatten() {
            if button.name.is_empty() || button.name.len() > 20 || !button.name.is_ascii() {
                return fail("button2 and button3: `name` must have 1 to 20 plain letters");
            }
        }
        let mut used: Vec<(&str, i32)> = Vec::new();
        for (name, pin) in self.pins() {
            let reason = match pin {
                0..=21 | 33..=48 => None,
                26..=32 => Some("belongs to the flash"),
                _ => Some("does not exist"),
            };
            let reason =
                reason.or((m.psram == Psram::Octal && (33..=37).contains(&pin)).then_some("belongs to octal PSRAM"));
            let reason = reason
                .or((m.console == Console::Usb && (19..=20).contains(&pin)).then_some("belongs to the USB console"));
            let reason = reason
                .or((m.console == Console::Uart && (43..=44).contains(&pin)).then_some("belongs to the UART console"));
            let reason = reason.or(match name {
                "power.battery" if !(1..=10).contains(&pin) => Some("cannot measure the battery, only 1 to 10 can"),
                "input.joystick_x" | "input.joystick_y" if !(1..=20).contains(&pin) => {
                    Some("cannot measure a voltage, only 1 to 20 can")
                }
                "input.button" if pin > 21 => Some("cannot wake the remote, only 0 to 21 can"),
                _ => None,
            });
            if let Some(reason) = reason {
                return Err(format!("{name}: GPIO {pin} {reason}"));
            }
            if let Some((other, _)) = used.iter().find(|(_, used)| *used == pin) {
                return Err(format!("{name}: GPIO {pin} is already used by {other}"));
            }
            used.push((name, pin));
        }
        // All of them are on one I2C bus.
        let touch = self.touch.as_ref().map(|t| match t.driver {
            TouchDriver::Cst816s => 0x15,
            TouchDriver::Ft3168 => 0x38,
            TouchDriver::Cst9217 => 0x5A,
        });
        let charger = match p.driver {
            Charger::Sy6970 => Some(0x6A),
            Charger::Axp2101 => Some(0x34),
            Charger::Adc => None,
        };
        let chips = [
            ("touch", touch),
            ("power", charger),
            ("imu", self.imu.as_ref().map(|i| i.address)),
            ("haptic", self.haptic.as_ref().map(|_| 0x5A)),
        ];
        for (i, (name, address)) in chips.iter().enumerate() {
            if let Some((other, _)) = chips[..i].iter().find(|(_, a)| a.is_some() && a == address) {
                return Err(format!("{name}: the chip has the same I2C address as {other}, {:#x}", address.unwrap()));
            }
        }
        if self.imu.as_ref().is_some_and(|i| ![0x6A, 0x6B].contains(&i.address)) {
            return fail("imu: the address of a QMI8658 is 0x6A or 0x6B");
        }
        Ok(())
    }
    /// The body of the crate `pm-board`.
    pub fn constants(&self) -> String {
        let (d, t, p, i) = (&self.display, self.touch.as_ref(), &self.power, &self.input);
        let (imu, m) = (self.imu.as_ref(), &self.module);
        let mut out = String::new();
        let data = d.data.map(|data| data.map(Some)).unwrap_or_default();
        for (name, value) in [
            ("ACC1_POWER", self.acc1.as_ref().map(|a| a.pin)),
            ("ACC2_POWER", self.acc2.as_ref().map(|a| a.pin)),
            // The channel of ADC1, not the GPIO.
            ("BAT_ADC", p.battery.map(|pin| pin - 1)),
            ("BUZZER_PWM", self.buzzer.as_ref().map(|b| b.pin)),
            ("DISP_BL", d.backlight),
            ("DISP_CLK", Some(d.clock)),
            ("DISP_CS", Some(d.select)),
            ("DISP_DC", d.dc),
            ("DISP_MOSI", d.mosi),
            ("DISP_RST", d.reset),
            ("DISP_SDIO0", data[0]),
            ("DISP_SDIO1", data[1]),
            ("DISP_SDIO2", data[2]),
            ("DISP_SDIO3", data[3]),
            ("DISP_TE", d.te),
            ("HAPTIC_EN", self.haptic.as_ref().and_then(|h| h.enable)),
            ("IMU_INT", imu.and_then(|i| i.interrupt)),
            ("JOYSTICK_X", i.joystick_x),
            ("JOYSTICK_Y", i.joystick_y),
            ("LED_DATA", self.leds.as_ref().map(|l| l.pin)),
            ("PMU_INT", p.interrupt),
            ("PRIMARY_BUTTON", i.button),
            ("TP_INT", t.and_then(|t| t.interrupt)),
            ("TP_RST", t.and_then(|t| t.reset)),
        ] {
            out += &format!("pub const {name}: Option<i32> = {value:?};\n");
        }
        for (name, value) in [
            ("DISP_GC9A01", d.driver == Panel::Gc9a01),
            ("DISP_SH8601", d.driver == Panel::Sh8601),
            ("DISP_CO5300", d.driver == Panel::Co5300),
            ("DISP_FRAMEBUFFER", d.framebuffer),
            ("TP_CST816S", t.is_some_and(|t| t.driver == TouchDriver::Cst816s)),
            ("TP_FT3168", t.is_some_and(|t| t.driver == TouchDriver::Ft3168)),
            ("TP_CST9217", t.is_some_and(|t| t.driver == TouchDriver::Cst9217)),
            ("PMU_SY6970", p.driver == Charger::Sy6970),
            ("PMU_AXP2101", p.driver == Charger::Axp2101),
            ("IMU_QMI8658", imu.is_some()),
            ("HAPTIC_DRV2605", self.haptic.is_some()),
            ("IMU_SWAP_XY", imu.is_some_and(|i| i.swap_xy)),
            ("IMU_INVERT_X", imu.is_some_and(|i| i.invert_x)),
            ("IMU_INVERT_Y", imu.is_some_and(|i| i.invert_y)),
            ("IMU_INVERT_Z", imu.is_some_and(|i| i.invert_z)),
            ("INVERT_X_AXIS", i.invert_x),
            ("INVERT_Y_AXIS", i.invert_y),
            ("DOUBLE_PRESS_MENU", matches!(i.double_press, DoublePress::Menu)),
            ("FLASH_QIO", m.flash == Flash::Qio),
            ("PSRAM_OCTAL", m.psram == Psram::Octal),
            ("CODE_IN_PSRAM", m.code_in_psram),
            ("CONSOLE_UART", m.console == Console::Uart),
        ] {
            out += &format!("pub const {name}: bool = {value};\n");
        }
        for (name, value) in [
            ("PSRAM_MHZ", m.psram_mhz.unwrap_or(80)),
            ("HOR_RES", d.width),
            ("VER_RES", d.height),
            ("I2C_SDA", self.i2c.sda),
            ("I2C_SCL", self.i2c.scl),
            ("PANEL_X_GAP", d.x_gap),
            ("PANEL_Y_GAP", d.y_gap),
            ("ACC1_POWER_ON_LEVEL", self.acc1.as_ref().map_or(1, |a| a.on_level)),
            ("ACC2_POWER_ON_LEVEL", self.acc2.as_ref().map_or(1, |a| a.on_level)),
            ("ACC2_POWER_DEFAULT_LEVEL", self.acc2.as_ref().map_or(20, |a| a.brightness)),
            ("BAT_ADC_F", p.battery_divider.unwrap_or(0)),
            ("BUZZER_LEVEL", self.buzzer.as_ref().map_or(1, |b| b.on_level)),
            ("JOYSTICK_BUTTON_LEVEL", i.button_level),
            ("LED_COUNT", self.leds.as_ref().map_or(1, |l| l.count)),
            ("QMI8658_ADDR", imu.map_or(0x6A, |i| i.address)),
            ("UI_SHAPE", (d.shape == Shape::Square) as i32),
            ("SY6970_DPDM_DETECT", p.input_detection as i32),
            ("SY6970_IR_COMP_MOHM", p.ir_compensation_mohm),
            ("SY6970_IR_COMP_CLAMP_MV", p.ir_compensation_max_mv),
            ("DISP_BL_HIGH_LEVEL", d.backlight_on_level),
        ] {
            out += &format!("pub const {name}: i32 = {value};\n");
        }
        let extra = [&self.button2, &self.button3].map(|button| match button {
            None => "None".into(),
            Some(ExtraButton { pin, on_level, name, press, double_press, double_hold, long_press }) => format!(
                "Some(ExtraButton {{ pin: {pin}, active_level: {on_level}, name: {name:?}, roles: {:?} }})",
                [press, double_press, double_hold, long_press].map(|role| *role as i32)
            ),
        });
        out += &format!("pub const EXTRA_BUTTONS: [Option<ExtraButton>; 2] = [{}];\n", extra.join(", "));
        out
    }
}
