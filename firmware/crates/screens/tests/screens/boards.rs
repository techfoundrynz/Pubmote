//! The Boards screen: list, selection, removal and the choice of a protocol.
use super::support::*;
use pm_control::{
    boards::{settings_get_active_comms_mode, settings_get_board_comms_mode},
    comms::{CommsType, comms_get_active_type, comms_select_driver},
    connection::*,
};
use pm_hal::{EspErr, NvsValue, Pool, ResetReason, exec::block_on, fake, system};
use pm_settings::{records::settings_flush, state::*};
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

/// The dialog that asks for a restart, with this message.
#[track_caller]
fn assert_asks_for_restart(app: &App, message: &str) {
    assert_eq!(app.dialog().as_deref(), Some("Restart Remote"));
    let state = app.state();
    assert_eq!(state.get_confirm_dialog_message(), message);
    assert_eq!(
        (state.get_confirm_dialog_confirm_text(), state.get_confirm_dialog_cancel_text()),
        ("Restart".into(), "Cancel".into())
    );
}
/// What the next start finds.
fn note() -> Option<u32> {
    fake::system::set_reset_reason(ResetReason::Software);
    system::take_restart_note()
}

/// Too little for a second radio: the largest block is too small.
fn split_the_memory() {
    fake::heap::set_sizes(Pool::Internal, 80 << 10, 9 << 10);
}

#[test]
fn a_board_with_the_other_protocol_needs_a_restart_without_memory() {
    let _g = fake::start();
    split_the_memory();
    for (first, other, message) in [
        (0, 1, "This board uses Bluetooth. Restart the remote to connect to it?"),
        (1, 0, "This board uses ESP-NOW. Restart the remote to connect to it?"),
    ] {
        let app = App::with(|s| pair(s, &[board(0x11, 6), board(0x22, 0x80)], first));
        let kind = settings_get_board_comms_mode(first);
        block_on(comms_select_driver(kind)).unwrap();
        app.open(Screen::Boards);
        radio_calls();
        // "Cancel" changes nothing.
        app.state().invoke_select_board(other);
        assert_asks_for_restart(&app, message);
        app.reject();
        assert_eq!(app.dialog(), None);
        app.assert_idle();
        app.assert_screen(Screen::Boards);
        assert_eq!(settings_get_pairing().default_index, first);

        app.state().invoke_select_board(other);
        assert_asks_for_restart(&app, message);
        app.accept();
        assert_eq!(app.dialog(), None);
        app.operate("Restarting...").unwrap();
        assert_eq!(i32::from(settings_get_pairing().default_index), other);
        // The next start does the rest.
        assert_eq!(comms_get_active_type(), kind);
        assert!(!radio_calls().iter().any(|call| call.starts_with("connect")));
        assert_eq!(note(), None);
    }
}

#[test]
fn removing_the_active_board_restarts_without_memory_for_the_next_one() {
    let _g = fake::start();
    split_the_memory();
    let app = App::with(|s| pair(s, &[board(0x11, 6), board(0x22, 0x80)], 0));
    app.open(Screen::Boards);
    radio_calls();
    app.state().invoke_delete_board(0);
    app.ui.run_pending();
    app.accept();
    app.operate("Removing board...").unwrap();
    app.operate("Restarting...").unwrap();
    assert_eq!(settings_get_pairing().device_count, 1);
    assert_eq!(settings_get_active_comms_mode(), CommsType::Ble);
    assert!(!radio_calls().iter().any(|call| call.starts_with("connect")));
}

#[test]
fn removing_the_last_bluetooth_board_ends_its_link() {
    let _g = fake::start();
    let app = App::with(|s| pair(s, &[board(0x22, 0x80)], 0));
    block_on(comms_select_driver(CommsType::Ble)).unwrap();
    app.open(Screen::Boards);
    radio_calls();
    app.state().invoke_delete_board(0);
    app.ui.run_pending();
    app.accept();
    app.operate("Removing board...").unwrap();
    app.assert_idle();
    assert_eq!(comms_get_active_type(), CommsType::Ble);
    assert!(radio_calls().contains(&"disconnect a001020bcd22".to_string()));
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

#[test]
fn pairing_with_the_other_protocol_goes_on_after_a_restart_without_memory() {
    let _g = fake::start();
    split_the_memory();
    for (running, message, kind) in [
        (CommsType::Espnow, "Pairing over Bluetooth needs a restart. Restart now?", CommsType::Ble),
        (CommsType::Ble, "Pairing over ESP-NOW needs a restart. Restart now?", CommsType::Espnow),
    ] {
        // Also on a remote without boards.
        let app = App::new();
        block_on(comms_select_driver(running)).unwrap();
        app.open(Screen::Boards);
        for restart in [false, true] {
            app.state().invoke_boards_pair_new();
            assert_eq!(app.dialog().as_deref(), Some("Pair New Board"));
            if kind == CommsType::Ble {
                app.reject()
            } else {
                app.accept()
            }
            assert_asks_for_restart(&app, message);
            if !restart {
                app.reject();
                assert_eq!(app.dialog(), None);
                app.assert_idle();
                assert_eq!(note(), None);
                continue;
            }
            app.accept();
            app.operate("Restarting...").unwrap();
            assert_eq!(note(), Some(if kind == CommsType::Ble { 0x5041_4901 } else { 0x5041_4900 }));
            assert_eq!(comms_get_active_type(), running);
        }
    }
}

/// "Delete Board" and "Pair New Board" share one dialog. Each must act on its own question.
#[test]
fn delete_and_pair_never_get_the_answers_of_each_other() {
    let _g = fake::start();
    let app = app();
    app.state().invoke_delete_board(1);
    assert_eq!(app.dialog().as_deref(), Some("Delete Board"));
    app.reject();
    assert_eq!(app.dialog(), None);
    app.assert_idle();

    // A failed radio switch leaves the user on this page
    for (ble, message) in [(false, "Starting ESP-NOW..."), (true, "Starting Bluetooth...")] {
        app.state().invoke_boards_pair_new();
        assert_eq!(app.dialog().as_deref(), Some("Pair New Board"));
        if ble {
            app.reject()
        } else {
            app.accept()
        }
        app.operate_with(message, Err(EspErr::FAIL));
        app.state().set_operation_error("".into());
        assert_eq!(app.dialog(), None);
        app.assert_screen(Screen::Boards);

        // "Cancel" must not start pairing
        app.state().invoke_delete_board(1);
        app.ui.run_pending();
        app.reject();
        assert_eq!(app.dialog(), None);
        app.assert_idle();
        assert_eq!(settings_get_pairing().device_count, 3);
    }

    // "Delete" must delete, and not start pairing
    app.state().invoke_delete_board(1);
    app.ui.run_pending();
    app.accept();
    app.operate("Removing board...").unwrap();
    app.ui.run_pending();
    app.assert_screen(Screen::Boards);
    assert_eq!(list(&app).iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["0B:CD:11", "0B:CD:33"]);

    // Two quick taps: the board named last is the one that goes
    app.state().invoke_delete_board(0);
    app.state().invoke_delete_board(1);
    app.ui.run_pending();
    assert!(app.state().get_confirm_dialog_message().ends_with("0B:CD:33?"));
    app.accept();
    app.operate("Removing board...").unwrap();
    app.ui.run_pending();
    assert_eq!(list(&app).iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["0B:CD:11"]);

    // Deleting does not break pairing
    app.state().invoke_boards_pair_new();
    app.ui.run_pending();
    app.accept();
    app.operate("Starting ESP-NOW...").unwrap();
    app.assert_screen(Screen::Pairing);
}
