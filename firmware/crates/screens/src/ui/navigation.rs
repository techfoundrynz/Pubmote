//! Screen changes, stick and button navigation, and the callbacks of the window.
use crate::ui::{
    color_utils::generate_color_slider_track,
    device_preferences::ui_apply_theme,
    screen_status::{cached_active_screen, set_cached_active_screen},
    slint_window::{get_slint_window, ui_display_ready},
};
use crate::{
    display::event_loop::invoke_from_event_loop,
    screens::{
        about_screen::*, bms_screen::*, board_lights_screen::*, boards_screen::*, charge_screen::*, extras_screen::*,
        game_screen::*, games_screen::*, input_calibration_screen::*, inputs_screen::*, menu_screen::*,
        motion_screen::*, pairing_screen::*, settings_screen::*, stats_screen::*, update_screen::*, wifi_screen::*,
    },
    ui_operation::ui_processing_active,
};
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use pm_control::{
    input_router::*,
    remoteinputs::{
        input_pins_button_enabled, input_pins_joystick_enabled, input_pins_x_enabled, input_pins_y_enabled,
    },
};
use pm_core::haptic::HapticFeedbackPattern;
use pm_hal::ResetReason;
use pm_services::{
    haptic::{haptic_tap, haptic_tick},
    powermanagement::power_management_take_shipping_error,
};
use pm_settings::{
    input_state::settings_calibration_needed,
    state::{settings_get_calibration, settings_get_pins, settings_snapshot},
};
use pm_ui::{
    AppWindow, ColorSliderGenerator, Haptics, Navigation, Screen, UiState,
    slint::{
        ComponentHandle, SharedString,
        platform::{Key, WindowEvent},
    },
};

const STICK_REPEAT: InputRepeat = InputRepeat { delay_ms: 750, interval_ms: 500 };

/// One key press and release, straight to the window. UI task only.
fn send_key(window: &AppWindow, key: Key, press: bool, release: bool) {
    let text: SharedString = key.into();
    if press {
        window.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    }
    if release {
        window.window().dispatch_event(WindowEvent::KeyReleased { text });
    }
}
fn post_input(input: impl FnOnce(&AppWindow) + Send + 'static) {
    // Buttons init before the display; there is nothing to post to before the platform exists.
    if !ui_display_ready() {
        return;
    }
    invoke_from_event_loop(move || {
        if let Some(window) = get_slint_window()
            && !ui_processing_active()
        {
            input(&window);
        }
    });
}
fn post_key_event(key: Key, press: bool, release: bool) {
    post_input(move |window| send_key(window, key, press, release));
}
fn nav_dispatch_key(key: Key) {
    post_key_event(key, true, true);
}
/// The current key has moved the focus or changed a value. UI task only.
static STEPPED: AtomicBool = AtomicBool::new(false);
/// One step of the stick. It is felt once if it did something, even if it passed several items on the way.
fn nav_step(key: Key) {
    // Without a calibration, the stick may rest off its middle.
    if settings_calibration_needed(&settings_get_pins(), &settings_get_calibration()) {
        return;
    }
    post_input(move |window| {
        STEPPED.store(false, SeqCst);
        send_key(window, key, true, true);
        if STEPPED.load(SeqCst) {
            haptic_tick();
        }
    });
}
fn nav_focus_next() {
    nav_step(if input_pins_x_enabled() { Key::DownArrow } else { Key::Tab });
}
fn nav_focus_previous() {
    nav_step(if input_pins_x_enabled() { Key::UpArrow } else { Key::Backtab });
}
fn nav_left() {
    nav_step(Key::LeftArrow);
}
fn nav_right() {
    nav_step(Key::RightArrow);
}
fn nav_back() {
    nav_dispatch_key(Key::Escape);
}
/// Input workers post key events to the UI event loop.
pub fn ui_dispatch_activate() {
    nav_dispatch_key(Key::Return);
}
pub fn ui_dispatch_activate_edge(pressed: bool) {
    post_key_event(Key::Return, pressed, !pressed);
}

fn set_screen(screen: Screen) {
    if let Some(window) = get_slint_window() {
        window.global::<UiState>().set_screen(screen);
    }
}

