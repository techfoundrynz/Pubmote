//! Random packets for the ESP-NOW and BLE receive paths, with the real control tasks behind
//! them. Nothing from outside may stop the firmware: a panic restarts the remote during a
//! ride. `PM_FUZZ_SECONDS` sets the time per test, 2 s by default, `PM_FUZZ_SEED` the start.
mod ble_sim;
use ble_sim::*;
use pm_control::{
    comms::*,
    connection::{self, *},
    pairing::pairing_set_screen_open,
    receiver::{self, *},
    stats,
    transmitter::{self, *},
};
use pm_core::vesc_utils::vesc_wrap_packet;
use pm_hal::fake::{self, ble_port, exec::run_for_ms};
use pm_settings::state::*;
use std::time::{Duration, Instant};

fn end() -> Instant {
    let seconds = std::env::var("PM_FUZZ_SECONDS").map_or(2, |s| s.parse().unwrap());
    Instant::now() + Duration::from_secs(seconds)
}
fn first_seed() -> u32 {
    std::env::var("PM_FUZZ_SEED").map_or(0x1357_9bdf, |s| s.parse().unwrap())
}
const SECRET: u32 = 0x1234_5678;

/// The control tasks with a paired board.
fn start_control() {
    stats::reset();
    connection::fake::reset();
    receiver::fake::reset();
    transmitter::fake::reset();
    let mut settings = settings_snapshot();
    settings.pairing.remote_addr = BOARD;
    settings.pairing.secret_code = SECRET;
    settings.pairing.channel = 1;
    settings_state_init(&settings);
    settings_remember_active_peer();
    pairing_set_screen_open(false);
    fake::exec::spawn(receiver_task());
    fake::exec::spawn(transmitter_task());
    fake::exec::spawn(connection_task());
}
fn start_tasks() {
    receiver_start().unwrap();
    transmitter_start().unwrap();
    connection_init();
    run_for_ms(20);
}
/// Random, or with a right start: command, header, secret.
fn packet(seed: &mut u32) -> Vec<u8> {
    let max = if random(seed) % 20 == 0 { 250 } else { 48 };
    let mut data = random_bytes(seed, max);
    if random(seed) % 4 != 0 {
        data.insert(0, random(seed) as u8 % 24);
        if random(seed) % 2 == 0 {
            data.splice(1..1, SECRET.to_le_bytes());
        }
        if random(seed) % 4 != 0 {
            data.splice(0..0, [36, 169]);
        }
    }
    data
}
/// Changes what a user or a screen could change.
fn disturb(seed: &mut u32) {
    match random(seed) % 400 {
        0 => connection_update_pairing_state(PairingState::Pairing),
        1 => connection_update_pairing_state(PairingState::Pending),
        2 => connection_update_pairing_state(PairingState::Paired),
        3 => pairing_set_screen_open(random(seed) % 2 == 0),
        4 => connection_connect_to_default_peer(),
        5 => {
            let _ = settings_set_saved_secret(SECRET);
        }
        _ => {}
    }
}

#[test]
fn esp_now_survives_random_packets() {
    let _guard = setup();
    fake::exec::block_on(comms_select_driver(CommsType::Espnow)).unwrap();
    start_control();
    fake::exec::block_on(comms_init()).unwrap();
    start_tasks();
    let tasks = fake::exec::task_count();
    let (end, mut seed, mut count) = (end(), first_seed(), 0u64);
    while Instant::now() < end {
        for _ in 0..1000 {
            disturb(&mut seed);
            let from = if random(&mut seed) % 4 == 0 { [random(&mut seed) as u8; 6] } else { BOARD };
            let data = packet(&mut seed);
            fake::espnow::receive(&from, &data, random(&mut seed) as u8, random(&mut seed) as i8 as i32);
            count += 1;
            if random(&mut seed) % 3 == 0 {
                run_for_ms(random(&mut seed) as u64 % 8);
            }
        }
        fake::log::reset();
        fake::espnow::with(|s| s.events.clear());
        fake::wifi_core::with(|s| s.calls.clear());
    }
    assert_eq!(fake::exec::task_count(), tasks);
    println!("{count} packets");
}

