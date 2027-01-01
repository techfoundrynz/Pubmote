//! The Stats screen: dimming by the pose, taps, the stick, and the display of telemetry.
use super::support::*;
use pm_board::IMU_ENABLED;
use pm_control::{
    connection::*,
    input_router::*,
    receiver::{RSSI_NONE, receiver_start},
    stats::*,
};
use pm_core::{
    protocol::{PROTOCOL_BOARD_DATA_BYTES, command::REM_SET_CORE_DATA},
    telemetry_types::*,
};
use pm_hal::{NvsValue, fake};
use pm_screens::{
    display::{display_get_bl_level, display_get_hbm, display_set_bl_level, display_supports_hbm},
    screens::stats_screen::{handle_imu_gesture, stats_screen_refresh_brightness},
    ui_operation::{ui_processing_begin, ui_processing_end},
};
use pm_services::{
    imu::ImuGesture::{self, Lowered, Raised},
    sleep_timer::{self, sleep_timer_init},
};
use pm_settings::{state::*, types::*};
use pm_ui::Screen;

fn pose(app: &App, gesture: ImuGesture, ms: i64) {
    fake::time::advance_ms((ms - pm_hal::time::now_ms()).try_into().expect("time runs forward"));
    handle_imu_gesture(gesture);
    app.ui.run_pending();
}
/// Brightness and HBM must be this with an IMU, and `without` without one.
#[track_caller]
fn assert_light(with_imu: (u8, bool), without: (u8, bool)) {
    assert_eq!((display_get_bl_level(), display_get_hbm()), if IMU_ENABLED { with_imu } else { without });
}

#[test]
fn dimming_follows_the_pose_and_never_outlives_the_screen() {
    let _g = fake::start();
    let app = App::with(|s| s.device.dimming_mode = DimmingMode::Dim);
    // The test's clock starts after the boot animation.
    let t0 = pm_hal::time::now_ms() + 1000;
    fake::time::advance_ms(1000);
    app.open(Screen::Stats);
    assert_light((100, false), (200, false));
    pose(&app, Raised, t0 + 50);
    assert_light((200, false), (200, false));
    pose(&app, Lowered, t0 + 100);
    assert_light((200, false), (200, false)); // Debounce both directions.
    pose(&app, Lowered, t0 + 550);
    assert_light((100, false), (200, false));
    settings_set_bl_level(101);
    stats_screen_refresh_brightness();
    assert_light((50, false), (101, false)); // Use new saved level immediately.
    settings_set_dimming_mode(DimmingMode::ScreenOff);
    stats_screen_refresh_brightness();
    assert_light((0, false), (101, false));
    pose(&app, Raised, t0 + 1600);
    assert_light((101, false), (101, false));
    pose(&app, Lowered, t0 + 2100);
    assert_light((0, false), (101, false));

    app.state().set_show_confirm_dialog(true);
    pose(&app, Lowered, t0 + 2150);
    assert_light((101, false), (101, false)); // Dialogs bypass debounce and remain readable.
    app.state().set_show_confirm_dialog(false);
    settings_set_pocket_mode(PocketMode::Enabled);
    pose(&app, Lowered, t0 + 2200);
    assert_light((101, false), (101, false));
    settings_set_pocket_mode(PocketMode::Disabled);
    ui_processing_begin("Busy");
    pose(&app, Lowered, t0 + 2250);
    assert_light((101, false), (101, false));
    ui_processing_end(None);
    app.ui.advance_ms(500);
    let t0 = t0 + 1000;
    settings_set_dimming_mode(DimmingMode::Off);
    stats_screen_refresh_brightness();
    assert_light((101, false), (101, false));
    settings_set_dimming_mode(DimmingMode::ScreenOff);
    stats_screen_refresh_brightness();

    // Work queued by the old Stats session.
    handle_imu_gesture(Raised);
    app.state().set_screen(Screen::Charge);
    app.ui.run_pending();
    assert_light((101, false), (101, false));
    display_set_bl_level(0); // Charging's independent timeout must not be overwritten.
    stats_screen_refresh_brightness();
    app.ui.run_pending();
    assert_eq!(display_get_bl_level(), 0);
    app.open(Screen::Stats);
    handle_imu_gesture(Raised);
    pm_screens::screens::stats_screen::teardown_stats_properties();
    pm_screens::screens::stats_screen::setup_stats_properties(); // A callback from before is discarded.
    app.ui.run_pending();
    assert_light((0, false), (101, false));
    app.open(Screen::Menu);
    assert_light((101, false), (101, false));
    pose(&app, Lowered, t0 + 3000);
    assert_light((101, false), (101, false));
    assert_eq!(settings_get_device().bl_level, 101); // Temporary overrides never change saved brightness.

    settings_set_dimming_mode(DimmingMode::Off);
    settings_set_hbm_mode(HbmMode::Raised);
    app.open(Screen::Stats);
    assert_light((101, false), (101, false));
    let hbm = display_supports_hbm();
    pose(&app, Raised, t0 + 4000);
    assert_light((101, hbm), (101, false));
    pose(&app, Lowered, t0 + 4500);
    assert_light((101, false), (101, false));
    pose(&app, Raised, t0 + 5000);
    app.state().set_show_confirm_dialog(true);
    pose(&app, Raised, t0 + 5050);
    assert_light((101, false), (101, false)); // Dialog suppresses automatic HBM immediately.
    app.state().set_show_confirm_dialog(false);
    settings_set_hbm_mode(HbmMode::Always);
    stats_screen_refresh_brightness();
    assert_light((101, hbm), (101, hbm)); // Permanent HBM does not require an IMU.
    pose(&app, Lowered, t0 + 6000);
    assert_light((101, hbm), (101, hbm));
    app.open(Screen::Menu);
    assert_light((101, hbm), (101, hbm)); // Permanent mode survives leaving Stats.
    app.open(Screen::Stats);
    settings_set_dimming_mode(DimmingMode::Dim);
    stats_screen_refresh_brightness();
    assert_light((50, false), (101, hbm)); // Lowered: dark wins over bright.
    pose(&app, Raised, t0 + 7000);
    assert_light((101, hbm), (101, hbm));
}

