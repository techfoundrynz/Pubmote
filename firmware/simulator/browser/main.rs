//! Desktop service doubles bound to the firmware's unmodified Slint UI.
use slint::{Model, ModelRc, Timer, TimerMode, VecModel};
use slint_interpreter::{
    Brush, Color, Compiler, ComponentHandle, ComponentInstance, Image, Rgba8Pixel, SharedPixelBuffer, Struct, Value,
};
use std::{
    cell::{Cell, RefCell},
    path::Path,
    time::Duration,
};
use web_time::Instant;

const DOUBLE_PRESS: [&str; 3] = ["None", "Open menu", "Z button"];
const DOUBLE_HOLD: [&str; 4] = ["None", "Menu / back", "Next stat", "Z button"];

thread_local! {
    /// Of a double press, and of one that is held.
    static BUTTON_OPTIONS: RefCell<[usize; 2]> = const { RefCell::new([1, 3]) };
    /// The setting whose list is open.
    static SETTING: RefCell<String> = RefCell::new("dimming".into());
    static LAST_KEY: RefCell<Option<(usize, usize, Instant)>> = const { RefCell::new(None) };
    static BASELINE: Cell<bool> = const { Cell::new(false) };
}

fn keyboard_mode(ui: &ComponentInstance, mode: &str) {
    let keys = match mode {
        "abc" => [".,?!", "abc", "def", "ghi", "jkl", "mno", "pqrs", "tuv", "wxyz", " ", "0", "Del"],
        "ABC" => [".,?!", "ABC", "DEF", "GHI", "JKL", "MNO", "PQRS", "TUV", "WXYZ", " ", "0", "Del"],
        "#+=" => ["!@#", "$%&", "()", "-_", "+=", "/\\", ":;", "\"'", "<>?", " ", "*[]{}", "Del"],
        _ => ["1", "2", "3", "4", "5", "6", "7", "8", "9", " ", "0", "Del"],
    };
    set(ui, "wifi-mode-label", text(mode));
    set(ui, "wifi-keys", strings(&keys));
    LAST_KEY.with(|last| *last.borrow_mut() = None);
}

fn text(s: &str) -> Value {
    Value::String(s.into())
}
fn list(values: Vec<Value>) -> Value {
    Value::Model(ModelRc::new(VecModel::from(values)))
}
fn strings(values: &[&str]) -> Value {
    list(values.iter().map(|s| text(s)).collect())
}
fn record(fields: &[(&str, Value)]) -> Value {
    let mut value = Struct::default();
    for (name, v) in fields {
        value.set_field(name.replace('-', "_"), v.clone());
    }
    Value::Struct(value)
}
fn set(ui: &ComponentInstance, name: &str, value: impl Into<Value>) {
    update_global(ui, "UiState", name, value.into());
}
pub(crate) fn get(ui: &ComponentInstance, name: &str) -> Value {
    match ui.get_global_property("UiState", name) {
        Ok(value) => value,
        Err(_) if BASELINE.get() => Value::Void,
        Err(error) => panic!("UiState.{name}: {error:?}"),
    }
}
fn update_global(ui: &ComponentInstance, global: &str, name: &str, value: Value) {
    if let Err(error) = ui.set_global_property(global, name, value) {
        if BASELINE.get() {
            eprintln!("Base fixture skipped {global}.{name}: {error:?}");
        } else {
            panic!("{global}.{name}: {error:?}");
        }
    }
}
fn number(v: Value) -> f64 {
    if let Value::Number(n) = v { n } else { 0.0 }
}
fn boolean(v: Value) -> bool {
    matches!(v, Value::Bool(true))
}
fn string(v: Value) -> String {
    if let Value::String(s) = v { s.to_string() } else { String::new() }
}
pub(crate) fn screen(ui: &ComponentInstance, name: &str) {
    set(ui, "screen", Value::EnumerationValue("Screen".into(), name.replace('_', "-")));
}
fn theme(ui: &ComponentInstance, name: &str, value: impl Into<Value>) {
    update_global(ui, "Theme", name, value.into());
}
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
    let m = v - c;
    Color::from_rgb_u8(((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8)
}
fn apply_settings(ui: &ComponentInstance) {
    let color = hsv(number(get(ui, "theme-h")), number(get(ui, "theme-s")) / 100.0, number(get(ui, "theme-l")) / 100.0);
    theme(ui, "accent", Value::Brush(Brush::SolidColor(color)));
    theme(
        ui,
        "primary-button-text",
        Value::Brush(Brush::SolidColor(
            if 0.299 * color.red() as f64 + 0.587 * color.green() as f64 + 0.114 * color.blue() as f64 > 140.0 {
                Color::from_rgb_u8(0, 0, 0)
            } else {
                Color::from_rgb_u8(255, 255, 255)
            },
        )),
    );
}
fn button_rows(ui: &ComponentInstance) {
    let [press, hold] = BUTTON_OPTIONS.with_borrow(|options| *options);
    let row = |gesture: i32, action: &str, fixed: bool| {
        record(&[("gesture", gesture.into()), ("action", text(action)), ("fixed", fixed.into())])
    };
    let rows = vec![
        row(1, DOUBLE_PRESS[press], false),
        row(2, DOUBLE_HOLD[hold], false),
        row(0, "Press: select or C button", true),
        row(3, "Hold 1 s: power off", true),
    ];
    set(ui, "button-rows", list(rows));
    set(ui, "double-press-opens-menu", press == 1);
}
/// The property with the present value, the title of the list and the values.
fn setting_list(setting: &str) -> (&'static str, &'static str, &'static [&'static str]) {
    match setting {
        "dimming" => ("dimming-mode-label", "DIMMING", &["Off", "50%", "Screen off"]),
        "hbm" => ("hbm-label", "HBM MODE", &["Off", "Raise", "Always"]),
        "rotation" => ("rotation-label", "ROTATION", &["None", "90 degrees", "180 degrees", "270 degrees"]),
        "auto-off" => {
            ("auto-off-label", "AUTO-OFF", &["Off", "2 minutes", "5 minutes", "10 minutes", "20 minutes", "30 minutes"])
        }
        "led-mode" => ("led-mode-label", "", &["Off", "Solid", "Alerts"]),
        "distance" => ("distance-label", "", &["Kilometers", "Miles"]),
        "temperature" => ("temperature-label", "", &["Celsius", "Fahrenheit"]),
        "startup-sound" => ("startup-sound-label", "", &["Off", "Beep", "Melody"]),
        _ => panic!("unknown setting {setting}"),
    }
}
fn change_setting(ui: &ComponentInstance, setting: &str) {
    if setting == "connection-alerts" || setting == "haptics" {
        return set(ui, setting, !boolean(get(ui, setting)));
    }
    let (label, title, options) = setting_list(setting);
    let value = string(get(ui, label));
    let present = options.iter().position(|option| *option == value).unwrap();
    if title.is_empty() {
        return set(ui, label, text(options[(present + 1) % options.len()]));
    }
    SETTING.replace(setting.into());
    set(ui, "choice-title", text(title));
    set(ui, "choice-options", strings(options));
    set(ui, "choice", present as i32);
    set(ui, "choice-return", get(ui, "screen"));
    screen(ui, "choice");
}
fn boards(ui: &ComponentInstance, paired: bool) {
    set(
        ui,
        "paired-boards",
        list(if paired {
            vec![record(&[
                ("mac", text("02:00:00:00:00:01")),
                ("index", 0.into()),
                ("is-active", true.into()),
                ("is-ble", false.into()),
            ])]
        } else {
            vec![]
        }),
    );
    set(ui, "menu-show-connect", paired);
}
fn wifi_scan(ui: &ComponentInstance) {
    set(
        ui,
        "wifi-networks",
        list(
            ["Simulator Wi-Fi", "Workshop"]
                .iter()
                .map(|ssid| record(&[("ssid", text(ssid)), ("detail", text("Lock -45"))]))
                .collect(),
        ),
    );
    set(ui, "wifi-status", text("Two simulated networks found"));
}
fn edit_wifi(ui: &ComponentInstance, secret: bool) {
    set(ui, "wifi-editing", true);
    set(ui, "wifi-secret", secret);
    set(ui, "wifi-heading", text(if secret { "PASSWORD" } else { "NETWORK NAME" }));
    set(ui, "wifi-value", text(""));
    set(ui, "wifi-masked-value", text(""));
    keyboard_mode(ui, "abc");
}

