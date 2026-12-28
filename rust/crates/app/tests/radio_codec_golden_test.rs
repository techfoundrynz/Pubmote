//! Compares the packet code with the output of the C code. The vectors come from
//! `tests/tools/radio_golden.py`.
use pm_app::modules::{comms::*, input_types::RemoteData, protocol::*, vesc_utils::*};

const GOLDEN: &str = include_str!("../../../tests/golden/radio/codec.txt");

fn hex(text: &str) -> Vec<u8> {
    let text = text.trim_start_matches('.');
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}
fn show(data: &[u8]) -> String {
    if data.is_empty() { ".".into() } else { data.iter().map(|b| format!("{b:02x}")).collect() }
}
fn word(text: &str) -> u32 {
    u32::from_str_radix(text, 16).unwrap()
}
fn kind(text: &str) -> CommsType {
    CommsType::from_raw(text.parse().unwrap()).unwrap()
}

/// The answer in the format of the C program.
fn answer(op: &str, a: &[&str]) -> String {
    let none = || "-".to_string();
    match op {
        "board" => protocol_decode_board(&hex(a[1]), word(a[0])).map_or_else(none, |t| {
            format!(
                "{:08x} {} {} {} {:08x} {} {:08x} {:08x} {:08x} {} {}",
                t.speed.to_bits(),
                t.duty_cycle,
                t.phase_utilization,
                t.battery_utilization,
                t.battery_voltage.to_bits(),
                t.battery_percentage,
                t.trip_distance.to_bits(),
                t.motor_temp.to_bits(),
                t.controller_temp.to_bits(),
                t.state,
                t.switch_state
            )
        }),
        "rver" => protocol_decode_receiver_version(&hex(a[0])).map_or_else(none, |v| {
            format!("{} {}", v.api_version, v.vehicle_type.map_or_else(none, |t| t.to_string()))
        }),
        // The result comes after the other arguments here.
        "pair" => {
            let sender = hex(a[2]).try_into().unwrap();
            let channel = protocol_decode_pair_init(&hex(a[0]), &sender, a[3] == "1", a[4].parse().unwrap());
            format!("{} {} {} {}", a[2], a[3], a[4], channel.map_or_else(none, |c| c.to_string()))
        }
        "secret" => protocol_decode_pair_secret(&hex(a[0])).map_or_else(none, |s| format!("{s:08x}")),
        "done" => protocol_decode_pair_complete(&hex(a[0])).map_or_else(none, |d| (d as u8).to_string()),
        "input" => {
            let input = RemoteData {
                js_y: f32::from_bits(word(a[1])),
                js_x: f32::from_bits(word(a[2])),
                bt_c: a[3] == "1",
                bt_z: a[4] == "1",
                is_rev: a[5] == "1",
            };
            show(&protocol_encode_input(word(a[0]), &input))
        }
        "ver" => show(&protocol_encode_version(word(a[0]), [1, 2, 3].map(|i| a[i].parse().unwrap()))),
        "vreq" => show(&protocol_encode_version_request(word(a[0]))),
        "response" => show(&protocol_encode_pair_response()),
        "head" => {
            let mut out = vec![0; a[1].parse().unwrap()];
            let len = comms_write_headers(&mut out, &hex(a[2]), kind(a[0]));
            show(&out[..len])
        }
        "strip" => comms_strip_headers(&hex(a[1]), kind(a[0])).map_or_else(none, show),
        "wrap" => {
            let mut out = vec![0; a[0].parse().unwrap()];
            let len = vesc_wrap_packet(&hex(a[1]), &mut out);
            show(&out[..len])
        }
        "parse" => {
            let mut out = vec![0; a[0].parse().unwrap()];
            let (code, consumed, len) = match vesc_parse_packet(&hex(a[1]), &mut out) {
                VescParse::Packet { payload_len, consumed } => (1, consumed, payload_len),
                VescParse::Incomplete => (0, 0, 0),
                VescParse::Invalid { consumed } => (-1, consumed, 0),
                VescParse::TooSmall { consumed } => (-2, consumed, 0),
            };
            format!("{code} {consumed} {}", show(&out[..len]))
        }
        _ => panic!("unknown operation {op}"),
    }
}

#[test]
fn packets_match_the_c_code() {
    let _g = pm_hal::fake::start();
    let mut counts = std::collections::BTreeMap::new();
    for (number, line) in GOLDEN.lines().enumerate() {
        let (question, expected) = line.split_once(" = ").unwrap();
        let mut words = question.split(' ');
        let op = words.next().unwrap();
        let mut args: Vec<&str> = words.collect();
        if op == "pair" {
            args.push("=");
            args.extend(expected.split(' '));
        }
        assert_eq!(answer(op, &args), expected, "line {}: {line}", number + 1);
        *counts.entry(op).or_insert(0) += 1;
    }
    assert_eq!(counts.len(), 13);
    assert_eq!(counts.values().sum::<i32>(), 6521);
}