#[test]
fn a_raise_keeps_the_remote_awake_only_if_the_brightness_follows_it() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    sleep_timer_init(|| {});
    sleep_timer::fake::AUTO_OFF_MS.set(Some(60_000));
    let deadline = sleep_timer::fake::deadline_us;
    let moved = |act: &dyn Fn()| {
        fake::time::advance_ms(10);
        let before = deadline();
        act();
        app.ui.run_pending();
        deadline() != before
    };
    assert!(!moved(&|| handle_imu_gesture(Raised)));
    settings_set_dimming_mode(DimmingMode::Dim);
    assert!(moved(&|| handle_imu_gesture(Raised)));
    assert!(!moved(&|| handle_imu_gesture(Lowered)));
    settings_set_dimming_mode(DimmingMode::Off);
    settings_set_hbm_mode(HbmMode::Always);
    assert!(!moved(&|| handle_imu_gesture(Raised)));
    settings_set_hbm_mode(HbmMode::Raised);
    assert!(moved(&|| handle_imu_gesture(Raised)));
    assert!(moved(&|| handle_imu_gesture(ImuGesture::DoubleTap)));
    settings_set_pocket_mode(PocketMode::Enabled);
    assert!(!moved(&|| handle_imu_gesture(Raised)));
    sleep_timer::fake::AUTO_OFF_MS.set(None);
}

fn telemetry(speed: f32, state: i32, switch: i32) -> BoardTelemetry {
    BoardTelemetry {
        speed,
        duty_cycle: 42,
        battery_voltage: 63.25,
        battery_percentage: 77,
        trip_distance: 1530.0,
        motor_temp: 40.0,
        controller_temp: 35.0,
        state,
        switch_state: switch,
        ..Default::default()
    }
}

/// Long enough for the dials to settle.
fn reading(speed: f32, state: i32, switch: i32, timestamp: i64) {
    fake::time::advance_ms(1000);
    stats_publish_board(&telemetry(speed, state, switch), timestamp);
    stats_update();
}

