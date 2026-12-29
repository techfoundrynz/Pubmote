//! `comms_ble` over `trouble-host`, with a simulated controller and board.
mod ble_sim;
use ble_sim::*;
use pm_control::comms::*;
use pm_core::vesc_utils::vesc_wrap_packet;
use pm_hal::{
    EspErr,
    fake::{
        self, ble_port,
        exec::{run_for_ms, run_until_idle},
    },
    time::now_ms,
};

const PAYLOAD: [u8; 60] = [0; 60];

/// A framed packet, as the board sends it.
fn framed(payload: &[u8]) -> Vec<u8> {
    let mut packet = [0; 600];
    let len = vesc_wrap_packet(payload, &mut packet);
    packet[..len].to_vec()
}

#[test]
fn sets_a_link_up_in_a_fixed_order() {
    let _guard = setup();
    connect();
    let mut sim = sim();
    let from = sim.commands.iter().position(|c| c.0 == CONNECT).unwrap();
    let commands: Vec<u16> = sim.commands[from..].iter().map(|c| c.0).filter(|c| *c != RSSI).collect();
    assert_eq!(commands, [CONNECT, FEATURES, VERSION, UPDATE, DATA_LENGTH]);
    // Scan 10/10 ms, own address public, 30 to 50 ms, latency 0, 2560 ms.
    let mut wanted = vec![16, 0, 16, 0, 0, 0];
    wanted.extend(BOARD);
    wanted.extend([0, 24, 0, 40, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
    assert_eq!(sim.commands[from].1, wanted);
    // 15 to 30 ms, latency 0, 4 s.
    let update = &sim.commands.iter().find(|c| c.0 == UPDATE).unwrap().1;
    assert_eq!(update[2..], [12, 0, 24, 0, 0, 0, 0x90, 1, 0, 0, 0, 0]);
    let length = &sim.commands.iter().find(|c| c.0 == DATA_LENGTH).unwrap().1;
    assert_eq!(length[2..], [251, 0, 0x90, 0x42]);
    // No request for a larger MTU, and the packet for stock boards comes last.
    assert!(sim.att.iter().all(|a| a[0] != 0x02));
    assert_eq!(sim.att.last().unwrap()[0], 0x52);
    let writes = core::mem::take(&mut sim.writes);
    drop(sim);
    assert_eq!(writes, [framed(&[36, 169, 10, 0, 0, 0, 0])]);
    let order = [
        "Initializing BLE driver...",
        "BLE Host Task Started",
        "BLE Host synced",
        "BLE connecting to peer: 11:22:33:44:55:66",
        "BLE discovery stopped",
        "BLE Connected successfully! handle=64",
        "Conn params updated: interval=30.00ms latency=0 timeout=4000ms (status=0)",
        "Starting service discovery...",
        "Discovered NUS Service: start_handle=11, end_handle=16",
        "Discovered NUS TX (Write) Characteristic: handle=13",
        "Discovered NUS RX (Notify) Characteristic: handle=15",
        "Subscribing to notifications on handle 15",
        "Characteristic discovery complete",
        "Successfully subscribed to notifications",
        "Sending connection-init dummy packet to VESC Express...",
    ];
    let lines = fake::log::lines();
    let found: Vec<_> = order.iter().map(|text| lines.iter().position(|l| l.contains(text)).expect(text)).collect();
    assert!(found.is_sorted(), "{lines:#?}");
}

#[test]
fn sends_a_packet_in_parts_and_reports_it_once() {
    let _guard = setup();
    connect();
    take(&SENT);
    sim().writes.clear();
    comms_send(&BOARD, &PAYLOAD).unwrap();
    assert_eq!(take(&SENT), [true]);
    run_until_idle();
    let writes = core::mem::take(&mut sim().writes);
    assert_eq!(writes.iter().map(Vec::len).collect::<Vec<_>>(), [20, 20, 20, 7]);
    assert_eq!(writes.concat(), framed(&[&[36, 169], &PAYLOAD[..]].concat()));
}
#[test]
fn a_larger_mtu_of_the_peer_is_used() {
    let _guard = setup();
    connect();
    sim().writes.clear();
    notify(&[0x02, 247, 0]);
    run_for_ms(1);
    assert_eq!(logged("MTU size updated to 247"), 1);
    println!("{:?}", sim().att.last());
    comms_send(&BOARD, &PAYLOAD).unwrap();
    run_until_idle();
    assert_eq!(sim().writes.len(), 1);
}
/// All parts of a packet are queued at once, so the link can only change before they are sent.
#[test]
fn parts_for_an_old_link_are_dropped() {
    let _guard = setup();
    connect();
    sim().writes.clear();
    comms_send(&BOARD, &PAYLOAD).unwrap();
    comms_disconnect_peer(&BOARD).unwrap();
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(5000);
    assert!(sim().writes.iter().all(|w| w.len() != 20), "parts of the old packet");
}
#[test]
fn sending_fails_without_a_link_and_reports_it() {
    let _guard = setup();
    start();
    assert_eq!(comms_send(&BOARD, &PAYLOAD), Err(EspErr::INVALID_STATE));
    assert_eq!(take(&SENT), [false]);
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(20);
    take(&SENT);
    assert_eq!(comms_send(&BOARD, &[0; 200]), Err(EspErr::INVALID_SIZE));
    assert_eq!(take(&SENT), [false]);
}
#[test]
fn full_buffers_fail_at_once_and_drain_later() {
    let _guard = setup();
    sim().buffers = 4;
    connect();
    sim().completes = false;
    sim().writes.clear();
    take(&SENT);
    let results: Vec<_> = (0..20)
        .map(|_| {
            let result = comms_send(&BOARD, &[1]);
            run_for_ms(1);
            result
        })
        .collect();
    let sent = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(sent, 4 + 6, "the buffers of the controller, and our own");
    assert_eq!(results[sent..], vec![Err(EspErr::FAIL); 20 - sent]);
    assert!(logged("chunk failed; rc=6") > 0);
    // Nothing else stops: the state machine still answers, and the writes go out later.
    sim().completes = true;
    sim().complete_all();
    run_for_ms(5);
    assert_eq!(sim().writes.len(), sent);
    comms_send(&BOARD, &[1]).unwrap();
    // A link that ends with full buffers does not block the next one.
    sim().completes = false;
    for _ in 0..20 {
        let _ = comms_send(&BOARD, &[1]);
        run_for_ms(1);
    }
    let mut state = sim();
    state.cut(0x08);
    state.completes = true;
    drop(state);
    run_for_ms(600);
    assert!(ble_is_connected());
    comms_send(&BOARD, &[1]).unwrap();
}
#[test]
fn a_silent_rssi_never_delays_sending() {
    let _guard = setup();
    connect();
    run_for_ms(3000);
    assert!(sim().count(RSSI) >= 3, "once per second");
    sim().rssi = None;
    run_for_ms(1500);
    sim().writes.clear();
    for _ in 0..50 {
        comms_send(&BOARD, &[1]).unwrap();
        run_for_ms(20);
    }
    assert_eq!(sim().writes.len(), 50);
}

#[test]
fn packets_arrive_in_any_pieces() {
    let _guard = setup();
    connect();
    let packets = [framed(&[1; 30]), framed(&[2; 3]), framed(&[3; 200])];
    let stream = [&packets[0][..], &[0xff, 0x00, 0x03], &packets[1], &packets[2]].concat();
    for size in [1, 7, 20, 200] {
        for piece in stream.chunks(size) {
            board_sends(piece);
            run_until_idle();
        }
        let received = take(&RECEIVED);
        assert_eq!(received.len(), 3, "pieces of {size}");
        assert!(received.iter().all(|r| (r.0, r.2, r.3) == (BOARD, 0, -40)));
        assert_eq!(received[2].1, [3; 200]);
    }
    // +127 means "no fresh value": the last one stays.
    sim().rssi = Some(127);
    run_for_ms(1500);
    board_sends(&packets[0]);
    run_until_idle();
    assert_eq!(take(&RECEIVED)[0].3, -40);
}
#[test]
fn a_flood_of_notifications_loses_nothing() {
    let _guard = setup();
    connect();
    let packet = framed(&[5; 10]);
    for _ in 0..500 {
        board_sends(&packet);
    }
    comms_send(&BOARD, &[1]).unwrap();
    run_until_idle();
    assert_eq!(take(&RECEIVED).len(), 500);
    assert!(ble_is_connected());
}
#[test]
fn other_attributes_are_ignored() {
    let _guard = setup();
    connect();
    notify(&[&[0x1b, 99, 0], &framed(&[1])[..]].concat());
    run_until_idle();
    assert!(take(&RECEIVED).is_empty());
}

/// The driver asks the board two questions before it reports a link. A link that ends before is not reported, and
/// the driver does not connect again.
#[test]
fn recovers_from_a_disconnect_at_every_stage() {
    let packets = {
        let _guard = setup();
        connect();
        sim().packets
    };
    assert!(packets >= 11, "{packets}");
    for stage in 1..=packets {
        let _guard = setup();
        start();
        sim().cut_at = Some(stage);
        comms_connect_peer(&BOARD, 0x80).unwrap();
        run_for_ms(50);
        assert!(!ble_is_connected(), "stage {stage}");
        sim().cut_at = None;
        let reported = logged("BLE Disconnected; reason=520");
        run_for_ms(40_000);
        if stage <= 2 {
            assert_eq!((reported, sim().count(CONNECT), ble_is_connected()), (0, 1, false), "stage {stage}");
            comms_connect_peer(&BOARD, 0x80).unwrap(); // the next request works
            run_for_ms(20);
        } else {
            assert_eq!(reported, 1, "stage {stage}");
        }
        assert!(ble_is_connected(), "stage {stage}");
        assert_eq!(sim().count(CONNECT), 2);
        stop();
        assert!(!ble_port::state().open);
    }
}
#[test]
fn a_silent_board_can_be_left_at_every_stage() {
    for stage in 1..=11 {
        let _guard = setup();
        start();
        sim().silent_at = Some(stage);
        comms_connect_peer(&BOARD, 0x80).unwrap();
        run_for_ms(100);
        let before = now_ms();
        stop();
        assert!(now_ms() - before < 2500, "stage {stage}");
        assert!(!ble_port::state().open);
        sim().silent_at = None;
        connect();
    }
}
#[test]
fn a_link_that_never_worked_is_tried_three_more_times() {
    let _guard = setup();
    start();
    sim().never_established = true;
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(20_000);
    assert_eq!(sim().count(CONNECT), 4);
    assert_eq!(logged("BLE Disconnected"), 0);
}
#[test]
fn a_setup_error_drops_the_link_and_tries_again() {
    for (break_it, message) in [
        ((|s| s.has_service = false) as fn(&mut Sim), "NUS service not found - dropping connection to retry"),
        (|s| s.has_notify = false, "NUS characteristics not found - dropping connection to retry"),
        (|s| s.att_error = Some(0x06), "Service discovery failed; status=270 - dropping connection to retry"),
        (|s| s.att_error = Some(0x08), "Characteristic discovery failed; status=270 - dropping connection to retry"),
        (|s| s.att_error = Some(0x12), "CCCD write failed; status=270 - dropping connection to retry"),
    ] {
        let _guard = setup();
        start();
        break_it(&mut sim());
        comms_connect_peer(&BOARD, 0x80).unwrap();
        run_for_ms(1200);
        assert_eq!(logged(message), 3, "{message}: {:#?}", fake::log::lines());
        let mut state = sim();
        (state.has_service, state.has_notify, state.att_error) = (true, true, None);
        drop(state);
        run_for_ms(600);
        assert!(ble_is_connected(), "{message}");
    }
}

/// A signalling packet of the board.
fn board_signals(data: &[u8]) {
    let len = data.len() as u8;
    ble_port::push(&[&[2, HANDLE as u8, 0x20, len + 4, 0, len, 0, 5, 0], data].concat());
    run_until_idle();
}
/// The board may ask for other connection parameters.
#[test]
fn answers_requests_of_the_board_about_the_link() {
    let _guard = setup();
    connect();
    let updates = sim().count(UPDATE);
    // 20 to 40 ms, latency 1, 5 s: accepted.
    board_signals(&[0x12, 7, 8, 0, 16, 0, 32, 0, 1, 0, 0xf4, 1]);
    assert_eq!(sim().signals, [[0x13, 7, 2, 0, 0, 0]]);
    assert_eq!(sim().count(UPDATE), updates + 1);
    let update = sim().commands.iter().rfind(|c| c.0 == UPDATE).unwrap().1.clone();
    assert_eq!(update[2..10], [16, 0, 32, 0, 1, 0, 0xf4, 1]);
    // The shortest interval is above the longest: refused.
    board_signals(&[0x12, 8, 8, 0, 32, 0, 16, 0, 1, 0, 0xf4, 1]);
    assert_eq!(sim().signals[1..], [[0x13, 8, 2, 0, 1, 0]]);
    assert_eq!(sim().count(UPDATE), updates + 1);
    // An unknown request.
    board_signals(&[0x44, 9, 0, 0]);
    assert_eq!(sim().signals[2..], [[0x01, 9, 2, 0, 0, 0]]);
    assert!(ble_is_connected());
    comms_send(&BOARD, &[1]).unwrap();
}
/// The same request as a link layer packet, as a VESC Express sends it. The controller answers the replies with the
/// handle of the connection.
#[test]
fn answers_link_layer_requests_of_the_board_about_the_link() {
    let _guard = setup();
    connect();
    let count = |command| sim().count(command);
    assert_eq!((count(ACCEPT_PARAMS), count(REFUSE_PARAMS)), (0, 0));
    // 20 to 40 ms, latency 1, 5 s: accepted.
    for times in 1..=3 {
        sim().request_params([16, 32, 1, 500]);
        run_until_idle();
        assert_eq!((count(ACCEPT_PARAMS), count(REFUSE_PARAMS)), (times, 0));
    }
    let reply = sim().commands.iter().rfind(|c| c.0 == ACCEPT_PARAMS).unwrap().1.clone();
    assert_eq!(reply[..10], [HANDLE as u8, 0, 16, 0, 32, 0, 1, 0, 0xf4, 1]);
    // The shortest interval is above the longest: refused.
    sim().request_params([32, 16, 1, 500]);
    run_until_idle();
    assert_eq!((count(ACCEPT_PARAMS), count(REFUSE_PARAMS)), (3, 1));
    assert!(ble_is_connected());
    comms_send(&BOARD, &[1]).unwrap();
}
#[test]
fn reconnects_after_500_ms_and_then_every_2_s() {
    let _guard = setup();
    connect();
    sim().in_range = false;
    sim().cut(0x08);
    run_for_ms(499);
    assert_eq!(sim().count(CONNECT), 1);
    run_for_ms(2);
    assert_eq!(sim().count(CONNECT), 2);
    // Nobody answers: 30 s, then a pause of 2 s.
    run_for_ms(29_990);
    assert_eq!(sim().count(CANCEL), 0);
    run_for_ms(20);
    // The stack cancels once more by itself, which has no effect.
    assert_eq!((sim().count(CANCEL), logged("BLE Connection failed; status=13")), (2, 1));
    run_for_ms(1950);
    assert_eq!(sim().count(CONNECT), 2);
    run_for_ms(60);
    assert_eq!(sim().count(CONNECT), 3);
    // The controller reports a failure.
    sim().connect_status = 0x3e;
    sim().accept();
    run_for_ms(1);
    assert_eq!(logged("BLE Connection failed; status=574"), 1);
    let mut state = sim();
    (state.connect_status, state.in_range) = (0, true);
    drop(state);
    run_for_ms(2100);
    assert!(ble_is_connected());
}
#[test]
fn a_connect_call_can_be_cancelled() {
    let _guard = setup();
    start();
    sim().in_range = false;
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(100);
    comms_disconnect_peer(&BOARD).unwrap();
    run_for_ms(1);
    assert_eq!((sim().count(CANCEL), logged("BLE Connection failed; status=9")), (2, 1));
    run_for_ms(60_000);
    assert_eq!(sim().count(CONNECT), 1, "no peer, no reconnect");
    // The board answers in the moment of the cancel command: this link must not stay.
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(100);
    comms_disconnect_peer(&BOARD).unwrap();
    sim().accept();
    run_for_ms(100);
    assert!(!sim().connected);
}
#[test]
fn a_disconnect_ends_the_link_for_good() {
    let _guard = setup();
    connect();
    comms_disconnect_peer(&BOARD).unwrap();
    run_for_ms(10_000);
    let sim = sim();
    assert_eq!((sim.connected, sim.count(CONNECT), sim.count(DISCONNECT)), (false, 1, 1));
    assert!(!comms_peer_exists(&BOARD));
}

fn device(name: &str) -> Vec<u8> {
    [&[name.len() as u8 + 1, 0x09], name.as_bytes()].concat()
}
#[test]
fn scans_and_uses_the_address_type_of_the_scan() {
    let _guard = setup();
    comms_register_discovery_cb(Some(|mac, name, rssi| FOUND.lock().unwrap().push((*mac, name.into(), rssi)))).unwrap();
    start();
    let params = sim().commands.iter().find(|c| c.0 == SCAN_PARAMS).unwrap().1.clone();
    assert_eq!(params, [1, 48, 0, 48, 0, 0, 0], "active, 30/30 ms, public address, no list");
    let enables: Vec<_> = sim().commands.iter().filter(|c| c.0 == SCAN_ENABLE).map(|c| c.1.clone()).collect();
    assert_eq!(enables.last().unwrap(), &[1, 1], "on, each device once");
    advertise(&BOARD, 1, 4, -60, &device("VESC Express"));
    advertise(&[9; 6], 0, 0, -60, &device("Speaker"));
    run_for_ms(5);
    assert_eq!(take(&FOUND), [(BOARD, "VESC Express".to_string(), -60)]);
    comms_register_discovery_cb(None).unwrap();
    comms_connect_peer(&BOARD, 0).unwrap();
    run_for_ms(20);
    assert!(ble_is_connected());
    let connect = sim().commands.iter().find(|c| c.0 == CONNECT).unwrap().1.clone();
    assert_eq!(connect[5], 1, "a random address");
    assert_eq!(comms_get_peer_channel(&BOARD), 0x81);
    assert!(take(&FOUND).is_empty());
}

#[test]
fn starts_and_stops_many_times() {
    let _guard = setup();
    for round in 0..50 {
        connect();
        if round % 3 == 0 {
            comms_send(&BOARD, &PAYLOAD).unwrap();
        }
        if round % 4 == 0 {
            sim().cut(0x13);
        }
        stop();
        assert!(!comms_is_initialized());
        assert!(!ble_port::state().open);
        assert_eq!(comms_send(&BOARD, &PAYLOAD), Err(EspErr::INVALID_STATE));
    }
    assert_eq!(ble_port::state().opened, 50);
}
#[test]
fn a_failed_start_is_tried_three_more_times() {
    let _guard = setup();
    ble_port::state().failures = 3;
    fake::exec::block_on(comms_init()).unwrap();
    assert_eq!((now_ms(), ble_port::state().opened), (200 + 3 * 400, 4));
    stop();
    ble_port::state().failures = 4;
    assert_eq!(fake::exec::block_on(comms_init()), Err(EspErr::FAIL));
    assert!(!comms_is_initialized());
    connect();
}
/// The host does not stop. The driver then stays initialized and refuses to work, the transport is not changed, and
/// the next try continues.
#[test]
fn a_failed_stop_can_be_repeated() {
    let _guard = setup();
    sim().held = Some(Vec::new()); // a controller that does not answer
    start();
    let before = now_ms();
    assert_eq!(fake::exec::block_on(comms_select_driver(CommsType::Espnow)), Err(EspErr::FAIL));
    assert_eq!(now_ms() - before, 5000);
    assert_eq!(comms_get_active_type(), CommsType::Ble);
    assert!(comms_is_initialized() && ble_port::state().open);
    assert_eq!(comms_send(&BOARD, &[1]), Err(EspErr::INVALID_STATE));
    assert_eq!(comms_connect_peer(&BOARD, 0x80), Err(EspErr::INVALID_STATE));
    assert_eq!(fake::exec::block_on(comms_init()), Err(EspErr::INVALID_STATE));
    sim().release();
    for _ in 0..30 {
        run_for_ms(1);
    }
    stop();
    assert!(!ble_port::state().open);
}
/// Such a link stays up and carries telemetry, but the board never gets a packet.
#[test]
fn a_link_without_the_write_characteristic_stays() {
    let _guard = setup();
    sim().has_write = false;
    start();
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(5000);
    assert!(sim().connected && !ble_is_connected());
    assert_eq!(sim().count(CONNECT), 1);
    assert_eq!(logged("Cannot send dummy packet: nus_tx_handle is still 0"), 1);
    assert_eq!(comms_send(&BOARD, &[1]), Err(EspErr::INVALID_STATE));
    assert_eq!(sim().writes, [[0u8; 0]; 0]);
    board_sends(&framed(&[1, 2, 3]));
    run_until_idle();
    assert_eq!(take(&RECEIVED), [(BOARD, vec![1, 2, 3], 0, -40)]);
    // The user connects again: a new link.
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(1000);
    assert_eq!(logged("Connected to peer but NUS not ready - restarting link"), 1);
    assert_eq!(sim().count(CONNECT), 2);
}
/// After a stall the board gets the oldest positions first, at most six, and then new ones.
#[test]
fn a_stall_delays_at_most_six_writes_in_order() {
    let _guard = setup();
    connect();
    sim().writes.clear();
    sim().completes = false;
    let buffers = sim().buffers as usize;
    let sent = (0..40u8).filter(|n| comms_send(&BOARD, &[*n]).is_ok()).count();
    assert_eq!(sent, 6, "the task did not run yet");
    run_for_ms(5);
    let more = (6..40u8).filter(|n| {
        let ok = comms_send(&BOARD, &[*n]).is_ok();
        run_for_ms(1);
        ok
    });
    assert_eq!(6 + more.count(), buffers + 6);
    sim().completes = true;
    sim().complete_all();
    run_for_ms(5);
    comms_send(&BOARD, &[99]).unwrap();
    run_until_idle();
    let numbers: Vec<u8> = sim().writes.iter().map(|w| w[4]).collect();
    let mut wanted: Vec<u8> = (0..buffers as u8 + 6).collect();
    wanted.push(99);
    assert_eq!(numbers, wanted);
}
