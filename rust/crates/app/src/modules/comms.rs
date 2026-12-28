use super::settings_types::Mac;
use alloc::vec::Vec;
use pm_hal::EspResult;
c_enum! { pub enum CommsType { Espnow = 0, Ble = 1, } }
pub struct CommsEvent { pub mac_addr: Mac, pub data: Vec<u8>, pub chan: u8, pub rssi: i32 }
/// Runs on the radio task: source, data, channel (BLE: address type), RSSI.
pub type RecvCb = fn(&Mac, &[u8], u8, i32);
pub type SendCb = fn(&Mac, bool);
pub type DiscoveryCb = fn(&Mac, &str, i32);
/// A transport. `comms` calls the selected one.
pub trait CommsDriver: Sync {
    fn comms_type(&self) -> CommsType;
    fn name(&self) -> &'static str;
    fn init(&self) -> EspResult;
    fn deinit(&self) -> EspResult;
    fn is_initialized(&self) -> bool;
    fn register_recv_cb(&self, cb: Option<RecvCb>) -> EspResult;
    fn register_send_cb(&self, cb: Option<SendCb>) -> EspResult;
    fn register_discovery_cb(&self, cb: Option<DiscoveryCb>) -> EspResult;
    fn send(&self, peer: &Mac, data: &[u8]) -> EspResult;
    fn connect_peer(&self, peer: &Mac, channel: u8) -> EspResult;
    fn disconnect_peer(&self, peer: &Mac) -> EspResult;
    fn peer_exists(&self, peer: &Mac) -> bool;
    fn get_peer_channel(&self, peer: &Mac) -> u8;
    fn set_channel(&self, channel: u8) -> EspResult;
}
/// Bind once during boot, before any transport starts.
pub fn comms_bind_channel_config(_get: Option<fn() -> u8>, _set: Option<fn(u8)>) { todo!() }
pub fn comms_init() -> EspResult { todo!() }
pub fn comms_deinit() -> EspResult { todo!() }
/// Stops the active transport for IP networking, keeping ESP-NOW's Wi-Fi buffers.
pub fn comms_prepare_wifi() -> EspResult { todo!() }
pub fn comms_is_initialized() -> bool { todo!() }
pub fn comms_register_recv_cb(_cb: Option<RecvCb>) -> EspResult { todo!() }
pub fn comms_register_send_cb(_cb: Option<SendCb>) -> EspResult { todo!() }
pub fn comms_register_discovery_cb(_cb: Option<DiscoveryCb>) -> EspResult { todo!() }
pub fn comms_send(_peer: &Mac, _data: &[u8]) -> EspResult { todo!() }
pub fn comms_connect_peer(_peer: &Mac, _channel: u8) -> EspResult { todo!() }
pub fn comms_disconnect_peer(_peer: &Mac) -> EspResult { todo!() }
pub fn comms_peer_exists(_peer: &Mac) -> bool { todo!() }
pub fn comms_get_peer_channel(_peer: &Mac) -> u8 { todo!() }
pub fn comms_set_channel(_channel: u8) -> EspResult { todo!() }
pub fn comms_select_driver(_kind: CommsType) -> EspResult { todo!() }
pub fn comms_get_active_type() -> CommsType { todo!() }
pub fn comms_is_same_mac(a: &Mac, b: &Mac) -> bool { a == b }
pub const VESC_COMM_CUSTOM_APP_DATA: u8 = 36;
pub const PUBMOTE_MAGIC: u8 = 169;
/// Transport headers + payload. Returns the length, or 0 if `out` is too small.
pub fn comms_write_headers(_out: &mut [u8], _data: &[u8], _kind: CommsType) -> usize { todo!() }
/// The payload after the transport headers, or `None` if they are missing.
pub fn comms_strip_headers(_data: &[u8], _kind: CommsType) -> Option<&[u8]> { todo!() }
