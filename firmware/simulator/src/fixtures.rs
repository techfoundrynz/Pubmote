//! Every screen with fixed example data, for screenshots.
//!
//! The data, the callbacks and the key presses are those of `browser/main.rs` (`initialize`, `tick`,
//! `handle`, `capture_scenarios`), so that a picture from here and one from the browser
//! simulator show the same thing. No firmware logic runs; `tests/tools/compare_ui.py` compares both.
use pm_board::{HOR_RES, VER_RES};
use pm_screens::{
    display::event_loop::fake::{Frame, Ui},
    ui::color_utils::generate_color_slider_track,
};
use pm_ui::{
    BmsCell, BmsRow, ColorSliderGenerator, DisplayTouchPoint, GestureAction, Navigation, PairedBoard, Screen,
    StatEntry, Theme, UiState, WifiNetwork,
    slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel, platform::Key},
};

/// All pictures, in the order of the browser simulator.
pub const SCENARIOS: [&str; 48] = [
    "stats",
    "stats-disconnected",
    "stats-low-battery",
    "menu",
    "display",
    "theme-color",
    "choice",
    "settings",
    "sound",
    "boards",
    "boards-empty",
    "board-lights",
    "bms",
    "pairing",
    "wifi",
    "wifi-keyboard",
    "inputs",
    "input-calibration",
    "stick-curve",
    "button",
    "button-action",
    "motion",
    "motion-details",
    "about",
    "update",
    "charge",
    "charge-full",
    "charge-estimate",
    "charge-no-current",
    "extras",
    "display-test",
    "display-test-multi-touch",
    "games",
    "shutdown-dialog",
    "board-locked",
    "board-alarm",
    "menu-focus",
    "settings-focus",
    "display-focus",
    "display-edit",
    "theme-color-focus",
    "theme-color-edit",
    "boards-focus",
    "bms-focus",
    "header-focus",
    "keyboard-focus",
    "inputs-focus",
    "shutdown-focus",
];

/// What the controls window holds.
#[derive(Clone, Copy)]
struct Controls {
    speed: f64,
    battery: f64,
    remote_battery: i32,
    charge_current: u32,
    rssi: i32,
    connected: bool,
    charging: bool,
}

/// A Slint list.
pub fn model<T: Clone + 'static>(values: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(values))
}
fn strings(values: &[&str]) -> ModelRc<SharedString> {
    model(values.iter().map(|s| (*s).into()).collect())
}

/// `hsv` of the browser simulator, in 64 bits.
fn hsv(h: f64, s: f64, v: f64) -> Color {
    let c = v * s;
    let h = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |f: f64| ((f + v - c) * 255.0) as u8;
    Color::from_rgb_u8(byte(r), byte(g), byte(b))
}
/// 50 cells: number 14 is the lowest one, number 31 the highest one.
fn bms(ui: &Ui) {
    let state = ui.state();
    state.set_bms_charge("82%".into());
    state.set_bms_voltage("194.92 V".into());
    let row = |(label, value): (&str, &str)| BmsRow { label: label.into(), value: value.into(), warning: false };
    let rows = [
        ("Lowest cell 14", "3.880 V"),
        ("Highest cell 31", "3.920 V"),
        ("Difference", "40 mV"),
        ("Current", "3.2 A"),
        ("Hottest cell", "31 C"),
        ("BMS temperature", "28 C"),
        ("Balancing", "Yes"),
    ];
    state.set_bms_rows(model(rows.map(row).into()));
    let cell = |i| BmsCell {
        voltage: [3.898, 3.88, 3.92][(i == 13) as usize + 2 * (i == 30) as usize],
        level: [0.49, 0.4, 0.6][(i == 13) as usize + 2 * (i == 30) as usize],
        lowest: i == 13,
        highest: i == 30,
        balancing: i == 30,
        warning: false,
    };
    state.set_bms_cells(model((0..50).map(cell).collect()));
}
fn apply_settings(ui: &Ui) {
    let (state, theme) = (ui.state(), ui.window().global::<Theme>());
    let color =
        hsv(state.get_theme_h().into(), f64::from(state.get_theme_s()) / 100.0, f64::from(state.get_theme_l()) / 100.0);
    theme.set_accent(color);
    let luminance = 0.299 * f64::from(color.red()) + 0.587 * f64::from(color.green()) + 0.114 * f64::from(color.blue());
    let text = if luminance > 140.0 { 0 } else { 255 };
    theme.set_primary_button_text(Color::from_rgb_u8(text, text, text));
}
/// One paired board, or none.
pub fn boards(ui: &Ui, paired: bool) {
    let board = PairedBoard { mac: "02:00:00:00:00:01".into(), index: 0, is_active: true, is_ble: false };
    ui.state().set_paired_boards(model(if paired { vec![board] } else { vec![] }));
    ui.state().set_menu_show_connect(paired);
}
fn edit_wifi(ui: &Ui, secret: bool) {
    let state = ui.state();
    state.set_wifi_editing(true);
    state.set_wifi_secret(secret);
    state.set_wifi_heading(if secret { "PASSWORD" } else { "NETWORK NAME" }.into());
    state.set_wifi_value("".into());
    state.set_wifi_masked_value("".into());
    state.set_wifi_mode_label("abc".into());
    let keys = [".,?!", "abc", "def", "ghi", "jkl", "mno", "pqrs", "tuv", "wxyz", " ", "0", "Del"];
    state.set_wifi_keys(strings(&keys));
}
fn ask_shutdown(ui: &Ui) {
    let state = ui.state();
    state.set_confirm_dialog_title("Simulated power off".into());
    state.set_confirm_dialog_message("Return to the splash screen? Settings remain in this session.".into());
    state.set_show_confirm_dialog(true);
}

