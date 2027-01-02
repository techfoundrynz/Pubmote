use crate::{input_types::RemoteData, telemetry_types::BoardTelemetry};
pub type Mac = [u8; 6];
pub mod command {
    pub const REM_VERSION: u8 = 0;
    pub const REM_RECEIVER_VERSION: u8 = 5;
    pub const REM_PAIR_INIT: u8 = 10;
    pub const REM_PAIR_BOND: u8 = 11;
    pub const REM_PAIR_COMPLETE: u8 = 12;
    pub const REM_SET_CORE_DATA: u8 = 100;
    pub const REM_LIGHTS: u8 = 101;
    pub const REM_BMS_SUMMARY: u8 = 102;
    pub const REM_BMS_CELLS: u8 = 103;
    pub const REM_LOCK: u8 = 104;
    pub const REM_SET_INPUT_STATE: u8 = 150;
    pub const REM_SET_LIGHTS: u8 = 151;
    pub const REM_GET_BMS: u8 = 152;
    pub const REM_SET_LOCK: u8 = 153;
}
pub const PROTOCOL_BOARD_DATA_BYTES: usize = 33;
/// Of receiver API version 1.
const PROTOCOL_BOARD_DATA_V1_BYTES: usize = 32;
pub const PROTOCOL_INPUT_PACKET_BYTES: usize = 17;
pub const PROTOCOL_VERSION_PACKET_BYTES: usize = 8;
pub const PROTOCOL_VERSION_REQUEST_BYTES: usize = 5;
pub const PROTOCOL_PAIR_RESPONSE_BYTES: usize = 2;
pub const PROTOCOL_LIGHTS_PACKET_BYTES: usize = 11;
pub mod lights {
    pub const ON: u8 = 1;
    pub const HIGH_BEAM: u8 = 2;
    /// Only in [`super::LightsChange::mask`].
    pub const RIDING: u8 = 4;
    pub const IDLE: u8 = 8;
    pub const STATUS: u8 = 16;
    /// Only in [`super::BoardLights::flags`].
    pub const SET_UP: u8 = 4;
    pub const HAS_HIGH_BEAM: u8 = 8;
    /// The brightness of Refloat counts, not that of the board's own settings.
    pub const REFLOAT_BRIGHTNESS: u8 = 16;
    pub const HAS_STATUS_BAR: u8 = 32;
}
/// The lights of the board. Brightness is in percent.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct BoardLights {
    pub flags: u8,
    pub riding: u8,
    pub idle: u8,
    pub status: u8,
    /// The board never goes above this, whatever the others say. 0: the brightness is not known.
    pub max: u8,
}
/// The wanted state of everything in `mask`. An empty mask only asks for the state.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct LightsChange {
    pub mask: u8,
    pub values: u8,
    pub riding: u8,
    pub idle: u8,
    pub status: u8,
}
pub const PROTOCOL_LOCK_PACKET_BYTES: usize = 7;
/// What the board says about its lock.
pub mod lock {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Change {
        Lock = 1,
        Unlock = 2,
        /// The board stays locked.
        StopAlarm = 3,
    }
    pub const LOCKED: u8 = 1;
    /// Locked, and it was moved a little.
    pub const MOVED: u8 = 2;
    pub const ALARM: u8 = 3;
    /// By other means, so nothing watches the board.
    pub const DISABLED: u8 = 4;
    pub const RIDING: u8 = 6;
    /// Locked, and there was an alarm since then.
    pub const AFTER_ALARM: u8 = 7;
    /// Nothing that can be locked.
    pub const NO_VEHICLE: u8 = 255;
}
pub const PROTOCOL_BMS_REQUEST_BYTES: usize = 6;
pub const BMS_MAX_CELLS: usize = 50;
pub const BMS_CELLS_PER_PACKET: usize = 24;
/// Asks for the summary, in place of the first cell.
pub const BMS_SUMMARY: u8 = 255;
/// Of a temperature.
pub const BMS_UNKNOWN: i8 = -128;
/// Of [`BoardBms::flags`]. 2 is "charging".
pub mod bms {
    pub const FRESH: u8 = 1;
    pub const BALANCING: u8 = 4;
    pub const TEMPERATURE_FAULT: u8 = 8;
    pub const EMPTY: u8 = 16;
    pub const OVERCHARGED: u8 = 32;
    pub const CURRENT_KNOWN: u8 = 64;
}
/// The summary of the BMS of the board.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct BoardBms {
    /// 0: no BMS.
    pub cells: u8,
    pub flags: u8,
    /// State of charge in percent.
    pub charge: u8,
    /// 0.01 V.
    pub voltage: i16,
    /// 0.1 A, negative while charging.
    pub current: i16,
    /// mV.
    pub lowest: i16,
    pub highest: i16,
    /// Degrees Celsius of the hottest cell and of the BMS itself.
    pub cell_temperature: i8,
    pub temperature: i8,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReceiverVersion {
    pub api_version: u16,
    pub vehicle_type: Option<u8>,
}

