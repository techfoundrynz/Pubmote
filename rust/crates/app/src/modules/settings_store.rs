use alloc::{string::String, vec::Vec};
use pm_hal::EspResult;
pub fn nvs_write_int(_key: &str, _value: u32) -> EspResult { todo!() }
pub fn nvs_read_int(_key: &str) -> EspResult<u32> { todo!() }
pub fn nvs_write_str(_key: &str, _value: &str) -> EspResult { todo!() }
pub fn nvs_read_str(_key: &str) -> EspResult<String> { todo!() }
pub fn nvs_write_blob(_key: &str, _value: &[u8]) -> EspResult { todo!() }
/// Reads a blob of at most `max` bytes.
pub fn nvs_read_blob(_key: &str, _max: usize) -> EspResult<Vec<u8>> { todo!() }
pub fn reset_all_settings() -> EspResult { todo!() }
