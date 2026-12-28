//! Wi-Fi station for the updater. See `wifi.h` for the full contracts.
use alloc::{string::String, vec::Vec};
use pm_hal::EspResult;
c_enum! { pub enum WifiState { Disconnected = 0, Connecting = 1, Connected = 2, Reconnecting = 3, } }
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WifiNetwork { pub ssid: String, pub rssi: i32, pub password_protected: bool }
pub fn wifi_init() -> EspResult { todo!() }
pub fn wifi_scan_networks() -> EspResult<Vec<WifiNetwork>> { todo!() }
pub fn wifi_connect_to_network(_ssid: &str, _password: Option<&str>) -> EspResult { todo!() }
/// `cancelled` returning true aborts within 200 ms.
pub fn wifi_connect_to_network_cancellable(
    _ssid: &str, _password: Option<&str>, _cancelled: Option<&dyn Fn() -> bool>,
) -> EspResult { todo!() }
pub fn wifi_disconnect() -> EspResult { todo!() }
pub fn wifi_uninit() -> EspResult { todo!() }
pub fn wifi_get_connection_state() -> WifiState { todo!() }
pub fn wifi_get_connection_state_string() -> &'static str { todo!() }
pub fn wifi_set_auto_reconnect(_enable: bool) { todo!() }
pub fn wifi_is_auto_reconnect_enabled() -> bool { todo!() }
pub fn wifi_is_initialized() -> bool { todo!() }
pub fn wifi_get_rssi() -> i8 { todo!() }
