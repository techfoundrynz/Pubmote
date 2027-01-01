//! Loading the settings of other firmware versions, and saving them on `Worker`.
use pm_control::boards::*;
use pm_hal::{EspErr, NvsValue, espnow, fake, nvs};
use pm_services::{preferences::save_device_settings, radio_session::settings_replace_pairing};
use pm_settings::{input_state::*, records::*, state::*, store::*, types::*};

fn init() {
    settings_init(&SettingsChecks {
        dimming_mode_supported: |_| true,
        hbm_mode_supported: |_| true,
        validate_pins: |_| Ok(()),
    });
}
fn put(key: &str, value: u32) {
    nvs::set("nvs", key, &NvsValue::U32(value)).unwrap();
}
fn stored(key: &str) -> Option<NvsValue> {
    fake::nvs::dump().remove(&("nvs".into(), key.into()))
}
fn count() -> Option<NvsValue> {
    stored("paired_count")
}
fn pair(i: u8) {
    settings_set_peer(&[i; 6], i);
    settings_set_pairing_secret(i as u32);
    save_pairing_data();
}
fn logged(text: &str) -> bool {
    fake::log::lines().iter().any(|line| line.contains(text))
}
/// Removes the save of an earlier test.
fn start() -> impl Drop {
    let guard = fake::start();
    fake::exec::block_on(settings_flush());
    fake::nvs::reset();
    init();
    fake::log::reset();
    guard
}

/// Before 0.11.7 the version was never saved, because its key was longer than NVS allows.
#[test]
fn a_store_without_a_version_loads_completely() {
    let _g = start();
    fake::nvs::reset();
    assert_eq!(nvs::set("nvs", "settings_version", &NvsValue::U32(1)), Err(EspErr::NVS_KEY_TOO_LONG));
    put("bl_level", 77);
    put("screen_rotation", 2);
    put("auto_off_time", 5);
    put("theme_color", 0x112233);
    put("imu_off_x", -250_i32 as u32);
    put("paired_count", 1);
    put("default_index", 0);
    put("paired_blob_ver", 3);
    let mut blob = [0; 80];
    blob[..13].copy_from_slice(&[1, 2, 3, 4, 5, 6, 0x81, 0, 0x78, 0x56, 0x34, 0x12, 2]);
    nvs_write_blob("paired_devices", &blob).unwrap();
    let before = fake::nvs::dump();

    init();
    let s = settings_snapshot();
    assert_eq!((s.device.bl_level, s.device.theme_color), (77, 0x112233));
    assert_eq!((s.device.screen_rotation, s.device.auto_off_time), (ScreenRotation::R180, AutoOff::Minutes30));
    assert_eq!(s.device.startup_sound, StartupSound::Beep); // Not stored: the default.
    assert_eq!((s.device.haptics, s.device.connection_alerts), (Haptics::On, ConnectionAlerts::On));
    assert_eq!(s.imu.accel_x_offset, -0.25);
    let device = PairedDevice { mac: [1, 2, 3, 4, 5, 6], channel: 0x81, secret_code: 0x1234_5678, vehicle_type: 2 };
    assert_eq!((s.pairing.device_count, s.pairing.default_index, s.pairing.devices[0]), (1, 0, device));
    assert_eq!((s.pairing.remote_addr, s.pairing.secret_code), (device.mac, device.secret_code));
    // Only the version is new.
    let mut after = fake::nvs::dump();
    assert_eq!(after.remove(&("nvs".into(), "settings_ver".into())), Some(NvsValue::U32(SETTINGS_VERSION)));
    assert!(after == before);
}