fn initialize(ui: &Ui, controls: Controls) {
    let state = ui.state();
    state.set_boot_ready(true);
    state.set_splash_visible(true);
    state.set_imu_supported(true);
    state.set_buzzer_supported(true);
    state.set_haptics_supported(true);
    state.set_joystick_supported(true);
    state.set_joystick_x_supported(true);
    state.set_joystick_y_supported(true);
    state.set_button_supported(true);
    state.set_dimming_mode_supported(true);
    state.set_hbm_supported(true);
    state.set_led_mode_supported(true);
    state.set_shipping_mode_supported(true);
    state.set_dimming_mode_label("Off".into());
    state.set_hbm_label("Off".into());
    state.set_led_mode_label("Off".into());
    state.set_rotation_label("None".into());
    state.set_distance_label("Kilometers".into());
    state.set_temperature_label("Celsius".into());
    state.set_auto_off_label("5 minutes".into());
    state.set_startup_sound_label("Beep".into());
    state.set_choice_title("DIMMING".into());
    state.set_choice_options(strings(&["Off", "50%", "Screen off", "HBM raised", "HBM always"]));
    state.set_secondary_stat_left_label("Temp".into());
    state.set_version_info("Version: simulator\nType: desktop\nHardware: simulated".into());
    state.set_vehicle_type(1);
    state.set_lights_on(true);
    state.set_high_beam_supported(true);
    state.set_status_bar_supported(true);
    state.set_riding_brightness(80.0);
    state.set_idle_brightness(30.0);
    state.set_status_bar_brightness(20.0);
    state.set_theme_h(207.0);
    state.set_theme_s(86.0);
    state.set_theme_l(95.0);
    let [button2, button3] = pm_board::EXTRA_BUTTONS.map(|button| button.map_or("", |button| button.name));
    state.set_button2_name(button2.into());
    state.set_button3_name(button3.into());
    let row = |gesture, action: &str, fixed| GestureAction { gesture, action: action.into(), fixed };
    let rows = [
        row(1, "Open menu", false),
        row(2, "Z button", false),
        row(0, "Press: select or C button", true),
        row(3, "Hold 1 s: power off", true),
    ];
    state.set_button_name("Primary button".into());
    state.set_button_rows(model(rows.into()));
    state.set_button_gesture(2);
    state.set_button_options(strings(&["None", "Menu / back", "Next stat", "Z button"]));
    state.set_button_option(3);
    let backend = StatEntry { label: "Backend".into(), value: "Desktop simulator".into(), is_header: false };
    state.set_about_stats(model(vec![backend]));
    boards(ui, true);
    let network = |ssid: &str| WifiNetwork { ssid: ssid.into(), detail: "Lock -45".into() };
    state.set_wifi_networks(model(vec![network("Simulator Wi-Fi"), network("Workshop")]));
    state.set_wifi_status("Two simulated networks found".into());
    bms(ui);
    apply_settings(ui);

    let weak = ui.window().as_weak();
    ui.window().global::<Navigation>().on_focus_step(move |steps| {
        let Some(window) = weak.upgrade() else { return };
        let key: SharedString = if steps < 0 { Key::Backtab } else { Key::Tab }.into();
        for _ in 0..steps.clamp(-32, 32).abs() {
            use pm_ui::slint::platform::WindowEvent;
            window.window().dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
            window.window().dispatch_event(WindowEvent::KeyReleased { text: key.clone() });
        }
    });
    let weak = ui.window().as_weak();
    let shipping = move || {
        if let Some(window) = weak.upgrade() {
            window.global::<UiState>().set_shipping_mode_available(!controls.charging);
        }
    };
    state.on_extras_refresh(shipping.clone());
    state.on_screen_changed(move |_| shipping());
    let weak = ui.window().as_weak();
    state.on_charge_poll(move || {
        let Some(window) = weak.upgrade() else { return };
        let state = window.global::<UiState>();
        let current = if controls.charging && controls.charge_current > 0 {
            format!("{} mA", controls.charge_current)
        } else {
            String::new()
        };
        state.set_charge_current(current.into());
        state.set_charge_percent(controls.remote_battery);
        state.set_charge_label(if controls.charging { "Charging" } else { "Power connected" }.into());
    });
    ui.window().global::<ColorSliderGenerator>().on_generate_track(generate_color_slider_track);
}

