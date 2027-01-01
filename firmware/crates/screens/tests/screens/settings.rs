//! The Display and the Settings screen, and those behind them: what they show, and that a change applies at once.
use super::support::*;
use pm_board::IMU_ENABLED;
use pm_hal::{NvsValue, fake};
use pm_screens::display::{display_get_bl_level, display_get_hbm, display_supports_hbm};
use pm_services::led::led_is_supported;
use pm_settings::{records::*, state::*, types::*};
use pm_ui::{
    Screen, Setting, Theme,
    slint::{Color, ComponentHandle, platform::software_renderer::RenderingRotation},
};

fn app(screen: Screen) -> App {
    let app = App::with(|s| {
        s.device.auto_off_time = AutoOff::Minutes10;
        s.device.distance_units = DistanceUnits::Imperial;
        s.device.theme_color = 0xFF0000;
        s.device.startup_sound = StartupSound::Beep;
    });
    app.open(screen);
    app
}
fn stored(name: &str) -> Option<NvsValue> {
    fake::nvs::dump().into_iter().find(|((_, key), _)| key == name).map(|(_, value)| value)
}

#[test]
fn the_stored_values_are_shown() {
    let _g = fake::start();
    let app = app(Screen::Display);
    let state = app.state();
    assert_eq!((state.get_brightness(), state.get_rotation_label().as_str()), (78.0, "None"));
    assert_eq!((state.get_theme_h(), state.get_theme_s(), state.get_theme_l()), (0.0, 100.0, 100.0));
    assert_eq!(state.get_led_mode_supported(), led_is_supported());
    assert_eq!((state.get_dimming_mode_supported(), state.get_hbm_supported()), (IMU_ENABLED, display_supports_hbm()));
    let labels = [state.get_auto_off_label(), state.get_distance_label(), state.get_temperature_label()];
    assert_eq!(labels, ["10 minutes", "Miles", "Celsius"]);
}

#[test]
fn sliders_apply_at_once_and_are_saved_later() {
    let _g = fake::start();
    let app = app(Screen::Display);
    let state = app.state();
    let theme = app.ui.window().global::<Theme>();
    for (percent, level) in [(5.0, 13), (50.0, 128), (100.0, 255), (33.0, 84)] {
        state.set_brightness(percent);
        state.invoke_brightness_edited();
        assert_eq!((display_get_bl_level(), settings_get_device().bl_level), (level, level));
    }
    app.ui.advance_ms(749);
    assert_eq!(work_count(), 0);
    app.ui.advance_ms(1);
    run_work().unwrap();
    assert_eq!(stored("bl_level"), Some(NvsValue::U32(84)));

    app.open(Screen::ThemeColor);
    state.set_theme_h(120.0);
    state.invoke_theme_color_edited();
    assert_eq!(theme.get_accent(), Color::from_rgb_u8(0, 255, 0));
    assert_eq!(theme.get_primary_button_text(), Color::from_rgb_u8(0, 0, 0)); // Dark on a light colour.
    state.set_theme_h(240.0);
    state.invoke_theme_color_edited();
    assert_eq!(theme.get_accent(), Color::from_rgb_u8(0, 0, 255));
    assert_eq!(theme.get_primary_button_text(), Color::from_rgb_u8(255, 255, 255));
    app.open(Screen::Display); // Saves at once.
    run_work().unwrap();
    assert_eq!(stored("theme_color"), Some(NvsValue::U32(0x0000FF)));
}