#[test]
fn telemetry_is_shown_and_updates_are_dropped_while_one_waits() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    let state = app.state();
    assert_eq!(state.get_connection_state_label(), "Disconnected");
    connection_update_state(ConnectionState::Connected);
    app.ui.run_pending();
    reading(20.0, BoardState::RunningTiltback as i32, SwitchState::Both as i32, 1);
    app.ui.run_pending();
    assert_eq!((state.get_speed().as_str(), state.get_speed_unit().as_str()), ("20", "KPH"));
    assert_eq!(state.get_board_battery(), "77%");
    assert_eq!(state.get_secondary_stat_left_value(), "42%");
    assert_eq!(state.get_secondary_stat_left_label(), "DUTY");
    assert_eq!(state.get_board_state_message(), "TILTBACK");
    assert!(state.get_left_pad() && state.get_right_pad() && state.get_is_connected());
    assert_eq!(state.get_speed_fraction(), 0.5); // Of the first scale of 40.

    // Only the first of several updates in one frame is shown.
    reading(9.94, 0, SwitchState::Left as i32, 2);
    for i in 0..5 {
        assert!(!logged("stats updates dropped"), "{i}");
        stats_publish_board(&telemetry(30.0, 0, 0), 3);
        stats_update();
    }
    assert!(logged("stats updates dropped"));
    app.ui.run_pending();
    assert_eq!(state.get_speed(), "9.9");
    assert!(state.get_left_pad() && !state.get_right_pad());
    reading(30.0, 0, 0, 3);
    app.ui.run_pending();
    assert_eq!(state.get_speed(), "30");

    // The scale grows with the top speed and stays.
    for (speed, fraction) in [(80.0, 1.0), (40.0, 0.5)] {
        reading(speed, 0, 0, 4);
        app.ui.run_pending();
        assert_eq!(state.get_speed_fraction(), fraction);
    }

    // A short peak is shown even if its frame is dropped.
    let peak = BoardTelemetry { battery_utilization: -90, ..telemetry(40.0, 0, 0) };
    reading(40.0, 0, 0, 5);
    stats_publish_board(&peak, 6);
    stats_update();
    stats_publish_board(&telemetry(40.0, 0, 0), 7);
    app.ui.run_pending();
    fake::time::advance_ms(10);
    stats_update();
    app.ui.run_pending();
    assert!(state.get_utilization_fraction() > 0.85);

    // Without a link the values show at once: no later reading would finish the movement.
    connection_update_state(ConnectionState::Reconnecting);
    app.ui.run_pending();
    stats_publish_board(&telemetry(0.0, BoardState::RunningTiltback as i32, 0), 8);
    stats_update();
    app.ui.run_pending();
    assert_eq!(state.get_connection_state_label(), "Reconnecting");
    assert_eq!((state.get_speed().as_str(), state.get_speed_fraction()), ("0.0", 0.0));
    assert_eq!(state.get_board_state_message(), ""); // Old news.
}

#[test]
fn taps_change_the_shown_values_and_save_them_later() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    stats_publish_board(&telemetry(0.0, 0, 0), 1);
    let state = app.state();
    state.invoke_board_battery_clicked();
    app.ui.run_pending();
    assert_eq!(state.get_board_battery(), "63.2V");
    for (value, label) in [("40C|35C", "TEMP"), ("1.5km", "TRIP"), ("42%", "DUTY"), ("40C|35C", "TEMP")] {
        state.invoke_secondary_stat_left_clicked();
        app.ui.run_pending();
        assert_eq!(state.get_secondary_stat_left_value(), value);
        assert_eq!(state.get_secondary_stat_left_label(), label);
    }
    app.ui.advance_ms(749);
    assert_eq!(work_count(), 0);
    app.ui.advance_ms(1);
    assert_eq!(work_count(), 1); // One write for all taps.
    assert!(!state.get_processing()); // Without the overlay.
    run_work().unwrap();
    let saved = |key: &str| fake::nvs::dump().into_iter().find(|((_, k), _)| k == key).map(|(_, v)| v);
    assert_eq!(saved("battery_display"), Some(NvsValue::U32(BatteryDisplay::Voltage as u32)));
    assert_eq!(saved("sec_stat_disp"), Some(NvsValue::U32(SecondaryStat::Temps as u32)));

    // Leaving the screen saves at once.
    app.ui.run_pending();
    state.invoke_board_battery_clicked();
    app.open(Screen::Menu);
    assert_eq!(work_count(), 1);
}

