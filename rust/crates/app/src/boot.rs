//! `firmware/src/main.c`: starts all modules in order.
use crate::{
    imu::pose_brightness::pose_brightness_mode_supported,
    modules::{diagnostic_log::diagnostic_log_init, game_store::game_store_mount},
    remote::{
        adc::init_adcs,
        buzzer::buzzer_init,
        display::{display_init, display_prepare},
        haptic::haptic_init,
        i2c::init_i2c,
        imu::imu_init,
        led::led_init,
        powermanagement::*,
        radio_session::radio_start,
        remoteinputs::{buttons_init, thumbstick_init},
        boards::boards_init,
        control_events::{ControlEvents, control_set_listener},
        display::display_off,
        input_pins::input_pins_validate,
        settings::{SettingsChecks, settings_init},
        sleep_timer::reset_sleep_timer,
        startup::startup_cb,
        wake_button_sampler::wake_button_sampler_finish,
    },
    tasks,
    ui::{
        device_preferences::ui_refresh_input_support, navigation::ui_navigation_finish_boot,
        pairing_feedback::pairing_feedback,
    },
};
use alloc::boxed::Box;
use pm_board as board;
use pm_drivers::panel::PANEL;
use pm_hal::{
    EspErr, check, exec,
    log::{Level, set_level},
    logi, logw,
    sync::Semaphore,
    task::{self, TaskConfig},
    time,
};

const TAG: &core::ffi::CStr = c"PUBREMOTE-MAIN";
/// Rails and sensors need this long after the accessory power is on.
const PERIPHERAL_POWER_MS: i64 = 50;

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

/// Lower layers never call upward. Here they learn whom to tell.
fn connect_layers() {
    control_set_listener(ControlEvents {
        activity: reset_sleep_timer,
        pairing: pairing_feedback,
        inputs_changed: ui_refresh_input_support,
    });
    power_management_set_display_off(|| Box::pin(display_off()));
}

/// Starts the display and the IMU at the same time.
fn init_display_and_imu() {
    static IMU_READY: Semaphore = Semaphore::new();
    let imu_task = board::IMU_ENABLED && {
        let config = TaskConfig { name: c"imu_init", stack: 4096, priority: 1, core: None };
        let body = || {
            exec::block_on(imu_init());
            IMU_READY.give();
        };
        task::spawn(config, body).is_ok()
    };
    pm_hal::exec::block_on(display_init());
    if imu_task {
        check(if IMU_READY.take(5000) { Ok(()) } else { Err(EspErr::TIMEOUT) });
    } else {
        exec::block_on(imu_init());
    }
}

/// Runs on a thread of its own, which ends here, like the main task of ESP-IDF. It may block.
pub fn app_main() {
    configure_log_levels();
    connect_layers();
    if !diagnostic_log_init() {
        logw!(TAG, "Diagnostic capture unavailable (PSRAM or mutex allocation failed)");
    }

    // Until the power management task exists, nothing else could recover from an init step that
    // hangs forever.
    let watchdog = task::Wdt::new(c"main");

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
    settings_init(&SettingsChecks {
        dimming_mode_supported: |mode| {
            pose_brightness_mode_supported(mode, board::IMU_ENABLED, PANEL.supports_hbm())
        },
        validate_pins: |pins| input_pins_validate(pins).map_err(|(_, reason)| reason),
    });
    boards_init();
    wake_button_sampler_finish(&watchdog);
    // The button is sampled from here on, as in C.
    tasks::start_executors();
    buttons_init();
    let left = power_started + PERIPHERAL_POWER_MS - time::now_ms();
    if left > 0 {
        task::delay_ms(left as u32);
    }
    power_management_check_early_wake(&watchdog);
    init_adcs();
    buzzer_init();
    exec::block_on(led_init());
    exec::block_on(power_management_init(&watchdog));
    tasks::start_power();
    watchdog.feed();

    // The panel reset overlaps with the haptic setup.
    display_prepare();
    exec::block_on(haptic_init());

    // Boot is confirmed now.
    startup_cb();
    if board::ACC2_POWER.is_some() {
        acc2_power_set_level(board::ACC2_POWER_DEFAULT_LEVEL as u8);
    }

    thumbstick_init();
    game_store_mount(); // Never formats the file system if mounting fails.
    init_display_and_imu();
    tasks::start_vehicle_monitor();
    watchdog.feed();

    tasks::start_radio();
    exec::block_on(radio_start());
    if board::TEST_MODE {
        tasks::start_test_mode();
    }
    tasks::start_console();

    // The runtime tasks take over the watchdog.
    drop(watchdog);
    logi!(TAG, "Boot complete");
    ui_navigation_finish_boot();
}
