//! RF calibration data in NVS, as `esp_phy_load_cal_and_init` of ESP-IDF keeps
//! it. Both firmwares use the same keys, so neither needs a full calibration
//! after a switch. Wi-Fi and Bluetooth call [`load`] before and [`store`] after
//! they first turn the radio on.
use super::nvs;
use crate::{EspErr, EspResult, NvsValue, loge, logi, logw, sync::Mutex};
use alloc::vec::Vec;
use core::ffi::CStr;
use esp_radio::CalibrationResult;
use esp_wifi_sys_esp32s3::include as sys;

const TAG: &CStr = c"phy_init";
const NAMESPACE: &str = "phy";
const SIZE: usize = size_of::<sys::esp_phy_calibration_data_t>();

enum State {
    New,
    /// The PHY starts next, with this load result.
    Loaded(EspResult),
    Done,
}
static STATE: Mutex<State> = Mutex::new(State::New);

fn version() -> u32 {
    // SAFETY: returns a constant of the PHY library.
    unsafe { sys::phy_get_rf_cal_version() & !(1 << 16) }
}
fn mac() -> [u8; 6] {
    let mut mac = [0; 6];
    mac.copy_from_slice(esp_hal::efuse::base_mac_address().as_bytes());
    mac
}
fn blob(key: &str) -> EspResult<Vec<u8>> {
    match nvs::get(NAMESPACE, key)? {
        NvsValue::Blob(data) => Ok(data),
        _ => Err(EspErr::NVS_NOT_FOUND),
    }
}
fn read() -> EspResult<Vec<u8>> {
    match nvs::get(NAMESPACE, "cal_version")? {
        NvsValue::U32(found) if found == version() => {}
        NvsValue::U32(_) => return Err(EspErr::FAIL),
        _ => return Err(EspErr::NVS_NOT_FOUND),
    }
    let found = blob("cal_mac")?;
    if found.len() != 6 {
        return Err(EspErr::INVALID_SIZE);
    }
    if found != mac() {
        loge!(TAG, "load_cal_data_from_nvs_handle: calibration data MAC check failed");
        return Err(EspErr::FAIL);
    }
    let mut data = blob("cal_data")?;
    if data.len() != SIZE {
        return Err(EspErr::INVALID_SIZE);
    }
    // Layout: 4 bytes version, 6 bytes MAC, then private data.
    data[4..10].copy_from_slice(&mac());
    Ok(data)
}

pub fn load() {
    let mut state = STATE.lock();
    if !matches!(*state, State::New) {
        return;
    }
    // SAFETY: a constant, zero-terminated string of the PHY library.
    let text = unsafe { CStr::from_ptr(sys::get_phy_version_str()) };
    logi!(TAG, "phy_version {}", text.to_str().unwrap_or(""));
    // Without data `esp-phy` does a full calibration.
    let loaded = read().map(|data| {
        if let Ok(data) = data.as_slice().try_into() {
            esp_radio::set_phy_calibration_data(data);
        }
    });
    if let Err(error) = loaded {
        logw!(TAG, "failed to load RF calibration data ({:#x}), falling back to full calibration", error.0);
    }
    *state = State::Loaded(loaded);
}

pub fn store() {
    let mut state = STATE.lock();
    let State::Loaded(loaded) = *state else { return };
    // `None`: the radio did not start, so try again next time.
    let Some(result) = esp_radio::last_calibration_result() else { return };
    *state = State::Done;
    let failed = matches!(result, CalibrationResult::DataCheckFailed);
    if failed {
        logi!(TAG, "Saving new calibration data due to checksum failure or outdated calibration data");
    }
    // After deep sleep the saved data is used without a calibration.
    let calibrated = loaded.is_err() || crate::system::reset_reason() != crate::ResetReason::DeepSleep;
    if !(calibrated && (loaded.is_err() || failed)) {
        return;
    }
    let mut data = alloc::vec![0; SIZE];
    if let Ok(data) = data.as_mut_slice().try_into() {
        esp_radio::phy_calibration_data(data);
    }
    let written = nvs::set(NAMESPACE, "cal_data", &NvsValue::Blob(data))
        .and_then(|_| nvs::set(NAMESPACE, "cal_mac", &NvsValue::Blob(mac().to_vec())))
        .and_then(|_| nvs::set(NAMESPACE, "cal_version", &NvsValue::U32(version())));
    if let Err(error) = written {
        loge!(TAG, "store calibration data failed({:#x})", error.0);
    }
}
