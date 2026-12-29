//! The hand-over of the radio between the board link and Wi-Fi, with a failure at every step. Everything above the
//! drivers is the real code.
#[path = "../../control/tests/ble_sim/mod.rs"]
mod ble_sim;
use pm_control::{
    comms::*,
    connection::{self, *},
    receiver::{self, *},
    stats,
    transmitter::{self, *},
};
use pm_hal::{
    EspErr, EspResult, ResetReason,
    fake::{self, ble_port, espnow, exec, wifi_core},
    time::now_ms,
};
use pm_net::wifi::{self, *};
use pm_services::{
    radio_session::*,
    restart::{pair_after_restart, take_pairing_request},
    settings_console::CHECKS,
};
use pm_settings::{
    records::settings_init,
    state::{settings_get_pairing, settings_publish_pairing},
    types::PairedDevice,
};
use std::sync::{Arc, Mutex};
use wifi_core::Call;

const TYPES: [CommsType; 2] = [CommsType::Espnow, CommsType::Ble];

/// The remote with a paired board, just before the radio starts. `late` is the task that hangs until [`wake`].
fn before_radio_start(kind: CommsType, late: &str) -> pm_hal::fake::Guard {
    let guard = fake::start();
    connection::fake::reset();
    receiver::fake::reset();
    transmitter::fake::reset();
    stats::reset();
    wifi::reset();
    settings_init(&CHECKS);
    ble_sim::attach(); // also resets `comms`
    let mut pairing = settings_get_pairing();
    let channel = if kind == CommsType::Ble { 0x80 } else { 6 };
    pairing.devices[0] = PairedDevice { mac: ble_sim::BOARD, channel, secret_code: 1, vehicle_type: 1 };
    (pairing.device_count, pairing.default_index) = (1, 0);
    assert!(settings_publish_pairing(&pairing));

    for task in ["manager", "tx", "rx"] {
        if task != late {
            wake(task);
        }
    }
    exec::spawn(wifi_task());
    exec::spawn(radio_session_task());
    guard
}
/// The same with a running link.
fn start(kind: CommsType, connected: bool, intent: bool, late: &str) -> pm_hal::fake::Guard {
    let guard = before_radio_start(kind, late);
    exec::block_on(radio_start());
    connection_set_auto_reconnect(intent);
    connection_update_state(if connected { ConnectionState::Connected } else { ConnectionState::Disconnected });
    assert_eq!(comms_get_active_type(), kind);
    assert!(comms_is_initialized());
    fake::log::reset();
    guard
}
fn wake(task: &str) {
    match task {
        "manager" => exec::spawn(connection_task()),
        "tx" => exec::spawn(transmitter_task()),
        _ => exec::spawn(receiver_task()),
    }
}
/// Sends a request and waits for its answer.
fn request(submit: fn(SessionDone) -> EspResult) -> EspResult {
    let result = Arc::new(Mutex::new(None));
    let slot = result.clone();
    submit(Box::new(move |done| *slot.lock().unwrap() = Some(done))).unwrap();
    let from = now_ms();
    loop {
        if let Some(result) = result.lock().unwrap().take() {
            return result;
        }
        exec::run_for_ms(1);
        assert!(now_ms() - from < 20_000, "no answer");
    }
}
fn begin() -> EspResult {
    request(radio_session_begin)
}
fn end() -> EspResult {
    request(radio_session_end)
}
/// How often the remote has called the board since the start of the test.
fn reconnects() -> usize {
    ble_sim::logged("DISCONNECTED -> CONNECTING")
}
/// These log lines come in this order.
#[track_caller]
fn assert_order(texts: &[&str]) {
    let lines = fake::log::lines();
    let mut rest = lines.iter();
    for text in texts {
        assert!(rest.any(|line| line.contains(text)), "{text} is missing or out of order in {lines:#?}");
    }
}
const WORKERS_STOP: [&str; 3] = ["Connection management task ended", "TX task ended", "RX task ended"];

