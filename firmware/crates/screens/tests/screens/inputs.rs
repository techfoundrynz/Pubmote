//! The Inputs page, and those of the curve and the buttons.
use super::support::*;
use pm_hal::fake;
use pm_settings::{state::*, types::*};
use pm_ui::{Screen, slint::Model};

/// Waits for the quiet save and does it.
fn save(app: &App) {
    app.ui.advance_ms(800);
    assert_eq!(work_count(), 1);
    run_work().unwrap();
    app.ui.run_pending();
}
fn actions(app: &App) -> Vec<(i32, String, bool)> {
    app.state().get_button_rows().iter().map(|row| (row.gesture, row.action.into(), row.fixed)).collect()
}

#[test]
fn a_direction_changes_only_after_a_question() {
    let _g = fake::start();
    let app = App::with(|s| s.calibration.invert_y = false);
    app.open(Screen::Inputs);
    let before = settings_get_calibration();
    app.state().invoke_invert_stick(true);
    assert_eq!(app.dialog().as_deref(), Some("Swap up and down?"));
    app.reject();
    assert_eq!((app.dialog(), settings_get_calibration()), (None, before));
    app.state().invoke_invert_stick(true);
    app.accept();
    assert_eq!(app.dialog(), None);
    assert!(app.state().get_invert_y());
    assert_eq!(settings_get_calibration(), CalibrationSettings { invert_y: true, ..before });
    app.state().invoke_invert_stick(false);
    assert_eq!(app.dialog().as_deref(), Some("Swap left and right?"));
    app.accept();
    assert_eq!(
        settings_get_calibration(),
        CalibrationSettings { invert_x: !before.invert_x, invert_y: true, ..before }
    );
    save(&app);
}

#[test]
fn the_curve_is_saved_when_its_page_closes() {
    let _g = fake::start();
    let app = App::with(|s| s.calibration.expo = 1.4);
    app.open(Screen::Inputs);
    app.open(Screen::StickCurve);
    app.open(Screen::Inputs);
    app.ui.advance_ms(800);
    assert_eq!(work_count(), 0, "nothing has changed");
    app.open(Screen::StickCurve);
    assert_eq!(app.state().get_expo_value(), 1.4);
    app.state().set_expo_value(2.0);
    assert_eq!(settings_get_calibration().expo, 1.4);
    app.open(Screen::Inputs);
    assert_eq!((settings_get_calibration().expo, app.state().get_expo_value()), (2.0, 2.0));
    save(&app);
}

#[test]
fn the_primary_button_gets_its_actions() {
    let _g = fake::start();
    let app = App::with(|s| {
        s.device.double_press_action = DoublePressAction::OpenMenu;
        s.device.double_hold_action = ButtonRole::None;
    });
    app.open(Screen::Inputs);
    app.state().invoke_open_button(0);
    app.assert_screen(Screen::Button);
    let row = |gesture, action: &str, fixed| (gesture, action.into(), fixed);
    let fixed = [row(0, "Press: select or C button", true), row(3, "Hold 1 s: power off", true)];
    assert_eq!(actions(&app)[..2], [row(1, "Open menu", false), row(2, "None", false)]);
    assert_eq!(actions(&app)[2..], fixed);

    app.state().invoke_open_button_action(2);
    app.assert_screen(Screen::ButtonAction);
    assert_eq!(rows(app.state().get_button_options()), ["None", "Menu / back", "Next stat", "Z button"]);
    assert_eq!(app.state().get_button_option(), 0);
    app.state().invoke_choose_button_action(3);
    app.assert_screen(Screen::Button);
    assert_eq!(actions(&app)[..2], [row(1, "Open menu", false), row(2, "Z button", false)]);
    app.state().invoke_open_button_action(1);
    assert_eq!(rows(app.state().get_button_options()), ["None", "Open menu", "Z button"]);
    assert_eq!(app.state().get_button_option(), 1);
    app.state().invoke_choose_button_action(0);
    let device = settings_get_device();
    assert_eq!((device.double_press_action, device.double_hold_action), (DoublePressAction::None, ButtonRole::ButtonZ));
    save(&app);
}

/// No remote has such a button yet, but its settings exist.
#[test]
fn the_other_buttons_get_their_actions() {
    let _g = fake::start();
    let all = [ButtonRole::NextStat, ButtonRole::None, ButtonRole::ButtonZ, ButtonRole::Menu];
    let app = App::with(|s| s.device.button_roles = [all; 2]);
    app.open(Screen::Inputs);
    app.state().invoke_open_button(2);
    let labels = |app: &App| actions(app).into_iter().map(|(_, action, _)| action).collect::<Vec<_>>();
    assert_eq!(labels(&app), ["Next stat", "None", "Z button", "Menu / back"]);
    app.state().invoke_open_button_action(3);
    assert_eq!((app.state().get_button_options().row_count(), app.state().get_button_option()), (6, 1));
    app.state().invoke_choose_button_action(ButtonRole::ButtonC as i32);
    assert_eq!(labels(&app), ["Next stat", "None", "Z button", "C button"]);
    let [first, _, held, _] = all;
    assert_eq!(settings_get_device().button_roles, [all, [first, ButtonRole::None, held, ButtonRole::ButtonC]]);
    save(&app);
}
