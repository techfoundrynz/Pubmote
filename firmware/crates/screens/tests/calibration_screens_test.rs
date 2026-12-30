//! Both calibration pages, from the first tap to the saved values, with the real window, tasks and settings.
use pm_board::{IMU_ENABLED, QMI8658_ADDR};
use pm_control::{adc::*, input_router::*, remoteinputs::*};
use pm_hal::{fake, fake::exec};
use pm_screens::{
    display::event_loop::fake::Ui,
    ui_operation::{TEST_HOOKS, TestHooks, ui_processing_active},
};
use pm_services::imu::*;
use pm_services::settings_console::CHECKS;
use pm_settings::input_pins::*;
use pm_settings::{
    records::settings_init,
    state::*,
    types::{CalibrationSettings, INPUT_PIN_DISABLED, ImuCalibrationSettings, InputPinSettings},
};
use pm_ui::Screen;
use std::sync::{Arc, Mutex};

/// The real settings and tasks, but the work of the overlay runs on another thread at once.
fn start(ui: &Ui) {
    TEST_HOOKS.set(Some(TestHooks {
        radio_session_run: |work, done| {
            std::thread::spawn(move || done(pm_hal::exec::block_on(work))).join().unwrap();
            Ok(())
        },
        reset_sleep_timer: || (),
    }));
    ui.start_navigation();
}
fn open(ui: &Ui, screen: Screen) {
    ui.state().set_screen(screen);
    ui.advance_ms(1);
}

struct Stick {
    x: i32,
    y: i32,
}
impl Stick {
    fn move_to(&self, ui: &Ui, x: i32, y: i32) {
        fake::adc::set(self.x, x);
        fake::adc::set(self.y, y);
        ui.advance_ms(100);
    }
    /// Two free ADC pins of this board.
    fn connect() -> Option<Stick> {
        let free = input_pins_adc_capable_mask() & input_pins_assignable_mask() & !input_pins_reserved_mask();
        let mut pins = (1..=20).filter(|pin| free >> pin & 1 != 0);
        let (x, y) = (pins.next()?, pins.next()?);
        settings_init(&CHECKS);
        let pins = InputPinSettings { js_x_gpio: x, js_y_gpio: y, btn1_gpio: INPUT_PIN_DISABLED, btn1_active_level: 0 };
        settings_publish_input(&pins, &settings_get_calibration());
        exec::spawn(thumbstick_task(|| ()));
        thumbstick_init();
        Some(Stick { x: x as i32, y: y as i32 })
    }
}
fn tap_primary(ui: &Ui) {
    ui.state().invoke_input_calibration_primary();
    ui.run_pending();
}
/// Label, button, and what else is visible: measuring, expo slider, axis switches.
fn page(ui: &Ui) -> (String, String, [bool; 3]) {
    let s = ui.state();
    let shown = [s.get_input_calibration_measuring(), s.get_show_expo_slider(), s.get_show_invert_switch()];
    (s.get_input_calibration_step().into(), s.get_input_calibration_primary_text().into(), shown)
}
fn expect_page(ui: &Ui, step: &str, button: &str, shown: [bool; 3]) {
    assert_eq!(page(ui), (step.into(), button.into(), shown));
    // The stick must not move the focus while it is measured.
    assert_eq!(input_router_is_claimed(InputAction::StickUp), !shown[0]);
}

