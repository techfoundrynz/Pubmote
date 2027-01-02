//! The bytes that the remote sends, and what it reads from packets of the board.
use pm_core::{input_types::RemoteData, protocol::*};

const SECRET: u32 = 0x8123_4567;

#[test]
fn encoding() {
    let input = RemoteData { js_y: -1.0, js_x: 0.5, bt_c: true, bt_z: false, is_rev: true };
    let golden = [150, 0x67, 0x45, 0x23, 0x81, 0, 0, 0x80, 0xbf, 0, 0, 0, 0x3f, 1, 0, 1, 0];
    assert_eq!(protocol_encode_input(SECRET, &input), golden);
    assert_eq!(protocol_encode_version(SECRET, [1, 2, 3]), [0, 0x67, 0x45, 0x23, 0x81, 1, 2, 3]);
    assert_eq!(protocol_encode_version_request(SECRET), [5, 0x67, 0x45, 0x23, 0x81]);
    assert_eq!(protocol_encode_pair_response(), [11, 0]);
}

fn packet() -> [u8; 34] {
    let mut packet = [0; 34];
    packet[..4].copy_from_slice(&[0x81, 0x23, 0x45, 0x67]);
    packet
}
#[test]
fn board_data() {
    let mut packet = packet();
    assert!(protocol_decode_board(&packet[..32], SECRET).is_none());
    assert!(protocol_is_board_data_v1(&packet[..32], SECRET));
    assert!(!protocol_is_board_data_v1(&packet[..32], 1));
    assert!(!protocol_is_board_data_v1(&packet[..33], SECRET));
    assert!(!protocol_is_board_data_v1(&packet[..31], SECRET));
    assert!(protocol_decode_board(&packet, SECRET).is_none());
    assert!(protocol_decode_board(&packet[..33], 1).is_none());
    let decode = |packet: &[u8]| protocol_decode_board(&packet[..33], SECRET).unwrap();
    // The exact rounding of all duty bytes and all speed values.
    for i in 0..=255u8 {
        packet[19] = i;
        let old_duty = (i as f32 as f64 / 100.0 - 0.5) as f32;
        assert_eq!(decode(&packet).duty_cycle, ((old_duty as f64).abs() * 100.0) as u8);
    }
    // The utilization bytes are signed (negative: braking, regen) and clamped.
    packet[20] = 42;
    packet[21] = -37i8 as u8;
    let out = decode(&packet);
    assert_eq!((out.phase_utilization, out.battery_utilization), (42, -37));
    packet[20] = 0x7f;
    packet[21] = 0x80;
    let out = decode(&packet);
    assert_eq!((out.phase_utilization, out.battery_utilization), (100, -100));
    for speed in i16::MIN..=i16::MAX {
        packet[15..17].copy_from_slice(&speed.to_be_bytes());
        let old_speed = (speed as f64 / 10.0) as f32;
        assert_eq!(decode(&packet).speed, ((old_speed as f64).abs() * 3.6) as f32);
    }
}
#[test]
fn receiver_version() {
    let version = [0, 0, 0, 0, 0x34, 0x12, 4];
    let decode = |len: usize| protocol_decode_receiver_version(&version[..len]);
    assert_eq!(decode(4), None);
    assert_eq!(decode(5), Some(ReceiverVersion { api_version: 0x34, vehicle_type: None }));
    assert_eq!(decode(6), Some(ReceiverVersion { api_version: 0x1234, vehicle_type: None }));
    assert_eq!(decode(7), Some(ReceiverVersion { api_version: 0x1234, vehicle_type: Some(4) }));
}
#[test]
fn pairing() {
    let sender = [1, 2, 3, 4, 5, 6];
    let mut pair = [1, 2, 3, 4, 5, 6, 11];
    assert_eq!(protocol_decode_pair_init(&pair, &sender, false, 6), Some(11));
    pair[6] = 0;
    assert_eq!(protocol_decode_pair_init(&pair, &sender, false, 6), Some(6));
    pair[0] = 9;
    assert_eq!(protocol_decode_pair_init(&pair, &sender, false, 6), None);
    assert_eq!(protocol_decode_pair_init(&pair, &sender, true, 6), Some(0x86));
    assert_eq!(protocol_decode_pair_secret(&packet()[..3]), None);
    assert_eq!(protocol_decode_pair_secret(&packet()[..4]), Some(SECRET));
    assert_eq!(protocol_decode_pair_complete(&[1]), Some(true));
    assert_eq!(protocol_decode_pair_complete(&[2]), Some(false));
    assert_eq!(protocol_decode_pair_complete(&[2, 2]), None);
}
#[test]
fn board_lights() {
    let change = LightsChange { mask: 5, values: 1, riding: 80, idle: 30, status: 20 };
    assert_eq!(protocol_encode_lights(SECRET, 9, &change), [151, 0x67, 0x45, 0x23, 0x81, 9, 5, 1, 80, 30, 20]);
    let answer = [0x81, 0x23, 0x45, 0x67, 9, 13, 80, 30, 20, 90, 77];
    let state = Some((9, BoardLights { flags: 13, riding: 80, idle: 30, status: 20, max: 90 }));
    assert_eq!(protocol_decode_lights(&answer[..10], SECRET), state);
    assert_eq!(protocol_decode_lights(&answer, SECRET), state); // of a newer board
    assert_eq!(protocol_decode_lights(&answer[..9], SECRET), None);
    assert_eq!(protocol_decode_lights(&answer, 1), None);
}
#[test]
fn board_lock() {
    use lock::Change::*;
    for (change, action) in [(None, 0), (Some(Lock), 1), (Some(Unlock), 2), (Some(StopAlarm), 3)] {
        assert_eq!(protocol_encode_lock(SECRET, 9, change), [153, 0x67, 0x45, 0x23, 0x81, 9, action]);
    }
    let answer = [0x81, 0x23, 0x45, 0x67, 9, 3, 77];
    assert_eq!(protocol_decode_lock(&answer[..6], SECRET), Some((9, 3)));
    assert_eq!(protocol_decode_lock(&answer, SECRET), Some((9, 3))); // of a newer board
    assert_eq!(protocol_decode_lock(&answer[..5], SECRET), None);
    assert_eq!(protocol_decode_lock(&answer, 1), None);
}
#[test]
fn bms_summary() {
    assert_eq!(protocol_encode_bms_request(SECRET, 24), [152, 0x67, 0x45, 0x23, 0x81, 24]);
    let answer = [0x81, 0x23, 0x45, 0x67, 50, 69, 64, 0x52, 0x08, 0xFF, 0xE0, 0x0F, 0x28, 0x0F, 0x3C, 31, 0x80];
    let summary = BoardBms {
        cells: 50,
        flags: 69,
        charge: 64,
        voltage: 21_000,
        current: -32,
        lowest: 3880,
        highest: 3900,
        cell_temperature: 31,
        temperature: BMS_UNKNOWN,
    };
    assert_eq!(protocol_decode_bms(&answer, SECRET), Some(summary));
    assert_eq!(protocol_decode_bms(&answer, 1), None);
    for len in 0..17 {
        assert_eq!(protocol_decode_bms(&answer[..len], SECRET), None);
    }
    assert_eq!(protocol_decode_bms(&[&answer[..], &[0]].concat(), SECRET), None);
    let mut too_many = answer;
    too_many[4] = 51;
    assert_eq!(protocol_decode_bms(&too_many, SECRET), None);
}
#[test]
fn bms_cells() {
    let answer = |from: u8, bytes: usize| [&[0x81, 0x23, 0x45, 0x67, from][..], &vec![0x8F; bytes]].concat();
    for (from, cells) in [(0, 0), (0, 1), (0, 24), (24, 24), (26, 24), (48, 2), (50, 0)] {
        let packet = answer(from, 2 * cells);
        let part = vec![[0x8F; 2]; cells];
        assert_eq!(protocol_decode_bms_cells(&packet, SECRET), Some((from as usize, &part[..])));
        assert_eq!(protocol_decode_bms_cells(&packet, 1), None);
    }
    for (from, bytes) in [(0, 1), (0, 47), (0, 50), (27, 48), (48, 6), (50, 2), (255, 0)] {
        assert_eq!(protocol_decode_bms_cells(&answer(from, bytes), SECRET), None, "{from} {bytes}");
    }
    assert_eq!(protocol_decode_bms_cells(&answer(0, 0)[..4], SECRET), None);
}
