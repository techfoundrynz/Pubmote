//! The executors and every permanent task. [`crate::boot`] calls these functions in the right order.
//!
//! A task that only runs at times, such as the transmitter, waits for its start signal. So all of them can
//! start here, and nothing allocates a stack later.
use crate::selftest::{selftest_command, selftest_task};
use alloc::vec;
use pm_control::{
    connection::connection_task,
    receiver::receiver_task,
    remoteinputs::{ButtonHooks, buttons_task, thumbstick_task},
    test_mode::test_mode_task,
    transmitter::transmitter_task,
};
use pm_hal::{Exec, check, exec, log, poll_time};
use pm_screens::{
    display::{
        display_get_frame_count,
        slint_display::{panel_task, stick_navigation_task, ui_task},
    },
    screens::{pets_screen::pets_screen_task, update_screen::update_screen_task, wifi_screen::wifi_screen_task},
    ui::{
        device_preferences::ui_refresh_device_settings,
        navigation::{ui_dispatch_activate, ui_dispatch_activate_edge},
        screen_status::is_splash_screen_active,
    },
};
use pm_services::{
    buzzer::buzzer_task,
    console::{ConsoleHooks, console_task},
    game_store::game_store_console_command,
    haptic::{haptic_task, haptic_vibrate},
    imu::imu_task,
    led::led_task,
    mem_debug::mem_debug_task,
    powermanagement::power_management_task,
    radio_session::radio_session_task,
    restart::restart_task,
    sleep_timer::{reset_sleep_timer, sleep_timer_task},
    vehicle_state::vehicle_monitor_task,
};
use pm_settings::{records::settings_save_task, schema::settings_device_changed};

/// The image that checks the hardware.
pub const SELFTEST: bool = cfg!(feature = "selftest");

fn spawn<F: Future<Output = ()> + 'static>(exec: Exec, task: fn() -> F) {
    check(exec::spawn_local(exec, task));
}
/// Tasks on `Control`, where a long poll of one holds up the others.
fn spawn_control<F: Future<Output = ()> + 'static>(name: &'static str, task: fn() -> F) {
    check(exec::spawn_local(Exec::Control, move || poll_time::measured(name, task())));
}

/// Starts the executors of core 0, and the tasks that wait for the `_init` function of their module. `Ui` starts
/// with the display.
pub fn start_executors() {
    if SELFTEST || pm_board::DEBUG_MEMORY {
        poll_time::enable();
    }
    for executor in [Exec::System, Exec::Control, Exec::Worker] {
        check(exec::start(executor, |_| ()));
    }
    spawn(Exec::System, || async { log::writer().await });
    spawn(Exec::System, sleep_timer_task);
    spawn(Exec::System, restart_task);
    spawn(Exec::System, || {
        buttons_task(ButtonHooks {
            activity: reset_sleep_timer,
            vibrate: haptic_vibrate,
            activate: ui_dispatch_activate,
            activate_edge: ui_dispatch_activate_edge,
        })
    });
    spawn(Exec::System, buzzer_task);
    spawn(Exec::System, led_task);
    spawn(Exec::System, haptic_task);
    spawn(Exec::System, imu_task);
    spawn_control("thumbstick_task", || thumbstick_task(reset_sleep_timer));
    spawn(Exec::Worker, settings_save_task);
}
/// After `display_prepare`: starts the panel, then reads the touch controller.
pub fn start_panel() {
    spawn(Exec::System, panel_task);
}
/// Before `display_init`, which waits for the first frame.
pub fn start_ui() {
    check(exec::start(Exec::Ui, |spawner| check(spawner.spawn(ui_task()))));
    spawn_control("stick_navigation_task", stick_navigation_task);
}
/// After `power_management_init`, when the buzzer, LED and haptic tasks run.
pub fn start_power() {
    spawn(Exec::System, power_management_task);
}
/// The task that watches the state of the vehicle.
pub fn start_vehicle_monitor() {
    spawn(Exec::System, vehicle_monitor_task);
}
/// The drivers of the radio. They do nothing until something starts them.
pub fn start_radio_drivers() {
    // Both wait until the Wi-Fi station starts.
    spawn(Exec::System, pm_net::wifi::wifi_task);
    // Apart from `net_task`: each access to a socket wakes this one.
    spawn(Exec::System, pm_net::wifi::net_driver_task);
    spawn(Exec::System, pm_net::wifi::net_task);
}
/// The tasks that hand the radio over between the board link and Wi-Fi, and those of the board link, which
/// wait for `radio_start`.
pub fn start_radio() {
    spawn(Exec::System, update_screen_task);
    spawn(Exec::System, wifi_screen_task);
    spawn(Exec::System, pets_screen_task);
    spawn(Exec::System, radio_session_task);
    spawn_control("connection_task", connection_task);
    spawn_control("receiver_task", receiver_task);
    spawn_control("transmitter_task", transmitter_task);
}
/// The task of the test mode.
pub fn start_test_mode() {
    spawn(Exec::System, test_mode_task);
}
/// The console, and the task that shows settings changed over the console on the open page.
pub fn start_console() {
    spawn(Exec::System, || {
        console_task(ConsoleHooks {
            splash_visible: is_splash_screen_active,
            frame_count: display_get_frame_count,
            commands: if SELFTEST {
                vec![game_store_console_command(), selftest_command()]
            } else {
                vec![game_store_console_command()]
            },
        })
    });
    if pm_board::DEBUG_MEMORY {
        spawn(Exec::System, mem_debug_task);
    }
    if SELFTEST {
        spawn(Exec::System, selftest_task);
    }
    spawn(Exec::Ui, || async {
        loop {
            let previous = settings_device_changed().await;
            ui_refresh_device_settings(&previous);
        }
    });
}