/// Only after a downgrade. Firmware up to 0.12 shows the same for such numbers.
#[test]
fn unknown_choices_fall_back_to_what_the_user_saw() {
    let _g = start();
    for key in [
        "screen_rotation",
        "auto_off_time",
        "temp_units",
        "distance_units",
        "startup_sound",
        "battery_display",
        "sec_stat_disp",
        "pocket_mode",
        "stats_dp",
        "btn1_dblhold",
        "dimming_mode",
        "hbm_mode",
        "led_mode",
        "haptics",
        "conn_alerts",
    ] {
        put(key, 99);
    }
    init();
    let d = settings_get_device();
    assert_eq!((d.screen_rotation, d.auto_off_time), (ScreenRotation::R0, AutoOff::Disabled));
    assert_eq!((d.temp_units, d.distance_units), (TempUnits::Celsius, DistanceUnits::Metric));
    assert_eq!((d.startup_sound, d.battery_display), (StartupSound::Disabled, BatteryDisplay::Percent));
    assert_eq!((d.secondary_stat_display, d.pocket_mode), (SecondaryStat::Duty, PocketMode::Enabled));
    assert_eq!((d.double_press_action, d.dimming_mode), (DoublePressAction::None, DimmingMode::Off));
    assert_eq!(d.hbm_mode, HbmMode::Off);
    assert_eq!(d.double_hold_action, ButtonRole::None);
    assert_eq!((d.led_mode, d.haptics, d.connection_alerts), (LedMode::Solid, Haptics::On, ConnectionAlerts::On));
    // The store keeps its values until the user saves.
    assert_eq!(stored("led_mode"), Some(NvsValue::U32(99)));
}

#[test]
fn pairing_is_saved_by_the_worker_and_the_caller_never_waits() {
    let _g = start();
    let image = fake::nvs::image();
    pair(1);
    pair(2);
    assert_eq!(settings_get_pairing().device_count, 2);
    assert!(logged("Saving pairing data...") && !logged("Pairing data saved successfully."));
    assert!(fake::nvs::image() == image, "written by the caller");
    // Changes after the call are not part of the save.
    settings_set_saved_secret(99);
    fake::exec::spawn(settings_save_task());
    fake::exec::run_until_idle();
    // One write for both requests.
    let saved = fake::log::lines().iter().filter(|line| line.contains("Pairing data saved")).count();
    assert_eq!((saved, count()), (1, Some(NvsValue::U32(2))));
    let Some(NvsValue::Blob(blob)) = stored("paired_devices") else { panic!() };
    assert_eq!((blob.len(), &blob[..16], blob[24]), (80, &[1, 1, 1, 1, 1, 1, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0][..], 2));

    pair(3);
    assert_eq!(count(), Some(NvsValue::U32(2)));
    fake::exec::run_until_idle();
    assert_eq!(count(), Some(NvsValue::U32(3)));
}

#[test]
fn flush_waits_for_every_save_requested_before() {
    let _g = start();
    pair(1);
    // Without the save task.
    fake::exec::block_on(settings_flush());
    assert_eq!(count(), Some(NvsValue::U32(1)));
    // Nothing left to write.
    let image = fake::nvs::image();
    fake::exec::spawn(settings_save_task());
    fake::exec::block_on(settings_flush());
    fake::exec::run_until_idle();
    assert!(fake::nvs::image() == image);
}

#[test]
fn a_failed_save_is_logged_and_the_next_one_works() {
    let _g = start();
    fake::exec::spawn(settings_save_task());
    fake::nvs::fail_writes(Some(EspErr::NVS_NOT_ENOUGH_SPACE));
    pair(1);
    fake::exec::run_until_idle();
    assert!(logged("Error saving paired device count!") && !logged("Pairing data saved"));
    assert_eq!((count(), settings_get_pairing().device_count), (None, 1));
    let boards = [PairedDevice { mac: [9; 6], channel: 3, secret_code: 5, vehicle_type: 1 }];
    assert_eq!(settings_replace_pairing(&boards, 0), Err(EspErr::NVS_NOT_ENOUGH_SPACE));
    assert_eq!(save_device_settings(), Err(EspErr::NVS_NOT_ENOUGH_SPACE));
    assert!(logged("Failed to save device settings: ESP_ERR_NVS_NOT_ENOUGH_SPACE"));
    assert_eq!(save_wifi_ssid("x"), Err(EspErr::NVS_NOT_ENOUGH_SPACE));
    fake::nvs::fail_writes(None);
    assert_eq!(settings_replace_pairing(&boards, 0), Ok(()));
    assert_eq!(settings_get_pairing().devices[0], boards[0]);
    assert_eq!(count(), Some(NvsValue::U32(1)));
}