/// `tick` of the browser simulator.
fn show_telemetry(ui: &Ui, c: Controls) {
    let state = ui.state();
    let speed = if c.connected { c.speed } else { 0.0 };
    let shown = speed as f32;
    let text = if (shown * 10.0).round() / 10.0 >= 10.0 { format!("{shown:.0}") } else { format!("{shown:.1}") };
    state.set_speed(text.into());
    state.set_speed_unit("KPH".into());
    state.set_speed_fraction((speed / 60.0).clamp(0.0, 1.0) as f32);
    state.set_utilization_fraction((speed / 65.0).clamp(0.0, 1.0) as f32);
    state.set_is_connected(c.connected);
    state.set_board_lights_message(if c.connected { "" } else { "No board connected" }.into());
    state.set_bms_message(if c.connected { "" } else { "No board connected" }.into());
    state.set_connection_state(if c.connected { 2 } else { 0 });
    state.set_connection_state_label(if c.connected { "Connected" } else { "Disconnected" }.into());
    state.set_menu_connect_label(if c.connected { "Disconnect" } else { "Connect" }.into());
    state.set_left_pad(true);
    state.set_right_pad(true);
    state.set_remote_battery(c.remote_battery);
    state.set_rssi(c.rssi);
    state.set_remote_charging(c.charging);
    state.set_charge_percent(c.remote_battery);
    state.set_board_battery(format!("{:.0}%", c.battery).into());
    state.set_input_calibration_ready(true);
    state.set_motion_works(true);
    state.set_motion_pose(0);
    state.set_motion_accel("0.00  0.00  1.00".into());
    state.set_motion_gyro("0  0  0".into());
    state.set_secondary_stat_left_value("32°C".into());
}

fn target(name: &str) -> Screen {
    match name {
        "stats" | "board-locked" | "board-alarm" | "stats-disconnected" | "stats-low-battery" => Screen::Stats,
        "menu" | "menu-focus" | "header-focus" | "shutdown-focus" | "shutdown-dialog" => Screen::Menu,
        "boards" | "boards-empty" | "boards-focus" => Screen::Boards,
        "board-lights" => Screen::BoardLights,
        "bms" | "bms-focus" => Screen::Bms,
        "pairing" => Screen::Pairing,
        "wifi" | "wifi-keyboard" | "keyboard-focus" => Screen::Wifi,
        "inputs" | "inputs-focus" => Screen::Inputs,
        "input-calibration" => Screen::InputCalibration,
        "stick-curve" => Screen::StickCurve,
        "button" => Screen::Button,
        "button-action" => Screen::ButtonAction,
        "motion" => Screen::Motion,
        "motion-details" => Screen::MotionDetails,
        "about" => Screen::About,
        "update" => Screen::Update,
        "charge" | "charge-full" | "charge-estimate" | "charge-no-current" => Screen::Charge,
        "extras" => Screen::Extras,
        "display-test" | "display-test-multi-touch" => Screen::DisplayTest,
        "games" => Screen::Games,
        "display" | "display-focus" | "display-edit" => Screen::Display,
        "theme-color" | "theme-color-focus" | "theme-color-edit" => Screen::ThemeColor,
        "choice" => Screen::Choice,
        "settings" | "settings-focus" => Screen::Settings,
        "sound" => Screen::Sound,
        _ => panic!("unknown scenario {name}"),
    }
}

