//! Turns one board environment of `platformio.ini` into Rust constants.
//!
//! The C++ firmware and the Rust firmware read the same file, so pins and the
//! firmware version cannot drift apart.
use std::{collections::BTreeMap, env, fs, path::Path};

type Ini = BTreeMap<String, BTreeMap<String, String>>;

fn parse(text: &str) -> Ini {
    let (mut ini, mut section, mut key) = (Ini::new(), String::new(), String::new());
    for raw in text.lines() {
        let line = raw.split(';').next().unwrap();
        if line.trim().is_empty() || raw.trim_start().starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = line.trim().trim_matches(['[', ']']).into();
            ini.entry(section.clone()).or_default();
        } else if line.starts_with([' ', '\t']) {
            let value = ini.get_mut(&section).unwrap().get_mut(&key).unwrap();
            value.push('\n');
            value.push_str(line.trim());
        } else if let Some((k, v)) = line.split_once('=') {
            key = k.trim().into();
            ini.get_mut(&section).unwrap().insert(key.clone(), v.trim().into());
        }
    }
    ini
}

fn get(ini: &Ini, section: &str, key: &str) -> String {
    let map = ini.get(section).unwrap_or_else(|| panic!("no section [{section}] in platformio.ini"));
    let value = match (map.get(key), map.get("extends")) {
        (Some(v), _) => v.clone(),
        (None, Some(parent)) => return get(ini, parent, key),
        _ => String::new(),
    };
    let mut out = String::new();
    let mut rest = value.as_str();
    while let Some(start) = rest.find("${") {
        let end = rest[start..].find('}').unwrap() + start;
        out.push_str(&rest[..start]);
        let (s, k) = rest[start + 2..end].rsplit_once('.').unwrap();
        out.push_str(&get(ini, s, k));
        rest = &rest[end + 1..];
    }
    out + rest
}

