use std::{env, process::Command};

/// What ESP-IDF puts into the app description when a project sets no version.
fn git_version(dir: &str) -> Option<String> {
    let git = Command::new("git").args(["-C", dir, "describe", "--always", "--tags", "--dirty"]).output().ok()?;
    let version = String::from_utf8(git.stdout).ok()?.trim().to_string();
    (git.status.success() && !version.is_empty()).then_some(version)
}

/// Driver functions that `hal/src/esp/wifi_core.rs` replaces, to see their errors.
const WRAPPED: [&str; 10] = [
    "esp_wifi_init_internal",
    "esp_wifi_set_mode",
    "esp_supplicant_init",
    "esp_wifi_set_tx_done_cb",
    "esp_wifi_internal_reg_rxcb",
    "esp_wifi_start",
    "esp_wifi_stop",
    "esp_wifi_internal_set_mac_sleep",
    "esp_wifi_deinit_internal",
    "esp_supplicant_deinit",
];

fn main() {
    let dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bins=-T{dir}/pubmote.x");
    for function in WRAPPED {
        println!("cargo:rustc-link-arg-bins=-Wl,--wrap={function}");
    }
    // `boot.rs` and `psram.rs` of the hardware layer have the functions that `esp-hal` calls instead.
    for function in ["ets_set_appcpu_boot_addr", "esp_rom_opiflash_exec_cmd"] {
        println!("cargo:rustc-link-arg-bins=-Wl,--wrap={function}");
    }
    println!("cargo:rerun-if-changed=pubmote.x");
    // `firmware/tools/build.py` sets it, so that a commit alone does not build everything again.
    println!("cargo:rerun-if-env-changed=PUBMOTE_GIT_VERSION");
    let version = env::var("PUBMOTE_GIT_VERSION").ok().or_else(|| git_version(&dir)).unwrap_or("1".into());
    println!("cargo:rustc-env=PUBMOTE_GIT_VERSION={version}");
}
