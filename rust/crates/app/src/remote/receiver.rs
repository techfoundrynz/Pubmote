use pm_hal::EspResult;
pub const RSSI_NONE: i32 = -100;
pub const RSSI_POOR: i32 = -95;
pub const RSSI_FAIR: i32 = -85;
pub const RSSI_GOOD: i32 = -75;
/// Held while the radio channel must not change. `None` after 1 s.
pub fn receiver_lock_channel() -> Option<pm_hal::sync::MutexGuard<'static, ()>> { todo!() }
pub fn receiver_init() { todo!() }
pub fn receiver_start() -> EspResult { todo!() }
pub fn receiver_deinit() -> EspResult { todo!() }
