//! Runs the transmitter, receiver and connection tasks with the events of `timeline.txt`, and compares every radio
//! call and log line, with its time. The file was recorded from the C++ firmware 0.12.1, which repeated unchanged
//! input over ESP-NOW every 500 ms. `stick_to_board_test.rs` checks the 100 ms of today, and `pairing_test.rs` the
//! refusal of telemetry that is one byte too short.
use pm_board as board;
use pm_control::{
    comms::{self, *},
    connection::{self, *},
    input_router::*,
    pairing::pairing_set_screen_open,
    receiver::{self, *},
    remoteinputs::fake::set_remote_data,
    stats::{self, stats_publish_board, stats_snapshot},
    transmitter::{self, *},
};
use pm_core::{input_types::RemoteData, protocol::command::REM_SET_CORE_DATA, telemetry_types::BoardTelemetry};
use pm_hal::{EspErr, EspResult, fake, sync::Critical, time::now_ms};
use pm_settings::{state::*, types::*};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::SeqCst};

const GOLDEN: &str = include_str!("../../../tests/golden/radio/timeline.txt");

fn hex(text: &str) -> Vec<u8> {
    let text = text.trim_start_matches('.');
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}
fn show(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn mac(text: &str) -> Mac {
    hex(text).try_into().unwrap()
}

// ---- The BLE driver, which only records.
type Line = (i64, String);
static LINES: std::sync::Mutex<Vec<Line>> = std::sync::Mutex::new(Vec::new());
static SEND_RESULT: AtomicI32 = AtomicI32::new(0);
static SLOW_SEND_MS: AtomicU32 = AtomicU32::new(0);
static RECV: Critical<Option<RecvCb>> = Critical::new(None);
static SENT: Critical<Option<SendCb>> = Critical::new(None);

fn record(line: String) {
    LINES.lock().unwrap().push((now_ms(), line));
}
fn slow(_: &[u8]) {
    fake::time::advance_ms(SLOW_SEND_MS.load(SeqCst) as u64);
}
struct Recorder;
impl CommsDriver for Recorder {
    fn is_initialized(&self) -> bool {
        true
    }
    fn register_recv_cb(&self, cb: Option<RecvCb>) -> EspResult {
        RECV.set(cb);
        Ok(())
    }
    fn register_send_cb(&self, cb: Option<SendCb>) -> EspResult {
        SENT.set(cb);
        Ok(())
    }
    fn register_discovery_cb(&self, _: Option<DiscoveryCb>) -> EspResult {
        Ok(())
    }
    fn send(&self, peer: &Mac, data: &[u8]) -> EspResult {
        let mut out = [0; 300];
        let len = comms_write_headers(&mut out, data, CommsType::Ble);
        let code = SEND_RESULT.load(SeqCst);
        record(format!("s {} {} {code:x}", show(peer), show(&out[..len])));
        slow(data);
        if code == 0 { Ok(()) } else { Err(EspErr(code)) }
    }
    fn connect_peer(&self, peer: &Mac, channel: u8) -> EspResult {
        record(format!("a {} {channel}", show(peer)));
        Ok(())
    }
    fn disconnect_peer(&self, peer: &Mac) -> EspResult {
        record(format!("d {}", show(peer)));
        Ok(())
    }
    fn peer_exists(&self, _: &Mac) -> bool {
        true
    }
    fn get_peer_channel(&self, _: &Mac) -> u8 {
        0
    }
    fn set_channel(&self, _: u8) -> EspResult {
        Ok(())
    }
}

// ---- Events
struct World {
    ble: bool,
    input: RemoteData,
    forwards: bool,
    board: Mac,
}
impl World {
    fn publish_input(&self) {
        set_remote_data(self.input);
        if !self.forwards {
            input_router_restore_defaults(); // as every change of the page
        } else if !input_router_forwards_to_board() {
            input_router_claim_board_forwarding();
            input_router_poll_stick(0.0, 0.0); // the router waits for a released stick
        }
    }
    fn apply(&mut self, a: &[&str]) {
        let flag = |i: usize| a[i] == "1";
        match a[0] {
            "R" => {
                let (from, channel, rssi) = (mac(a[1]), a[2].parse().unwrap(), a[3].parse().unwrap());
                let mut data = hex(a[4]);
                // One byte too short means an old board today. The recorded firmware ignored every wrong length.
                let command = if self.ble { 2 } else { 1 };
                if data.len() == command + 1 + 32 && data[command] == REM_SET_CORE_DATA {
                    data.pop();
                }
                if !self.ble {
                    fake::espnow::receive(&from, &data, channel, rssi);
                } else if let Some(cb) = RECV.get() {
                    cb(&from, &data, channel, rssi);
                }
            }
            "I" => {
                let float = |i: usize| f32::from_bits(u32::from_str_radix(a[i], 16).unwrap());
                self.input =
                    RemoteData { js_y: float(1), js_x: float(2), bt_c: flag(3), bt_z: flag(4), is_rev: flag(5) };
                self.publish_input();
            }
            "W" => {
                self.forwards = flag(1);
                self.publish_input();
            }
            "C" => {
                connection_set_auto_reconnect(true);
                connection_connect_to_default_peer();
            }
            "D" => {
                connection_set_auto_reconnect(false);
                connection_update_state(ConnectionState::Disconnected);
                let _ = comms_disconnect_peer(&settings_get_pairing().remote_addr);
            }
            "P" => {
                pairing_set_screen_open(flag(1));
                if flag(1) {
                    let _ = comms_disconnect_peer(&settings_get_pairing().remote_addr);
                    connection_update_state(ConnectionState::Disconnected);
                    connection_update_pairing_state(PairingState::Unpaired);
                } else {
                    connection_refresh_pairing_state();
                }
            }
            "E" => {
                let code = i32::from_str_radix(a[1], 16).unwrap();
                SEND_RESULT.store(code, SeqCst);
                fake::espnow::with(|s| {
                    s.fail.retain(|f| f.0 != "send");
                    if code != 0 {
                        s.fail.push(("send", EspErr(code)));
                    }
                });
            }
            "K" => {
                if !self.ble {
                    fake::espnow::send_done(&self.board, flag(1));
                    // The recorded firmware did not send a lost frame again.
                    fake::espnow::send_done(&self.board, true);
                } else if let Some(cb) = SENT.get() {
                    cb(&self.board, flag(1));
                }
            }
            "T" => SLOW_SEND_MS.store(a[1].parse().unwrap(), SeqCst),
            "G" => connection_update_state(ConnectionState::from_raw(a[1].parse().unwrap()).unwrap()),
            "B" => stats_publish_board(&BoardTelemetry::default(), now_ms()),
            other => panic!("unknown event {other}"),
        }
    }
}

// ---- Output in the format of the golden file
fn radio_lines(ble: bool) -> Vec<String> {
    use fake::espnow::Event;
    let code = |r: EspResult| r.map_or_else(|e| e.0, |()| 0);
    let calls: Vec<Line> = if ble {
        LINES.lock().unwrap().clone()
    } else {
        let line = |event: &Event| match event {
            Event::Send { to, data, result } => format!("s {} {} {:x}", show(to), show(data), code(*result)),
            Event::AddPeer { peer, channel } => format!("a {} {channel}", show(peer)),
            Event::DelPeer { peer } => format!("d {}", show(peer)),
            Event::SetChannel { channel, result } => format!("c {channel} {}", result.is_ok() as u8),
        };
        fake::espnow::with(|s| s.events.iter().map(|(at, event)| (*at, line(event))).collect())
    };
    let version = [board::VERSION_MAJOR, board::VERSION_MINOR, board::VERSION_PATCH].map(|v| v as u8);
    let mut out = Vec::new();
    let mut last: Option<Line> = None;
    let mut repeats = 0;
    for (at, line) in calls {
        // The recording has version 1.2.3.
        let is_version = |m: &str| line.contains(&format!(" {m}00"));
        let line = if is_version("a9") || is_version("24a9") {
            assert!(line.contains(&format!("{} ", show(&version))), "{line}");
            line.replace(&format!("{} ", show(&version)), "010203 ")
        } else {
            line
        };
        if line.starts_with('s') && last.as_ref().is_some_and(|l| l.1 == line && at == l.0 + 20) {
            repeats += 1;
        } else {
            if repeats > 0 {
                out.push(format!("x {repeats}"));
            }
            repeats = 0;
            out.push(format!("r {at} {line}"));
        }
        last = line.starts_with('s').then_some((at, line));
    }
    if repeats > 0 {
        out.push(format!("x {repeats}"));
    }
    out
}
const TAGS: [&str; 5] = ["CONNECTION", "RECEIVER", "TRANSMITTER", "PAIRING", "ESPNOW-DRV"];
fn log_lines() -> Vec<String> {
    let wanted = |tag: &str, text: &str| {
        TAGS.iter().any(|t| tag == format!("PUBMOTE-{t}"))
            || (tag == "PUBMOTE-SETTINGS" && text == "Saving pairing data...")
    };
    let split = |line: String| {
        let (level, rest) = line.trim_end_matches('\n').split_once(" (").unwrap();
        let (at, rest) = rest.split_once(") ").unwrap();
        let (tag, text) = rest.split_once(": ").unwrap();
        // The recording has the old name.
        wanted(tag, text).then(|| format!("l {at} {level} {}: {text}", tag.replace("PUBMOTE", "PUBREMOTE")))
    };
    fake::log::lines().into_iter().filter_map(split).collect()
}
fn final_line() -> String {
    let s = stats_snapshot();
    let p = settings_get_pairing();
    format!(
        "f {} {} {} {} {:08x} {} {} {} {} {} {} {:08x} {} {}",
        connection_get_state() as i32,
        connection_get_pairing_state() as i32,
        connection_get_auto_reconnect() as i32,
        s.last_updated,
        s.speed.to_bits(),
        s.duty_cycle,
        s.battery_percentage,
        s.signal_strength,
        s.vehicle_type,
        show(&p.remote_addr),
        p.channel,
        p.secret_code,
        p.device_count,
        p.default_index
    )
}
#[track_caller]
fn compare(what: &str, number: u32, ours: &[String], golden: &[&str]) {
    for (i, (ours, golden)) in ours.iter().zip(golden).enumerate() {
        assert_eq!(ours, golden, "scenario {number}, {what} line {i}");
    }
    assert_eq!(ours.len(), golden.len(), "scenario {number}, number of {what} lines");
}

fn reset() {
    connection::fake::reset();
    receiver::fake::reset();
    transmitter::fake::reset();
    transmitter::fake::set_espnow_keepalive(500);
    comms::fake::reset();
    stats::reset();
    LINES.lock().unwrap().clear();
    SEND_RESULT.store(0, SeqCst);
    SLOW_SEND_MS.store(0, SeqCst);
}
fn initial_settings(a: &[&str]) -> PairingSettings {
    let vehicle: i32 = a[8].parse().unwrap();
    let (remote_addr, channel) = (mac(a[5]), a[6].parse().unwrap());
    let secret_code = u32::from_str_radix(a[7], 16).unwrap();
    let mut devices = [PairedDevice::default(); MAX_PAIRED_DEVICES];
    if vehicle >= 0 {
        devices[0] = PairedDevice { mac: remote_addr, channel, secret_code, vehicle_type: vehicle as u8 };
    }
    PairingSettings {
        secret_code,
        remote_addr,
        channel,
        devices,
        device_count: (vehicle >= 0) as u8,
        default_index: if vehicle >= 0 { 0 } else { -1 },
    }
}
/// The board is the paired device. Without one it is the sender of most packets.
fn board_mac(scenario: &[&str], events: &[&str]) -> Mac {
    if scenario[8] != "-1" || scenario[5] != "ffffffffffff" {
        return mac(scenario[5]);
    }
    let mut senders = std::collections::BTreeMap::new();
    for event in events {
        if let ["e", _, "R", from, ..] = event.split(' ').collect::<Vec<_>>()[..] {
            *senders.entry(from).or_insert(0) += 1;
        }
    }
    senders.into_iter().max_by_key(|s| s.1).map_or([0xff; 6], |s| mac(s.0))
}
/// Plays one scenario and compares it.
fn play(lines: &[&str]) {
    let a: Vec<&str> = lines[0][2..].split(' ').collect();
    let number: u32 = a[0].parse().unwrap();
    let ble = a[1] == "ble";
    let only_transmitter = a[2] == "4";
    let end = a[3].parse::<i64>().unwrap() * 1000;
    let refused: u32 = a[4].parse().unwrap();
    let of = |kind: &str| -> Vec<&str> { lines.iter().filter(|l| l.starts_with(kind)).copied().collect() };

    reset();
    let mut settings = settings_snapshot();
    settings.pairing = initial_settings(&a);
    settings_state_init(&settings);
    pairing_set_screen_open(false);
    World { ble, input: RemoteData::default(), forwards: true, board: [0; 6] }.publish_input();
    for channel in (0..15).filter(|c| refused >> c & 1 != 0) {
        fake::wifi_core::with(|s| {
            s.fail.push((fake::wifi_core::Call::SetChannel(channel), EspErr::INVALID_ARG));
        });
    }
    fake::exec::spawn(receiver_task());
    fake::exec::spawn(transmitter_task());
    fake::exec::spawn(connection_task());
    if ble {
        comms::fake::set_driver(Some(&Recorder));
        fake::exec::block_on(comms_select_driver(CommsType::Ble)).unwrap();
    } else {
        fake::espnow::with(|s| s.on_send = Some(slow));
        fake::exec::block_on(comms_init()).unwrap();
    }

    // The tasks start in the same ticks as in the recording.
    if !only_transmitter {
        receiver_start().unwrap();
    }
    fake::exec::run_for_ms(1);
    transmitter_start().unwrap();
    fake::exec::run_for_ms(1);
    if only_transmitter {
        connection_refresh_pairing_state();
        connection_connect_to_default_peer();
    } else {
        connection_init();
    }
    let mut world = World { ble, input: RemoteData::default(), forwards: true, board: board_mac(&a, &of("e ")) };
    for event in of("e ") {
        let a: Vec<&str> = event[2..].split(' ').collect();
        let at: i64 = a[0].parse().unwrap();
        fake::exec::run_for_ms((at - now_ms()) as u64);
        assert_eq!(now_ms(), at, "scenario {number}: {event}");
        world.apply(&a[1..]);
    }
    // The recording stops before the tick `end`.
    let left = end * 1000 - 1 - pm_hal::time::now_us();
    fake::exec::run_for_us(left.max(0) as u64);

    // The log shows the change of the vehicle address in failed sends only.
    compare(
        "radio",
        number,
        &radio_lines(ble),
        &lines.iter().filter(|l| l.starts_with(['r', 'x'])).copied().collect::<Vec<_>>(),
    );
    let log: Vec<&str> = of("l ").into_iter().filter(|l| l.split(' ').nth(2) != Some("ui")).collect();
    compare("log", number, &log_lines(), &log);
    // The rest of the golden line is not compared: it counts the passes of the recorded loops.
    let golden = of("f ")[0];
    let ours = final_line();
    assert!(golden.starts_with(&format!("{ours} ")), "scenario {number}\n  ours: {ours}\ngolden: {golden}");
}

#[test]
fn tasks_match_the_recording() {
    let lines: Vec<&str> = GOLDEN.lines().collect();
    let starts: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].starts_with("S ")).collect();
    assert_eq!(starts.len(), 26);
    for (i, start) in starts.iter().enumerate() {
        let _g = fake::start();
        play(&lines[*start..starts.get(i + 1).copied().unwrap_or(lines.len())]);
    }
}