/// Every service action is explicit; an added firmware callback fails the smoke test
/// instead of silently becoming an inert button.
fn handle(ui: &ComponentInstance, controls: &ComponentInstance, name: &str, args: &[Value]) {
    let first = || args.first().cloned().unwrap_or_default();
    match name {
        "screen-changed" | "extras-refresh" => {
            set(ui, "shipping-mode-supported", true);
            set(ui, "shipping-mode-available", !boolean(controls.get_property("charging").unwrap()));
        }
        // The controls window supplies charge telemetry; screen selection is manual.
        "charge-poll" => {
            let charging = boolean(controls.get_property("charging").unwrap());
            let current = number(controls.get_property("charge-current").unwrap()).round() as u32;
            let current_text = if charging && current > 0 { format!("{current} mA") } else { String::new() };
            set(ui, "charge-current", text(&current_text));
            set(ui, "charge-percent", controls.get_property("remote-battery").unwrap());
            set(
                ui,
                "charge-label",
                text(if boolean(controls.get_property("charging").unwrap()) { "Charging" } else { "Power connected" }),
            );
        }
        "charge-tapped" => {
            if matches!(get(ui, "screen"), Value::EnumerationValue(_, name) if name == "charge") {
                screen(ui, "stats");
            }
        }
        "splash-exit" => {
            if boolean(get(ui, "boot-ready")) && boolean(get(ui, "splash-minimum-elapsed")) {
                screen(ui, "stats");
            }
        }
        "menu-back" | "board-lights-back" => screen(ui, "stats"),
        "stats-swiped-down" | "about-back" | "boards-back" => screen(ui, "menu"),
        "open-display" => screen(ui, "display"),
        "wifi-back" => screen(ui, "settings"),
        "open-settings" => screen(ui, "settings"),
        "open-inputs" => screen(ui, "inputs"),
        "open-input-calibration" => {
            set(ui, "input-calibration-step", 0);
            set(ui, "input-calibration-ready", true);
            screen(ui, "input-calibration");
        }
        "invert-stick" => {
            let name = if boolean(first()) { "invert-y" } else { "invert-x" };
            set(ui, name, !boolean(get(ui, name)));
        }
        "open-button" => screen(ui, "button"),
        "open-button-action" => {
            let gesture = number(first()) as i32;
            let hold = gesture == 2;
            set(ui, "button-gesture", gesture);
            set(ui, "button-options", strings(if hold { &DOUBLE_HOLD } else { &DOUBLE_PRESS }));
            set(ui, "button-option", BUTTON_OPTIONS.with_borrow(|options| options[hold as usize] as i32));
            screen(ui, "button-action");
        }
        "choose-button-action" => {
            BUTTON_OPTIONS.with_borrow_mut(|options| {
                options[(number(get(ui, "button-gesture")) == 2.0) as usize] = number(first()) as usize;
            });
            button_rows(ui);
            screen(ui, "button");
        }
        "open-pairing" => screen(ui, "boards"),
        "menu-board-lock" => {
            let lock = string(get(ui, "menu-lock-label")) == "Off";
            set(ui, "menu-lock-label", text(if lock { "On" } else { "Off" }));
            set(ui, "board-state-message", text(if lock { "LOCKED" } else { "" }));
            set(ui, "lock-page", lock as i32);
        }
        "lock-page-closed" => set(ui, "lock-page", 0),
        "open-board-lights" => screen(ui, "board-lights"),
        "toggle-board-lights" => set(ui, "lights-on", !boolean(get(ui, "lights-on"))),
        "board-lights-refresh" | "board-lights-changed" | "board-lock-refresh" | "bms-refresh" => {}
        "open-about" => screen(ui, "about"),
        "open-wifi" => {
            wifi_scan(ui);
            screen(ui, "wifi");
        }
        "open-motion" => {
            set(ui, "motion-set", false);
            screen(ui, "motion");
        }
        "motion-back" if boolean(get(ui, "motion-set")) => set(ui, "motion-set", false),
        "motion-back" => screen(ui, "settings"),
        "motion-primary" if boolean(get(ui, "motion-set")) => screen(ui, "settings"),
        "motion-primary" => set(ui, "motion-set", true),
        "motion-change" => {
            let names = ["motion-invert-x", "motion-invert-y", "motion-swap"];
            match names.get(number(first()) as usize) {
                Some(name) => set(ui, name, !boolean(get(ui, name))),
                None => names.iter().for_each(|name| set(ui, name, false)),
            }
        }
        "open-extras" => screen(ui, "extras"),
        "extras-back" => screen(ui, "about"),
        "open-games" => screen(ui, "games"),
        "games-back" => screen(ui, "extras"),
        "game-back" => screen(ui, "games"),
        "menu-connect" => {
            let connected = !boolean(controls.get_property("connected").unwrap());
            controls.set_property("connected", connected.into()).unwrap();
            screen(ui, "stats");
        }
        "menu-pocket-mode" => set(ui, "pocket-mode-active", !boolean(get(ui, "pocket-mode-active"))),
        "extras-factory-reset" => {
            set(ui, "confirm-dialog-title", text("Factory reset"));
            set(ui, "confirm-dialog-message", text("This will wipe all settings. Proceed?"));
            set(ui, "confirm-dialog-confirm-text", text("Reset"));
            set(ui, "confirm-dialog-variant", text("danger"));
            set(ui, "show-confirm-dialog", true);
        }
        "extras-shipping-mode" => {
            set(ui, "confirm-dialog-title", text("Shipping mode"));
            set(
                ui,
                "confirm-dialog-message",
                text("Disconnect battery power for storage? Connect USB to wake it again."),
            );
            set(ui, "confirm-dialog-confirm-text", text("Enter"));
            set(ui, "show-confirm-dialog", true);
        }
        "menu-shutdown" => {
            set(ui, "confirm-dialog-title", text("Simulated power off"));
            set(ui, "confirm-dialog-message", text("Return to the splash screen? Settings remain in this session."));
            set(ui, "show-confirm-dialog", true);
        }
        "confirm-dialog-accepted" => {
            set(ui, "show-confirm-dialog", false);
            set(ui, "splash-minimum-elapsed", false);
            screen(ui, "splash");
        }
        "confirm-dialog-rejected" => set(ui, "show-confirm-dialog", false),
        "brightness-edited" => {}
        "theme-color-edited" => apply_settings(ui),
        "change-setting" => {
            if let Value::EnumerationValue(_, setting) = first() {
                change_setting(ui, &setting);
            }
        }
        "choose" => {
            let (label, _, options) = setting_list(&SETTING.with_borrow(|setting| setting.clone()));
            set(ui, label, text(options[number(first()) as usize]));
            set(ui, "screen", get(ui, "choice-return"));
        }
        "secondary-stat-left-clicked" => {
            let duty = string(get(ui, "secondary-stat-left-label")) != "Duty";
            set(ui, "secondary-stat-left-label", text(if duty { "Duty" } else { "Temp" }));
        }
        "board-battery-long-pressed" => {
            if string(get(ui, "bms-message")).is_empty() {
                screen(ui, "bms");
            }
        }
        "board-battery-clicked" => {
            let voltage = string(get(ui, "board-battery")).ends_with('%');
            set(ui, "board-battery", text(if voltage { "78.4V" } else { "82%" }));
        }
        "delete-board" => boards(ui, false),
        "select-board" => {
            boards(ui, true);
            controls.set_property("connected", true.into()).unwrap();
            screen(ui, "stats");
        }
        "boards-pair-new" => {
            set(ui, "pairing-code", text("1234"));
            set(ui, "pairing-status", text("Simulated board ready to pair"));
            set(ui, "pairing-action-text", text("Pair"));
            screen(ui, "pairing");
        }
        "pairing-action" | "select-device" => {
            boards(ui, true);
            screen(ui, "boards");
        }
        "retry-ble-scan" => {
            set(ui, "discovered-devices", list(vec![record(&[("name", text("Simulated VESC")), ("index", 0.into())])]))
        }
        "input-calibration-primary" => match number(get(ui, "input-calibration-step")) {
            3.0 => {
                set(ui, "calibration-needed", false);
                screen(ui, "inputs");
            }
            step => set(ui, "input-calibration-step", step + 1.0),
        },
        "input-calibration-back" => match number(get(ui, "input-calibration-step")) {
            0.0 => screen(ui, "inputs"),
            step => set(ui, "input-calibration-step", step - 1.0),
        },
        "about-refresh" => {}
        "about-check-updates" => {
            set(ui, "updates", strings(&["Simulator firmware"]));
            set(ui, "update-show-dropdown", true);
            set(ui, "update-body", text("A simulated update is available"));
            set(ui, "update-primary-text", text("Install"));
            screen(ui, "update");
        }
        "update-primary" => {
            set(ui, "update-body", text("Simulated update completed. No firmware was downloaded or flashed."));
            set(ui, "update-primary-text", text("Done"));
        }
        "update-secondary" => screen(ui, "about"),
        "update-selected" => {}
        "wifi-scan" => wifi_scan(ui),
        "wifi-select" => {
            set(
                ui,
                "wifi-saved",
                text(if number(args.first().cloned().unwrap_or_default()) == 0.0 {
                    "Simulator Wi-Fi"
                } else {
                    "Workshop"
                }),
            );
            edit_wifi(ui, true);
        }
        "wifi-manual" => edit_wifi(ui, false),
        "wifi-forget" => {
            set(ui, "wifi-saved", text(""));
            set(ui, "wifi-status", text("Simulated network forgotten"));
        }
        "wifi-connect-saved" => set(ui, "wifi-status", text("Connected to simulated Wi-Fi")),
        "wifi-mode" => {
            let mode = string(get(ui, "wifi-mode-label"));
            keyboard_mode(
                ui,
                match mode.as_str() {
                    "abc" => "ABC",
                    "ABC" => "123",
                    "123" => "#+=",
                    _ => "abc",
                },
            );
        }
        "wifi-key" => {
            let index = number(args.first().cloned().unwrap_or_default()) as usize;
            let mut value = string(get(ui, "wifi-value"));
            if index == 11 {
                value.pop();
                LAST_KEY.with(|last| *last.borrow_mut() = None);
            } else if let Value::Model(model) = get(ui, "wifi-keys") {
                if let Some(key) = model.row_data(index) {
                    let chars: Vec<_> = string(key).chars().collect();
                    LAST_KEY.with(|last| {
                        let mut last = last.borrow_mut();
                        let cycle = if let Some((previous, cycle, time)) = *last {
                            if previous == index && chars.len() > 1 && time.elapsed() < Duration::from_millis(800) {
                                value.pop();
                                (cycle + 1) % chars.len()
                            } else {
                                0
                            }
                        } else {
                            0
                        };
                        if let Some(ch) = chars.get(cycle) {
                            if value.chars().count() < if boolean(get(ui, "wifi-secret")) { 64 } else { 32 } {
                                value.push(*ch);
                                *last = Some((index, cycle, Instant::now()));
                            }
                        }
                    });
                }
            }
            set(ui, "wifi-value", text(&value));
            set(ui, "wifi-masked-value", text(&"*".repeat(value.chars().count())));
        }
        "wifi-done" => {
            if !boolean(get(ui, "wifi-secret")) {
                set(ui, "wifi-saved", get(ui, "wifi-value"));
                edit_wifi(ui, true);
            } else {
                set(ui, "wifi-editing", false);
                set(ui, "wifi-status", text("Connected to simulated Wi-Fi"));
            }
        }
        "wifi-cancel" => set(ui, "wifi-editing", false),
        "games-launch" => {
            set(ui, "game-error", text("Use scripts/play_game.py for the desktop Lua game runtime"));
            screen(ui, "game");
        }
        "game-tick" | "game-event" => {}
        _ => panic!("Simulator has no handler for UiState.{name}"),
    }
}

