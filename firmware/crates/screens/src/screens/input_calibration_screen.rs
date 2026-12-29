use crate::screens::ui_access::{global, open_screen, set_screen};
use crate::{
    ui::{screen_status::is_input_calibration_screen_active, slint_window::get_slint_window, ui_local::ui_local},
    ui_operation::ui_operation_start,
};
use alloc::{boxed::Box, format};
use core::{cell::RefCell, ffi::CStr, time::Duration};
use pm_control::{adc::*, input_router::*, remoteinputs::*};
use pm_core::stick::{AxisCalibration, convert_adc_to_axis};
use pm_hal::{exec, logi};
use pm_settings::{
    records::save_input_calibration,
    state::{settings_get_calibration, settings_set_calibration},
    types::CalibrationSettings,
};
use pm_ui::{
    Screen,
    slint::{Timer, TimerMode},
};

const TAG: &CStr = c"PUBREMOTE-INPUT_CALIBRATION_SCREEN";
const UPDATE_INTERVAL: Duration = Duration::from_millis(30);

pm_core::c_enum! { pub enum Step { Start = 0, Center = 1, MinMax = 2, Deadband = 3, Expo = 4, StickFlags = 5, Done = 6, } }
impl Step {
    fn is_measuring(self) -> bool {
        matches!(self, Step::Center | Step::MinMax | Step::Deadband)
    }
    fn label(self) -> &'static str {
        match self {
            Step::Start => "Press start to begin calibration",
            Step::Center => "Move stick to center",
            Step::MinMax => "Move stick to min/max",
            Step::Deadband => "Move stick within deadband",
            Step::Expo => "Set expo factor",
            Step::StickFlags => "Axis options",
            Step::Done => "Calibration complete!",
        }
    }
    fn primary_label(self) -> &'static str {
        match self {
            Step::Start => "Start",
            Step::Done => "Save",
            _ => "Next",
        }
    }
}

/// The lowest and the highest raw value since the start of the step.
#[derive(Clone, Copy)]
struct Range {
    min: u16,
    max: u16,
}
impl Range {
    const EMPTY: Range = Range { min: STICK_MAX_VAL as u16, max: STICK_MIN_VAL as u16 };
    fn add(&mut self, value: u16) {
        self.min = self.min.min(value);
        self.max = self.max.max(value);
    }
    /// The largest distance from the center.
    fn deviation(&self, center: u16) -> i32 {
        (self.max as i32 - center as i32).max(center as i32 - self.min as i32)
    }
}

struct Calibration {
    step: Step,
    data: CalibrationSettings,
    x_range: Range,
    y_range: Range,
    deadband: u16,
}
impl Calibration {
    fn new(data: CalibrationSettings) -> Self {
        let deadband = STICK_DEADBAND as u16;
        Calibration { step: Step::Start, data, x_range: Range::EMPTY, y_range: Range::EMPTY, deadband }
    }
    /// Widest resting deviation seen on any wired axis
    fn widest_deadband(&self) -> u16 {
        let mut widest = STICK_DEADBAND;
        if input_pins_x_enabled() {
            widest = widest.max(self.x_range.deviation(self.data.x_center));
        }
        if input_pins_y_enabled() {
            widest = widest.max(self.y_range.deviation(self.data.y_center));
        }
        widest.min(STICK_DEADBAND_MAX) as u16
    }
    fn sample(&mut self, stick: JoystickData) {
        self.x_range.add(stick.x);
        self.y_range.add(stick.y);
        if self.step == Step::Deadband {
            self.deadband = self.widest_deadband();
        }
    }
    /// The position with the new calibration.
    fn axes(&self, stick: JoystickData, invert_x: bool, invert_y: bool) -> (f32, f32) {
        let c = &self.data;
        let axis = |enabled: bool, value: u16, min: u16, mid: u16, max: u16, invert: bool| {
            let [min, mid, max] = [min, mid, max].map(i32::from);
            let calibration = AxisCalibration { min, mid, max, deadband: c.deadband as i32, expo: c.expo, invert };
            if enabled { convert_adc_to_axis(value as i32, &calibration) } else { 0.0 }
        };
        (
            axis(input_pins_x_enabled(), stick.x, c.x_min, c.x_center, c.x_max, invert_x),
            axis(input_pins_y_enabled(), stick.y, c.y_min, c.y_center, c.y_max, invert_y),
        )
    }
    /// Takes the result of the step and goes to the next one.
    fn finish_step(&mut self, stick: JoystickData, controls: Controls) {
        let c = &mut self.data;
        // Skip unwired axes - a stored zero range would break them once assigned
        let (x, y) = (input_pins_x_enabled(), input_pins_y_enabled());
        self.step = match self.step {
            Step::Start => {
                let (min, mid, max) = (STICK_MIN_VAL as u16, STICK_MID_VAL as u16, STICK_MAX_VAL as u16);
                *c = CalibrationSettings {
                    x_min: min,
                    x_center: mid,
                    x_max: max,
                    y_min: min,
                    y_center: mid,
                    y_max: max,
                    deadband: STICK_DEADBAND as u16,
                    expo: STICK_EXPO,
                    invert_x: INVERT_X_AXIS,
                    invert_y: INVERT_Y_AXIS,
                };
                Step::Center
            }
            Step::Center => {
                if x {
                    c.x_center = stick.x;
                }
                if y {
                    c.y_center = stick.y;
                }
                Step::MinMax
            }
            Step::MinMax => {
                if x {
                    (c.x_min, c.x_max) = (self.x_range.min, self.x_range.max);
                }
                if y {
                    (c.y_min, c.y_max) = (self.y_range.min, self.y_range.max);
                }
                Step::Deadband
            }
            Step::Deadband => {
                c.deadband = self.deadband;
                Step::Expo
            }
            Step::Expo => {
                c.expo = controls.expo;
                Step::StickFlags
            }
            Step::StickFlags => {
                (c.invert_x, c.invert_y) = (controls.invert_x, controls.invert_y);
                Step::Done
            }
            Step::Done => Step::Done,
        };
        (self.x_range, self.y_range) = (Range::EMPTY, Range::EMPTY);
        self.deadband = STICK_DEADBAND as u16;
    }
}

