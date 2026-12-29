//! Turns `firmware/boards/<board>.toml` and `firmware/VERSION` into Rust constants.
use std::{env, fs, path::Path};

#[allow(dead_code, reason = "the build tools use the rest")]
mod board_file;

/// The time of this build as `Jan  2 2026 03:04:05`, in UTC.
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

/// A switch for development builds, off by default: `PUBMOTE_...=1`.
fn switch(name: &str) -> bool {
    match env::var(name).as_deref() {
        Err(_) | Ok("" | "0") => false,
        Ok("1") => true,
        Ok(other) => panic!("{name} is {other:?} and must be 0 or 1"),
    }
}

fn main() {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    for v in [
        "PUBMOTE_BOARD",
        "PUBMOTE_SHOW_FPS",
        "PUBMOTE_PERF_LOG",
        "PUBMOTE_DEBUG_MEMORY",
        "RELEASE_VARIANT",
        "API_BASE_URL",
        "BUILD_ID",
    ] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    let read = |path: &Path| {
        println!("cargo:rerun-if-changed={}", path.display());
        fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    println!("cargo:rerun-if-changed=board_file.rs");
    println!("cargo:rerun-if-changed=build.rs");

    let board = env::var("PUBMOTE_BOARD").unwrap_or("pingumote_esp32s3_touch_amoled_132".into());
    let path = root.join("boards").join(format!("{board}.toml"));
    let base = |name: &str| Ok(read(&root.join("boards/base").join(format!("{name}.toml"))));
    let mut out = match board_file::Board::parse(&read(&path), base) {
        Ok(file) => {
            let bootloader = root.join("bootloader").join(file.bootloader());
            assert!(bootloader.exists(), "{} is missing, see docs/development.md", bootloader.display());
            file.constants()
        }
        Err(error) => panic!("{}:\n{error}", path.display()),
    };

    let version = read(&root.join("VERSION")).trim().to_string();
    let parts: Vec<u8> = version.split('.').map(|part| part.parse().expect("VERSION must be like 1.2.3")).collect();
    let [major, minor, patch] = parts[..] else { panic!("VERSION must be like 1.2.3") };
    let variant = env::var("RELEASE_VARIANT").unwrap_or("dev".into());
    let api = env::var("API_BASE_URL").unwrap_or("https://api.pubmote.com".into());
    let build_id = env::var("BUILD_ID").unwrap_or("00000000".into());
    for (name, value) in [
        ("BOARD", &board),
        ("VERSION", &version),
        ("RELEASE_VARIANT", &variant),
        ("API_BASE_URL", &api),
        ("BUILD_ID", &build_id),
        ("BUILD_DATE", &build_date()),
    ] {
        out += &format!("pub const {name}: &str = {value:?};\n");
    }
    for (name, value) in [("VERSION_MAJOR", major), ("VERSION_MINOR", minor), ("VERSION_PATCH", patch)] {
        out += &format!("pub const {name}: i32 = {value};\n");
    }
    for name in ["SHOW_FPS", "PERF_LOG", "DEBUG_MEMORY"] {
        out += &format!("pub const {name}: bool = {};\n", switch(&format!("PUBMOTE_{name}")));
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("board.rs"), out).unwrap();
}
