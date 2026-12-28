//! The real NVS code on a 20 KB partition in RAM, so errors and limits are those of the device.
//! Starts initialized and empty.
use super::ram_flash::RamFlash;
use crate::{EspErr, EspResult, NvsType, NvsValue, nvs_flash::NvsFlash};
use std::sync::{LazyLock, Mutex, MutexGuard};

const PARTITION_SIZE: usize = 0x5000;
struct State {
    nvs: NvsFlash<RamFlash>,
    fail: Option<EspErr>,
    /// Writes to this key fail. With true the value is stored all the same.
    fail_key: Option<(&'static str, bool)>,
}
impl State {
    fn new() -> Self {
        let mut nvs = NvsFlash::new(RamFlash::new(PARTITION_SIZE));
        nvs.init().unwrap();
        State { nvs, fail: None, fail_key: None }
    }
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::new()));
fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `nvs_flash_init`.
pub fn init() -> EspResult {
    state().nvs.init()
}
/// `nvs_flash_erase`: clears the whole NVS partition. Needs [`init`] before the next use.
pub fn erase_all() -> EspResult {
    let mut state = state();
    match state.fail {
        Some(e) => Err(e),
        None => state.nvs.erase(),
    }
}
/// `nvs_open`: only checks the namespace, or creates it with `write`. The other functions do this themselves.
pub fn open(namespace: &str, write: bool) -> EspResult {
    state().nvs.open_namespace(namespace, write)
}
/// Reads any stored type. The variant tells which one it was.
pub fn get(namespace: &str, key: &str) -> EspResult<NvsValue> {
    let nvs = &mut state().nvs;
    let t = nvs.find_key(namespace, key)?;
    nvs.get(namespace, key, t)
}
/// Reads a value of exactly this type, `NVS_NOT_FOUND` if it is of another type.
pub fn get_typed(namespace: &str, key: &str, t: NvsType) -> EspResult<NvsValue> {
    state().nvs.get(namespace, key, t)
}
/// Opens the namespace, writes one value, commits and closes.
pub fn set(namespace: &str, key: &str, value: &NvsValue) -> EspResult {
    let mut state = state();
    match (state.fail, state.fail_key) {
        (Some(e), _) => Err(e),
        (None, Some((name, stored))) if name == key => {
            if stored {
                state.nvs.set(namespace, key, value)?;
            }
            Err(EspErr::FAIL)
        }
        _ => state.nvs.set(namespace, key, value),
    }
}
/// Removes one key and commits. `NVS_NOT_FOUND` if it did not exist.
pub fn erase_key(namespace: &str, key: &str) -> EspResult {
    state().nvs.erase_key(namespace, key)
}

pub mod fake {
    use super::*;
    use std::{collections::BTreeMap, string::String, vec::Vec};

    pub fn reset() {
        *state() = State::new();
    }
    /// Makes every later write and `erase_all` fail, or work again with `None`.
    pub fn fail_writes(error: Option<EspErr>) {
        state().fail = error;
    }
    /// Makes later writes of one key fail. With `stored` the value is written, and only the commit fails.
    pub fn fail_key(key: Option<&'static str>, stored: bool) {
        state().fail_key = key.map(|key| (key, stored));
    }
    /// Every stored value by namespace and key.
    pub fn dump() -> BTreeMap<(String, String), NvsValue> {
        let nvs = &mut state().nvs;
        let entries = nvs.entries().into_iter();
        entries.map(|(ns, key, t)| (nvs.get(&ns, &key, t).unwrap(), (ns, key))).map(|(v, k)| (k, v)).collect()
    }
    /// The power fails after `ops` more flash operations. `bytes` of the next one still reach the flash.
    pub fn cut_power(ops: u32, bytes: usize) {
        let flash = &mut state().nvs.flash;
        (flash.cut_after, flash.cut_bytes) = (Some(ops), bytes);
    }
    /// The remote restarts with the flash as it is. Needs [`init`](super::init).
    pub fn restart() {
        let nvs = &mut state().nvs;
        nvs.deinit();
        nvs.flash.restore_power();
    }
    /// The partition content, as in the device's flash.
    pub fn image() -> Vec<u8> {
        state().nvs.flash.data.clone()
    }
    /// Replaces the partition and restarts NVS on it.
    pub fn load_image(image: &[u8]) -> EspResult {
        let mut state = state();
        state.nvs = NvsFlash::new(RamFlash::from_image(image));
        state.nvs.init()
    }
}
