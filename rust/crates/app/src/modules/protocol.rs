use super::{input_types::RemoteData, settings_types::Mac, telemetry_types::BoardTelemetry};
pub mod command {
    pub const REM_VERSION: u8 = 0;
    pub const REM_RECEIVER_VERSION: u8 = 5;
    pub const REM_PAIR_INIT: u8 = 10;
    pub const REM_PAIR_BOND: u8 = 11;
    pub const REM_PAIR_COMPLETE: u8 = 12;
    pub const REM_SET_CORE_DATA: u8 = 100;
    pub const REM_SET_INPUT_STATE: u8 = 150;
}
pub const PROTOCOL_BOARD_DATA_BYTES: usize = 33;
pub const PROTOCOL_INPUT_PACKET_BYTES: usize = 17;
pub const PROTOCOL_VERSION_PACKET_BYTES: usize = 8;
pub const PROTOCOL_VERSION_REQUEST_BYTES: usize = 5;
pub const PROTOCOL_PAIR_RESPONSE_BYTES: usize = 2;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReceiverVersion { pub api_version: u16, pub vehicle_type: Option<u8> }
pub fn protocol_decode_board(_data: &[u8], _expected_secret: u32) -> Option<BoardTelemetry> { todo!() }
pub fn protocol_decode_receiver_version(_data: &[u8]) -> Option<ReceiverVersion> { todo!() }
pub fn protocol_decode_pair_init(_data: &[u8], _sender: &Mac, _ble: bool, _heard_channel: u8) -> Option<u8> { todo!() }
pub fn protocol_decode_pair_secret(_data: &[u8]) -> Option<u32> { todo!() }
pub fn protocol_decode_pair_complete(_data: &[u8]) -> Option<bool> { todo!() }
pub fn protocol_encode_input(_secret: u32, _input: &RemoteData) -> [u8; PROTOCOL_INPUT_PACKET_BYTES] { todo!() }
pub fn protocol_encode_version(_secret: u32, _version: [u8; 3]) -> [u8; PROTOCOL_VERSION_PACKET_BYTES] { todo!() }
pub fn protocol_encode_version_request(_secret: u32) -> [u8; PROTOCOL_VERSION_REQUEST_BYTES] { todo!() }
pub fn protocol_encode_pair_response() -> [u8; PROTOCOL_PAIR_RESPONSE_BYTES] { todo!() }