/// What the user set on the page.
struct Controls {
    expo: f32,
    invert_x: bool,
    invert_y: bool,
}
fn controls() -> Option<Controls> {
    global(|s| Controls { expo: s.get_expo_value(), invert_x: s.get_invert_x(), invert_y: s.get_invert_y() })
}

ui_local! {
    static CALIBRATION: RefCell<Option<Calibration>> = const { RefCell::new(None) };
    static UPDATE_TIMER: Timer = Timer::default();
}
fn with_calibration<R>(f: impl FnOnce(&mut Calibration) -> R) -> R {
    CALIBRATION.with(|c| f(c.borrow_mut().get_or_insert_with(|| Calibration::new(settings_get_calibration()))))
}

fn update_calibration_ui_strings() {
    if get_slint_window().is_none() {
        return;
    }
    let (step, data) = with_calibration(|c| (c.step, c.data));

    // Navigation is available before/after measurement, including expo and inversion.
    input_router_restore_defaults();
    if step.is_measuring() {
        for action in [InputAction::StickUp, InputAction::StickDown, InputAction::StickLeft, InputAction::StickRight] {
            input_router_claim(action, None, INPUT_ONCE);
        }
    }
    global(|state| {
        state.set_input_calibration_step(step.label().into());
        state.set_input_calibration_primary_text(step.primary_label().into());
        state.set_input_calibration_measuring(step.is_measuring());
        state.set_show_expo_slider(step == Step::Expo);
        state.set_show_invert_switch(step == Step::StickFlags);
        if step == Step::Expo {
            state.set_expo_value(data.expo);
        }
        if step == Step::StickFlags {
            state.set_invert_x(data.invert_x);
            state.set_invert_y(data.invert_y);
        }
    });
}

/// Shows the stick, and measures it during a calibration. Runs every 30 ms while the page is open.
fn update_readout() {
    if !is_input_calibration_screen_active() {
        logi!(TAG, "Calibration task ended");
        UPDATE_TIMER.with(|timer| timer.stop());
        return;
    }
    let Some(controls) = controls() else { return };
    let stick = joystick_data();
    let (step, (x, y)) = with_calibration(|c| {
        c.sample(stick);
        // On the axis options step, preview the live toggles so the user can see their effect before saving
        let (invert_x, invert_y) = match c.step {
            Step::StickFlags => (controls.invert_x, controls.invert_y),
            _ => (c.data.invert_x, c.data.invert_y),
        };
        (c.step, c.axes(stick, invert_x, invert_y))
    });
    let readout = match step {
        Step::Expo => format!("Expo: {:.2}", controls.expo),
        _ => format!("X: {x:.2} | Y: {y:.2}"),
    };
    global(|state| {
        state.set_input_calibration_readout(readout.as_str().into());
        state.set_joystick_x(x);
        state.set_joystick_y(y);
    });
}

pub fn setup_input_calibration_properties() {
    CALIBRATION.with(|c| *c.borrow_mut() = Some(Calibration::new(settings_get_calibration())));
    update_calibration_ui_strings();
    update_readout();
    UPDATE_TIMER.with(|timer| timer.start(TimerMode::Repeated, UPDATE_INTERVAL, update_readout));
}
pub fn handle_input_calibration_primary() {
    let (step, data) = with_calibration(|c| (c.step, c.data));
    logi!(TAG, "Calibration primary action at step {}", step as i32);
    if step == Step::Done {
        settings_set_calibration(&data);
        let work = Box::pin(async { exec::on_worker(save_input_calibration).await });
        ui_operation_start("Saving calibration...", work, Some(Box::new(|| set_screen(Screen::Menu))));
        return;
    }
    let Some(controls) = controls() else { return };
    with_calibration(|c| c.finish_step(joystick_data(), controls));
    update_calibration_ui_strings();
}
pub fn handle_input_calibration_secondary() {
    logi!(TAG, "Calibration secondary action (Cancel)");
    open_screen(Screen::Menu);
}