/// One test, because the stick task keeps its state.
#[test]
fn stick_calibration() {
    let _g = fake::start();
    let ui = Ui::new();
    let Some(stick) = Stick::connect() else { return };
    all_steps(&ui, &stick);
    limits(&ui, &stick);
}
/// With two axes, there are two switches above the values.
#[test]
fn the_axis_switches_do_not_cover_the_values() {
    let _g = fake::start();
    let ui = Ui::new();
    let state = ui.state();
    state.set_show_invert_switch(true);
    state.set_joystick_x_supported(true);
    state.set_joystick_y_supported(true);
    state.set_screen(Screen::InputCalibration);
    ui.advance_ms(600);
    // The rows of the panel that differ after a change.
    let changed = |change: &dyn Fn()| {
        let before = ui.render();
        change();
        ui.advance_ms(300);
        let after = ui.render();
        let rows = before.pixels.chunks(before.width).zip(after.pixels.chunks(after.width));
        let rows: Vec<usize> = rows.enumerate().filter(|(_, (a, b))| a != b).map(|(y, _)| y).collect();
        (rows[0], rows[rows.len() - 1])
    };
    let x = changed(&|| state.set_invert_x(!state.get_invert_x()));
    let y = changed(&|| state.set_invert_y(!state.get_invert_y()));
    let values = changed(&|| state.set_input_calibration_readout("".into()));
    let step = changed(&|| state.set_input_calibration_step("".into()));
    assert!(x.1 < y.0 && y.1 < values.0 && values.1 < step.0, "{x:?} {y:?} {values:?} {step:?}");
}
fn all_steps(ui: &Ui, stick: &Stick) {
    start(ui);
    stick.move_to(ui, 2100, 1950);

    // "Cancel" keeps the old values, also after a few steps.
    let before = settings_get_calibration();
    open(ui, Screen::InputCalibration);
    expect_page(ui, "Press start to begin calibration", "Start", [false; 3]);
    tap_primary(ui);
    tap_primary(ui);
    ui.state().invoke_input_calibration_secondary();
    ui.run_pending();
    assert_eq!(ui.state().get_screen(), Screen::Menu);
    assert_eq!(settings_get_calibration(), before);
    ui.advance_ms(100);
    assert!(fake::log::lines().iter().any(|l| l.contains("INPUT_CALIBRATION_SCREEN: Calibration task ended")));

    open(ui, Screen::InputCalibration);
    expect_page(ui, "Press start to begin calibration", "Start", [false; 3]);
    tap_primary(ui);
    expect_page(ui, "Move stick to center", "Next", [true, false, false]);
    ui.advance_ms(100);
    tap_primary(ui);
    expect_page(ui, "Move stick to min/max", "Next", [true, false, false]);
    for (x, y) in [(150, 1950), (3900, 1950), (2100, 220), (2100, 3800), (2100, 1950)] {
        stick.move_to(ui, x, y);
    }
    tap_primary(ui);
    expect_page(ui, "Move stick within deadband", "Next", [true, false, false]);
    stick.move_to(ui, 2100 + 60, 1950);
    stick.move_to(ui, 2100, 1950 - 75);
    stick.move_to(ui, 2100, 1950);
    tap_primary(ui);
    expect_page(ui, "Set expo factor", "Next", [false, true, false]);
    assert_eq!(ui.state().get_expo_value(), STICK_EXPO);
    ui.state().set_expo_value(1.5);
    ui.advance_ms(30);
    assert_eq!(ui.state().get_input_calibration_readout(), "Expo: 1.50");
    tap_primary(ui);
    expect_page(ui, "Axis options", "Next", [false, false, true]);

    // The switches show their effect before saving.
    stick.move_to(ui, 3900, 1950);
    let x = ui.state().get_joystick_x();
    assert_eq!((x.abs(), ui.state().get_joystick_y()), (1.0, 0.0));
    let shown = ui.state().get_invert_x();
    ui.state().set_invert_x(!shown);
    ui.advance_ms(30);
    assert_eq!(ui.state().get_joystick_x(), -x);
    assert!(ui.state().get_input_calibration_readout().contains(&format!("X: {:.2} | Y: ", -x)));
    tap_primary(ui);
    expect_page(ui, "Calibration complete!", "Save", [false; 3]);
    assert_eq!(settings_get_calibration(), before);
    tap_primary(ui);
    assert!(ui_processing_active());
    assert_eq!(ui.state().get_processing_message(), "Saving calibration...");
    ui.advance_ms(600);
    assert_eq!(ui.state().get_screen(), Screen::Menu);

    let expected = CalibrationSettings {
        x_min: 150,
        x_center: 2100,
        x_max: 3900,
        y_min: 220,
        y_center: 1950,
        y_max: 3800,
        deadband: 75.max(STICK_DEADBAND as u16),
        expo: 1.5,
        invert_x: !shown,
        invert_y: settings_get_calibration().invert_y,
    };
    assert_eq!(settings_get_calibration(), expected);
    settings_set_calibration(&before);
    settings_init(&CHECKS); // Reads what was written.
    assert_eq!(settings_get_calibration(), expected);
}