/// 50 cells: number 14 is the lowest one, number 31 the highest one.
fn bms(ui: &ComponentInstance) {
    set(ui, "bms-charge", text("82%"));
    set(ui, "bms-voltage", text("194.92 V"));
    let rows = [
        ("Lowest cell 14", "3.880 V"),
        ("Highest cell 31", "3.920 V"),
        ("Difference", "40 mV"),
        ("Current", "3.2 A"),
        ("Hottest cell", "31 C"),
        ("BMS temperature", "28 C"),
        ("Balancing", "Yes"),
    ];
    let row = |(label, value)| record(&[("label", text(label)), ("value", text(value)), ("warning", false.into())]);
    set(ui, "bms-rows", list(rows.map(row).into()));
    let cell = |i| {
        record(&[
            ("voltage", [3.898, 3.88, 3.92][(i == 13) as usize + 2 * (i == 30) as usize].into()),
            ("level", [0.49, 0.4, 0.6][(i == 13) as usize + 2 * (i == 30) as usize].into()),
            ("lowest", (i == 13).into()),
            ("highest", (i == 30).into()),
            ("balancing", (i == 30).into()),
            ("warning", false.into()),
        ])
    };
    set(ui, "bms-cells", list((0..50).map(cell).collect()));
}
pub(crate) fn initialize(ui: &ComponentInstance, controls: &ComponentInstance, width: f64, height: f64, square: bool) {
    theme(ui, "panel-res", width.min(height));
    theme(ui, "panel-width", width);
    theme(ui, "panel-height", height);
    theme(ui, "is-square-mode", square);
    for name in [
        "boot-ready",
        "splash-visible",
        "imu-supported",
        "motion-works",
        "buzzer-supported",
        "haptics-supported",
        "joystick-supported",
        "joystick-x-supported",
        "joystick-y-supported",
        "button-supported",
        "dimming-mode-supported",
        "hbm-supported",
        "led-mode-supported",
        "shipping-mode-supported",
        "lights-on",
        "high-beam-supported",
        "status-bar-supported",
    ] {
        set(ui, name, true);
    }
    for (name, value) in [
        ("dimming-mode-label", "Off"),
        ("hbm-label", "Off"),
        ("led-mode-label", "Off"),
        ("rotation-label", "None"),
        ("distance-label", "Kilometers"),
        ("temperature-label", "Celsius"),
        ("auto-off-label", "5 minutes"),
        ("startup-sound-label", "Beep"),
        ("choice-title", "DIMMING"),
        ("speed-unit", "KPH"),
        ("secondary-stat-left-label", "Temp"),
        ("secondary-stat-left-value", "32°C"),
        ("version-info", "Version: simulator\nType: desktop\nHardware: simulated"),
    ] {
        set(ui, name, text(value));
    }
    set(ui, "vehicle-type", 1);
    set(ui, "button-name", text("Primary button"));
    set(ui, "button-gesture", 2);
    set(ui, "button-option", 3);
    set(ui, "input-calibration-ready", true);
    button_rows(ui);
    set(ui, "riding-brightness", 80);
    set(ui, "idle-brightness", 30);
    set(ui, "status-bar-brightness", 20);
    set(ui, "theme-h", 207);
    set(ui, "theme-s", 86);
    set(ui, "theme-l", 95);
    for (name, values) in
        [("button-options", DOUBLE_HOLD.to_vec()), ("choice-options", setting_list("dimming").2.to_vec())]
    {
        set(ui, name, strings(&values));
    }
    set(
        ui,
        "about-stats",
        list(vec![record(&[
            ("label", text("Backend")),
            ("value", text("Desktop simulator")),
            ("is-header", false.into()),
        ])]),
    );
    boards(ui, true);
    bms(ui);
    wifi_scan(ui);
    apply_settings(ui);
    let weak = ui.as_weak();
    let cweak = controls.as_weak();
    let focus_weak = weak.clone();
    let directional_binding = ui.set_global_callback("Navigation", "focus-step", move |args| {
        if let Some(ui) = focus_weak.upgrade() {
            let steps = (number(args[0].clone()) as i32).clamp(-32, 32);
            for _ in 0..steps.abs() {
                send_key(&ui, if steps < 0 { slint::platform::Key::Backtab } else { slint::platform::Key::Tab });
            }
        }
        Value::Void
    });
    if let Err(error) = directional_binding {
        if !BASELINE.get() {
            panic!("Navigation: {error:?}");
        }
    }
    let callbacks: Vec<_> = ui.definition().global_callbacks("UiState").unwrap().collect();
    for name in callbacks {
        let weak = weak.clone();
        let cweak = cweak.clone();
        let callback = name.clone();
        ui.set_global_callback("UiState", &name, move |args| {
            if let (Some(ui), Some(controls)) = (weak.upgrade(), cweak.upgrade()) {
                handle(&ui, &controls, &callback, args);
            }
            Value::Void
        })
        .unwrap();
    }
    let gradient = ui.set_global_callback("ColorSliderGenerator", "generate-track", |args| {
        let n = |i: usize| number(args[i].clone());
        let width = n(0).ceil().clamp(1.0, 1200.0) as u32;
        let height = n(1).ceil().clamp(1.0, 1200.0) as u32;
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        let radius = height as f64 / 2.0;
        for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
            let x = (i as u32 % width) as f64;
            let y = (i as u32 / width) as f64;
            // As in crates/screens/src/ui/color_utils.rs: transparency forms the track's
            // rounded ends; the Slint Image itself has rectangular bounds.
            let dx = if x < radius {
                x - radius
            } else if x > width as f64 - radius {
                x - (width as f64 - radius)
            } else {
                0.0
            };
            let dy = y - radius;
            if dx * dx + dy * dy > radius * radius {
                *pixel = Rgba8Pixel::new(0, 0, 0, 0);
                continue;
            }
            let fraction = x / width.saturating_sub(1).max(1) as f64;
            let color = hsv(
                if n(2) == 0.0 { fraction * 360.0 } else { n(3) },
                if n(2) == 1.0 { fraction } else { n(4) / 100.0 },
                if n(2) == 2.0 { fraction } else { n(5) / 100.0 },
            );
            *pixel = Rgba8Pixel::new(color.red(), color.green(), color.blue(), 255);
        }
        Value::Image(Image::from_rgba8(pixels))
    });
    if let Err(error) = gradient {
        if !BASELINE.get() {
            panic!("ColorSliderGenerator: {error:?}");
        }
    }
    let weak = ui.as_weak();
    controls
        .set_callback("navigate", move |args| {
            if let Some(ui) = weak.upgrade() {
                screen(&ui, &string(args[0].clone()));
            }
            Value::Void
        })
        .unwrap();
    let weak = ui.as_weak();
    controls
        .set_callback("input", move |args| {
            if let Some(ui) = weak.upgrade() {
                let key = match number(args[0].clone()) as i32 {
                    0 => slint::platform::Key::UpArrow,
                    1 => slint::platform::Key::DownArrow,
                    2 => slint::platform::Key::Return,
                    4 => slint::platform::Key::LeftArrow,
                    5 => slint::platform::Key::RightArrow,
                    _ => slint::platform::Key::Escape,
                };
                send_key(&ui, key);
            }
            Value::Void
        })
        .unwrap();
}