/// Puts `stream` into L2CAP packets: mostly right ones, some with a wrong length, channel or
/// fragment order.
fn send_l2cap(seed: &mut u32, att: &[u8]) {
    let mut len = att.len() as u16;
    let mut cid = 4;
    match random(seed) % 12 {
        0 => len = random(seed) as u16,
        1 => len = len.wrapping_add(random(seed) as u16 % 5),
        2 => cid = 5 + random(seed) as u16 % 2,
        3 => cid = random(seed) as u16,
        _ => {}
    }
    let whole = [&len.to_le_bytes()[..], &cid.to_le_bytes(), att].concat();
    let mut size = whole.len().min(251);
    if random(seed) % 4 == 0 {
        size = (random(seed) as usize % 40 + 1).min(size);
    }
    for (index, part) in whole.chunks(size).enumerate() {
        let mut flags = if index == 0 { 2 } else { 1 };
        if random(seed) % 100 == 0 {
            flags = random(seed) as u8 % 4;
        }
        let length = (part.len() as u16).to_le_bytes();
        ble_port::push(&[&[2, HANDLE as u8, flags << 4, length[0], length[1]], part].concat());
    }
}
fn att(seed: &mut u32) -> Vec<u8> {
    let kind = random(seed) % 10;
    if kind < 2 {
        return random_bytes(seed, 270);
    }
    if kind < 4 {
        // Requests, answers and the like, with a random rest.
        let mut data = random_bytes(seed, 30);
        data.insert(0, random(seed) as u8 % 0x24);
        return data;
    }
    let mut payload = packet(seed);
    let mut framed = [0; 300];
    let len = vesc_wrap_packet(&payload, &mut framed);
    payload = framed[..len].to_vec();
    if random(seed) % 4 == 0 && !payload.is_empty() {
        let at = random(seed) as usize % payload.len();
        payload[at] = random(seed) as u8;
    }
    [&[0x1b, NOTIFY as u8, 0], &payload[..]].concat()
}
#[test]
fn ble_survives_random_packets_and_a_malicious_board() {
    let _guard = setup();
    start_control();
    comms_register_discovery_cb(Some(|_, name, _| assert!(name.len() < 64))).unwrap();
    start();
    comms_register_discovery_cb(Some(|_, name, _| assert!(name.len() < 64))).unwrap();
    start_tasks();
    let tasks = fake::exec::task_count();
    let (end, mut seed, mut count, mut links) = (end(), first_seed(), 0u64, 0);
    while Instant::now() < end {
        for _ in 0..500 {
            disturb(&mut seed);
            if sim().connected {
                for _ in 0..random(&mut seed) % 40 {
                    let data = att(&mut seed);
                    send_l2cap(&mut seed, &data);
                    count += 1;
                }
            } else {
                // Half of the links have an honest discovery, so that they live longer.
                let nonsense = random(&mut seed) | 1;
                sim().malicious = (nonsense % 4 < 2).then_some(nonsense);
                let data = random_bytes(&mut seed, 31);
                advertise(&BOARD, random(&mut seed) as u8 % 4, random(&mut seed) as u8 % 5, -50, &data);
                run_for_ms(50);
            }
            match random(&mut seed) % 3000 {
                0 => sim().cut(0x08),
                1 => stop_and_start(),
                2 => comms_disconnect_peer(&BOARD).unwrap(),
                _ => {}
            }
            run_for_ms(random(&mut seed) as u64 % 8);
        }
        links += sim().count(CONNECT);
        let mut state = sim();
        state.commands.clear();
        state.att.clear();
        state.writes.clear();
        drop(state);
        take(&SENT);
        take(&RECEIVED);
        fake::log::reset();
    }
    assert_eq!(fake::exec::task_count(), tasks);
    // It still works with a good board.
    sim().malicious = None;
    // Otherwise, a connection attempt from above may run out during the check.
    connection_update_state(ConnectionState::Disconnected);
    stop_and_start();
    run_for_ms(5000);
    settings_set_saved_secret(SECRET);
    assert!(links > 5, "{links}");
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(5000);
    assert!(ble_is_connected());
    println!("{count} packets, {links} links");
}
fn stop_and_start() {
    stop();
    start();
    comms_connect_peer(&BOARD, 0x80).unwrap();
}
