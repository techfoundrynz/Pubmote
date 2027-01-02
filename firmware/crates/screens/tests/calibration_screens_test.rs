//! Both calibration pages, from the first tap to the saved values, with the real window, tasks and settings.
use pm_board::{IMU_ENABLED, IMU_INVERT_X, IMU_INVERT_Y, IMU_INVERT_Z, IMU_SWAP_XY, QMI8658_ADDR};
use pm_control::{adc::*, input_router::*, remoteinputs::*};
use pm_core::{imu::level::Pose, stick::calibration::STEADY_SAMPLES};
use pm_hal::{fake, fake::exec};
use pm_screens::{
    display::event_loop::fake::Ui,
    ui::navigation::ui_dispatch_activate,
    ui_operation::{TEST_HOOKS, TestHooks, ui_processing_active},
};
use pm_services::imu::*;
use pm_services::settings_console::CHECKS;
use pm_settings::input_pins::*;
use pm_settings::{
    records::{reset_axis_calibration, settings_init},
    state::*,
    types::{CalibrationSettings, INPUT_PIN_DISABLED, ImuCalibrationSettings, InputPinSettings, ScreenRotation},
};
use pm_ui::{Navigation, Screen, slint::ComponentHandle};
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
/// The step, and whether it has what it needs.
fn expect_step(ui: &Ui, step: i32, ready: bool) {
    ui.advance_ms(30 * STEADY_SAMPLES as u64);
    let state = ui.state();
    assert_eq!((state.get_input_calibration_step(), state.get_input_calibration_ready()), (step, ready));
}

/// Whether a page reacts to this.
fn navigates(ui: &Ui, input: impl FnOnce()) -> bool {
    open(ui, Screen::Menu);
    ui.advance_ms(500); // Keys do nothing while the page slides in.
    ui.window().global::<Navigation>().set_active(false);
    input();
    ui.run_pending();
    ui.window().global::<Navigation>().get_active()
}
fn stick_navigates(ui: &Ui, stick: &Stick) -> bool {
    navigates(ui, || {
        for y in [3800, 1950] {
            stick.move_to(ui, 2100, y);
            let input = remote_data();
            input_router_poll_stick(input.js_x, input.js_y);
        }
    })
}

