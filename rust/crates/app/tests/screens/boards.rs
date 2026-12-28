//! The Boards screen: list, selection, removal and the choice of a protocol.
use super::support::*;
use pm_app::{
    modules::{
        comms::{CommsType, comms_get_active_type},
        settings_state::*,
    },
    remote::{connection::*, settings::settings_flush},
};
use pm_hal::{EspErr, NvsValue, exec::block_on, fake};
use pm_ui::Screen;

const FAILED: &str = "The operation could not finish. Please try again.";

fn app() -> App {
    let app = App::with(|s| pair(s, &[board(0x11, 6), board(0x22, 0x80), board(0x33, 1)], 0));
    app.open(Screen::Boards);
    app
}
fn list(app: &App) -> Vec<(String, i32, bool, bool)> {
    let boards = rows(app.state().get_paired_boards());
    boards.into_iter().map(|b| (b.mac.into(), b.index, b.is_active, b.is_ble)).collect()
}

#[test]
fn the_list_shows_the_end_of_the_address_and_the_protocol() {
    let _g = fake::start();
    let app = app();
    assert_eq!(
        list(&app),
        [
            ("0B:CD:11".into(), 0, true, false),
            ("0B:CD:22".into(), 1, false, true),
            ("0B:CD:33".into(), 2, false, false),
        ]
    );
    app.state().invoke_boards_back();
    app.assert_screen(Screen::Menu);
    app.state().invoke_open_pairing();
    app.assert_screen(Screen::Boards);
}

#[test]
fn selecting_a_board_switches_the_radio_and_connects() {
    let _g = fake::start();
    let app = app();
    connection_update_state(ConnectionState::Connected);
    app.state().invoke_select_board(1);
    app.operate("Connecting to board...").unwrap();
    app.assert_screen(Screen::Menu);
    assert_eq!(settings_get_pairing().default_index, 1);
    assert_eq!(comms_get_active_type(), CommsType::Ble);
    assert!(radio_calls().contains(&"connect a001020bcd22 128".to_string()));
    block_on(settings_flush());
    let stored = fake::nvs::dump();
    let index = stored.iter().find(|((_, key), _)| key == "default_index").map(|(_, value)| value.clone());
    assert_eq!(index, Some(NvsValue::U32(1)));

    // An index that is gone changes nothing.
    app.open(Screen::Boards);
    app.state().invoke_select_board(7);
    assert_eq!(app.operate("Connecting to board..."), Err(EspErr::INVALID_ARG));
    app.assert_screen(Screen::Boards);
    assert_eq!(app.state().get_operation_error(), FAILED);
    assert_eq!(settings_get_pairing().default_index, 1);
}

#[test]
fn deleting_a_board_asks_first() {
    let _g = fake::start();
    let app = app();
    app.state().invoke_delete_board(0);
    assert_eq!(app.dialog().as_deref(), Some("Delete Board"));
    assert_eq!(app.state().get_confirm_dialog_message(), "Are you sure you want to delete board A0:01:02:0B:CD:11?");
    assert_eq!(app.state().get_confirm_dialog_confirm_text(), "Delete");
    assert_eq!(app.state().get_confirm_dialog_variant(), "danger");
    app.reject();
    assert_eq!(app.dialog(), None);
    app.accept(); // Nothing is pending any more.
    app.assert_idle();
    assert_eq!(list(&app).len(), 3);

    app.state().invoke_delete_board(0);
    app.accept();
    assert_eq!(app.dialog(), None);
    app.operate("Removing board...").unwrap();
    app.ui.run_pending();
    assert_eq!(list(&app).iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["0B:CD:22", "0B:CD:33"]);
    assert_eq!(settings_get_pairing().device_count, 2);

    app.state().invoke_delete_board(9);
    assert_eq!(app.state().get_confirm_dialog_message(), "");
    assert_eq!(app.dialog().as_deref(), Some("Delete Board"));
    assert_eq!(app.state().get_confirm_dialog_message(), "Are you sure you want to delete board this board?");
    app.accept();
    assert_eq!(app.operate("Removing board..."), Err(EspErr::INVALID_ARG));
    assert_eq!(app.state().get_operation_error(), FAILED);
}

#[test]
fn removing_the_last_board_leaves_the_remote_unpaired() {
    let _g = fake::start();
    let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
    app.open(Screen::Boards);
    connection_update_state(ConnectionState::Connected);
    radio_calls();
    app.state().invoke_delete_board(0);
    app.ui.run_pending();
    app.accept();
    app.operate("Removing board...").unwrap();
    app.ui.run_pending();
    assert!(list(&app).is_empty());
    assert_eq!(connection_get_pairing_state(), PairingState::Unpaired);
    assert_eq!(connection_get_state(), ConnectionState::Disconnected);
    assert!(!radio_calls().iter().any(|call| call.starts_with("connect")));
}

#[test]
fn pairing_starts_with_the_chosen_protocol() {
    let _g = fake::start();
    let app = app();
    for (ble, message, kind) in
        [(false, "Starting ESP-NOW...", CommsType::Espnow), (true, "Starting Bluetooth...", CommsType::Ble)]
    {
        app.open(Screen::Boards);
        app.state().invoke_boards_pair_new();
        assert_eq!(app.dialog().as_deref(), Some("Pair New Board"));
        let state = app.state();
        assert_eq!(state.get_confirm_dialog_message(), "Select the wireless protocol to pair a new board:");
        assert_eq!(
            (state.get_confirm_dialog_confirm_text(), state.get_confirm_dialog_cancel_text()),
            ("ESP-NOW".into(), "BLE".into())
        );
        if ble {
            app.reject()
        } else {
            app.accept()
        }
        assert_eq!(app.dialog(), None);
        app.operate(message).unwrap();
        app.assert_screen(Screen::Pairing);
        assert_eq!(comms_get_active_type(), kind);
        assert_eq!(app.state().get_is_ble_scan(), ble);
        let search = if ble { "Starting Bluetooth scan..." } else { "Starting board search..." };
        app.operate(search).unwrap();
        app.state().invoke_pairing_action();
        app.operate("Restoring board connection...").unwrap();
        app.assert_screen(Screen::Boards);
        assert_eq!(comms_get_active_type(), CommsType::Espnow); // Of the selected board.
    }
}

/// A bug of the C++ firmware, kept: after a failed start the dialog's answers still belong to pairing.
#[test]
fn after_a_failed_pairing_start_the_delete_dialog_starts_pairing_as_in_cpp() {
    let _g = fake::start();
    let app = app();
    app.state().invoke_boards_pair_new();
    app.ui.run_pending();
    app.accept();
    app.operate_with("Starting ESP-NOW...", Err(EspErr::FAIL));
    assert_eq!(app.state().get_operation_error(), FAILED);
    app.state().set_operation_error("".into());
    app.state().invoke_delete_board(0);
    app.ui.run_pending();
    app.accept();
    app.assert_busy("Starting ESP-NOW...");
    assert_eq!(settings_get_pairing().device_count, 3);
}
