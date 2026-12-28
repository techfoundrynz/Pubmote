//! Placeholder. The settings area writes the real NVS driver.
use crate::{EspResult, NvsValue};

/// `nvs_flash_init`.
pub fn init() -> EspResult {
    todo!()
}
/// `nvs_flash_erase`: clears the whole NVS partition.
pub fn erase_all() -> EspResult {
    todo!()
}
/// Reads any stored type. The variant tells which one it was.
pub fn get(_namespace: &str, _key: &str) -> EspResult<NvsValue> {
    todo!()
}
/// Opens the namespace, writes one value, commits and closes.
pub fn set(_namespace: &str, _key: &str, _value: &NvsValue) -> EspResult {
    todo!()
}
/// Removes one key and commits. `NVS_NOT_FOUND` if it did not exist.
pub fn erase_key(_namespace: &str, _key: &str) -> EspResult {
    todo!()
}