fn screen_changed(screen: Screen) {
    let prev = cached_active_screen();
    if prev != screen && ui_processing_active() {
        set_screen(prev);
        return;
    }
    let destination = screen as i32;
    if prev != screen
        && match prev {
            Screen::Wifi => wifi_screen_prepare_exit(destination),
            Screen::Update => update_screen_prepare_exit(destination),
            Screen::Pairing => pairing_screen_prepare_exit(destination),
            Screen::Game => game_screen_prepare_exit(destination),
            _ => false,
        }
    {
        set_screen(prev);
        return;
    }
    set_cached_active_screen(screen);
    if prev == screen {
        return;
    }
    // Exit hooks
    match prev {
        Screen::Charge => teardown_charge_properties(),
        Screen::Wifi => teardown_wifi_properties(),
        Screen::Stats => teardown_stats_properties(),
        Screen::Pairing => teardown_pairing_properties(),
        Screen::Boards => teardown_boards_properties(),
        Screen::Menu => teardown_menu_properties(),
        Screen::Game => teardown_game_properties(),
        Screen::Extras => teardown_extras_properties(),
        Screen::About => teardown_about_properties(),
        Screen::Inputs | Screen::Button => teardown_inputs_properties(),
        Screen::StickCurve => save_stick_curve(),
        Screen::MotionDetails => teardown_motion_properties(),
        Screen::Display | Screen::Settings | Screen::Sound | Screen::Choice => teardown_settings_properties(),
        Screen::ThemeColor => teardown_theme_color_properties(),
        _ => {}
    }
    // Drops the outgoing screen's claims
    input_router_restore_defaults();
    // Enter hooks
    match screen {
        Screen::Charge => setup_charge_properties(),
        Screen::Wifi => setup_wifi_properties(),
        Screen::Stats => setup_stats_properties(),
        Screen::Menu => setup_menu_properties(),
        Screen::Display | Screen::Settings | Screen::Sound => setup_settings_properties(),
        Screen::Inputs => setup_inputs_properties(),
        Screen::InputCalibration => setup_input_calibration_properties(),
        Screen::StickCurve => setup_stick_curve_properties(),
        Screen::Pairing => setup_pairing_properties(),
        Screen::About => setup_about_properties(),
        Screen::Motion if prev != Screen::MotionDetails => setup_motion_properties(),
        Screen::Update => setup_update_properties(),
        Screen::Boards => setup_boards_properties(),
        Screen::Extras => setup_extras_properties(),
        Screen::Games => setup_games_properties(),
        Screen::Game => setup_game_properties(),
        Screen::Bms => handle_bms_refresh(),
        _ => {}
    }
}