fn send_key(ui: &ComponentInstance, key: slint::platform::Key) {
    let text: slint::SharedString = key.into();
    ui.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
    ui.window().dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
}

// Exercise the diagnostic with mock time and rendered pixels, including two
// simultaneous contacts and removal of individual contacts.
#[cfg(not(target_arch = "wasm32"))]
fn verify_display_test(ui: &ComponentInstance) -> Result<(), Box<dyn std::error::Error>> {
    use slint::platform::{PointerEventButton, WindowEvent};
    screen(ui, "display-test");
    let _ = ui.window().take_snapshot()?;
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(600));
    let rgb = |x: u32, y: u32| -> (u8, u8, u8) {
        let image = ui.window().take_snapshot().unwrap();
        let p = image.as_slice()[(y * image.width() + x) as usize];
        (p.r, p.g, p.b)
    };
    assert_eq!(rgb(5, 5), (255, 0, 0)); // Transparent standard header.
    assert_eq!(rgb(5, (ui.window().size().height as f32 * 0.5) as u32), (255, 0, 0));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4399));
    assert_eq!(rgb(5, (ui.window().size().height as f32 * 0.5) as u32), (255, 0, 0));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    assert_eq!(rgb(5, (ui.window().size().height as f32 * 0.5) as u32), (0, 255, 0));
    for expected in [(0, 0, 255), (255, 255, 255), (0, 0, 0), (255, 0, 0)] {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(5000));
        assert_eq!(rgb(5, (ui.window().size().height as f32 * 0.5) as u32), expected);
    }
    let size = ui.window().size();
    let scale = size.width.min(size.height) as f32 / 240.0;
    let ring_edge = (17.0 * scale - 0.5).floor() as u32;
    // Edge pixels can be antialiased at fractional theme scales.
    let assert_edge = |actual: (u8, u8, u8), expected: (u8, u8, u8)| {
        assert!(
            actual.0.abs_diff(expected.0) <= 40
                && actual.1.abs_diff(expected.1) <= 40
                && actual.2.abs_diff(expected.2) <= 40,
            "circle pixel {actual:?}, expected {expected:?}"
        );
    };
    let x1 = (size.width as f32 * 0.3).round() as u32;
    let y1 = (size.height as f32 * 0.5).round() as u32;
    let x2 = (size.width as f32 * 0.7).round() as u32;
    let y2 = (size.height as f32 * 0.6).round() as u32;
    let contact = |x: u32, y: u32| {
        Value::Struct(Struct::from_iter([("x".into(), Value::Number(x as f64)), ("y".into(), Value::Number(y as f64))]))
    };
    set(ui, "display-test-hardware-input", true);
    set(ui, "display-test-coordinates", text("X 100 Y 200\nX 200 Y 250"));
    set(ui, "display-test-points", list(vec![contact(x1, y1), contact(x2, y2)]));
    assert_edge(rgb(x1 + ring_edge, y1), (255, 255, 255));
    assert_edge(rgb(x2 + ring_edge, y2), (255, 255, 255));
    assert_eq!(rgb(x1, y1), (255, 0, 0)); // A circle, with no crosshair.
    // Contrast follows the background for every active contact.
    for (background, ink) in [
        ((0, 255, 0), (0, 0, 0)),
        ((0, 0, 255), (255, 255, 255)),
        ((255, 255, 255), (0, 0, 0)),
        ((0, 0, 0), (255, 255, 255)),
        ((255, 0, 0), (255, 255, 255)),
    ] {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(5000));
        assert_eq!(rgb(x1, y1), background);
        assert_edge(rgb(x1 + ring_edge, y1), ink);
        assert_edge(rgb(x2 + ring_edge, y2), ink);
    }
    set(ui, "display-test-points", list(vec![contact(x2, y2)]));
    assert_edge(rgb(x1 + ring_edge, y1), (255, 0, 0));
    assert_edge(rgb(x2 + ring_edge, y2), (255, 255, 255));
    set(ui, "display-test-points", list(vec![]));
    assert_edge(rgb(x2 + ring_edge, y2), (255, 0, 0));
    assert_eq!(string(get(ui, "display-test-coordinates")), "X 100 Y 200\nX 200 Y 250");
    set(ui, "display-test-hardware-input", false);
    let position = slint::LogicalPosition::new(x1 as f32, y1 as f32);
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    assert_edge(rgb(x1 + ring_edge, y1), (255, 255, 255));
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
    assert_edge(rgb(x1 + ring_edge, y1), (255, 0, 0));
    let header_x = (size.width as f32 * 0.8).round() as u32;
    let header_y = (size.height as f32 * 0.05).round() as u32;
    set(ui, "display-test-hardware-input", true);
    set(ui, "display-test-points", list(vec![contact(header_x, header_y)]));
    assert_edge(rgb(header_x + ring_edge, header_y), (255, 255, 255));
    set(ui, "display-test-points", list(vec![]));
    set(ui, "display-test-hardware-input", false);
    let exit = slint::LogicalPosition::new(header_x as f32, header_y as f32);
    ui.window().dispatch_event(WindowEvent::PointerPressed { position: exit, button: PointerEventButton::Left });
    assert_edge(rgb(header_x + ring_edge, header_y), (255, 255, 255));
    ui.window().dispatch_event(WindowEvent::PointerReleased { position: exit, button: PointerEventButton::Left });
    assert!(matches!(get(ui, "screen"), Value::EnumerationValue(_, name) if name == "extras"));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(600));
    screen(ui, "display-test");
    let _ = ui.window().take_snapshot()?;
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(600));
    assert_eq!(rgb(5, (ui.window().size().height as f32 * 0.5) as u32), (255, 0, 0)); // Re-enter starts a new cycle.
    send_key(ui, slint::platform::Key::Escape);
    assert!(matches!(get(ui, "screen"), Value::EnumerationValue(_, name) if name == "extras"));
    Ok(())
}

