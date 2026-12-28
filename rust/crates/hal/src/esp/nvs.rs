//! NVS in the `nvs` partition. The format and the library are in `nvs_flash`, which follows ESP-IDF.
//! Every function writes to flash in the calling task: see the rules in `flash.rs`.
use crate::{
    EspErr, EspResult, NvsType, NvsValue,
    flash::{self, Partition},
    nvs_flash::NvsFlash,
    sync::Mutex,
};

/// `None` until the partition was found.
static NVS: Mutex<Option<NvsFlash<Partition>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut NvsFlash<Partition>) -> EspResult<R>) -> EspResult<R> {
    let mut nvs = NVS.lock();
    if nvs.is_none() {
        let partition = flash::find(flash::TYPE_DATA, Some(flash::DATA_NVS), Some("nvs"));
        *nvs = Some(NvsFlash::new(partition.ok_or(EspErr::NVS_PART_NOT_FOUND)?));
    }
    f(nvs.as_mut().ok_or(EspErr::NVS_PART_NOT_FOUND)?)
}

/// `nvs_flash_init`.
pub fn init() -> EspResult {
    with(|n| n.init())
}
/// `nvs_flash_erase`: clears the whole NVS partition. Needs [`init`] before the next use.
pub fn erase_all() -> EspResult {
    with(|n| n.erase())
}
/// `nvs_open`: only checks the namespace, or creates it with `write`. The other functions do this themselves.
pub fn open(namespace: &str, write: bool) -> EspResult {
    with(|n| n.open_namespace(namespace, write))
}
/// Reads any stored type. The variant tells which one it was.
pub fn get(namespace: &str, key: &str) -> EspResult<NvsValue> {
    with(|n| {
        let t = n.find_key(namespace, key)?;
        n.get(namespace, key, t)
    })
}
/// Reads a value of exactly this type, `NVS_NOT_FOUND` if it is of another type.
pub fn get_typed(namespace: &str, key: &str, t: NvsType) -> EspResult<NvsValue> {
    with(|n| n.get(namespace, key, t))
}
/// Opens the namespace, writes one value, commits and closes.
pub fn set(namespace: &str, key: &str, value: &NvsValue) -> EspResult {
    with(|n| n.set(namespace, key, value))
}
/// Removes one key and commits. `NVS_NOT_FOUND` if it did not exist.
pub fn erase_key(namespace: &str, key: &str) -> EspResult {
    with(|n| n.erase_key(namespace, key))
}