fn connect_callbacks(window: &AppWindow) {
    window.global::<Navigation>().on_focus_step(|steps| {
        let Some(window) = get_slint_window() else { return };
        if ui_processing_active() {
            return;
        }
        let key = if steps < 0 { Key::Backtab } else { Key::Tab };
        for _ in 0..steps.clamp(-32, 32).abs() {
            send_key(&window, key, true, true);
        }
    });

    let haptics = window.global::<Haptics>();
    haptics.on_tap(|| haptic_tap(HapticFeedbackPattern::SingleClick));
    // As a hold of the button that leaves a game.
    haptics.on_hold(|| haptic_tap(HapticFeedbackPattern::SoftBuzz));
    haptics.on_step(|| STEPPED.store(true, SeqCst));

    let state = window.global::<UiState>();
    state.set_show_fps(pm_board::SHOW_FPS);
    state.set_imu_supported(pm_board::IMU_ENABLED);
    state.set_haptics_supported(pm_board::HAPTIC_ENABLED);
    state.set_buzzer_supported(pm_board::BUZZER_ENABLED);
    state.set_joystick_supported(input_pins_joystick_enabled());
    state.set_joystick_x_supported(input_pins_x_enabled());
    state.set_joystick_y_supported(input_pins_y_enabled());
    state.set_button_supported(input_pins_button_enabled());
    let [button2, button3] = pm_board::EXTRA_BUTTONS.map(|button| button.map_or("", |button| button.name));
    state.set_button2_name(button2.into());
    state.set_button3_name(button3.into());

    input_router_set_default(InputAction::StickDown, Some(nav_focus_next), STICK_REPEAT);
    input_router_set_default(InputAction::StickUp, Some(nav_focus_previous), STICK_REPEAT);
    input_router_set_default(InputAction::StickLeft, Some(nav_left), STICK_REPEAT);
    input_router_set_default(InputAction::StickRight, Some(nav_right), STICK_REPEAT);
    input_router_set_default(InputAction::DoublePress, Some(nav_back), INPUT_ONCE);
    input_router_set_default(InputAction::Menu, Some(nav_back), INPUT_ONCE);

    state.on_screen_changed(screen_changed);

    state.on_splash_exit(handle_splash_exit);
    state.on_charge_poll(poll_charge_screen);
    state.on_charge_tapped(handle_charge_tapped);
    state.on_stats_swiped_down(handle_stats_swiped_down);
    state.on_menu_back(handle_menu_back);
    state.on_menu_connect(handle_menu_connect);
    state.on_menu_pocket_mode(handle_menu_pocket_mode);
    state.on_menu_board_lock(handle_menu_board_lock);
    state.on_board_lock_refresh(handle_board_lock_refresh);
    state.on_lock_page_closed(handle_lock_page_closed);
    state.on_open_board_lights(|| set_screen(Screen::BoardLights));
    state.on_toggle_board_lights(handle_toggle_board_lights);
    state.on_board_lights_back(|| set_screen(Screen::Stats));
    state.on_board_lights_refresh(handle_board_lights_refresh);
    state.on_board_lights_changed(handle_board_lights_changed);
    state.on_bms_refresh(handle_bms_refresh);
    state.on_open_display(|| set_screen(Screen::Display));
    state.on_open_settings(handle_open_settings);
    state.on_open_inputs(|| set_screen(Screen::Inputs));
    state.on_open_input_calibration(|| set_screen(Screen::InputCalibration));
    state.on_open_pairing(handle_open_pairing);
    state.on_open_about(handle_open_about);
    state.on_open_wifi(|| open_wifi(false));
    state.on_open_motion(|| set_screen(Screen::Motion));
    state.on_motion_back(handle_motion_back);
    state.on_motion_primary(handle_motion_primary);
    state.on_motion_change(handle_motion_change);
    state.on_menu_shutdown(handle_menu_shutdown);
    state.on_brightness_edited(handle_brightness_edited);
    state.on_theme_color_edited(handle_theme_color_edited);
    state.on_change_setting(handle_change_setting);
    state.on_choose(handle_choose);
    state.on_pairing_action(handle_pairing_action);
    state.on_select_board(handle_select_board);
    state.on_delete_board(handle_delete_board);
    state.on_boards_back(handle_boards_back);
    state.on_boards_pair_new(handle_boards_pair_new);
    state.on_input_calibration_primary(handle_input_calibration_primary);
    state.on_input_calibration_back(handle_input_calibration_back);
    state.on_invert_stick(handle_invert_stick);
    state.on_open_button(handle_open_button);
    state.on_open_button_action(handle_open_button_action);
    state.on_choose_button_action(handle_choose_button_action);
    state.on_about_check_updates(handle_about_check_updates);
    state.on_about_back(handle_about_back);
    state.on_about_refresh(update_about_stats);
    state.on_open_extras(handle_open_extras);
    state.on_extras_back(handle_extras_back);
    state.on_extras_refresh(update_extras_properties);
    state.on_extras_factory_reset(handle_extras_factory_reset);
    state.on_extras_shipping_mode(handle_extras_shipping_mode);
    state.on_update_primary(handle_update_primary);
    state.on_update_secondary(handle_update_secondary);
    state.on_update_selected(handle_update_selected);
    state.on_open_games(handle_open_games);
    state.on_games_launch(handle_game_launch);
    state.on_games_back(handle_games_back);
    state.on_game_tick(handle_game_tick);
    state.on_game_event(handle_game_event);
    state.on_game_back(handle_game_back);

    window.global::<ColorSliderGenerator>().on_generate_track(generate_color_slider_track);
}

/// UI task only.
pub fn ui_navigation_init(reset_reason: ResetReason) {
    let Some(window) = get_slint_window() else { return };
    let state = window.global::<UiState>();
    if power_management_take_shipping_error() {
        state.set_boot_notice("Shipping mode failed. Unplug USB and try again.".into());
    }
    // Surface unexpected reboots (panic / watchdog / brownout) as a dismissable
    // dialog so crashes don't go unnoticed as a silent restart
    let notice = match reset_reason {
        ResetReason::Panic => "The remote restarted after a firmware crash",
        ResetReason::TaskWdt => "The remote restarted because a task stopped responding",
        ResetReason::IntWdt | ResetReason::Wdt => "The remote restarted after a watchdog timeout",
        ResetReason::Brownout => "The remote restarted due to a power brownout",
        _ => "",
    };
    if !notice.is_empty() {
        state.set_boot_notice(notice.into());
    }
    let snapshot = settings_snapshot();
    state.set_calibration_prompt(settings_calibration_needed(&snapshot.pins, &snapshot.calibration));
    connect_callbacks(&window);
    ui_apply_theme();
    poll_charge_screen();
}
/// Reports device readiness; the splash minimum is enforced on the UI task.
pub fn ui_navigation_finish_boot() {
    invoke_from_event_loop(|| {
        if let Some(window) = get_slint_window() {
            window.global::<UiState>().set_boot_ready(true);
        }
        pm_hal::logi!(c"PUBMOTE-BOOT", "All initialization complete");
        handle_splash_exit();
    });
}
