//! The calibration of the stick, in four steps. Nothing changes before "Save".
use crate::screens::ui_access::{global, set_screen};
use crate::{
    ui::{screen_status::is_input_calibration_screen_active, ui_local::ui_local},
    ui_operation::ui_operation_start,
};
use alloc::boxed::Box;
use core::{cell::RefCell, ffi::CStr, time::Duration};
use pm_control::{input_router::*, remoteinputs::*};
use pm_core::stick::{
    AxisCalibration,
    calibration::{AxisView, Step, StickCalibration},
};
use pm_hal::{exec, logi};
use pm_services::haptic::haptic_tick;
use pm_settings::{
    records::save_input_calibration,
    state::{settings_get_calibration, settings_set_calibration},
};
use pm_ui::{
    Screen, StickAxis,
    slint::{Timer, TimerMode},
};

const TAG: &CStr = c"PUBMOTE-INPUT_CALIBRATION_SCREEN";
const UPDATE_INTERVAL: Duration = Duration::from_millis(30);

ui_local! {
    static CALIBRATION: RefCell<Option<StickCalibration>> = const { RefCell::new(None) };
    static UPDATE_TIMER: Timer = Timer::default();
}
fn with_calibration<R>(f: impl FnOnce(&mut StickCalibration) -> R) -> Option<R> {
    CALIBRATION.with(|c| c.borrow_mut().as_mut().map(f))
}

/// The axes of this remote as they are saved.
pub(super) fn saved_axes() -> [Option<AxisCalibration>; 2] {
    let c = settings_get_calibration();
    let axis = |enabled: bool, min: u16, mid: u16, max: u16, invert: bool| {
        let [min, mid, max, deadband] = [min, mid, max, c.deadband].map(i32::from);
        enabled.then_some(AxisCalibration { min, mid, max, deadband, expo: c.expo, invert })
    };
    [
        axis(input_pins_x_enabled(), c.x_min, c.x_center, c.x_max, c.invert_x),
        axis(input_pins_y_enabled(), c.y_min, c.y_center, c.y_max, c.invert_y),
    ]
}

fn show() {
    let Some((step, ready, deadzone, view)) =
        with_calibration(|c| (c.step(), c.is_ready(), c.deadzone(), c.view().map(stick_axis)))
    else {
        return;
    };
    global(|state| {
        if step == Step::Range && ready && !state.get_input_calibration_ready() {
            haptic_tick();
        }
        state.set_input_calibration_step(step as i32);
        state.set_input_calibration_ready(ready);
        state.set_input_calibration_deadzone(deadzone);
        let [x, y] = view;
        state.set_stick_x(x);
        state.set_stick_y(y);
    });
}
fn stick_axis(view: AxisView) -> StickAxis {
    let AxisView { position, low, high, low_found, high_found } = view;
    StickAxis { position, low, high, low_found, high_found }
}

/// Runs every 30 ms while the page is open.
fn update() {
    if !is_input_calibration_screen_active() {
        logi!(TAG, "Calibration task ended");
        UPDATE_TIMER.with(|timer| timer.stop());
        return;
    }
    let stick = joystick_data();
    with_calibration(|c| c.sample([stick.x, stick.y]));
    show();
}

pub fn setup_input_calibration_properties() {
    CALIBRATION.with(|c| *c.borrow_mut() = Some(StickCalibration::new(saved_axes())));
    // The stick is measured, so it must not move the focus.
    for action in [InputAction::StickUp, InputAction::StickDown, InputAction::StickLeft, InputAction::StickRight] {
        input_router_claim(action, None, INPUT_ONCE);
    }
    update();
    UPDATE_TIMER.with(|timer| timer.start(TimerMode::Repeated, UPDATE_INTERVAL, update));
}
pub fn handle_input_calibration_primary() {
    let Some((step, axes)) = with_calibration(|c| {
        let step = c.step();
        c.next();
        (step, c.result())
    }) else {
        return;
    };
    show();
    if step == Step::Test {
        save(axes);
    }
}
fn save([x, y]: [Option<AxisCalibration>; 2]) {
    // An axis that this remote does not have keeps its range. An empty one would break it once it gets a pin.
    let mut c = settings_get_calibration();
    if let Some(x) = x {
        [c.x_min, c.x_center, c.x_max, c.deadband] = [x.min, x.mid, x.max, x.deadband].map(|v| v as u16);
    }
    if let Some(y) = y {
        [c.y_min, c.y_center, c.y_max, c.deadband] = [y.min, y.mid, y.max, y.deadband].map(|v| v as u16);
    }
    settings_set_calibration(&c);
    let work = Box::pin(async { exec::on_worker(save_input_calibration).await });
    ui_operation_start("Saving calibration...", work, Some(Box::new(|| set_screen(Screen::Inputs))));
}
/// The step before. From the first one, it leaves the page.
pub fn handle_input_calibration_back() {
    if with_calibration(|c| c.back()) == Some(true) {
        show();
    } else {
        set_screen(Screen::Inputs);
    }
}