#[test]
fn the_stick_drives_the_board_and_a_double_press_opens_the_menu() {
    let _g = fake::start();
    let app = App::with(|s| s.device.double_press_action = DoublePressAction::OpenMenu);
    app.open(Screen::Stats);
    // Only after the stick was seen at rest.
    input_router_poll_stick(0.0, 1.0);
    assert!(!input_router_forwards_to_board());
    input_router_poll_stick(0.0, 0.0);
    assert!(input_router_forwards_to_board());
    for action in [InputAction::StickUp, InputAction::StickDown, InputAction::StickLeft, InputAction::StickRight] {
        assert!(!input_router_dispatch(action));
    }
    // Overlays get it first.
    app.state().set_operation_error("Failed".into());
    assert!(input_router_dispatch(InputAction::DoublePress));
    app.ui.run_pending();
    app.assert_screen(Screen::Stats);
    app.state().set_operation_error("".into());
    input_router_dispatch(InputAction::DoublePress);
    app.assert_screen(Screen::Menu);
    assert!(!input_router_forwards_to_board());

    settings_set_double_press_action(DoublePressAction::None);
    app.open(Screen::Stats);
    input_router_dispatch(InputAction::DoublePress);
    app.assert_screen(Screen::Stats);
    app.state().invoke_stats_swiped_down();
    app.assert_screen(Screen::Menu);
    app.state().invoke_menu_back();
    app.assert_screen(Screen::Stats);
}

#[test]
fn the_roles_of_the_other_buttons() {
    let _g = fake::start();
    let app = App::with(|s| {
        s.device.double_press_action = DoublePressAction::None; // Does not matter for them.
        s.device.secondary_stat_display = SecondaryStat::Distance;
    });
    app.open(Screen::Stats);
    let press = |action| {
        assert!(input_router_dispatch(action));
        app.ui.run_pending();
    };
    press(InputAction::NextStat);
    assert_eq!(settings_get_device().secondary_stat_display, SecondaryStat::Duty);
    press(InputAction::NextStat);
    assert_eq!(settings_get_device().secondary_stat_display, SecondaryStat::Temps);
    // Overlays get it first.
    app.state().set_operation_error("Failed".into());
    press(InputAction::Menu);
    app.assert_screen(Screen::Stats);
    app.state().set_operation_error("".into());
    press(InputAction::Menu);
    app.assert_screen(Screen::Menu);
    assert!(!input_router_dispatch(InputAction::NextStat));
}

#[test]
fn the_signal_is_shown_only_while_connected() {
    let _g = fake::start();
    let paired = board(0x11, 6);
    let app = App::with(|s| pair(s, &[paired], 0));
    receiver_start().unwrap();
    connection_start().unwrap();
    app.open(Screen::Stats);
    app.ui.advance_ms(20);
    let mut packet = [0; 2 + PROTOCOL_BOARD_DATA_BYTES];
    packet[..2].copy_from_slice(&[169, REM_SET_CORE_DATA]);
    packet[2..6].copy_from_slice(&paired.secret_code.to_be_bytes());
    let receive = |rssi| {
        RECV.get().unwrap()(&paired.mac, &packet, 6, rssi);
        app.ui.advance_ms(40);
        stats_update(); // As the battery does.
        app.ui.run_pending();
        (connection_get_state(), app.state().get_rssi())
    };
    for _ in 0..2 {
        connection_connect_to_default_peer();
        assert_eq!(receive(-60), (ConnectionState::Connected, -60));
        assert_eq!(receive(-80), (ConnectionState::Connected, -80));
        connection_update_state(ConnectionState::Disconnected);
        assert_eq!(receive(-50), (ConnectionState::Disconnected, RSSI_NONE)); // The board still sends.
    }
}
