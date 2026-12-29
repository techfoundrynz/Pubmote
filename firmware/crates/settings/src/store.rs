//! Reads and writes values in the `nvs` namespace of the NVS partition.
use alloc::{string::String, vec::Vec};
use core::ffi::CStr;
use pm_hal::{EspErr, EspResult, NvsType, NvsValue, loge, logi, nvs};

const TAG: &CStr = c"PUBREMOTE-SETTINGS-STORE";
const NAMESPACE: &str = "nvs";

fn open(write: bool) -> EspResult {
    nvs::open(NAMESPACE, write).inspect_err(|e| loge!(TAG, "Error ({e}) opening NVS handle!"))
}
fn write(key: &str, value: &NvsValue) -> EspResult {
    open(true)?;
    nvs::set(NAMESPACE, key, value).inspect_err(|_| loge!(TAG, "Failed to write!"))?;
    logi!(TAG, "Write done");
    // `nvs::set` has already committed. The line keeps the log as it was in all releases.
    logi!(TAG, "Commit done");
    Ok(())
}
/// Logs the result of a read. A missing value is normal: callers use the default.
fn read_done<T>(result: EspResult<T>) -> EspResult<T> {
    match &result {
        Ok(_) => logi!(TAG, "Read done"),
        Err(EspErr::NVS_NOT_FOUND) => {}
        Err(e) => loge!(TAG, "Error ({e}) reading!"),
    }
    result
}

pub fn nvs_write_int(key: &str, value: u32) -> EspResult {
    write(key, &NvsValue::U32(value))
}
pub fn nvs_read_int(key: &str) -> EspResult<u32> {
    open(false)?;
    read_done(match nvs::get_typed(NAMESPACE, key, NvsType::U32) {
        Ok(NvsValue::U32(value)) => {
            logi!(TAG, "Read done, value = {value}");
            Ok(value)
        }
        Ok(_) => Err(EspErr::NVS_NOT_FOUND),
        Err(e) => Err(e),
    })
}
pub fn nvs_write_str(key: &str, value: &str) -> EspResult {
    write(key, &NvsValue::Str(value.into()))
}
/// Reads a string of fewer than `size` bytes: `size` includes the zero at the end in flash. The stored length does
/// not depend on what the caller expects, so a longer string is an error. 0 means no limit.
pub fn nvs_read_str(key: &str, size: usize) -> EspResult<String> {
    open(false)?;
    read_done(match nvs::get_typed(NAMESPACE, key, NvsType::Str) {
        Ok(NvsValue::Str(value)) => {
            let required = value.len() + 1;
            if size != 0 && required > size {
                loge!(TAG, "NVS string '{key}' ({required} bytes) exceeds caller buffer ({size}) - refusing");
                Err(EspErr::INVALID_SIZE)
            } else {
                // Never log the value: it can be the Wi-Fi password.
                Ok(value)
            }
        }
        Ok(_) => Err(EspErr::NVS_NOT_FOUND),
        Err(e) => Err(e),
    })
}
pub fn nvs_write_blob(key: &str, value: &[u8]) -> EspResult {
    write(key, &NvsValue::Blob(value.into()))
}
/// Reads a blob of at most `max` bytes.
pub fn nvs_read_blob(key: &str, max: usize) -> EspResult<Vec<u8>> {
    open(false)?;
    read_done(match nvs::get_typed(NAMESPACE, key, NvsType::Blob) {
        Ok(NvsValue::Blob(value)) if value.len() > max => Err(EspErr::NVS_INVALID_LENGTH),
        Ok(NvsValue::Blob(value)) => Ok(value),
        Ok(_) => Err(EspErr::NVS_NOT_FOUND),
        Err(e) => Err(e),
    })
}
/// Erases everything in NVS, also the values of the Wi-Fi driver. NVS works again after a restart.
pub fn reset_all_settings() -> EspResult {
    nvs::erase_all()
}