/// One test, because the stick task keeps its state.
#[test]
fn stick_calibration() {
    let _g = fake::start();
    let ui = Ui::new();
    let Some(stick) = Stick::connect() else { return };
    all_steps(&ui, &stick);
    every_axis_needs_a_calibration(&ui, &stick);
    one_axis(&ui, &stick);
}
fn all_steps(ui: &Ui, stick: &Stick) {
    start(ui);
    stick.move_to(ui, 2100, 1950);
    settings_set_calibration(&CalibrationSettings { expo: 1.5, invert_x: true, ..settings_get_calibration() });
    let before = settings_get_calibration();
    assert!(!stick_navigates(ui, stick));
    assert!(navigates(ui, ui_dispatch_activate), "The button still works");

    // Back goes to the step before, and from the first one it leaves the page. Nothing changes.
    open(ui, Screen::InputCalibration);
    assert!(!input_router_is_claimed(InputAction::StickUp), "The stick must not move the focus");
    expect_step(ui, 0, true);
    tap_primary(ui);
    expect_step(ui, 1, false);
    tap_primary(ui);
    expect_step(ui, 1, false);
    for screen in [Screen::InputCalibration, Screen::Inputs] {
        ui.state().invoke_input_calibration_back();
        ui.run_pending();
        assert_eq!(ui.state().get_screen(), screen);
    }
    assert_eq!(settings_get_calibration(), before);
    ui.advance_ms(100);
    assert!(fake::log::lines().iter().any(|l| l.contains("INPUT_CALIBRATION_SCREEN: Calibration task ended")));

    open(ui, Screen::InputCalibration);
    expect_step(ui, 0, true);
    tap_primary(ui);
    for (x, y) in [(150, 1950), (3900, 1950), (2100, 220)] {
        stick.move_to(ui, x, y);
    }
    // One direction is missing. Down of the stick is up on this axis of some boards.
    expect_step(ui, 1, false);
    let y = ui.state().get_stick_y();
    assert_eq!([y.low_found, y.high_found], [!before.invert_y, before.invert_y]);
    stick.move_to(ui, 2100, 3800);
    expect_step(ui, 1, true);
    stick.move_to(ui, 2100, 1950);
    tap_primary(ui);
    // Where the stick comes to rest counts, and not where a finger holds it.
    for (x, y) in [(2100 + 60, 1950), (3000, 1950), (2100, 1950 - 75), (2100, 1950)] {
        stick.move_to(ui, x, y);
        expect_step(ui, 2, true);
    }
    assert!((ui.state().get_input_calibration_deadzone() - 75.0 / 1730.0).abs() < 0.001);
    tap_primary(ui);

    // The test shows what the board will get.
    stick.move_to(ui, 3900, 1950);
    expect_step(ui, 3, true);
    assert_eq!((ui.state().get_stick_x().position, ui.state().get_stick_y().position), (-1.0, 0.0));
    assert_eq!(settings_get_calibration(), before);
    tap_primary(ui);
    assert!(ui_processing_active());
    assert_eq!(ui.state().get_processing_message(), "Saving calibration...");
    ui.advance_ms(600);
    assert_eq!(ui.state().get_screen(), Screen::Inputs);
    assert!(stick_navigates(ui, stick));

    // The curve and the directions stay.
    let expected = CalibrationSettings {
        x_min: 150,
        x_center: 2100,
        x_max: 3900,
        y_min: 220,
        y_center: 1950,
        y_max: 3800,
        deadband: 75.max(STICK_DEADBAND as u16),
        ..before
    };
    assert_eq!(settings_get_calibration(), expected);

    // The dot on the curve goes as far as the stick that is pushed further, without the curve.
    open(ui, Screen::StickCurve);
    for (x, y, push) in [(2100, 1950, 0.0), (3900, 1950, -1.0), (2100, 3800, if before.invert_y { -1.0 } else { 1.0 })]
    {
        stick.move_to(ui, x, y);
        assert_eq!(ui.state().get_stick_push(), push);
    }
    settings_set_calibration(&before);
    settings_init(&CHECKS); // Reads what was written.
    assert_eq!(settings_get_calibration(), expected);
}

fn every_axis_needs_a_calibration(ui: &Ui, stick: &Stick) {
    assert!(stick_navigates(ui, stick));
    reset_axis_calibration(true, false);
    assert!(!stick_navigates(ui, stick));
    let pins = settings_get_pins();
    let only_y = InputPinSettings { js_x_gpio: INPUT_PIN_DISABLED, ..pins };
    settings_publish_input(&only_y, &settings_get_calibration());
    assert!(stick_navigates(ui, stick));
    settings_publish_input(&pins, &settings_get_calibration());
}

