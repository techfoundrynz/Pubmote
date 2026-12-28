//! `firmware/src/main.c`: starts all modules in order.
use crate::{
    modules::{
        comms::{comms_init, comms_select_driver},
        diagnostic_log::diagnostic_log_init,
        game_store::game_store_mount,
    },
    remote::{
        adc::init_adcs,
        buzzer::buzzer_init,
        connection::connection_init,
        console::{ConsoleHooks, console_task},
        display::{display_get_frame_count, display_init, display_prepare},
        haptic::haptic_init,
        i2c::init_i2c,
        imu::imu_init,
        led::led_init,
        powermanagement::*,
        radio_session::radio_session_init,
        receiver::receiver_init,
        remoteinputs::{buttons_init, thumbstick_init},
        settings::{settings_get_active_comms_mode, settings_init},
        startup::startup_cb,
        test_mode::test_mode_task,
        transmitter::transmitter_init,
        vehicle_state::vehicle_monitor_init,
        wake_button_sampler::wake_button_sampler_finish,
    },
    ui::{navigation::ui_navigation_finish_boot, screen_status::is_splash_screen_active},
};
use pm_board as board;
use pm_hal::{
    EspErr, EspResult, Exec, exec,
    log::{Level, set_level},
    logi, logw,
    sync::Semaphore,
    task::{self, TaskConfig},
    time,
};

const TAG: &core::ffi::CStr = c"PUBREMOTE-MAIN";
/// Rails and sensors need this long after the accessory power is on.
const PERIPHERAL_POWER_MS: i64 = 50;

/// `ESP_ERROR_CHECK`: a failure here means the remote cannot work, so it restarts.
#[track_caller]
pub fn check(result: EspResult) {
    if let Err(error) = result {
        panic!("ESP_ERROR_CHECK failed: esp_err_t {:#x} ({error})", error.0);
    }
}

fn configure_log_levels() {
    // Third-party drivers, noisy on I2C NACKs during sleep.
    for tag in [c"FT5x06", c"CST816S", c"i2c.master", c"lcd_panel.io.i2c"] {
        set_level(tag, Level::None);
    }
    for tag in [
        c"PUBREMOTE-IMU",
        c"PUBREMOTE-IMU_DRIVER_QMI8658",
        c"PUBREMOTE-PANEL",
        c"PUBREMOTE-SLINT-DISPLAY",
        c"PUBREMOTE-DISPLAY-DRIVER",
    ] {
        set_level(tag, Level::Error);
    }
    set_level(c"NimBLE", Level::Warn);
}

/// Starts the display and the IMU at the same time.
fn init_display_and_imu() {
    static IMU_READY: Semaphore = Semaphore::new();
    let imu_task = board::IMU_ENABLED && {
        let config = TaskConfig { name: c"imu_init", stack: 4096, priority: 1, core: None };
        let body = || {
            imu_init();
            IMU_READY.give();
        };
        task::spawn(config, body).is_ok()
    };
    display_init();
    if imu_task {
        check(if IMU_READY.take(5000) { Ok(()) } else { Err(EspErr::TIMEOUT) });
    } else {
        imu_init();
    }
}

/// Runs on the main task.
pub fn app_main() {
    configure_log_levels();
    if !diagnostic_log_init() {
        logw!(TAG, "Diagnostic capture unavailable (PSRAM or mutex allocation failed)");
    }

    // Until the power management task exists, nothing else could recover from an init step that
    // hangs forever.
    check(task::wdt_add());

    // Held pads ignore any change until the hold of deep sleep is released.
    power_management_preinit();

    // ACC2 may be fed from the ACC1 rail and active low (button LED), so its pin must be at the
    // off level first, or the LED flashes until startup sets it.
    acc2_power_set_level(0);
    // The early charger probe needs powered, settled peripheral and I2C rails.
    acc1_power_set_level(true);
    let power_started = time::now_ms();
    let _ = pm_hal::gpio::install_isr_service();
    init_i2c();
    let _ = settings_init();
    wake_button_sampler_finish();
    buttons_init();
    let left = power_started + PERIPHERAL_POWER_MS - time::now_ms();
    if left > 0 {
        task::delay_ms(left as u32);
    }
    power_management_check_early_wake();
    init_adcs();
    buzzer_init();
    led_init();
    power_management_init();
    task::wdt_reset();

    // The panel reset overlaps with the haptic setup.
    display_prepare();
    haptic_init();

    // Boot is confirmed now.
    startup_cb();
    if board::ACC2_POWER.is_some() {
        acc2_power_set_level(board::ACC2_POWER_DEFAULT_LEVEL as u8);
    }

    thumbstick_init();
    game_store_mount(); // Never formats the file system if mounting fails.
    init_display_and_imu();
    vehicle_monitor_init();
    task::wdt_reset();

    let _ = comms_select_driver(settings_get_active_comms_mode());
    check(radio_session_init());
    check(comms_init());
    connection_init();
    receiver_init();
    transmitter_init();

    if board::TEST_MODE {
        let _ = exec::spawn(Exec::System, test_mode_task());
    }

    let hooks = ConsoleHooks {
        splash_visible: is_splash_screen_active,
        frame_count: display_get_frame_count,
        commands: alloc::vec![],
    };
    // The remote works without a console.
    let _ = exec::spawn(Exec::System, console_task(hooks));

    // The runtime tasks take over the watchdog.
    task::wdt_delete();
    logi!(TAG, "Boot complete");
    ui_navigation_finish_boot();
}
