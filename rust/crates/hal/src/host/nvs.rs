use crate::{EspErr, EspResult, NvsValue};
use alloc::{collections::BTreeMap, string::String, string::ToString};
use std::sync::Mutex;

type Store = BTreeMap<(String, String), NvsValue>;
static STORE: Mutex<Store> = Mutex::new(BTreeMap::new());
static FAIL: Mutex<Option<EspErr>> = Mutex::new(None);

/// `nvs_flash_init`.
pub fn init() -> EspResult {
    Ok(())
}
/// `nvs_flash_erase`: clears the whole NVS partition.
pub fn erase_all() -> EspResult {
    STORE.lock().unwrap().clear();
    Ok(())
}
/// Reads any stored type. The variant tells which one it was.
pub fn get(namespace: &str, key: &str) -> EspResult<NvsValue> {
    STORE.lock().unwrap().get(&(namespace.to_string(), key.to_string())).cloned().ok_or(EspErr::NVS_NOT_FOUND)
}
/// Opens the namespace, writes one value, commits and closes.
pub fn set(namespace: &str, key: &str, value: &NvsValue) -> EspResult {
    if let Some(e) = *FAIL.lock().unwrap() {
        return Err(e);
    }
    if key.len() > 15 || namespace.len() > 15 {
        return Err(EspErr(0x1109)); // ESP_ERR_NVS_KEY_TOO_LONG
    }
    STORE.lock().unwrap().insert((namespace.to_string(), key.to_string()), value.clone());
    Ok(())
}
/// Removes one key and commits. `NVS_NOT_FOUND` if it did not exist.
pub fn erase_key(namespace: &str, key: &str) -> EspResult {
    STORE.lock().unwrap().remove(&(namespace.to_string(), key.to_string())).map(drop).ok_or(EspErr::NVS_NOT_FOUND)
}
pub mod fake {
    use super::*;
    pub fn reset() {
        STORE.lock().unwrap().clear();
        *FAIL.lock().unwrap() = None;
    }
    /// Makes every later write fail, or work again with `None`.
    pub fn fail_writes(error: Option<EspErr>) {
        *FAIL.lock().unwrap() = error;
    }
    pub fn dump() -> Store {
        STORE.lock().unwrap().clone()
    }
}