/// An axis without a pin keeps its range.
fn one_axis(ui: &Ui, stick: &Stick) {
    let pins = InputPinSettings { js_y_gpio: INPUT_PIN_DISABLED, ..settings_get_pins() };
    settings_publish_input(&pins, &settings_get_calibration());
    let before = settings_get_calibration();
    stick.move_to(ui, 2000, 100);
    open(ui, Screen::InputCalibration);
    expect_step(ui, 0, true);
    tap_primary(ui);
    stick.move_to(ui, 300, 0);
    stick.move_to(ui, 3700, 4095);
    for step in 1..4 {
        expect_step(ui, step, true);
        tap_primary(ui);
    }
    ui.advance_ms(600);
    let c = settings_get_calibration();
    assert_eq!((c.x_min, c.x_center, c.x_max, c.deadband as i32), (300, 2000, 3700, STICK_DEADBAND));
    assert_eq!((c.y_min, c.y_center, c.y_max), (before.y_min, before.y_center, before.y_max));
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
/// The readings of the chip when the screen of this board faces up, or down.
fn lie(ui: &Ui, regs: &Registers, [x, y, up]: [f32; 3]) {
    tilt(ui, regs, [x, y, if IMU_INVERT_Z { -up } else { up }]);
    ui.advance_ms(1500);
}
fn tap_motion(ui: &Ui) {
    ui.state().invoke_motion_primary();
    ui.run_pending();
}
fn pose(ui: &Ui) -> i32 {
    ui.state().get_motion_pose()
}

#[test]
fn motion() {
    let _g = fake::start();
    let ui = Ui::new();
    settings_init(&CHECKS);
    start(&ui);
    open(&ui, Screen::Motion);
    assert!(!ui.state().get_motion_works());
    if !IMU_ENABLED {
        return;
    }
    open(&ui, Screen::Menu);

    let original = ImuCalibrationSettings { invert_z: IMU_INVERT_Z, ..Default::default() };
    settings_set_imu(&original);
    let regs = attach_imu();
    exec::spawn(imu_task());
    pm_hal::exec::block_on(imu_init());
    lie(&ui, &regs, [0.0, 0.0, -1.0]);
    open(&ui, Screen::Motion);
    ui.advance_ms(1000);
    assert!(ui.state().get_motion_works());
    assert_eq!((pose(&ui), ui.state().get_motion_tilt()), (Pose::FaceDown as i32, 180));
    lie(&ui, &regs, [0.5, 0.0, 0.875]);
    assert_eq!((pose(&ui), ui.state().get_motion_tilt()), (Pose::Tilted as i32, 29));
    tap_motion(&ui);
    assert!(!ui.state().get_motion_set(), "It does not lie flat");

    // The new level counts on the page, but only "Save" stores it.
    lie(&ui, &regs, [0.125, -0.0625, 1.0]);
    assert_eq!((pose(&ui), ui.state().get_motion_tilt()), (Pose::Flat as i32, 7));
    tap_motion(&ui);
    ui.advance_ms(100);
    assert!(ui.state().get_motion_set());
    assert_eq!((ui.state().get_motion_x(), ui.state().get_motion_tilt()), (0.0, 0));
    assert_eq!(settings_get_imu(), original);

    // "Redo" and "Back" forget it.
    ui.state().invoke_motion_back();
    ui.advance_ms(100);
    assert_eq!((ui.state().get_motion_set(), ui.state().get_motion_tilt()), (false, 7));
    ui.state().invoke_motion_back();
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), settings_get_imu()), (Screen::Settings, original));

    // The picture turns with the screen, and the directions can be changed.
    open(&ui, Screen::Motion);
    settings_set_screen_rotation(ScreenRotation::from_raw(1).unwrap());
    lie(&ui, &regs, [0.25, 0.0, 0.96875]);
    assert_eq!((ui.state().get_motion_x(), ui.state().get_motion_y()), (0.0, 0.25));
    settings_set_screen_rotation(ScreenRotation::from_raw(0).unwrap());
    open(&ui, Screen::MotionDetails);
    for change in 0..3 {
        ui.state().invoke_motion_change(change);
    }
    ui.advance_ms(100);
    let c = settings_get_imu();
    assert!(c.invert_x && c.invert_y && c.swap_xy);
    assert!(ui.state().get_motion_invert_x() && ui.state().get_motion_invert_y() && ui.state().get_motion_swap());
    assert_eq!((ui.state().get_motion_x(), ui.state().get_motion_y()), (0.0, -0.25));
    ui.state().invoke_motion_change(3);
    assert!(ui.state().get_show_confirm_dialog());
    assert_eq!(settings_get_imu(), c);
    ui.state().invoke_confirm_dialog_accepted();
    assert!(!ui.state().get_show_confirm_dialog());
    let c = settings_get_imu();
    assert_eq!((c.invert_x, c.invert_y, c.swap_xy), (IMU_INVERT_X, IMU_INVERT_Y, IMU_SWAP_XY));

    // From the details back to the level, and then the values are in flash.
    open(&ui, Screen::Motion);
    lie(&ui, &regs, [0.125, -0.0625, 1.0]);
    tap_motion(&ui);
    tap_motion(&ui);
    assert_eq!(ui.state().get_processing_message(), "Saving level...");
    ui.advance_ms(700);
    assert_eq!(ui.state().get_screen(), Screen::Settings);
    let saved = settings_get_imu();
    assert_eq!((saved.accel_x_offset, saved.accel_y_offset, saved.accel_z_offset), (0.125, -0.0625, 0.0));
    settings_set_imu(&original);
    settings_init(&CHECKS);
    let stored = settings_get_imu();
    assert_eq!((stored.accel_x_offset, stored.accel_y_offset, stored.invert_z), (0.125, -0.062, IMU_INVERT_Z));
}