#[test]
fn hands_the_radio_over_and_back() {
    for kind in TYPES {
        let ble = kind == CommsType::Ble;
        let _g = start(kind, true, true, "");
        assert_eq!(begin(), Ok(()));
        assert!(wifi_is_initialized() && !comms_is_initialized() && !ble_port::state().open);
        assert!(!espnow::with(|s| s.ready));
        let link_off = if ble { "Deinitializing BLE driver..." } else { "ESP-NOW stopped; retaining WiFi driver" };
        assert_order(&WORKERS_STOP);
        assert_order(&["RX task ended", link_off, "WiFi station initialization completed", "Wi-Fi handoff complete"]);
        assert_eq!(begin(), Err(EspErr::INVALID_STATE));
        assert_eq!(end(), Ok(()));
        assert_eq!((comms_get_active_type(), reconnects()), (kind, 1));
        assert!(comms_is_initialized() && !wifi_is_initialized());
        assert_eq!(wifi_core::with(|s| s.init), !ble);
        let link_on = if ble { "Initializing BLE driver..." } else { "ESP-NOW initialized successfully" };
        assert_order(&["WiFi uninitialized", link_on, "Starting receiver task", "DISCONNECTED -> CONNECTING"]);
        assert_order(&[link_on, "TX task started"]);
        assert_order(&["RX task ended", "Registered RX callback"]);
        // Nothing to give back any more.
        assert_eq!((end(), reconnects()), (Ok(()), 1));

        let _g = (drop(_g), start(kind, false, true, "")).1;
        assert_eq!((begin(), end()), (Ok(()), Ok(())));
        assert_eq!((reconnects(), connection_get_auto_reconnect()), (0, true));
        assert_eq!(connection_get_state(), ConnectionState::Disconnected);

        let _g = (drop(_g), start(kind, false, false, "")).1;
        assert_eq!((begin(), end()), (Ok(()), Ok(())));
        assert_eq!((reconnects(), connection_get_auto_reconnect()), (0, false));
    }
}

#[test]
fn a_worker_that_hangs_keeps_the_radio() {
    for kind in TYPES {
        for (task, ended) in [("manager", 0), ("tx", 1), ("rx", 2)] {
            let _g = start(kind, true, true, task);
            assert_eq!(begin(), Err(EspErr::TIMEOUT));
            assert!(!wifi_is_initialized() && comms_is_initialized(), "the link stays up");
            let stopped = WORKERS_STOP.iter().filter(|text| ble_sim::logged(text) > 0).count();
            assert_eq!(stopped, ended, "{task}: the first error ends the sequence");
            wake(task);
            assert_eq!((end(), reconnects()), (Ok(()), 1));
            assert_eq!(begin(), Ok(()), "the session was free again");
        }
    }
}

/// Makes a step fail, or work again.
type Switch = fn(bool);
fn wifi_fails(call: Call, fails: bool) {
    wifi_core::with(|s| if fails { s.fail.push((call, EspErr::TIMEOUT)) } else { s.fail.clear() });
}

#[test]
fn a_failed_begin_can_be_undone() {
    let steps: [(CommsType, Switch, EspErr); 4] = [
        (
            CommsType::Espnow,
            |fails| espnow::with(|s| if fails { s.fail.push(("deinit", EspErr::TIMEOUT)) } else { s.fail.clear() }),
            EspErr::TIMEOUT,
        ),
        // The controller does not answer the first commands, so the host does not stop.
        (
            CommsType::Ble,
            |fails| {
                let mut sim = ble_sim::sim();
                if fails { sim.held = Some(Vec::new()) } else { sim.release() }
            },
            EspErr::FAIL,
        ),
        (CommsType::Espnow, |fails| wifi_fails(Call::Start, fails), EspErr::TIMEOUT),
        (CommsType::Ble, |fails| wifi_fails(Call::Init, fails), EspErr::TIMEOUT),
    ];
    for (i, (kind, switch, error)) in steps.into_iter().enumerate() {
        let _g = start(kind, true, true, "");
        switch(true);
        assert_eq!(begin(), Err(error), "step {i}");
        assert!(!wifi_is_initialized());
        if i < 2 {
            assert_eq!(ble_sim::logged("Initializing WiFi station mode"), 0);
        }
        switch(false);
        assert_eq!((end(), reconnects()), (Ok(()), 1), "step {i}");
        assert!(comms_is_initialized());
        assert_eq!(begin(), Ok(()), "the session was free again");
    }
}