fn read_be32(data: &[u8]) -> u32 {
    u32::from_be_bytes([data[0], data[1], data[2], data[3]])
}
fn read_be16(data: &[u8]) -> i16 {
    i16::from_be_bytes([data[0], data[1]])
}
fn clamp_pct(value: u8) -> i8 {
    (value as i8).clamp(-100, 100)
}
/// `None` for a wrong length or secret. The mix of f64 and f32 is on purpose: it decides the last bit of the
/// results, which the golden test compares.
pub fn protocol_decode_board(data: &[u8], expected_secret: u32) -> Option<BoardTelemetry> {
    if data.len() != PROTOCOL_BOARD_DATA_BYTES || read_be32(data) != expected_secret {
        return None;
    }
    let speed = (read_be16(&data[15..]) as f64 / 10.0) as f32;
    let duty = (data[19] as f64 / 100.0 - 0.5) as f32;
    Some(BoardTelemetry {
        speed: (libm::fabs(speed as f64) * 3.6) as f32,
        battery_voltage: (read_be16(&data[11..]) as f64 / 10.0) as f32,
        battery_percentage: data[32] / 2,
        duty_cycle: (libm::fabs(duty as f64) * 100.0) as u8,
        phase_utilization: clamp_pct(data[20]),
        battery_utilization: clamp_pct(data[21]),
        motor_temp: data[27] as f32 / 2.0,
        controller_temp: data[26] as f32 / 2.0,
        state: data[9] as i32,
        switch_state: data[10] as i32,
        trip_distance: f32::from_le_bytes([data[22], data[23], data[24], data[25]]),
    })
}
/// Telemetry of a paired board that only knows API version 1.
pub fn protocol_is_board_data_v1(data: &[u8], expected_secret: u32) -> bool {
    data.len() == PROTOCOL_BOARD_DATA_V1_BYTES && read_be32(data) == expected_secret
}
pub fn protocol_decode_receiver_version(data: &[u8]) -> Option<ReceiverVersion> {
    if data.len() < 5 {
        return None;
    }
    let high = data.get(5).copied().unwrap_or(0);
    Some(ReceiverVersion { api_version: u16::from_le_bytes([data[4], high]), vehicle_type: data.get(6).copied() })
}
/// The channel to pair on. BLE: the address type with bit 7 set.
pub fn protocol_decode_pair_init(data: &[u8], sender: &Mac, ble: bool, heard_channel: u8) -> Option<u8> {
    if data.len() != 7 || (!ble && data[..6] != sender[..]) {
        return None;
    }
    Some(match data[6] {
        _ if ble => heard_channel | 0x80,
        channel @ 1..=14 => channel,
        _ => heard_channel,
    })
}
pub fn protocol_decode_pair_secret(data: &[u8]) -> Option<u32> {
    (data.len() == 4).then(|| read_be32(data))
}
pub fn protocol_decode_pair_complete(data: &[u8]) -> Option<bool> {
    (data.len() == 1).then(|| data[0] == 1)
}
fn command<const N: usize>(id: u8, secret: u32) -> [u8; N] {
    let mut out = [0; N];
    out[0] = id;
    out[1..5].copy_from_slice(&secret.to_le_bytes());
    out
}
pub fn protocol_encode_input(secret: u32, input: &RemoteData) -> [u8; PROTOCOL_INPUT_PACKET_BYTES] {
    let mut out = command(command::REM_SET_INPUT_STATE, secret);
    out[5..9].copy_from_slice(&input.js_y.to_le_bytes());
    out[9..13].copy_from_slice(&input.js_x.to_le_bytes());
    out[13] = input.bt_c as u8;
    out[14] = input.bt_z as u8;
    out[15] = input.is_rev as u8;
    out
}
pub fn protocol_encode_version(secret: u32, version: [u8; 3]) -> [u8; PROTOCOL_VERSION_PACKET_BYTES] {
    let mut out = command(command::REM_VERSION, secret);
    out[5..].copy_from_slice(&version);
    out
}
pub fn protocol_encode_version_request(secret: u32) -> [u8; PROTOCOL_VERSION_REQUEST_BYTES] {
    command(command::REM_RECEIVER_VERSION, secret)
}
pub fn protocol_encode_lights(secret: u32, sequence: u8, change: &LightsChange) -> [u8; PROTOCOL_LIGHTS_PACKET_BYTES] {
    let mut out = command(command::REM_SET_LIGHTS, secret);
    out[5..].copy_from_slice(&[sequence, change.mask, change.values, change.riding, change.idle, change.status]);
    out
}
/// The sequence number of the request and the state after it. Newer boards may send more bytes.
pub fn protocol_decode_lights(data: &[u8], expected_secret: u32) -> Option<(u8, BoardLights)> {
    let &[_, _, _, _, sequence, flags, riding, idle, status, max, ..] = data else { return None };
    (read_be32(data) == expected_secret).then_some((sequence, BoardLights { flags, riding, idle, status, max }))
}
/// `None` only asks for the state.
pub fn protocol_encode_lock(
    secret: u32,
    sequence: u8,
    change: Option<lock::Change>,
) -> [u8; PROTOCOL_LOCK_PACKET_BYTES] {
    let mut out = command(command::REM_SET_LOCK, secret);
    out[5..].copy_from_slice(&[sequence, change.map_or(0, |change| change as u8)]);
    out
}
/// The sequence number of the request and the state after it. Newer boards may send more bytes.
pub fn protocol_decode_lock(data: &[u8], expected_secret: u32) -> Option<(u8, u8)> {
    let &[_, _, _, _, sequence, state, ..] = data else { return None };
    (read_be32(data) == expected_secret).then_some((sequence, state))
}
/// `from` is the first wanted cell, or [`BMS_SUMMARY`].
pub fn protocol_encode_bms_request(secret: u32, from: u8) -> [u8; PROTOCOL_BMS_REQUEST_BYTES] {
    let mut out = command(command::REM_GET_BMS, secret);
    out[5] = from;
    out
}
pub fn protocol_decode_bms(data: &[u8], expected_secret: u32) -> Option<BoardBms> {
    let &[_, _, _, _, cells, flags, charge, v1, v0, a1, a0, l1, l0, h1, h0, hottest, temperature] = data else {
        return None;
    };
    (read_be32(data) == expected_secret && cells as usize <= BMS_MAX_CELLS).then_some(BoardBms {
        cells,
        flags,
        charge,
        voltage: i16::from_be_bytes([v1, v0]),
        current: i16::from_be_bytes([a1, a0]),
        lowest: i16::from_be_bytes([l1, l0]),
        highest: i16::from_be_bytes([h1, h0]),
        cell_temperature: hottest as i8,
        temperature: temperature as i8,
    })
}
/// The index of the first cell, and the cells.
pub fn protocol_decode_bms_cells(data: &[u8], expected_secret: u32) -> Option<(usize, &[[u8; 2]])> {
    let &[_, _, _, _, from, ref cells @ ..] = data else { return None };
    let (cells, []) = cells.as_chunks() else { return None };
    let from = from as usize;
    let fits = cells.len() <= BMS_CELLS_PER_PACKET && from + cells.len() <= BMS_MAX_CELLS;
    (read_be32(data) == expected_secret && fits).then_some((from, cells))
}
pub fn protocol_encode_pair_response() -> [u8; PROTOCOL_PAIR_RESPONSE_BYTES] {
    [command::REM_PAIR_BOND, 0]
}
