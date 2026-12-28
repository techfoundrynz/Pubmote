//! The Menu screen: labels, quick settings, the link and power off.
use super::support::*;
use pm_app::{
    modules::{settings_state::*, settings_types::*, stats::stats_update},
    remote::{
        connection::*,
        display::{display_get_hbm, display_supports_hbm},
        led::led_is_supported,
        powermanagement::power_management_enter_shipping_mode,
    },
};
use pm_board::{IMU_ENABLED, PMU_SY6970};
use pm_hal::{EspErr, fake};
use pm_ui::Screen;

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
fn quick_settings_change_at_once_and_are_saved_later() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Menu);
    let state = app.state();
    assert!(!state.get_pocket_mode_active());
    state.invoke_menu_pocket_mode();
    assert!(state.get_pocket_mode_active());
    assert_eq!(settings_get_device().pocket_mode, PocketMode::Enabled);

    let (imu, hbm) = (IMU_ENABLED, display_supports_hbm());
    assert_eq!(state.get_dimming_mode_supported(), imu || hbm);
    assert_eq!(state.get_dimming_mode_label(), "Off");
    let mut labels = vec![];
    if imu {
        labels.extend(["50%", "Screen off"]);
    }
    if imu && hbm {
        labels.push("HBM raised");
    }
    if hbm {
        labels.push("HBM always");
    }
    for label in labels.into_iter().chain(["Off"]) {
        state.invoke_menu_toggle_dimming();
        assert_eq!(state.get_dimming_mode_label(), label);
        assert_eq!(display_get_hbm(), label == "HBM always");
    }

    let led = settings_get_device().led_mode;
    state.invoke_menu_toggle_led();
    assert_eq!(state.get_led_mode_supported(), led_is_supported());
    assert_eq!(settings_get_device().led_mode != led, led_is_supported());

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