fn speed_text(speed: f64, miles: bool) -> String {
    // As in crates/screens/src/screens/stats_screen.rs: snap signed zero and drop the decimal once the
    // reading rounds to 10. The device deliberately limits readout width.
    let converted = speed as f32 * if miles { 0.621371_f32 } else { 1.0 };
    let converted = if converted.abs() < 0.05 { 0.0 } else { converted };
    if (converted * 10.0).round() / 10.0 >= 10.0 { format!("{converted:.0}") } else { format!("{converted:.1}") }
}

pub(crate) fn tick(ui: &ComponentInstance, controls: &ComponentInstance, seconds: f64) {
    let prop = |name| controls.get_property(name).unwrap();
    let connected = boolean(prop("connected"));
    let speed = if !connected {
        0.0
    } else if boolean(prop("animate")) {
        18.0 + 12.0 * (seconds * 0.3).sin()
    } else {
        number(prop("speed"))
    };
    let miles = string(get(ui, "distance-label")) == "Miles";
    set(ui, "speed", text(&speed_text(speed, miles)));
    set(ui, "speed-unit", text(if miles { "MPH" } else { "KPH" }));
    set(ui, "speed-fraction", (speed / 60.0).clamp(0.0, 1.0));
    set(ui, "utilization-fraction", (speed / 65.0).clamp(0.0, 1.0));
    set(ui, "is-connected", connected);
    let lights = string(prop("lights"));
    let message = match lights.as_str() {
        "none" if connected => "No lights set up",
        "ready" | "refloat" if connected => "",
        _ => "No board connected",
    };
    set(ui, "board-lights-message", text(message));
    set(ui, "refloat-brightness", lights == "refloat");
    set(ui, "bms-message", text(if connected { "" } else { "No board connected" }));
    set(ui, "menu-show-lock", connected);
    set(ui, "connection-state", if connected { 2 } else { 0 });
    set(ui, "connection-state-label", text(if connected { "Connected" } else { "Disconnected" }));
    set(ui, "menu-connect-label", text(if connected { "Disconnect" } else { "Connect" }));
    for name in ["left-pad", "right-pad", "remote-battery", "rssi"] {
        set(ui, name, prop(name));
    }
    set(ui, "remote-charging", prop("charging"));
    set(ui, "charge-percent", prop("remote-battery"));
    if string(get(ui, "board-battery")).ends_with('V') {
        set(ui, "board-battery", text(&format!("{:.1}V", 60.0 + number(prop("battery")) * 0.24)));
    } else {
        set(ui, "board-battery", text(&format!("{:.0}%", number(prop("battery")))));
    }
    let x = number(prop("joystick-x"));
    let y = number(prop("joystick-y"));
    for (name, position) in [("stick-x", x), ("stick-y", y)] {
        let found = [("low-found", true.into()), ("high-found", true.into())];
        let range = [("low", (-1.0).into()), ("high", 1.0.into()), ("position", position.into())];
        set(ui, name, record(&range.into_iter().chain(found).collect::<Vec<_>>()));
    }
    let flat = x.hypot(y) < 0.08;
    set(ui, "motion-x", x);
    set(ui, "motion-y", y);
    set(ui, "motion-tilt", x.hypot(y).min(1.0).asin().to_degrees().round());
    set(ui, "motion-pose", if flat { 0 } else { 2 });
    set(ui, "motion-accel", text(&format!("{x:.2}  {y:.2}  1.00")));
    set(ui, "motion-gyro", text("0  0  0"));
    let duty = string(get(ui, "secondary-stat-left-label")) == "Duty";
    set(
        ui,
        "secondary-stat-left-value",
        text(&if duty {
            format!("{:.0}%", speed / 65.0 * 100.0)
        } else if string(get(ui, "temperature-label")) == "Fahrenheit" {
            "90°F".into()
        } else {
            "32°C".into()
        }),
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn load(path: &Path, component: &str) -> Result<ComponentInstance, Box<dyn std::error::Error>> {
    let compiler = Compiler::default();
    let result = spin_on::spin_on(compiler.build_from_path(path));
    for diagnostic in result.diagnostics() {
        eprintln!("{diagnostic}");
    }
    Ok(result.component(component).ok_or("UI compilation failed")?.create()?)
}

#[cfg(not(target_arch = "wasm32"))]
fn verify_boards_actions(
    root: &Path,
    ui_root: &Path,
    width: u32,
    height: u32,
    square: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    use slint::platform::{PointerEventButton, WindowEvent};
    use std::rc::Rc;

    let ui = load(&app_window(ui_root), "AppWindow")?;
    let controls = load(&root.join("firmware/simulator/controls.slint"), "SimulatorControls")?;
    initialize(&ui, &controls, width.into(), height.into(), square);
    set(
        &ui,
        "paired-boards",
        list(
            (0..2)
                .map(|index| {
                    record(&[
                        ("mac", text(&format!("00:00:0{}", index + 1))),
                        ("index", index.into()),
                        ("is-active", (index == 0).into()),
                        ("is-ble", (index == 1).into()),
                    ])
                })
                .collect(),
        ),
    );
    let actions = Rc::new(RefCell::new(Vec::new()));
    for name in ["select-board", "delete-board"] {
        let actions = actions.clone();
        ui.set_global_callback("UiState", name, move |args| {
            actions.borrow_mut().push((name, number(args[0].clone()) as i32));
            Value::Void
        })?;
    }
    ui.show()?;
    screen(&ui, "boards");
    let _ = ui.window().take_snapshot()?;
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(600));
    let _ = ui.window().take_snapshot()?;
    let scale = width.min(height) as f32 / 240.0;
    // Rows are 34px tall with 8px between them; an open board adds an actions row.
    let press = |x: f32, row: u32| -> Result<(), Box<dyn std::error::Error>> {
        let position = slint::LogicalPosition::new(width as f32 * x, (65.0 + row as f32 * 42.0) * scale);
        ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
        ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        let _ = ui.window().take_snapshot()?;
        Ok(())
    };
    let (connect, delete) = (0.35, 0.65);
    press(0.5, 0)?;
    assert!(actions.borrow().is_empty(), "A tap must only open the actions");
    press(connect, 1)?;
    assert_eq!(&*actions.borrow(), &[("select-board", 0)]);
    press(delete, 1)?;
    assert_eq!(actions.borrow().last(), Some(&("delete-board", 0)));

    // A second tap closes the actions, so the other board moves back up.
    press(0.5, 0)?;
    press(0.5, 1)?;
    assert_eq!(actions.borrow().len(), 2);
    press(delete, 2)?;
    assert_eq!(actions.borrow().last(), Some(&("delete-board", 1)));

    // Opening one board closes the other.
    press(0.5, 0)?;
    press(connect, 1)?;
    assert_eq!(&actions.borrow()[2..], &[("delete-board", 1), ("select-board", 0)]);

    // Removing a board must not leave the next one open in its place.
    boards(&ui, true);
    let _ = ui.window().take_snapshot()?;
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
    let _ = ui.window().take_snapshot()?;
    press(delete, 1)?;
    assert_eq!(actions.borrow().len(), 4);
    ui.hide()?;
    Ok(())
}

/// The visual comparison also draws the pages of older versions. Up to 0.12 they were in another folder.
#[cfg(not(target_arch = "wasm32"))]
fn app_window(ui_root: &Path) -> std::path::PathBuf {
    let old = ui_root.join("firmware/src/slint/app-window.slint");
    if old.exists() { old } else { ui_root.join("firmware/slint/app-window.slint") }
}
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let option = |key: &str, fallback: &str| {
        args.windows(2).find(|a| a[0] == key).map(|a| a[1].clone()).unwrap_or(fallback.into())
    };
    let root = option("--root", ".");
    let root = Path::new(&root);
    let ui_root = option("--ui-root", &root.to_string_lossy());
    let ui_root = Path::new(&ui_root);
    let smoke = args.iter().any(|s| s == "--smoke-test");
    let capture = args.iter().any(|s| s == "--capture");
    if smoke || capture {
        slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
            i_slint_backend_testing::TestingBackendOptions {
                mock_time: true,
                threading: false,
                renderer_name: Some("software".into()),
            },
        )))?;
    }
    if capture {
        BASELINE.set(args.iter().any(|s| s == "--baseline"));
        capture_scenarios(
            root,
            ui_root,
            Path::new(&option("--snapshot-dir", "build/simulator/snapshots")),
            option("--width", "466").parse()?,
            option("--height", "466").parse()?,
            args.iter().any(|s| s == "--square"),
        )?;
        return Ok(());
    }
    let ui = load(&app_window(ui_root), "AppWindow")?;
    let controls = load(&root.join("firmware/simulator/controls.slint"), "SimulatorControls")?;
    initialize(
        &ui,
        &controls,
        option("--width", "466").parse()?,
        option("--height", "466").parse()?,
        args.iter().any(|s| s == "--square"),
    );
    tick(&ui, &controls, 0.0);
    if smoke {
        // Invoke each real exported callback to catch UI/simulator contract drift.
        let callbacks: Vec<_> = ui.definition().global_callbacks("UiState").unwrap().collect();
        for name in &callbacks {
            ui.invoke_global(
                "UiState",
                name,
                &match name.as_str() {
                    "screen-changed" => {
                        vec![Value::EnumerationValue("Screen".into(), "stats".into())]
                    }
                    "change-setting" => vec![Value::EnumerationValue("Setting".into(), "distance".into())],
                    "game-event" => vec![0.into(), 0.into(), 0.into()],
                    "board-lights-changed"
                    | "select-board"
                    | "delete-board"
                    | "select-device"
                    | "games-launch"
                    | "update-selected"
                    | "wifi-select"
                    | "wifi-key" => vec![0.into()],
                    _ => vec![],
                },
            )
            .unwrap();
        }
        // One of them locked the board.
        ui.invoke_global("UiState", "lock-page-closed", &[])?;
        assert_eq!(number(get(&ui, "lock-page")), 0.0);
        ui.invoke_global("UiState", "open-extras", &[])?;
        assert!(matches!(get(&ui, "screen"), Value::EnumerationValue(_, name) if name == "extras"));
        ui.invoke_global("UiState", "open-games", &[])?;
        ui.invoke_global("UiState", "games-back", &[])?;
        assert!(matches!(get(&ui, "screen"), Value::EnumerationValue(_, name) if name == "extras"));
        ui.invoke_global("UiState", "extras-back", &[])?;
        assert!(matches!(get(&ui, "screen"), Value::EnumerationValue(_, name) if name == "about"));
        controls.set_property("remote-battery", 73.into())?;
        controls.set_property("charging", true.into())?;
        screen(&ui, "charge");
        ui.invoke_global("UiState", "charge-poll", &[])?;
        assert_eq!(number(get(&ui, "charge-percent")), 73.0);
        assert_eq!(string(get(&ui, "charge-label")), "Charging");
        assert_eq!(string(get(&ui, "charge-current")), "480 mA");
        controls.set_property("charge-current", 0.into())?;
        ui.invoke_global("UiState", "charge-poll", &[])?;
        assert_eq!(string(get(&ui, "charge-current")), "");
        controls.set_property("charge-current", 480.into())?;
        ui.invoke_global("UiState", "charge-poll", &[])?;
        assert_eq!(string(get(&ui, "charge-current")), "480 mA");
        ui.invoke_global("UiState", "charge-tapped", &[])?;
        assert!(matches!(get(&ui, "screen"), Value::EnumerationValue(_, name) if name == "stats"));
        controls.set_property("charging", false.into())?;
        ui.invoke_global("UiState", "charge-poll", &[])?;
        assert_eq!(string(get(&ui, "charge-label")), "Power connected");
        assert_eq!(string(get(&ui, "charge-current")), "");
        set(&ui, "dimming-mode-label", text("Off"));
        for (i, label) in ["Off", "50%", "Screen off"].into_iter().enumerate() {
            let setting = Value::EnumerationValue("Setting".into(), "dimming".into());
            ui.invoke_global("UiState", "change-setting", &[setting])?;
            ui.invoke_global("UiState", "choose", &[(i as i32).into()])?;
            assert_eq!(string(get(&ui, "dimming-mode-label")), label);
        }
        controls.set_property("connected", false.into())?;
        tick(&ui, &controls, 0.0);
        assert!(!boolean(get(&ui, "is-connected")));
        assert_eq!(string(get(&ui, "speed")), "0.0");
        ui.invoke_global("UiState", "menu-connect", &[])?;
        tick(&ui, &controls, 0.0);
        assert!(boolean(get(&ui, "is-connected")));
        controls.set_property("animate", false.into())?;
        controls.set_property("speed", 40.into())?;
        set(&ui, "distance-label", text("Miles"));
        tick(&ui, &controls, 0.0);
        assert_eq!(string(get(&ui, "speed")), "25");
        for (speed, expected) in
            [(0.0, "0.0"), (-0.01, "0.0"), (8.8, "8.8"), (9.94, "9.9"), (9.95, "10"), (28.0, "28"), (28.8, "29")]
        {
            assert_eq!(speed_text(speed, false), expected);
        }
        ui.invoke_global("UiState", "wifi-manual", &[])?;
        ui.invoke_global("UiState", "wifi-key", &[1.into()])?;
        ui.invoke_global("UiState", "wifi-key", &[1.into()])?;
        assert_eq!(string(get(&ui, "wifi-value")), "b");
        ui.invoke_global("UiState", "wifi-key", &[2.into()])?;
        assert_eq!(string(get(&ui, "wifi-value")), "bd");
        ui.invoke_global("UiState", "wifi-key", &[11.into()])?;
        assert_eq!(string(get(&ui, "wifi-value")), "b");
        ui.invoke_global("UiState", "wifi-done", &[])?;
        assert_eq!(string(get(&ui, "wifi-saved")), "b");
        assert!(boolean(get(&ui, "wifi-secret")));
        assert_eq!(string(get(&ui, "wifi-value")), "");
        let snapshots = root.join("build/simulator/snapshots");
        std::fs::create_dir_all(&snapshots)?;
        ui.show()?;
        verify_boards_actions(
            root,
            ui_root,
            ui.window().size().width,
            ui.window().size().height,
            args.iter().any(|s| s == "--square"),
        )?;
        verify_display_test(&ui)?;
        for name in [
            "stats",
            "menu",
            "display",
            "theme-color",
            "choice",
            "settings",
            "sound",
            "boards",
            "board-lights",
            "bms",
            "pairing",
            "wifi",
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
            "extras",
            "display-test",
            "games",
        ] {
            screen(&ui, name);
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(600));
            save_snapshot(&ui, &snapshots.join(format!("{name}.png")))?;
        }
        controls.show()?;
        save_snapshot(&controls, &snapshots.join("controls.png"))?;
        println!(
            "Simulator smoke test passed: {} callbacks, telemetry, connection, units, keyboard and screen rendering",
            callbacks.len()
        );
        return Ok(());
    }
    let timer = Timer::default();
    let weak = ui.as_weak();
    let cweak = controls.as_weak();
    let start = Instant::now();
    timer.start(TimerMode::Repeated, Duration::from_millis(50), move || {
        if let (Some(ui), Some(controls)) = (weak.upgrade(), cweak.upgrade()) {
            tick(&ui, &controls, start.elapsed().as_secs_f64());
        }
    });
    ui.show()?;
    controls.show()?;
    slint_interpreter::run_event_loop()?;
    Ok(())
}

