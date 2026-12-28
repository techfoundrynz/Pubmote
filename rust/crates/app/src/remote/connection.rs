use crate::modules::{comms::CommsType, settings_types::Mac};
use pm_hal::EspResult;
c_enum! { pub enum ConnectionState { Disconnected = 0, Connecting = 1, Connected = 2, Reconnecting = 3, } }
c_enum! { pub enum PairingState { Unpaired = 0, Pairing = 1, Pending = 2, Paired = 3, } }
pub fn connection_get_state() -> ConnectionState { todo!() }
pub fn connection_get_pairing_state() -> PairingState { todo!() }
pub fn connection_update_pairing_state(_state: PairingState) { todo!() }
pub fn connection_update_state(_state: ConnectionState) { todo!() }
pub fn connection_init() { todo!() }
pub fn connection_start() -> EspResult { todo!() }
pub fn connection_deinit() -> EspResult { todo!() }
pub fn connection_connect_to_peer(_mac: &Mac, _channel: u8) { todo!() }
pub fn connection_connect_to_default_peer() { todo!() }
/// May wait for tasks and the controller; call it from a worker.
pub fn connection_switch_comms_mode(_kind: CommsType) -> EspResult { todo!() }
pub fn connection_set_auto_reconnect(_enabled: bool) { todo!() }
pub fn connection_get_auto_reconnect() -> bool { todo!() }
pub fn connection_refresh_pairing_state() { todo!() }