/// The deadband has a limit, and an axis without a pin keeps its default range.
fn limits(ui: &Ui, stick: &Stick) {
    let pins = InputPinSettings { js_y_gpio: INPUT_PIN_DISABLED, ..settings_get_pins() };
    settings_publish_input(&pins, &settings_get_calibration());
    stick.move_to(ui, 2000, 100);
    open(ui, Screen::InputCalibration);
    tap_primary(ui);
    tap_primary(ui);
    stick.move_to(ui, 300, 0);
    stick.move_to(ui, 3700, 4095);
    tap_primary(ui);
    stick.move_to(ui, 2000 + STICK_DEADBAND_MAX + 100, 100);
    for _ in 0..3 {
        tap_primary(ui);
    }
    tap_primary(ui);
    ui.advance_ms(600);
    let c = settings_get_calibration();
    assert_eq!((c.x_min, c.x_center, c.x_max, c.deadband as i32), (300, 2000, 3700, STICK_DEADBAND_MAX));
    assert_eq!((c.y_min as i32, c.y_center as i32, c.y_max as i32), (STICK_MIN_VAL, STICK_MID_VAL, STICK_MAX_VAL));
}

type Registers = Arc<Mutex<[u8; 256]>>;

/// A QMI8658, as far as the driver uses it.
fn attach_imu() -> Registers {
    let regs: Registers = Arc::new(Mutex::new([0; 256]));
    (regs.lock().unwrap()[0x00], regs.lock().unwrap()[0x02]) = (0x05, 0x20);
    let chip = regs.clone();
    fake::i2c::attach(
        QMI8658_ADDR as u8,
        Box::new(move |write, read| {
            let mut regs = chip.lock().unwrap();
            let reg = write[0] as usize;
            if let Some(value) = write.get(1) {
                regs[reg] = *value;
                match reg {
                    0x0A => regs[0x2D] = if *value != 0 { 0x80 } else { 0 },
                    0x60 => regs[0x4D] = 0x80,
                    _ => {}
                }
            }
            read.copy_from_slice(&regs[reg..][..read.len()]);
            Ok(())
        }),
    );
    regs
}
fn tilt(ui: &Ui, regs: &Registers, g: [f32; 3]) {
    for (i, g) in g.iter().enumerate() {
        let raw = (g * 8192.0) as i16;
        regs.lock().unwrap()[0x35 + 2 * i..][..2].copy_from_slice(&raw.to_le_bytes());
    }
    ui.advance_ms(150);
}
fn tap_imu_primary(ui: &Ui) {
    ui.state().invoke_imu_calibration_primary();
    ui.run_pending();
}
fn imu_page(ui: &Ui) -> (String, bool) {
    let s = ui.state();
    (s.get_imu_calibration_primary_button_text().into(), s.get_imu_calibration_show_axis_controls())
}
fn accel(ui: &Ui) -> [f32; 3] {
    let s = ui.state();
    [s.get_imu_calibration_accel_x(), s.get_imu_calibration_accel_y(), s.get_imu_calibration_accel_z()]
}

