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

fn parse(text: &str) -> Result<Board, String> {
    Board::parse(text, |name| Err(format!("no base {name}")))
}
fn error(from: &str, to: &str) -> String {
    assert!(GOOD.contains(from), "{from}");
    match parse(&GOOD.replacen(from, to, 1)) {
        Ok(_) => panic!("accepted: {to}"),
        Err(error) => error,
    }
}

#[test]
fn every_board_file_is_right() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    let read = |path: &Path| fs::read_to_string(path).map_err(|e| e.to_string());
    let mut boards = 0;
    for entry in fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        if path.ends_with("base") {
            continue;
        }
        assert_eq!(path.extension().unwrap(), "toml", "{}", path.display());
        let base = |name: &str| read(&folder.join(format!("base/{name}.toml")));
        let board = Board::parse(&read(&path).unwrap(), base).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(!board.description.is_empty());
        boards += board.release as usize;
    }
    assert!(boards > 0, "no board is part of a release");
}

#[test]
fn entries_become_constants() {
    let board = parse(GOOD).unwrap();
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
        "pub const DISP_TE: Option<i32> = None;",
        "pub const DISP_FRAMEBUFFER: bool = false;",
        "pub const DOUBLE_PRESS_MENU: bool = true;",
        "pub const EXTRA_BUTTONS: [Option<ExtraButton>; 2] = [None, None];",
    ] {
        assert!(constants.lines().any(|l| l == line), "{line}");
    }
}

#[test]
fn a_board_can_have_more_buttons() {
    let button = "[button3]\npin = 11\nname = \"Stick press\"\npress = \"next_stat\"\ndouble_hold = \"button_z\"\nlong_press = \"menu\"\n";
    let text = GOOD.replacen("button = 10", "button = 10\ndouble_press = \"none\"", 1) + button;
    let constants = parse(&text).unwrap().constants();
    assert!(constants.contains("DOUBLE_PRESS_MENU: bool = false;"));
    let expected =
        "[None, Some(ExtraButton { pin: 11, active_level: 0, name: \"Stick press\", roles: [2, 0, 3, 1] })];";
    assert!(constants.contains(expected), "{constants}");
    for (from, to, message) in [
        ("pin = 11", "pin = 10", "button3.pin: GPIO 10 is already used by input.button"),
        ("\"Stick press\"", "\"\"", "`name` must have"),
        ("next_stat", "back", "unknown variant `back`"),
        ("press = \"next_stat\"\n", "", "missing field `press`"),
    ] {
        let error = parse(&text.replacen(from, to, 1)).err().unwrap();
        assert!(error.contains(message), "{error}");
    }
}

/// GOOD without the first two entries, as a base.
fn base() -> String {
    GOOD.split_once("release = false\n").unwrap().1.into()
}
const HEAD: &str = "extends = \"base\"\ndescription = \"Test board\"\nrelease = false\n";

#[test]
fn a_board_can_extend_a_base() {
    let constants = |board: &str, base: String| {
        let read = |name: &str| if name == "base" { Ok(base) } else { Err("not there".into()) };
        Board::parse(&format!("{HEAD}{board}"), read).unwrap().constants()
    };
    let good = |from, to| parse(&GOOD.replacen(from, to, 1)).unwrap().constants();
    assert_eq!(constants("", base()), good("", ""));
    // Entries that the board names win, and the others of the section stay.
    assert_eq!(constants("[i2c]\nsda = 11", base()), good("sda = 1", "sda = 11"));
    assert_eq!(constants("[display]\nx_gap = 6", base()), good("height = 466", "height = 466\nx_gap = 6"));
    assert_eq!(constants("[leds]\npin = 12", base()), good("[input]", "[leds]\npin = 12\n[input]"));
    let with_leds = base() + "[leds]\npin = 12\n";
    assert_eq!(constants("leds = false", with_leds), good("", ""));
}
#[test]
fn a_wrong_base_fails() {
    let error = |board: &str, base: Result<String, String>| Board::parse(board, |_| base).err().unwrap();
    let with = |entry: &str| error(&format!("{HEAD}{entry}"), Ok(base()));
    for (error, message) in [
        (error(HEAD, Err("not there".into())), "base/base.toml: not there"),
        (error(HEAD, Ok(format!("extends = \"other\"\n{}", base()))), "base/base.toml: extends: a base only has"),
        (error("extends = 1", Ok(base())), "extends: must be the name"),
        (error("extends = \"base\"", Ok(base())), "missing field `description`"),
        (with("[i2c]\nsad = 11"), "unknown field `sad`"),
        (with("[i2c]\nsda = 6"), "display.data[0]: GPIO 6 is already used by i2c.sda"),
        // Only a section that the base has can be left out.
        (with("led = false"), "unknown field `led`"),
        (with("leds = false"), "invalid type"),
        (with("i2c = false"), "missing field `i2c`"),
    ] {
        assert!(error.contains(message), "{error}");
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
        ("psram = \"octal\"", "psram = \"octal\"\npsram_mhz = 100", "`psram_mhz` must be 80, or 120 with octal"),
        ("psram = \"octal\"", "psram = \"quad\"\npsram_mhz = 120", "`psram_mhz` must be 80, or 120 with octal"),
    ] {
        let error = error(from, to);
        assert!(error.contains(message), "{error}");
    }
    let error = |text: String| parse(&text).err().unwrap_or_default();
    let imu = "[imu]\ndriver = \"qmi8658\"\naddress = ";
    let sy6970 = GOOD.replace("\"adc\"", "\"sy6970\"");
    assert_eq!(error(format!("{sy6970}{imu}0x6A")), "imu: the chip has the same I2C address as power, 0x6a");
    assert_eq!(error(format!("{sy6970}{imu}0x6B")), "");
    assert_eq!(error(format!("{GOOD}{imu}0x6C")), "imu: the address of a QMI8658 is 0x6A or 0x6B");
    // The same pins are free on other modules.
    let uart = GOOD.replace("console = \"usb\"", "console = \"uart\"");
    assert!(parse(&uart.replace("sda = 1\n", "sda = 19\n")).is_ok());
    assert!(parse(&uart.replace("sda = 1\n", "sda = 43\n")).is_err());
    assert!(parse(&GOOD.replace("octal", "quad").replace("sda = 1\n", "sda = 35\n")).is_ok());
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