#[test]
fn replacing_the_boards_checks_the_list_and_forgets_removed_peers() {
    let _g = start();
    pair(1);
    pair(2);
    let kept = settings_get_pairing().devices[1];
    for mac in [[1; 6], [2; 6]] {
        let _ = espnow::add_peer(&mac, 1);
    }
    assert_eq!(settings_replace_pairing(&[kept; 6], 0), Err(EspErr::INVALID_ARG));
    assert_eq!(settings_replace_pairing(&[kept], 1), Err(EspErr::INVALID_ARG));
    assert_eq!(settings_replace_pairing(&[kept], -2), Err(EspErr::INVALID_ARG));
    assert_eq!(settings_get_pairing().device_count, 2);
    settings_replace_pairing(&[kept], 0).unwrap();
    assert!(!espnow::is_peer_exist(&[1; 6]));
    assert_eq!((get_paired_device_count(), get_default_device_index()), (1, 0));
    assert!(!delete_paired_device_index(1) && delete_paired_device_index(0));
    fake::exec::block_on(settings_flush());
    assert_eq!((count(), stored("default_index")), (Some(NvsValue::U32(0)), Some(NvsValue::U32(u32::MAX))));
}

#[test]
fn wifi_strings_keep_their_limits() {
    let _g = start();
    assert_eq!((get_wifi_ssid(), get_wifi_password()), (String::new(), String::new()));
    save_wifi_ssid(&"s".repeat(32)).unwrap();
    save_wifi_password(&"p".repeat(64)).unwrap();
    assert_eq!((get_wifi_ssid(), get_wifi_password()), ("s".repeat(32), "p".repeat(64)));
    assert_eq!(save_wifi_ssid(&"s".repeat(33)), Err(EspErr::INVALID_ARG));
    assert_eq!(save_wifi_password(&"p".repeat(65)), Err(EspErr::INVALID_ARG));
    save_wifi_ssid("").unwrap();
    assert_eq!(get_wifi_ssid(), "");
    // The length of another version of the text: not shown rather than cut.
    put("wifi_key_l", 10);
    assert_eq!(get_wifi_password(), "");
}

#[test]
fn truncated_and_future_input_records_are_not_used() {
    let _g = start();
    settings_store_input_state(&settings_get_pins(), &settings_get_calibration()).unwrap();
    let Some(NvsValue::Blob(record)) = stored("input_state") else { panic!() };
    let mut future = record.clone();
    future[0] = 99;
    for bad in [&record[..4], &record[..31], &future] {
        nvs_write_blob("input_state", bad).unwrap();
        assert!(settings_load_input_state().is_err());
        // Boot uses the defaults of the board.
        init();
        assert_eq!(settings_get_pins(), input_pins_load_defaults());
    }
    nvs_write_blob("input_state", &record).unwrap();
    assert!(settings_load_input_state().is_ok());
}

#[test]
fn calibration_needed() {
    let mut pins = InputPinSettings { js_x_gpio: 1, js_y_gpio: 2, btn1_gpio: 3, btn1_active_level: 0 };
    let mut calibration = CalibrationSettings {
        x_min: 10,
        x_max: 4000,
        x_center: 2000,
        y_min: 20,
        y_max: 3900,
        y_center: 2100,
        ..SettingsSnapshot::ZERO.calibration
    };
    assert!(!settings_calibration_needed(&pins, &calibration));
    settings_reset_calibration(&mut calibration, false, true);
    assert!(settings_calibration_needed(&pins, &calibration));
    pins.js_y_gpio = INPUT_PIN_DISABLED;
    assert!(!settings_calibration_needed(&pins, &calibration));
    settings_reset_calibration(&mut calibration, true, false);
    assert!(settings_calibration_needed(&pins, &calibration));
}

/// Users share exported logs.
#[test]
fn saved_text_is_never_logged() {
    let _g = start();
    let password = "correct horse";
    nvs_write_str("wifi_password", password).unwrap();
    assert_eq!(nvs_read_str("wifi_password", 32).as_deref(), Ok(password));
    // Too small a buffer is refused, also without showing the text
    assert_eq!(nvs_read_str("wifi_password", 4), Err(EspErr::INVALID_SIZE));
    assert!(logged("Read done") && logged("refusing"));
    assert!(!logged(password));
}
