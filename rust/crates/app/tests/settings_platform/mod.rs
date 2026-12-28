//! The start state and the stubs of `tests/settings_console_test.c`. NVS, the settings
//! state and the input record are the real modules here.
use pm_app::{
    modules::{settings_state::*, settings_types::*},
    remote::{input_pins::store_input_pins, settings_api::*},
};
use pm_hal::EspErr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

pub static SUPPORTS_HBM: AtomicBool = AtomicBool::new(true);
pub static SUPPORTS_LED: AtomicBool = AtomicBool::new(true);
pub static FAIL_APPLY: AtomicBool = AtomicBool::new(false);
pub static APPLIES: AtomicU32 = AtomicU32::new(0);
pub static IMU_SAVES: AtomicU32 = AtomicU32::new(0);
pub static PAIRING_REPLACEMENTS: AtomicU32 = AtomicU32::new(0);
pub static TIMER_RESETS: AtomicU32 = AtomicU32::new(0);

pub const STUBS: SettingsPlatform = SettingsPlatform {
    supports_hbm: || SUPPORTS_HBM.load(SeqCst),
    supports_led: || SUPPORTS_LED.load(SeqCst),
    axis_pins: || 1 << 1 | 1 << 2,
    button_pins: || 1 << 3,
    pin_warnings: |_| String::new(),
    validate_pins: |pins| {
        if pins.js_x_gpio >= 0 && pins.js_x_gpio == pins.js_y_gpio {
            return Err((EspErr::FAIL, "duplicate axis".into()));
        }
        Ok(())
    },
    apply_pins: |pins| Box::pin(apply_pins(pins)),
    apply_imu_calibration: |imu| {
        assert!(settings_set_imu(imu));
        IMU_SAVES.fetch_add(1, SeqCst);
    },
    replace_pairing: |boards, default_index| {
        let mut pairing = settings_get_pairing();
        pairing.devices[..boards.len()].copy_from_slice(boards);
        pairing.device_count = boards.len() as u8;
        pairing.default_index = default_index;
        assert!(settings_publish_pairing(&pairing));
        PAIRING_REPLACEMENTS.fetch_add(1, SeqCst);
        Ok(())
    },
    reset_sleep_timer: || {
        TIMER_RESETS.fetch_add(1, SeqCst);
    },
};

async fn apply_pins(pins: &InputPinSettings) -> Result<(), (EspErr, String)> {
    if FAIL_APPLY.load(SeqCst) || store_input_pins(pins).is_err() {
        return Err((EspErr::FAIL, String::new()));
    }
    let old = settings_snapshot();
    let mut calibration = old.calibration;
    let (x_moved, y_moved) = (pins.js_x_gpio != old.pins.js_x_gpio, pins.js_y_gpio != old.pins.js_y_gpio);
    pm_app::remote::input_settings::settings_reset_calibration(&mut calibration, x_moved, y_moved);
    settings_publish_input(pins, &calibration);
    APPLIES.fetch_add(1, SeqCst);
    Ok(())
}

pub fn reset() {
    for flag in [&SUPPORTS_HBM, &SUPPORTS_LED] {
        flag.store(true, SeqCst);
    }
    FAIL_APPLY.store(false, SeqCst);
    for count in [&APPLIES, &IMU_SAVES, &PAIRING_REPLACEMENTS, &TIMER_RESETS] {
        count.store(0, SeqCst);
    }
    let mut start = SettingsSnapshot::ZERO;
    start.device.bl_level = 200;
    start.pins = InputPinSettings { js_x_gpio: -1, js_y_gpio: -1, btn1_gpio: -1, btn1_active_level: 0 };
    start.calibration = CalibrationSettings {
        x_min: 10,
        x_max: 4000,
        x_center: 2000,
        y_min: 20,
        y_max: 3900,
        y_center: 2100,
        deadband: 70,
        ..start.calibration
    };
    start.imu.accel_x_offset = 0.25;
    start.imu.invert_z = true;
    start.pairing.default_index = -1;
    settings_state_init(&start);
}