#[test]
fn a_press_switches_to_the_next_value() {
    let _g = fake::start();
    let app = app(Screen::Settings);
    let state = app.state();
    let press = |setting| {
        state.invoke_change_setting(setting);
        app.assert_screen(Screen::Settings);
    };
    press(Setting::Distance);
    press(Setting::Temperature);
    assert_eq!(
        (state.get_distance_label().as_str(), state.get_temperature_label().as_str()),
        ("Kilometers", "Fahrenheit")
    );
    let device = settings_get_device();
    assert_eq!((device.distance_units, device.temp_units), (DistanceUnits::Metric, TempUnits::Fahrenheit));
    for label in ["Melody", "Off", "Beep"] {
        press(Setting::StartupSound);
        assert_eq!(state.get_startup_sound_label(), label);
    }
    for label in ["Solid", "Alerts", "Off"] {
        press(Setting::LedMode);
        assert_eq!(state.get_led_mode_label(), label);
    }
    press(Setting::ConnectionAlerts);
    assert!(state.get_connection_alerts());
    press(Setting::Haptics);
    assert!(!state.get_haptics());
    app.open(Screen::Menu);
    run_work().unwrap();
    for (name, value) in [("distance_units", 0), ("temp_units", 1), ("conn_alerts", 1), ("haptics", 0)] {
        assert_eq!(stored(name), Some(NvsValue::U32(value)), "{name}");
    }
}

#[test]
fn a_list_applies_the_choice_and_goes_back() {
    let _g = fake::start();
    let app = app(Screen::Settings);
    let state = app.state();
    let open = |setting, from, title: &str| {
        app.open(from);
        state.invoke_change_setting(setting);
        app.assert_screen(Screen::Choice);
        assert_eq!(state.get_choice_title(), title);
    };
    open(Setting::AutoOff, Screen::Settings, "AUTO-OFF");
    assert_eq!(rows(state.get_choice_options()), settings_auto_off_options());
    assert_eq!(state.get_choice(), AutoOff::Minutes10 as i32);
    state.invoke_choose(99); // Keeps the stored value.
    app.assert_screen(Screen::Settings);
    assert_eq!(settings_get_device().auto_off_time, AutoOff::Minutes10);
    open(Setting::AutoOff, Screen::Settings, "AUTO-OFF");
    state.invoke_choose(0);
    app.assert_screen(Screen::Settings);
    assert_eq!((settings_get_device().auto_off_time, state.get_auto_off_label().as_str()), (AutoOff::Disabled, "Off"));

    for (i, label) in ["Off", "50%", "Screen off"].into_iter().enumerate().rev() {
        open(Setting::Dimming, Screen::Display, "DIMMING");
        assert_eq!(rows(state.get_choice_options()), settings_dimming_options());
        state.invoke_choose(i as i32);
        app.assert_screen(Screen::Display);
        assert_eq!(state.get_dimming_mode_label(), label);
    }
    let labels: &[&str] = match (display_supports_hbm(), IMU_ENABLED) {
        (true, true) => &["Off", "Raise", "Always"],
        (true, false) => &["Off", "Always"],
        (false, _) => &["Off"],
    };
    for (i, label) in labels.iter().enumerate().rev() {
        open(Setting::Hbm, Screen::Display, "HBM MODE");
        assert_eq!(rows(state.get_choice_options()), labels);
        state.invoke_choose(i as i32);
        app.assert_screen(Screen::Display);
        assert_eq!(state.get_hbm_label(), *label);
        assert_eq!(display_get_hbm(), *label == "Always");
    }
    settings_set_hbm_mode(HbmMode::Always);
    state.set_brightness(50.0);
    state.invoke_brightness_edited();
    assert_eq!((state.get_hbm_label().as_str(), display_get_hbm()), ("Off", false));
}

#[test]
fn a_chosen_rotation_shows_at_once() {
    let _g = fake::start();
    let mut app = app(Screen::Display);
    app.draw();
    use RenderingRotation::*;
    for (index, expected) in [(2, Rotate180), (1, Rotate90), (3, Rotate270), (0, NoRotation)] {
        app.state().invoke_change_setting(Setting::Rotation);
        app.assert_screen(Screen::Choice);
        app.state().invoke_choose(index);
        app.assert_screen(Screen::Display);
        app.ui.advance_ms(600); // The page slides in.
        app.draw(); // Notices the change,
        app.draw(); // and turns.
        assert_eq!(app.ui.rotation(), expected);
        assert!(fake::lcd::panel().pixels == app.ui.render_native());
        assert_eq!(settings_get_device().screen_rotation as i32, index);
        assert_eq!(app.state().get_rotation_label(), settings_rotation_options()[index as usize]);
    }
}