#[test]
fn a_failed_end_can_be_repeated() {
    let steps: [(CommsType, Switch); 5] = [
        (CommsType::Espnow, |fails| wifi_fails(Call::Stop, fails)),
        (CommsType::Ble, |fails| wifi_fails(Call::Stop, fails)),
        (CommsType::Ble, |fails| wifi_fails(Call::Deinit, fails)),
        (CommsType::Espnow, |fails| {
            espnow::with(|s| if fails { s.fail.push(("init", EspErr::TIMEOUT)) } else { s.fail.clear() });
        }),
        (CommsType::Ble, |fails| ble_port::state().failures = if fails { u32::MAX } else { 0 }),
    ];
    for (i, (kind, switch)) in steps.into_iter().enumerate() {
        let _g = start(kind, true, true, "");
        assert_eq!(begin(), Ok(()));
        fake::log::reset();
        switch(true);
        assert!(end().is_err(), "step {i}");
        assert!(!comms_is_initialized());
        assert_eq!((reconnects(), ble_sim::logged("Starting receiver task")), (0, 0));
        if i < 3 {
            assert_eq!(ble_sim::logged("Initializing BLE driver") + ble_sim::logged("ESP-NOW initialized"), 0);
        }
        switch(false);
        assert_eq!((end(), reconnects()), (Ok(()), 1), "step {i}");
        assert!(comms_is_initialized() && connection_get_auto_reconnect());
    }
}

/// A failed start of Wi-Fi can leave its driver behind, which nobody owns then.
#[test]
fn frees_a_driver_that_was_left_behind() {
    let _g = start(CommsType::Espnow, true, true, "");
    wifi_fails(Call::Start, true);
    wifi_fails(Call::Deinit, true);
    assert_eq!(begin(), Err(EspErr::TIMEOUT));
    assert!(!wifi_is_initialized() && wifi_core::with(|s| s.init));
    wifi_fails(Call::Start, false);
    wifi_fails(Call::Deinit, true);
    assert_eq!(end(), Err(EspErr::TIMEOUT));
    assert!(!comms_is_initialized());
    wifi_fails(Call::Deinit, false);
    assert_eq!((end(), reconnects()), (Ok(()), 1));
}

#[test]
fn requests_run_in_order_and_a_full_queue_refuses() {
    let _g = start(CommsType::Espnow, false, true, "");
    let order = Arc::new(Mutex::new(Vec::new()));
    for i in 0..4 {
        let order = order.clone();
        let work: SessionWork = Box::pin(async move { if i == 1 { Err(EspErr::FAIL) } else { Ok(()) } });
        radio_session_run(work, Box::new(move |result| order.lock().unwrap().push((i, result)))).unwrap();
    }
    let refused = radio_session_end(Box::new(|_| panic!("was refused")));
    assert_eq!(refused, Err(EspErr::TIMEOUT));
    exec::run_for_ms(1);
    assert_eq!(*order.lock().unwrap(), [(0, Ok(())), (1, Err(EspErr::FAIL)), (2, Ok(())), (3, Ok(()))]);
}

/// The user chose a pairing that needs the other protocol. The start after the restart uses that one, and does not
/// look for the active board.
#[test]
fn a_pairing_goes_on_after_the_restart() {
    for (kind, other) in [(CommsType::Espnow, CommsType::Ble), (CommsType::Ble, CommsType::Espnow)] {
        for (reason, goes_on) in [(ResetReason::Software, true), (ResetReason::PowerOn, false)] {
            let _g = before_radio_start(kind, "");
            pair_after_restart(other);
            fake::system::set_reset_reason(reason);
            exec::block_on(radio_start());
            assert_eq!(comms_get_active_type(), if goes_on { other } else { kind });
            assert!(comms_is_initialized());
            assert_eq!(connection_get_state() == ConnectionState::Disconnected, goes_on);
            assert_eq!(take_pairing_request(), goes_on);
            assert!(!take_pairing_request());
        }
    }
}