const CONTROLS: Controls = Controls {
    speed: 28.0,
    battery: 82.0,
    remote_battery: 95,
    charge_current: 480,
    rssi: -55,
    connected: true,
    charging: false,
};

/// A new window with the example data, still on the splash screen. Needs the guard of
/// `pm_hal::fake::start()`.
pub fn open() -> Ui {
    open_with(CONTROLS)
}
fn open_with(controls: Controls) -> Ui {
    let ui = Ui::new();
    initialize(&ui, controls);
    show_telemetry(&ui, controls);
    ui
}

/// Draws one scenario on a new window. Needs the guard of `pm_hal::fake::start()`.
pub fn render(name: &str) -> Frame {
    let mut controls = CONTROLS;
    controls.charging = matches!(name, "charge" | "charge-estimate" | "charge-no-current");
    match name {
        "stats-disconnected" => controls.connected = false,
        "stats-low-battery" => (controls.battery, controls.remote_battery, controls.rssi) = (8.0, 12, -92),
        "charge-full" => controls.remote_battery = 100,
        "charge-no-current" => controls.charge_current = 0,
        _ => {}
    }
    let ui = open_with(controls);
    let state = ui.state();
    match name {
        "board-locked" => state.set_lock_page(1),
        "board-alarm" => {
            state.set_lock_page(2);
            state.set_lock_message("Someone is moving your board.".into());
        }
        "charge-full" => state.set_charge_label("Charged".into()),
        "charge-estimate" => state.set_charge_time_estimate("About 40 min remaining".into()),
        "boards-empty" => boards(&ui, false),
        "wifi-keyboard" | "keyboard-focus" => {
            edit_wifi(&ui, true);
            state.set_wifi_value("secret".into());
            state.set_wifi_masked_value("******".into());
        }
        "pairing" => {
            state.set_pairing_code("1234".into());
            state.set_pairing_status("Simulated board ready to pair".into());
            state.set_pairing_action_text("Pair".into());
        }
        "update" => {
            state.set_updates(strings(&["Simulator firmware"]));
            state.set_update_show_dropdown(true);
            state.set_update_body("A simulated update is available".into());
            state.set_update_primary_text("Install".into());
        }
        _ => {}
    }
    state.set_screen(target(name));
    ui.advance_ms(600);
    if name == "display-test-multi-touch" {
        let (w, h) = (f64::from(HOR_RES), f64::from(VER_RES));
        let points = [(w * 0.3, h * 0.5), (w * 0.7, h * 0.6)];
        state.set_display_test_hardware_input(true);
        let contact = |p: &(f64, f64)| DisplayTouchPoint { x: p.0 as f32, y: p.1 as f32 };
        state.set_display_test_points(model(points.iter().map(contact).collect()));
        let [(x1, y1), (x2, y2)] = points;
        state.set_display_test_coordinates(format!("X {x1:.0} Y {y1:.0}\nX {x2:.0} Y {y2:.0}").into());
    }
    if name.ends_with("-focus") || name.ends_with("-edit") {
        move_focus(&ui, name);
    }
    if name == "shutdown-dialog" {
        ask_shutdown(&ui);
    }
    ui.run_pending();
    ui.render()
}

fn move_focus(ui: &Ui, name: &str) {
    // The controls must exist, and the slide must have ended, before the focus moves.
    ui.render();
    ui.advance_ms(600);
    match name {
        "shutdown-focus" => {
            ask_shutdown(ui);
            ui.render();
            ui.advance_ms(40);
            ui.key(Key::Tab);
        }
        "header-focus" => ui.key(Key::Backtab),
        "boards-focus" => {
            // Opens the first board. The focus moves to its Connect action.
            ui.key(Key::Return);
            ui.advance_ms(200);
            ui.render();
            ui.key(Key::Return);
            ui.render();
        }
        "bms-focus" => {
            // Scrolls to the cells.
            ui.key(Key::Return);
            for _ in 0..4 {
                ui.key(Key::Tab);
            }
        }
        "inputs-focus" => ui.key(Key::Tab),
        _ => {
            // The first press only shows the focus.
            ui.key(Key::Return);
            ui.advance_ms(40);
            if name.ends_with("-edit") {
                ui.key(Key::Return);
            }
        }
    }
    ui.advance_ms(200);
}