/// Fresh instances for each fixture prevent callback order and preceding screens
/// from changing screenshots. The same harness renders base and PR UI sources.
#[cfg(not(target_arch = "wasm32"))]
fn capture_scenarios(
    root: &Path,
    ui_root: &Path,
    output: &Path,
    width: f64,
    height: f64,
    square: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(output)?;
    for name in [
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
    ] {
        if BASELINE.get() && (name.ends_with("-focus") || name.ends_with("-edit")) {
            continue;
        }
        let ui = load(&app_window(ui_root), "AppWindow")?;
        let controls = load(&root.join("firmware/simulator/controls.slint"), "SimulatorControls")?;
        initialize(&ui, &controls, width, height, square);
        controls.set_property("animate", false.into())?;
        controls.set_property("speed", 28.into())?;
        if name == "stats-disconnected" {
            controls.set_property("connected", false.into())?;
        }
        if name == "stats-low-battery" {
            controls.set_property("battery", 8.into())?;
            controls.set_property("remote-battery", 12.into())?;
            controls.set_property("rssi", (-92).into())?;
        }
        if name == "charge-full" {
            controls.set_property("remote-battery", 100.into())?;
        }
        if name == "charge" || name == "charge-estimate" || name == "charge-no-current" {
            controls.set_property("charging", true.into())?;
        }
        if name == "charge-no-current" {
            controls.set_property("charge-current", 0.into())?;
        }
        tick(&ui, &controls, 0.0);
        if name == "charge-full" {
            set(&ui, "charge-label", text("Charged"));
        }
        if name == "charge-estimate" {
            set(&ui, "charge-time-estimate", text("About 40 min remaining"));
        }
        let target = match name {
            "menu-focus" | "header-focus" | "shutdown-focus" => "menu",
            "settings-focus" => "settings",
            "display-focus" | "display-edit" => "display",
            "theme-color-focus" | "theme-color-edit" => "theme-color",
            "inputs-focus" => "inputs",
            "boards-focus" => "boards",
            "bms-focus" => "bms",
            "board-locked" | "board-alarm" | "stats-disconnected" | "stats-low-battery" => "stats",
            "charge-full" | "charge-estimate" | "charge-no-current" => "charge",
            "boards-empty" => {
                boards(&ui, false);
                "boards"
            }
            "wifi-keyboard" | "keyboard-focus" => {
                edit_wifi(&ui, true);
                set(&ui, "wifi-value", text("secret"));
                set(&ui, "wifi-masked-value", text("******"));
                "wifi"
            }
            "shutdown-dialog" => "menu",
            "display-test-multi-touch" => "display-test",
            _ => name,
        };
        if name == "board-locked" {
            set(&ui, "lock-page", 1);
        }
        if name == "board-alarm" {
            set(&ui, "lock-page", 2);
            set(&ui, "lock-message", text("Someone is moving your board."));
        }
        if name == "pairing" {
            set(&ui, "pairing-code", text("1234"));
            set(&ui, "pairing-status", text("Simulated board ready to pair"));
            set(&ui, "pairing-action-text", text("Pair"));
        }
        if name == "update" {
            set(&ui, "updates", strings(&["Simulator firmware"]));
            set(&ui, "update-show-dropdown", true);
            set(&ui, "update-body", text("A simulated update is available"));
            set(&ui, "update-primary-text", text("Install"));
        }
        screen(&ui, target);
        if BASELINE.get() && !matches!(get(&ui, "screen"), Value::EnumerationValue(_, member) if member == target) {
            eprintln!("Base fixture skipped screen {target}: not available in this revision");
            continue;
        }
        ui.show()?;
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(600));
        if name == "display-test-multi-touch" {
            set(&ui, "display-test-hardware-input", true);
            let points = [(width * 0.3, height * 0.5), (width * 0.7, height * 0.6)];
            set(
                &ui,
                "display-test-points",
                list(
                    points
                        .iter()
                        .map(|(x, y)| {
                            Value::Struct(Struct::from_iter([("x".into(), (*x).into()), ("y".into(), (*y).into())]))
                        })
                        .collect(),
                ),
            );
            set(
                &ui,
                "display-test-coordinates",
                text(&format!("X {:.0} Y {:.0}\nX {:.0} Y {:.0}", points[0].0, points[0].1, points[1].0, points[1].1)),
            );
        }
        if name.ends_with("-focus") || name.ends_with("-edit") {
            // Instantiate the controls and settle the transition before moving focus.
            let _ = ui.window().take_snapshot()?;
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(600));
            match name {
                "shutdown-focus" => {
                    handle(&ui, &controls, "menu-shutdown", &[]);
                    let _ = ui.window().take_snapshot()?;
                    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(40));
                    send_key(&ui, slint::platform::Key::Tab);
                }
                "header-focus" => {
                    send_key(&ui, slint::platform::Key::Backtab);
                }
                "boards-focus" => {
                    // Open the first board; focus moves to its Connect action.
                    send_key(&ui, slint::platform::Key::Return);
                    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
                    let _ = ui.window().take_snapshot()?;
                    send_key(&ui, slint::platform::Key::Return);
                    let _ = ui.window().take_snapshot()?;
                }
                "bms-focus" => {
                    // Scrolls to the cells.
                    send_key(&ui, slint::platform::Key::Return);
                    for _ in 0..4 {
                        send_key(&ui, slint::platform::Key::Tab);
                    }
                }
                "inputs-focus" => send_key(&ui, slint::platform::Key::Tab),
                _ => {
                    // The first press only shows the focus.
                    send_key(&ui, slint::platform::Key::Return);
                    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(40));
                    if name.ends_with("-edit") {
                        send_key(&ui, slint::platform::Key::Return);
                    }
                }
            }
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
        }
        if name == "shutdown-dialog" {
            handle(&ui, &controls, "menu-shutdown", &[]);
        }
        save_snapshot(&ui, &output.join(format!("{name}.png")))?;
        ui.hide()?;
    }
    println!("Captured deterministic screenshots in {}", output.display());
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn save_snapshot(ui: &ComponentInstance, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let pixels = ui.window().take_snapshot()?;
    assert!(pixels.width() > 0 && pixels.height() > 0);
    let mut encoder = png::Encoder::new(std::fs::File::create(path)?, pixels.width(), pixels.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(pixels.as_bytes())?;
    Ok(())
}
