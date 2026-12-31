//! The Settings screen: what it shows, the live preview and saving.
use super::support::*;
use pm_hal::{EspErr, NvsValue, fake};
use pm_screens::display::display_get_bl_level;
use pm_settings::{records::*, state::*, types::*};
use pm_ui::{
    ButtonActions, Screen, Theme,
    slint::{Color, ComponentHandle, platform::software_renderer::RenderingRotation},
};

fn app() -> App {
    let app = App::with(|s| {
        s.device.auto_off_time = AutoOff::Minutes10;
        s.device.distance_units = DistanceUnits::Imperial;
        s.device.theme_color = 0xFF0000;
    });
    app.open(Screen::Settings);
    app
}

#[test]
fn the_stored_values_and_all_options_are_shown() {
    let _g = fake::start();
    let app = app();
    let state = app.state();
    for (model, options) in [
        (state.get_double_press_options(), settings_double_press_options()),
        (state.get_double_hold_options(), settings_double_hold_options()),
        (state.get_button_role_options(), settings_button_role_options()),
        (state.get_rotation_options(), settings_rotation_options()),
        (state.get_auto_off_options(), settings_auto_off_options()),
        (state.get_temp_units_options(), settings_temp_units_options()),
        (state.get_distance_units_options(), settings_distance_units_options()),
        (state.get_startup_sound_options(), settings_startup_sound_options()),
    ] {
        assert!(!options.is_empty());
        assert_eq!(rows(model), options);
    }
    let names = pm_board::EXTRA_BUTTONS.map(|button| button.map_or("", |button| button.name));
    assert_eq!([state.get_button2_name().as_str(), state.get_button3_name().as_str()], names);
    let roles = settings_get_device().button_roles.map(|roles| roles.map(|role| role as i32));
    let shown = [state.get_button2_actions(), state.get_button3_actions()];
    assert_eq!(shown.map(|shown| [shown.press, shown.double_press, shown.double_hold, shown.long_press]), roles);
    assert_eq!(state.get_brightness(), 200.0);
    assert_eq!(state.get_auto_off_index(), AutoOff::Minutes10 as i32);
    assert_eq!(state.get_distance_units_index(), 1);
    assert_eq!((state.get_theme_h(), state.get_theme_s(), state.get_theme_l()), (0.0, 100.0, 100.0));
}

#[test]
fn sliders_preview_without_saving() {
    let _g = fake::start();
    let app = app();
    let state = app.state();
    let theme = app.ui.window().global::<Theme>();
    state.set_brightness(33.0);
    state.set_theme_h(120.0);
    state.invoke_settings_changed();
    assert_eq!(display_get_bl_level(), 33);
    assert_eq!(theme.get_accent(), Color::from_rgb_u8(0, 255, 0));
    assert_eq!(theme.get_primary_button_text(), Color::from_rgb_u8(0, 0, 0)); // Dark on a light colour.
    state.set_theme_h(240.0);
    state.invoke_settings_changed();
    assert_eq!(theme.get_accent(), Color::from_rgb_u8(0, 0, 255));
    assert_eq!(theme.get_primary_button_text(), Color::from_rgb_u8(255, 255, 255));
    assert_eq!((settings_get_device().bl_level, settings_get_device().theme_color), (200, 0xFF0000));
}

#[test]
fn a_picked_rotation_shows_at_once() {
    let _g = fake::start();
    let mut app = app();
    app.draw();
    use RenderingRotation::*;
    for (index, expected) in [(2, Rotate180), (1, Rotate90), (3, Rotate270), (99, Rotate270), (0, NoRotation)] {
        app.state().set_rotation_index(index); // As the stick or a tap on the list does.
        app.draw(); // Notices the change,
        app.draw(); // and turns.
        assert_eq!(app.ui.rotation(), expected);
        assert!(fake::lcd::panel().pixels == app.ui.render_native());
        app.assert_screen(Screen::Settings);
    }
    assert_eq!(settings_get_device().screen_rotation as i32, 0);
}

#[test]
fn saving_stores_every_field_and_returns_to_the_menu() {
    let _g = fake::start();
    let mut app = app();
    app.draw();
    let upright = fake::lcd::panel().pixels;
    assert!(upright == app.ui.render_native());
    let state = app.state();
    let before = settings_get_device();
    settings_set_pocket_mode(PocketMode::Enabled); // Not a field of this screen.
    state.set_brightness(77.9);
    state.set_double_press_index(1);
    state.set_double_hold_index(3);
    // Out of range: keeps the stored value.
    state.set_button2_actions(ButtonActions { press: 2, double_press: 4, double_hold: 3, long_press: 1 });
    state.set_button3_actions(ButtonActions { press: 99, double_press: -1, double_hold: 5, long_press: 2 });
    state.set_rotation_index(2);
    state.set_auto_off_index(99); // Out of range: keeps the stored value.
    state.set_temp_units_index(1);
    state.set_distance_units_index(0);
    state.set_startup_sound_index(0);
    assert!(!state.get_connection_alerts());
    state.set_connection_alerts(true);
    state.set_theme_h(240.0);
    state.invoke_settings_save();
    app.operate("Saving settings...").unwrap();
    app.assert_screen(Screen::Menu);
    let device = settings_get_device();
    assert_eq!((device.bl_level, device.auto_off_time), (77, AutoOff::Minutes10));
    assert_eq!(device.double_press_action, DoublePressAction::OpenMenu);
    assert_eq!(device.double_hold_action, ButtonRole::ButtonZ);
    let [press, double, ..] = before.button_roles[1];
    let button2 = [ButtonRole::NextStat, ButtonRole::Select, ButtonRole::ButtonZ, ButtonRole::Menu];
    assert_eq!(device.button_roles, [button2, [press, double, ButtonRole::ButtonC, ButtonRole::NextStat]]);
    assert_eq!(device.screen_rotation as i32, 2);
    assert_eq!((device.temp_units, device.distance_units), (TempUnits::Fahrenheit, DistanceUnits::Metric));
    assert_eq!((device.startup_sound, device.theme_color), (StartupSound::Disabled, 0x0000FF));
    assert_eq!(device.pocket_mode, PocketMode::Enabled);
    assert_eq!(device.connection_alerts, ConnectionAlerts::On);
    assert!(logged("Dropdown index 99 out of range"));
    assert_eq!(display_get_bl_level(), 77);
    let stored = fake::nvs::dump();
    let value = |name: &str| stored.iter().find(|((_, key), _)| key == name).map(|(_, v)| v.clone());
    assert_eq!(value("theme_color"), Some(NvsValue::U32(0x0000FF)));
    assert_eq!(value("conn_alerts"), Some(NvsValue::U32(1)));
    // Without a restart, the menu shows upside down.
    app.draw();
    assert_eq!(app.ui.rotation(), RenderingRotation::Rotate180);
    assert!(fake::lcd::panel().pixels == app.ui.render_native());
}

#[test]
fn a_failed_save_stays_on_the_screen() {
    let _g = fake::start();
    let app = app();
    fake::nvs::fail_writes(Some(EspErr::FAIL));
    app.state().invoke_settings_save();
    assert!(app.operate("Saving settings...").is_err());
    app.assert_screen(Screen::Settings);
    assert_eq!(app.state().get_operation_error(), "The operation could not finish. Please try again.");
}