#[test]
fn imu_calibration() {
    let _g = fake::start();
    let ui = Ui::new();
    settings_init(&CHECKS);
    start(&ui);
    open(&ui, Screen::ImuCalibration);
    assert!(!ui.state().get_imu_calibration_enabled());
    assert_eq!(imu_page(&ui), ("Next".into(), false));
    if !IMU_ENABLED {
        let warning = "IMU is disabled at compile time via IMU_ENABLED";
        assert!(fake::log::lines().iter().any(|l| l.contains(warning)));
        return;
    }
    open(&ui, Screen::Menu);

    settings_set_imu(&ImuCalibrationSettings::default());
    let original = settings_get_imu();
    let regs = attach_imu();
    exec::spawn(imu_task());
    pm_hal::exec::block_on(imu_init());
    tilt(&ui, &regs, [0.25, -0.125, -1.0]);
    open(&ui, Screen::ImuCalibration);
    ui.advance_ms(100);
    assert!(ui.state().get_imu_calibration_enabled());
    assert_eq!(accel(&ui), [0.25, -0.125, -1.0]);
    assert_eq!(ui.state().get_imu_calibration_accel_text(), "A: X=0.25 Y=-0.12 Z=-1.00");
    assert_eq!(ui.state().get_imu_calibration_event_text(), "Orient: Face Down (Z=-1.00)");
    ui.advance_ms(1000);
    assert!(fake::log::lines().iter().any(|l| l.contains("Live IMU - Accel: [0.25, -0.12, -1.00], Gyro: [")));

    // This position becomes level, and up.
    tap_imu_primary(&ui);
    assert_eq!(imu_page(&ui), ("Calibrate".into(), false));
    tap_imu_primary(&ui);
    assert_eq!(ui.state().get_processing_message(), "Calibrating level...");
    ui.advance_ms(700);
    assert_eq!(imu_page(&ui), ("Next".into(), true));
    let level = settings_get_imu();
    assert_eq!((level.accel_x_offset, level.accel_y_offset, level.accel_z_offset), (0.25, -0.125, 0.0));
    assert!(level.invert_z);
    assert_eq!(accel(&ui), [0.0, 0.0, 1.0]);
    assert_eq!(ui.state().get_imu_calibration_event_text(), "Orient: Face Up (Z=1.00)");

    // The axis buttons change the preview at once.
    tilt(&ui, &regs, [0.75, -0.125, -0.5]);
    assert_eq!(accel(&ui), [0.5, 0.0, 0.5]);
    assert_eq!(ui.state().get_imu_calibration_event_text(), "Orient: Tilted (Z=0.50)");
    ui.state().invoke_imu_calibration_toggle_swap_xy();
    ui.state().invoke_imu_calibration_toggle_invert_y();
    ui.advance_ms(100);
    assert_eq!(accel(&ui), [0.0, -0.5, 0.5]);
    assert!(ui.state().get_imu_calibration_swap_xy() && ui.state().get_imu_calibration_invert_y());
    ui.state().invoke_imu_calibration_toggle_invert_x();
    ui.run_pending();
    assert!(ui.state().get_imu_calibration_invert_x());

    // "Back" restores the old values. Nothing was saved.
    ui.state().invoke_imu_calibration_back();
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), settings_get_imu()), (Screen::Menu, original));

    // A sensor that fails during the measurement changes nothing.
    open(&ui, Screen::ImuCalibration);
    tap_imu_primary(&ui);
    fake::i2c::reset();
    tap_imu_primary(&ui);
    ui.advance_ms(700);
    assert_eq!((imu_page(&ui), settings_get_imu()), (("Calibrate".into(), false), original));
    assert_ne!(ui.state().get_operation_error(), "");

    // All steps, and then the values are in flash.
    let regs = attach_imu();
    tilt(&ui, &regs, [0.0, 0.5, 0.75]);
    tap_imu_primary(&ui);
    ui.advance_ms(700);
    tap_imu_primary(&ui);
    assert_eq!(imu_page(&ui), ("Save".into(), false));
    tap_imu_primary(&ui);
    ui.advance_ms(700);
    assert_eq!(ui.state().get_screen(), Screen::Menu);
    let saved = settings_get_imu();
    assert_eq!((saved.accel_y_offset, saved.accel_z_offset, saved.invert_z), (0.5, -0.25, false));
    settings_set_imu(&original);
    settings_init(&CHECKS);
    assert_eq!(settings_get_imu(), saved);
}
