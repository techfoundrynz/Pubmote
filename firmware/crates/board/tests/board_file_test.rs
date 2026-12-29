//! A board file must be right, or the build fails with a message that names the entry.
#[path = "../board_file.rs"]
#[allow(dead_code, reason = "the build script uses the rest")]
mod board_file;

use board_file::Board;
use std::{fs, path::Path};

const GOOD: &str = r#"
description = "Test board"
release = false
[module]
flash = "qio"
psram = "octal"
code_in_psram = true
console = "usb"
[i2c]
sda = 1
scl = 2
[display]
driver = "co5300"
shape = "round"
width = 466
height = 466
clock = 4
select = 5
data = [6, 7, 8, 9]
[power]
driver = "adc"
battery = 3
battery_divider = 2
[input]
button = 10
"#;

fn error(from: &str, to: &str) -> String {
    assert!(GOOD.contains(from), "{from}");
    match Board::parse(&GOOD.replacen(from, to, 1)) {
        Ok(_) => panic!("accepted: {to}"),
        Err(error) => error,
    }
}

#[test]
fn every_board_file_is_right() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    let mut boards = 0;
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        assert_eq!(path.extension().unwrap(), "toml", "{}", path.display());
        let board =
            Board::parse(&fs::read_to_string(&path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(!board.description.is_empty());
        boards += board.release as usize;
    }
    assert!(boards > 0, "no board is part of a release");
}

#[test]
fn entries_become_constants() {
    let board = Board::parse(GOOD).unwrap();
    assert_eq!((board.release, board.bootloader()), (false, "qio-usb.bin"));
    let constants = board.constants();
    for line in [
        "pub const DISP_CO5300: bool = true;",
        "pub const DISP_SDIO3: Option<i32> = Some(9);",
        "pub const DISP_DC: Option<i32> = None;",
        "pub const BAT_ADC: Option<i32> = Some(2);", // The channel of GPIO 3.
        "pub const TP_CST816S: bool = false;",
        "pub const ACC2_POWER_DEFAULT_LEVEL: i32 = 20;",
        "pub const CONSOLE_UART: bool = false;",
    ] {
        assert!(constants.lines().any(|l| l == line), "{line}");
    }
}

#[test]
fn unknown_and_missing_entries_fail() {
    for (from, to, message) in [
        ("sda = 1", "sda = 1\nspeed = 1", "unknown field `speed`"),
        ("[input]", "[radio]\npin = 1\n[input]", "unknown field `radio`"),
        ("sda = 1\n", "", "missing field `sda`"),
        ("console = \"usb\"\n", "", "missing field `console`"),
        ("[power]\ndriver = \"adc\"\nbattery = 3\nbattery_divider = 2\n", "", "missing field `power`"),
        ("release = false\n", "", "missing field `release`"),
        ("\"co5300\"", "\"st7789\"", "unknown variant `st7789`"),
        ("sda = 1", "sda = \"1\"", "invalid type"),
        ("sda = 1", "sda = 1\nsda = 1", "duplicate key"),
    ] {
        let error = error(from, to);
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn impossible_boards_fail() {
    for (from, to, message) in [
        ("sda = 1", "sda = 22", "i2c.sda: GPIO 22 does not exist"),
        ("sda = 1", "sda = 49", "i2c.sda: GPIO 49 does not exist"),
        ("sda = 1", "sda = -1", "i2c.sda: GPIO -1 does not exist"),
        ("sda = 1", "sda = 27", "i2c.sda: GPIO 27 belongs to the flash"),
        ("sda = 1", "sda = 35", "i2c.sda: GPIO 35 belongs to octal PSRAM"),
        ("sda = 1", "sda = 19", "i2c.sda: GPIO 19 belongs to the USB console"),
        ("sda = 1", "sda = 7", "display.data[1]: GPIO 7 is already used by i2c.sda"),
        ("button = 10", "button = 40", "input.button: GPIO 40 cannot wake the remote"),
        ("button = 10", "joystick_y = 40", "input.joystick_y: GPIO 40 cannot measure"),
        ("battery = 3", "battery = 12", "power.battery: GPIO 12 cannot measure"),
        ("battery_divider = 2\n", "", "`battery` and `battery_divider` belong together"),
        ("battery = 3\nbattery_divider = 2\n", "", "the driver \"adc\" needs `battery`"),
        ("data = [6, 7, 8, 9]", "mosi = 6\ndc = 7", "needs `data`"),
        ("\"co5300\"", "\"gc9a01\"", "needs `mosi` and `dc`"),
        ("width = 466", "width = 465", "must be even"),
    ] {
        let error = error(from, to);
        assert!(error.contains(message), "{error}");
    }
    let parse = |text: String| Board::parse(&text).err().unwrap_or_default();
    let imu = "[imu]\ndriver = \"qmi8658\"\naddress = ";
    let sy6970 = GOOD.replace("\"adc\"", "\"sy6970\"");
    assert_eq!(parse(format!("{sy6970}{imu}0x6A")), "imu: the chip has the same I2C address as power, 0x6a");
    assert_eq!(parse(format!("{sy6970}{imu}0x6B")), "");
    assert_eq!(parse(format!("{GOOD}{imu}0x6C")), "imu: the address of a QMI8658 is 0x6A or 0x6B");
    // The same pins are free on other modules.
    let uart = GOOD.replace("console = \"usb\"", "console = \"uart\"");
    assert!(Board::parse(&uart.replace("sda = 1\n", "sda = 19\n")).is_ok());
    assert!(Board::parse(&uart.replace("sda = 1\n", "sda = 43\n")).is_err());
    assert!(Board::parse(&GOOD.replace("octal", "quad").replace("sda = 1\n", "sda = 35\n")).is_ok());
}

/// The values of the environment and the version reach the firmware, and cargo notices when they change.
#[test]
fn build_values_arrive() {
    let env = |name: &str, default: &str| std::env::var(name).unwrap_or(default.into());
    assert_eq!(pm_board::VERSION, include_str!("../../../VERSION").trim());
    let numbers = [pm_board::VERSION_MAJOR, pm_board::VERSION_MINOR, pm_board::VERSION_PATCH];
    assert_eq!(numbers.map(|n| n.to_string()).join("."), pm_board::VERSION);
    assert_eq!(pm_board::BOARD, env("PUBMOTE_BOARD", "pingumote_esp32s3_touch_amoled_132"));
    assert_eq!(pm_board::RELEASE_VARIANT, env("RELEASE_VARIANT", "dev"));
    assert_eq!(pm_board::BUILD_ID, env("BUILD_ID", "00000000"));
    assert_eq!(pm_board::API_BASE_URL, env("API_BASE_URL", "https://api.pubmote.com"));
}
