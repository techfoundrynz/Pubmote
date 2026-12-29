//! The Pairing screen: search over ESP-NOW and BLE, and the way back.
use super::support::*;
use pm_control::{
    comms::{CommsType, comms_get_active_type, comms_select_driver},
    connection::*,
};
use pm_hal::{EspErr, Pool, exec::block_on, fake};
use pm_ui::Screen;

fn found(app: &App) -> Vec<(String, i32)> {
    rows(app.state().get_discovered_devices()).into_iter().map(|d| (d.name.into(), d.index)).collect()
}
fn discover(app: &App, last: u8, name: &str) {
    if let Some(cb) = DISCOVERY.get() {
        cb(&[1, 2, 3, 4, 5, last], name, -40);
    }
    app.ui.run_pending();
}

#[test]
fn esp_now_search_forgets_the_link_and_the_exit_restores_it() {
    let _g = fake::start();
    let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
    app.open(Screen::Boards);
    connection_update_state(ConnectionState::Connected);
    radio_calls();
    app.open(Screen::Pairing);
    let state = app.state();
    assert_eq!(connection_get_state(), ConnectionState::Disconnected);
    assert_eq!(connection_get_pairing_state(), PairingState::Unpaired);
    assert_eq!(state.get_pairing_code(), "----");
    assert_eq!(state.get_pairing_status(), "Searching for board...");
    assert_eq!(state.get_pairing_action_text(), "Cancel");
    assert!(!state.get_is_ble_scan());
    app.operate("Starting board search...").unwrap();
    assert_eq!(radio_calls(), ["disconnect a001020bcd11"]);

    // The first request to leave waits for the old link.
    state.invoke_pairing_action();
    app.assert_screen(Screen::Pairing);
    app.operate("Restoring board connection...").unwrap();
    app.assert_screen(Screen::Boards);
    let calls = radio_calls();
    assert_eq!(calls[..3], ["stop scan", "disconnect a001020bcd11", "connect a001020bcd11 6"]);
    assert_eq!(connection_get_pairing_state(), PairingState::Paired);
}

#[test]
fn the_first_pairing_has_no_peer_to_remove() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Boards);
    for (error, ok) in [(EspErr::NOT_FOUND, true), (EspErr::INVALID_STATE, true), (EspErr::FAIL, false)] {
        DISCONNECT_ERROR.set(Err(error));
        app.open(Screen::Pairing);
        assert_eq!(app.operate("Starting board search...").is_ok(), ok);
        assert_eq!(app.state().get_operation_error().is_empty(), ok);
        app.state().set_operation_error("".into());
        radio_calls();
        app.state().invoke_pairing_action();
        app.operate("Restoring board connection...").unwrap();
        app.assert_screen(Screen::Boards);
        assert!(!radio_calls().iter().any(|call| call.starts_with("connect"))); // Still unpaired.
    }
}

#[test]
fn ble_search_lists_each_board_once_and_connects_to_the_chosen_one() {
    let _g = fake::start();
    let app = App::new();
    block_on(comms_select_driver(CommsType::Ble)).unwrap();
    app.open(Screen::Boards);
    app.open(Screen::Pairing);
    let state = app.state();
    assert!(state.get_is_ble_scan());
    // Shown until the radio runs, and after a failure.
    assert_eq!(state.get_ble_scan_error(), "Scan stopped. Tap Retry.");
    app.operate_with("Starting Bluetooth scan...", Err(EspErr::NO_MEM));
    assert_eq!(state.get_ble_scan_error(), "Scan stopped. Tap Retry.");
    state.set_operation_error("".into());
    state.invoke_retry_ble_scan();
    app.operate("Starting Bluetooth scan...").unwrap();
    assert_eq!(state.get_ble_scan_error(), "");

    discover(&app, 1, "First");
    discover(&app, 2, "Second");
    discover(&app, 1, "First again");
    assert_eq!(found(&app), [("First".into(), 0), ("Second".into(), 1)]);
    radio_calls();
    let late = DISCOVERY.get().unwrap();
    state.invoke_select_device(5);
    assert!(radio_calls().is_empty() && state.get_is_ble_scan());
    state.invoke_select_device(1);
    app.ui.run_pending();
    assert_eq!(radio_calls(), ["stop scan", "connect 010203040502 1"]);
    assert!(!state.get_is_ble_scan());
    assert_eq!(
        (state.get_pairing_code().as_str(), state.get_pairing_status().as_str()),
        ("----", "Connecting to board...")
    );

    // A board that answers late is ignored.
    state.invoke_pairing_action();
    app.operate("Restoring board connection...").unwrap();
    app.assert_screen(Screen::Boards);
    assert!(DISCOVERY.get().is_none());
    late(&[9; 6], "Late", -40);
    app.ui.run_pending();
    assert_eq!(found(&app).len(), 2);
    assert_eq!(comms_get_active_type(), CommsType::Ble); // No board to go back to.
}

/// After a restart for a pairing, the radio may not fit to the active board.
#[test]
fn leaving_restarts_without_memory_for_the_radio_of_the_active_board() {
    let _g = fake::start();
    fake::heap::set_sizes(Pool::Internal, 47 << 10, 40 << 10);
    let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
    block_on(comms_select_driver(CommsType::Ble)).unwrap();
    app.open(Screen::Pairing);
    app.operate("Starting Bluetooth scan...").unwrap();
    radio_calls();
    app.state().invoke_pairing_action();
    app.operate("Restarting...").unwrap();
    assert_eq!(radio_calls(), ["stop scan"]);
    assert_eq!(comms_get_active_type(), CommsType::Ble);
}
