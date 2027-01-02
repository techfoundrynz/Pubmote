//! The Menu screen: labels, quick settings, the link and power off.
use super::support::*;
use pm_board::PMU_SY6970;
use pm_control::{connection::*, receiver::receiver_start, stats::*, transmitter::transmitter_start};
use pm_core::protocol::{command::*, lock::*};
use pm_hal::{EspErr, fake, time::now_ms};
use pm_services::powermanagement::power_management_enter_shipping_mode;
use pm_settings::{state::*, types::*};
use pm_ui::{Screen, slint::platform::Key};

#[test]
fn the_link_button_follows_the_connection() {
    let _g = fake::start();
    let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
    app.open(Screen::Menu);
    let state = app.state();
    assert!(state.get_menu_show_connect());
    assert_eq!(state.get_menu_connect_label(), "Connect");
    for (link, label) in [
        (ConnectionState::Connecting, "Disconnect"),
        (ConnectionState::Connected, "Disconnect"),
        (ConnectionState::Reconnecting, "Disconnect"),
        (ConnectionState::Disconnected, "Connect"),
    ] {
        connection_update_state(link);
        stats_update();
        stats_update(); // Telemetry without a change of state costs nothing.
        app.ui.run_pending();
        assert_eq!((state.get_menu_connect_label().as_str(), state.get_connection_state()), (label, link as i32));
    }

    radio_calls();
    connection_set_auto_reconnect(false);
    state.invoke_menu_connect();
    app.operate("Connecting to board...").unwrap();
    app.assert_screen(Screen::Stats);
    assert!(connection_get_auto_reconnect());
    // The receiver task may already look on the next channel.
    assert_eq!(radio_calls()[0], "connect a001020bcd11 6");
    assert_eq!(connection_get_state(), ConnectionState::Connecting);

    app.open(Screen::Menu);
    radio_calls();
    state.invoke_menu_connect();
    app.operate("Disconnecting...").unwrap();
    app.assert_screen(Screen::Stats);
    assert!(!connection_get_auto_reconnect());
    assert_eq!(connection_get_state(), ConnectionState::Disconnected);
    assert_eq!(radio_calls().last().unwrap(), "disconnect a001020bcd11");

    // Unpaired remotes have nothing to connect to.
    connection_update_pairing_state(PairingState::Unpaired);
    app.open(Screen::Menu);
    assert!(!state.get_menu_show_connect());
}

#[test]
fn pocket_mode_changes_at_once_and_is_saved_later() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Menu);
    let state = app.state();
    assert!(!state.get_pocket_mode_active());
    state.invoke_menu_pocket_mode();
    assert!(state.get_pocket_mode_active());
    assert_eq!(settings_get_device().pocket_mode, PocketMode::Enabled);

    app.ui.advance_ms(749);
    assert_eq!(work_count(), 0);
    app.ui.advance_ms(1);
    assert_eq!(work_count(), 1);
    run_work().unwrap();
    let stored = fake::nvs::dump();
    assert!(stored.iter().any(|((_, key), value)| key == "pocket_mode" && *value == pm_hal::NvsValue::U32(1)));
}

#[test]
fn a_failed_quiet_save_is_reported() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Menu);
    fake::nvs::fail_writes(Some(EspErr::FAIL));
    app.state().invoke_menu_pocket_mode();
    app.open(Screen::Stats); // Saves at once.
    assert_eq!(work_count(), 1);
    assert!(run_work().is_err());
    app.ui.run_pending();
    assert_eq!(app.state().get_operation_error(), "The setting could not be saved. Please try again.");
}

#[test]
fn power_off_asks_first() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Menu);
    app.state().invoke_menu_shutdown();
    assert_eq!(app.dialog().as_deref(), Some("Power Off"));
    assert_eq!(app.state().get_confirm_dialog_message(), "Are you sure you want to turn off the remote?");
    assert_eq!(app.state().get_confirm_dialog_confirm_text(), "Shutdown");
    app.reject();
    assert_eq!(app.dialog(), None);
    app.accept();
    app.assert_idle();

    app.state().invoke_menu_shutdown();
    app.ui.run_pending();
    app.accept();
    app.operate("Shutting down...").unwrap();
    // The overlay stays until the power is off.
    app.ui.advance_ms(5000);
    assert!(app.state().get_processing());
    if PMU_SY6970 {
        // The power task has the order, so it takes no other one.
        assert_eq!(power_management_enter_shipping_mode(), Err(EspErr::INVALID_STATE));
    }
}