/// The time of this build in the format of C's `__DATE__ " " __TIME__`, but in UTC.
fn build_date() -> String {
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let seconds = env::var("SOURCE_DATE_EPOCH").map_or(now, |v| v.parse().expect("SOURCE_DATE_EPOCH"));
    // Civil date from days since 1970, with years that start in March.
    let days = seconds as i64 / 86400 + 719_468;
    let (era, day_of_era) = (days / 146_097, days % 146_097);
    let year = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let names = ["Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "Jan", "Feb"];
    let year = year + era * 400 + (month >= 10) as i64;
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    format!("{} {day:2} {year} {hour:02}:{minute:02}:{second:02}", names[month as usize])
}

fn main() {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../..");
    let ini_path = root.join("platformio.ini");
    println!("cargo:rerun-if-changed={}", ini_path.display());
    for v in ["PUBMOTE_BOARD", "RELEASE_VARIANT", "API_BASE_URL", "BUILD_ID"] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    let board = env::var("PUBMOTE_BOARD").unwrap_or("pingumote_esp32s3_touch_amoled_132".into());
    let ini = parse(&fs::read_to_string(&ini_path).expect("platformio.ini"));
    let env_name = format!("env:{board}");

    let mut flags = BTreeMap::new();
    let text = get(&ini, &env_name, "build_flags");
    let mut words = text.split_whitespace();
    while let Some(word) = words.next() {
        let def = match word.strip_prefix("-D") {
            Some("") => words.next().unwrap(),
            Some(def) => def,
            None => continue,
        };
        let (k, v) = def.split_once('=').unwrap_or((def, "1"));
        let v = match v.strip_prefix("0x") {
            Some(hex) => i64::from_str_radix(hex, 16).unwrap(),
            None => v.parse().unwrap_or_else(|_| panic!("{k} is not a number")),
        };
        flags.insert(k.to_string(), v);
    }

    // Every flag the firmware understands. Unknown flags fail the build, so a
    // new one in platformio.ini cannot be ignored by accident.
    let optional = [
        "ACC1_POWER",
        "ACC2_POWER",
        "BAT_ADC",
        "BUZZER_PWM",
        "DISP_BL",
        "DISP_CLK",
        "DISP_CS",
        "DISP_DC",
        "DISP_MOSI",
        "DISP_RST",
        "DISP_SDIO0",
        "DISP_SDIO1",
        "DISP_SDIO2",
        "DISP_SDIO3",
        "HAPTIC_EN",
        "IMU_INT",
        "JOYSTICK_X",
        "JOYSTICK_Y",
        "LED_DATA",
        "PMU_INT",
        "PRIMARY_BUTTON",
        "TP_INT",
        "TP_RST",
    ];
    let boolean = [
        "DISP_GC9A01",
        "DISP_SH8601",
        "DISP_CO5300",
        "TP_CST816S",
        "TP_FT3168",
        "TP_CST9217",
        "PMU_SY6970",
        "PMU_AXP2101",
        "IMU_QMI8658",
        "HAPTIC_DRV2605",
        "IMU_SWAP_XY",
        "IMU_INVERT_X",
        "IMU_INVERT_Y",
        "IMU_INVERT_Z",
        "INVERT_X_AXIS",
        "INVERT_Y_AXIS",
        "SHOW_FPS",
        "SLINT_PERF_LOG",
        "CONFIG_SENSORLIB_ESP_IDF_NEW_API",
    ];
    let square = (flags["HOR_RES"] != flags["VER_RES"]) as i64;
    // Defaults repeat firmware/modules/config/include/config.h and the drivers.
    let valued = [
        ("HOR_RES", 0),
        ("VER_RES", 0),
        ("I2C_SDA", -1),
        ("I2C_SCL", -1),
        ("TX_RATE_MS", 20),
        ("INPUT_RATE_MS", 10),
        ("PANEL_X_GAP", 0),
        ("PANEL_Y_GAP", 0),
        ("ACC1_POWER_ON_LEVEL", 1),
        ("ACC2_POWER_ON_LEVEL", 1),
        ("ACC2_POWER_DEFAULT_LEVEL", 20),
        ("BAT_ADC_F", 0),
        ("BUZZER_LEVEL", 1),
        ("JOYSTICK_BUTTON_LEVEL", 0),
        ("LED_COUNT", 1),
        ("QMI8658_ADDR", 0x6A),
        ("UI_SHAPE", square),
        ("SY6970_DPDM_DETECT", 1),
        ("SY6970_IR_COMP_MOHM", 80),
        ("SY6970_IR_COMP_CLAMP_MV", 128),
        ("DISP_BL_HIGH_LEVEL", 1),
        ("TARGET_FPS", 60),
    ];
    for flag in flags.keys() {
        let f = flag.as_str();
        assert!(
            optional.contains(&f) || boolean.contains(&f) || valued.iter().any(|v| v.0 == f),
            "build flag {f} has no Rust counterpart"
        );
    }
    let mut out = String::new();
    for f in optional {
        let v = flags.get(f).copied().filter(|v| *v >= 0);
        out += &format!("pub const {f}: Option<i32> = {v:?};\n");
    }
    for f in boolean {
        out += &format!("pub const {f}: bool = {};\n", flags.get(f).is_some_and(|v| *v != 0));
    }
    for (f, default) in valued {
        out += &format!("pub const {f}: i32 = {};\n", flags.get(f).copied().unwrap_or(default));
    }
    let sdkconfig_path = root.join(format!("sdkconfig.{board}"));
    println!("cargo:rerun-if-changed={}", sdkconfig_path.display());
    let sdkconfig = fs::read_to_string(&sdkconfig_path).expect("sdkconfig of the board");
    for (name, option) in [
        ("FLASH_QIO", "ESPTOOLPY_FLASHMODE_QIO"),
        ("PSRAM_OCTAL", "SPIRAM_MODE_OCT"),
        ("CODE_IN_PSRAM", "SPIRAM_FETCH_INSTRUCTIONS"),
        ("CONSOLE_UART", "ESP_CONSOLE_UART_DEFAULT"),
    ] {
        let set = sdkconfig.lines().any(|line| line == format!("CONFIG_{option}=y"));
        out += &format!("/// `CONFIG_{option}`\npub const {name}: bool = {set};\n");
    }
    let version = get(&ini, &env_name, "custom_firmware_version");
    let parts: Vec<&str> = version.split('.').collect();
    let variant = env::var("RELEASE_VARIANT").unwrap_or("dev".into());
    let api = env::var("API_BASE_URL").unwrap_or("https://api.pubmote.com".into());
    let build_id = env::var("BUILD_ID").unwrap_or("00000000".into());
    out += &format!("pub const BUILD_ID: &str = {build_id:?};\n");
    out += &format!("pub const BUILD_DATE: &str = {:?};\n", build_date());
    out += &format!(
        "pub const BOARD: &str = {board:?};\npub const VERSION: &str = {version:?};\n\
         pub const VERSION_MAJOR: i32 = {};\npub const VERSION_MINOR: i32 = {};\npub const VERSION_PATCH: i32 = {};\n\
         pub const RELEASE_VARIANT: &str = {variant:?};\npub const API_BASE_URL: &str = {api:?};\n",
        parts[0], parts[1], parts[2]
    );
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("board.rs"), out).unwrap();
}
