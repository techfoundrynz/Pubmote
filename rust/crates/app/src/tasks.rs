//! The executors and every permanent task. [`crate::boot`] calls these functions in the order of `main.c`.
//!
//! A task that only runs at times, such as the transmitter, waits for its start signal. So all of them can
//! start here, and nothing allocates a stack later.
use crate::{
    boot::check,
    display::slint_display::{panel_task, stick_navigation_task, ui_task},
    remote::{
        connection::connection_task,
        console::{ConsoleHooks, console_task},
        display::display_get_frame_count,
        powermanagement::power_management_task,
        radio_session::radio_session_task,
        receiver::receiver_task,
        settings_api::settings_device_changed,
        settings::settings_save_task,
        sleep_timer::sleep_timer_task,
        test_mode::test_mode_task,
        transmitter::transmitter_task,
        vehicle_state::vehicle_monitor_task,
    },
    ui::{device_preferences::ui_refresh_device_settings, screen_status::is_splash_screen_active},
};
use alloc::vec::Vec;
use pm_hal::{Exec, exec, log};

fn spawn<F: Future<Output = ()> + 'static>(exec: Exec, task: fn() -> F) {
    check(exec::spawn_local(exec, task));
}

/// Starts the executors of core 0. `Ui` starts in [`start_ui`].
pub fn start_executors() {
    for executor in [Exec::System, Exec::Control, Exec::Worker] {
        check(exec::start(executor, |_| ()));
    }
    spawn(Exec::System, || async { log::writer().await });
    spawn(Exec::System, sleep_timer_task);
    spawn(Exec::Worker, settings_save_task);
}
/// During `display_prepare`: starts the panel, then reads the touch controller.
pub fn start_panel() {
    spawn(Exec::System, panel_task);
}
/// During `display_init`.
pub fn start_ui() {
    check(exec::start(Exec::Ui, |spawner| check(spawner.spawn(ui_task()))));
    spawn(Exec::Control, stick_navigation_task);
}
/// After `power_management_init`, when the buzzer, LED and haptic tasks run.
pub fn start_power() {
    spawn(Exec::System, power_management_task);
}
/// `vehicle_monitor_init`
pub fn start_vehicle_monitor() {
    spawn(Exec::System, vehicle_monitor_task);
}
/// `radio_session_init`, and the tasks of the board link, which wait for `radio_start`.
pub fn start_radio() {
    spawn(Exec::System, radio_session_task);
    spawn(Exec::Control, connection_task);
    spawn(Exec::Control, receiver_task);
    spawn(Exec::Control, transmitter_task);
}
/// `test_mode_init`
pub fn start_test_mode() {
    spawn(Exec::System, test_mode_task);
}
/// `orchestrator_init`, and the task that shows settings changed over the console on the open page.
pub fn start_console() {
    spawn(Exec::System, || {
        console_task(ConsoleHooks {
            splash_visible: is_splash_screen_active,
            frame_count: display_get_frame_count,
            commands: Vec::new(),
        })
    });
    spawn(Exec::Ui, || async {
        loop {
            let previous = settings_device_changed().await;
            ui_refresh_device_settings(&previous);
        }
    });
}
