//! Changing the input pins while the stick and button tasks run.
use pm_control::remoteinputs::*;
use pm_hal::{EspErr, Pull, fake, fake::exec, time};
use pm_services::settings_console::CHECKS;
use pm_settings::input_pins::*;
use pm_settings::{
    records::*,
    state::{settings_get_calibration, settings_get_pins, settings_publish_input},
    types::{INPUT_PIN_DISABLED, InputPinSettings},
};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

static PRESSES: AtomicU32 = AtomicU32::new(0);

fn pins(x: i8, y: i8, button: i8) -> InputPinSettings {
    InputPinSettings { js_x_gpio: x, js_y_gpio: y, btn1_gpio: button, btn1_active_level: 0 }
}
/// GPIOs that this board leaves free, first those with an ADC.
fn free_pins() -> Vec<i8> {
    let free = input_pins_adc_capable_mask() & input_pins_assignable_mask() & !input_pins_reserved_mask();
    (1..=20).filter(|pin| free >> pin & 1 != 0).collect()
}
fn press(button: i8) -> u32 {
    let before = PRESSES.load(SeqCst);
    for level in [false, true] {
        fake::gpio::drive(button as i32, level);
        exec::run_for_ms(600);
    }
    PRESSES.load(SeqCst) - before
}
fn watchdogs() -> usize {
    fake::task::watchdogs().iter().filter(|w| w.0 == c"thumbstick_task").count()
}

#[test]
fn pins_change_while_the_inputs_run() {
    let _g = fake::start();
    let free = free_pins();
    let [a, b, c, d, ..] = free[..] else { return eprintln!("only {free:?} are free on this board") };
    for (pin, raw) in [(a, 4095), (b, 0), (c, 0), (d, 4095)] {
        fake::adc::set(pin as i32, raw);
        fake::gpio::drive(pin as i32, true);
    }
    settings_init(&CHECKS);
    let mut calibration = settings_get_calibration();
    (calibration.x_min, calibration.y_min) = (111, 222);
    settings_publish_input(&pins(a, b, INPUT_PIN_DISABLED), &calibration);
    exec::spawn(thumbstick_task(|| ()));
    exec::spawn(buttons_task(ButtonHooks {
        activity: || (),
        vibrate: |_| (),
        activate: || (),
        activate_edge: |down| _ = PRESSES.fetch_add(down as u32, SeqCst),
    }));
    buttons_init();
    thumbstick_init();
    exec::run_for_ms(50);
    let old = remote_data();
    assert!(old.js_x == 1.0 && old.js_y == -1.0 || old.js_x == -1.0 || old.js_y == 1.0, "{old:?}");
    assert_eq!(watchdogs(), 1);

    // Nothing changes: not even a restart of the tasks.
    fake::adc::take_configured();
    exec::block_on(input_pins_apply(&pins(a, b, INPUT_PIN_DISABLED))).unwrap();
    exec::run_for_ms(50);
    assert!(fake::adc::take_configured().is_empty());

    // Bad pins and a failed write leave everything as it was.
    let (error, reason) = exec::block_on(input_pins_apply(&pins(a, a, INPUT_PIN_DISABLED))).unwrap_err();
    assert_eq!(error, EspErr::INVALID_ARG);
    assert!(!reason.is_empty());
    fake::nvs::fail_writes(Some(EspErr::NO_MEM));
    let (error, reason) = exec::block_on(input_pins_apply(&pins(a, c, d))).unwrap_err();
    assert_eq!((error, reason.as_str()), (EspErr::NO_MEM, "Could not save input pins: ESP_ERR_NO_MEM"));
    fake::nvs::fail_writes(None);
    exec::run_for_ms(50);
    assert_eq!(settings_get_pins(), pins(a, b, INPUT_PIN_DISABLED));
    assert_eq!(remote_data(), old);
    assert!(fake::adc::take_configured().is_empty());

    // Y moves and the button gets a pin. X keeps its calibration, the old Y pin is released.
    let start = time::now_ms();
    exec::block_on(input_pins_apply(&pins(a, c, d))).unwrap();
    assert!(time::now_ms() - start <= 10, "waited {} ms", time::now_ms() - start);
    assert_eq!((remote_data().js_x, remote_data().js_y), (0.0, 0.0)); // Neutral until the first new sample.
    assert_eq!(settings_get_calibration().x_min, 111);
    assert_ne!(settings_get_calibration().y_min, 222);
    let log = fake::log::lines().join("\n");
    assert!(log.contains(&format!("Applying input pins: js_x={a} js_y={c} btn={d} (level 0)")), "{log}");
    assert!(log.contains(&format!("Releasing GPIO {b}")) && !log.contains(&format!("Releasing GPIO {a}")));
    exec::run_for_ms(50);
    assert_eq!(fake::adc::take_configured(), [a as i32, c as i32]);
    assert_eq!(watchdogs(), 1);
    assert_eq!(remote_data().js_x, old.js_x);
    assert_eq!(press(d), 1);

    // Everything off: the stick is neutral and its task is out of the watchdog.
    exec::block_on(input_pins_apply(&pins(INPUT_PIN_DISABLED, INPUT_PIN_DISABLED, INPUT_PIN_DISABLED))).unwrap();
    exec::run_for_ms(50);
    assert_eq!((remote_data().js_x, remote_data().js_y, watchdogs()), (0.0, 0.0, 0));
    assert_eq!(fake::gpio::pin(d as i32).pull, Pull::Up); // As `gpio::reset_pin` leaves it.
    assert_eq!(press(d), 0);

    // And on again; the saved pins are the last ones.
    exec::block_on(input_pins_apply(&pins(a, INPUT_PIN_DISABLED, d))).unwrap();
    exec::run_for_ms(50);
    assert_eq!((remote_data().js_x, remote_data().js_y, watchdogs()), (old.js_x, 0.0, 1));
    assert_eq!(press(d), 1);
    settings_init(&CHECKS);
    assert_eq!(settings_get_pins(), pins(a, INPUT_PIN_DISABLED, d));
}
