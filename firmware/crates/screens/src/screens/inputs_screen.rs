//! The Inputs page and those behind it: the curve of the stick, and what the buttons do.
use crate::screens::{
    input_calibration_screen::saved_axes,
    settings_screen::build_options_model,
    ui_access::{ask, global, set_screen},
};
use crate::ui::{screen_status::is_stick_curve_screen_active, ui_local::ui_local};
use crate::ui_operation::{ui_save_quietly, ui_save_quietly_flush};
use alloc::vec::Vec;
use core::{
    sync::atomic::{AtomicU8, Ordering::SeqCst},
    time::Duration,
};
use pm_control::remoteinputs::joystick_data;
use pm_core::stick::{AxisCalibration, convert_adc_to_axis};
use pm_services::preferences::save_device_settings;
use pm_settings::{input_state::settings_calibration_needed, records::*, state::*, types::*};
use pm_ui::{
    GestureAction, Screen, UiState,
    slint::{Timer, TimerMode},
};

const DOUBLE_PRESS: usize = 1;
const DOUBLE_HOLD: usize = 2;

/// 0: the primary button. 1 and 2: `button2` and `button3`.
static BUTTON: AtomicU8 = AtomicU8::new(0);
static GESTURE: AtomicU8 = AtomicU8::new(0);
fn button() -> usize {
    BUTTON.load(SeqCst) as usize
}

fn show(state: &UiState) {
    let settings = settings_snapshot();
    state.set_calibration_needed(settings_calibration_needed(&settings.pins, &settings.calibration));
    state.set_expo_value(settings.calibration.expo);
    state.set_invert_x(settings.calibration.invert_x);
    state.set_invert_y(settings.calibration.invert_y);
    state.set_double_press_opens_menu(settings.device.double_press_action == DoublePressAction::OpenMenu);
}
pub fn setup_inputs_properties() {
    global(|state| show(&state));
}
pub fn teardown_inputs_properties() {
    ui_save_quietly_flush();
}

/// Asks first, because the board would then go the other way.
pub fn handle_invert_stick(vertical: bool) {
    let title = if vertical { "Swap up and down?" } else { "Swap left and right?" };
    ask(title, "The board will then do the opposite. Try it with the wheel off the ground first.", "Swap", move || {
        let mut calibration = settings_get_calibration();
        let invert = if vertical { &mut calibration.invert_y } else { &mut calibration.invert_x };
        *invert = !*invert;
        settings_set_calibration(&calibration);
        ui_save_quietly(save_input_calibration);
        global(|state| show(&state));
    });
}

ui_local! {
    static STICK_TIMER: Timer = Timer::default();
}
/// How far the stick is pushed, without the curve. Of two axes, the one that is pushed further.
fn stick_push() -> f32 {
    let stick = joystick_data();
    let push = |axis: Option<AxisCalibration>, adc| {
        axis.map_or(0.0, |axis| convert_adc_to_axis(adc, &AxisCalibration { expo: 1.0, ..axis }))
    };
    let [x, y] = saved_axes();
    let (x, y) = (push(x, stick.x.into()), push(y, stick.y.into()));
    if x.abs() > y.abs() { x } else { y }
}
fn show_stick() {
    if is_stick_curve_screen_active() {
        global(|state| state.set_stick_push(stick_push()));
    } else {
        STICK_TIMER.with(|timer| timer.stop());
    }
}
pub fn setup_stick_curve_properties() {
    show_stick();
    STICK_TIMER.with(|timer| timer.start(TimerMode::Repeated, Duration::from_millis(30), show_stick));
}
pub fn save_stick_curve() {
    let mut calibration = settings_get_calibration();
    let Some(expo) = global(|state| state.get_expo_value()) else { return };
    if calibration.expo != expo {
        calibration.expo = expo;
        settings_set_calibration(&calibration);
        ui_save_quietly(save_input_calibration);
    }
}

fn show_button(state: &UiState) {
    let settings = settings_get_device();
    let row =
        |gesture: usize, action: &str, fixed| GestureAction { gesture: gesture as i32, action: action.into(), fixed };
    let roles = settings_button_role_options();
    let rows: Vec<GestureAction> = if button() == 0 {
        let double = settings_double_press_options()[settings.double_press_action as usize];
        [
            row(DOUBLE_PRESS, double, false),
            row(DOUBLE_HOLD, roles[settings.double_hold_action as usize], false),
            row(0, "Press: select or C button", true),
            row(3, "Hold 1 s: power off", true),
        ]
        .into()
    } else {
        let actions = settings.button_roles[button() - 1].into_iter().enumerate();
        actions.map(|(gesture, role)| row(gesture, roles[role as usize], false)).collect()
    };
    state.set_button_rows(rows.as_slice().into());
}
pub fn handle_open_button(index: i32) {
    BUTTON.store(index.clamp(0, 2) as u8, SeqCst);
    global(|state| {
        let name = match index {
            0 => "Primary button".into(),
            1 => state.get_button2_name(),
            _ => state.get_button3_name(),
        };
        state.set_button_name(name);
        show_button(&state);
        state.set_screen(Screen::Button);
    });
}
pub fn handle_open_button_action(gesture: i32) {
    let gesture = gesture.clamp(0, 3) as usize;
    GESTURE.store(gesture as u8, SeqCst);
    let settings = settings_get_device();
    let (options, current) = match (button(), gesture) {
        (0, DOUBLE_HOLD) => (settings_double_hold_options(), settings.double_hold_action as i32),
        (0, _) => (settings_double_press_options(), settings.double_press_action as i32),
        (button, _) => (settings_button_role_options(), settings.button_roles[button - 1][gesture] as i32),
    };
    global(|state| {
        state.set_button_gesture(gesture as i32);
        state.set_button_options(build_options_model(options));
        state.set_button_option(current);
        state.set_screen(Screen::ButtonAction);
    });
}
pub fn handle_choose_button_action(option: i32) {
    let gesture = GESTURE.load(SeqCst) as usize;
    let role = ButtonRole::from_raw(option);
    let mut settings = settings_get_device();
    match (button(), gesture) {
        (0, DOUBLE_HOLD) => {
            settings_set_double_hold_action(role.unwrap_or(settings.double_hold_action));
        }
        (0, _) => {
            settings_set_double_press_action(
                DoublePressAction::from_raw(option).unwrap_or(settings.double_press_action),
            );
        }
        (button, _) => {
            let present = &mut settings.button_roles[button - 1][gesture];
            *present = role.unwrap_or(*present);
            settings_set_button_roles(settings.button_roles);
        }
    }
    ui_save_quietly(save_device_settings);
    global(|state| {
        show(&state);
        show_button(&state);
    });
    set_screen(Screen::Button);
}