#[test]
fn leaving_the_menu_forgets_the_power_off_question() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Menu);
    app.state().invoke_menu_shutdown();
    app.ui.run_pending();
    app.open(Screen::Settings);
    app.accept();
    app.assert_idle();
    app.open(Screen::Menu);
    app.accept();
    app.assert_idle();
}

#[test]
fn every_button_opens_its_screen() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Menu);
    app.state().invoke_open_settings();
    app.assert_screen(Screen::Settings);
    app.open(Screen::Menu);
    app.state().invoke_open_about();
    app.assert_screen(Screen::About);
    app.open(Screen::Menu);
    app.state().invoke_open_pairing();
    app.assert_screen(Screen::Boards);
}

/// A connected board with this state of its lock. `None`: an old version, which never answers.
struct Board {
    app: App,
    lock: Option<u8>,
    actions: Vec<u8>,
}
impl Board {
    fn new(lock: Option<u8>) -> Board {
        let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
        receiver_start().unwrap();
        transmitter_start().unwrap();
        connection_update_state(ConnectionState::Connected);
        app.open(Screen::Stats);
        SENT.lock().unwrap().clear();
        let mut board = Board { app, lock, actions: vec![] };
        board.run(600);
        board
    }
    fn run(&mut self, ms: i64) {
        for _ in 0..ms / 20 {
            stats_publish_board(&Default::default(), now_ms());
            stats_update();
            self.app.ui.advance_ms(20);
            for packet in core::mem::take(&mut *SENT.lock().unwrap()) {
                if let &[REM_SET_LOCK, a, b, c, d, sequence, action] = &packet[..]
                    && let Some(lock) = &mut self.lock
                {
                    *lock = match action {
                        1 if *lock != RIDING => LOCKED,
                        2 => 0,
                        _ => *lock,
                    };
                    self.actions.extend((action != 0).then_some(action));
                    let answer = [169, REM_LOCK, d, c, b, a, sequence, *lock];
                    RECV.get().unwrap()(&board(0x11, 6).mac, &answer, 6, -50);
                }
            }
        }
    }
    /// The entry in the menu and the message on the Stats page.
    fn shown(&self) -> (bool, String, String) {
        let s = self.app.state();
        (s.get_menu_show_lock(), s.get_menu_lock_label().into(), s.get_board_state_message().into())
    }
}
#[test]
fn the_menu_locks_the_board() {
    let _g = fake::start();
    let mut b = Board::new(Some(0));
    b.app.open(Screen::Menu);
    b.run(600);
    assert_eq!(b.shown(), (true, "Off".into(), "".into()));
    for (key, label, actions) in [(Key::Return, "On", &[1][..]), (Key::Return, "Off", &[1, 2][..])] {
        for _ in 0..if label == "On" { 3 } else { 0 } {
            b.app.ui.key(Key::Tab); // The mark on Connect, Pocket mode, Board lock
            b.run(200);
        }
        b.app.ui.key(key);
        assert_eq!(b.shown().1, "...");
        b.run(400);
        assert_eq!((b.shown().1.as_str(), &b.actions[..]), (label, actions));
    }
    for (lock, label, message) in [(LOCKED, "On", "LOCKED"), (MOVED, "On", "MOVED"), (ALARM, "Alarm", "ALARM")] {
        b.lock = Some(lock);
        b.run(1200);
        assert_eq!(b.shown().1, label);
        b.app.open(Screen::Stats);
        b.run(600);
        assert_eq!(b.shown().2, message);
        b.app.open(Screen::Menu);
    }
    connection_update_state(ConnectionState::Reconnecting);
    b.app.ui.advance_ms(300);
    assert!(!b.shown().0);
}
#[test]
fn a_board_that_does_not_lock_is_reported() {
    let _g = fake::start();
    let mut b = Board::new(Some(RIDING));
    b.app.open(Screen::Menu);
    b.app.state().invoke_menu_board_lock();
    b.run(400);
    assert_eq!(b.app.state().get_operation_error(), "Get off the board first.");
    b.app.state().set_operation_error("".into());
    b.lock = Some(0);
    b.run(1200);
    b.lock = None;
    b.app.state().invoke_menu_board_lock();
    b.run(4400);
    assert_eq!(b.app.state().get_operation_error(), "The board could not be locked.");
    assert_eq!(b.shown().1, "Off");
    drop(b);

    for lock in [None, Some(NO_VEHICLE)] {
        let mut b = Board::new(lock);
        b.app.open(Screen::Menu);
        b.run(1200);
        assert!(!b.shown().0);
    }
}
