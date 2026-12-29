//! The console on real executor threads with the real clock, as on the device. The other tests poll all tasks on
//! one thread, where a job for `Worker` runs at once. So a command that waits for `Worker` while it runs there
//! would pass them, but hang on the device. The threads never end, so this test has a file of its own.
use pm_control::remoteinputs::*;
use pm_hal::{
    Exec, exec,
    fake::{self, console as port},
};
use pm_services::{
    console::{ConsoleHooks, console_task},
    settings_console::CHECKS,
};
use pm_settings::{
    input_pins::*,
    input_state::settings_load_input_state,
    records::{settings_init, settings_save_task},
    state::{settings_get_device, settings_get_pins},
};
use std::time::{Duration, Instant};

/// Waits for `end` in the output. A deadlock fails here.
fn output_until(end: &str) -> String {
    let started = Instant::now();
    let mut text = String::new();
    while !text.contains(end) {
        assert!(started.elapsed() < Duration::from_secs(20), "no {end:?} after 20 s, only {text:?}");
        std::thread::sleep(Duration::from_millis(5));
        text += &String::from_utf8(port::take_output()).unwrap();
    }
    text
}

#[test]
fn pins_change_through_the_console() {
    let _g = fake::start();
    fake::time::use_real_clock();
    settings_init(&CHECKS);
    let before = settings_get_pins();
    let free = input_pins_adc_capable_mask() & input_pins_assignable_mask();
    let used = [before.js_x_gpio, before.js_y_gpio, before.btn1_gpio];
    let pin = (0..64).find(|pin| free >> pin & 1 != 0 && !used.contains(pin)).unwrap();

    for executor in [Exec::System, Exec::Control, Exec::Worker] {
        exec::start(executor, |_| ()).unwrap();
    }
    let hooks = ButtonHooks { activity: || (), vibrate: |_| (), activate: || (), activate_edge: |_| () };
    exec::spawn_local(Exec::System, move || buttons_task(hooks)).unwrap();
    exec::spawn_local(Exec::Control, || thumbstick_task(|| ())).unwrap();
    exec::spawn_local(Exec::Worker, settings_save_task).unwrap();
    buttons_init();
    thumbstick_init();
    port::set_connected(true);
    exec::spawn_local(Exec::System, || {
        console_task(ConsoleHooks { splash_visible: || false, frame_count: || 0, commands: Vec::new() })
    })
    .unwrap();
    output_until("instead.\r\npubconsole> ");

    // Every kind of write in one patch: pins, calibration, IMU, boards, text and preference.
    let imu = if pm_board::IMU_ENABLED { r#""imu_offset_x":5,"# } else { "" };
    let patch = format!(
        r#"{{"js_x_gpio":{pin},"stick_x_center":1900,{imu}"paired_boards":[],"wifi_ssid":"net","bl_level":77}}"#
    );
    port::send(&format!("save_settings \"{}\" a1\n", patch.replace('"', "\\\"")));
    let reply = output_until("}\npubconsole> ");
    assert!(reply.contains("{\"kind\":\"settings_result\",\"version\":1,\"ok\":true,\"id\":\"a1\"}\n"), "{reply}");
    assert_eq!((settings_get_pins().js_x_gpio, settings_get_device().bl_level), (pin, 77));
    let (stored, calibration) = settings_load_input_state().unwrap();
    assert_eq!((stored.js_x_gpio, calibration.x_center), (pin, 1900));

    // The inputs run again, so a second change finds them.
    let back = before.js_x_gpio;
    port::send(&format!("save_settings \"{{\\\"js_x_gpio\\\":{back}}}\" a2\nsettings a3\n"));
    let reply = output_until("\"id\":\"a3\"}\n");
    assert!(reply.contains("\"ok\":true,\"id\":\"a2\"}"), "{reply}");
    assert!(reply.contains(&format!("\"js_x_gpio\":{back},")), "{reply}");
    assert_eq!(settings_get_pins(), before);
}
