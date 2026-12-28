//! Loads the settings from NVS at boot and saves changes. The values in use are in `settings_state`.
use super::{
    adc::*, connection::*, display::display_supports_hbm, input_settings::*, radio_session::radio_session_run,
    remoteinputs::input_pins_validate, settings_api, sleep_timer::reset_sleep_timer,
};
use crate::{
    imu::pose_brightness::pose_brightness_mode_supported,
    modules::{
        comms::{CommsType, comms_bind_channel_config},
        settings_state::*,
        settings_store::*,
        settings_types::*,
        stats::{stats_set_vehicle_type, stats_update},
    },
};
use alloc::{boxed::Box, string::String};
use core::ffi::CStr;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use pm_board as board;
use pm_hal::{EspErr, EspResult, exec, loge, logi, nvs, sync::Mutex};

const TAG: &CStr = c"PUBREMOTE-SETTINGS";

/// NVS rejects keys longer than 15 characters. Before 0.11.7 this key was too long, so it was never saved.
const SETTINGS_VERSION_KEY: &str = "settings_ver";
const PAIRED_BLOB_VERSION: u32 = 3;
const DEFAULT_PEER_ADDR: Mac = [0xff; 6];
/// `COLOR_PRIMARY` of colors.h.
const COLOR_PRIMARY: u32 = 0x2095F6;
const DEFAULT_DEVICE_SETTINGS: DeviceSettings = DeviceSettings {
    bl_level: 200,
    screen_rotation: ScreenRotation::R0,
    auto_off_time: AutoOff::Minutes5,
    temp_units: TempUnits::Celsius,
    distance_units: DistanceUnits::Metric,
    startup_sound: StartupSound::Beep,
    theme_color: COLOR_PRIMARY,
    battery_display: BatteryDisplay::Percent,
    secondary_stat_display: SecondaryStat::Duty,
    pocket_mode: PocketMode::Disabled,
    double_press_action: DoublePressAction::OpenMenu,
    dimming_mode: DimmingMode::Off,
    // The behaviour before led_mode was configurable.
    led_mode: LedMode::Solid,
};

/// Forgets an ESP-NOW peer. Fails without an effect while ESP-NOW is off.
fn esp_now_del_peer(mac: &Mac) {
    let _ = pm_hal::espnow::del_peer(mac);
}

fn paired_device(pairing: &PairingSettings, index: i8) -> Option<PairedDevice> {
    let index = usize::try_from(index).ok().filter(|i| *i < pairing.device_count as usize)?;
    Some(pairing.devices[index])
}
pub fn is_paired_mac(mac: &Mac) -> bool {
    let pairing = settings_get_pairing();
    pairing.devices[..pairing.device_count as usize].iter().any(|d| d.mac == *mac)
}
/// Selects a paired device: its address, channel and secret become the active ones.
pub fn set_default_device_index(index: i8) {
    if settings_select_device(index) {
        if let Some(device) = paired_device(&settings_get_pairing(), index) {
            stats_set_vehicle_type(device.vehicle_type);
        }
        stats_update();
    }
}
fn publish_default_vehicle() {
    let pairing = settings_get_pairing();
    if let Some(device) = paired_device(&pairing, pairing.default_index) {
        stats_set_vehicle_type(device.vehicle_type);
        stats_update();
    }
}
pub fn delete_paired_device_index(index: u8) -> bool {
    let Some(device) = get_paired_device(index) else { return false };
    if !settings_remove_device(index) {
        return false;
    }
    esp_now_del_peer(&device.mac);
    if get_paired_device_count() == 0 {
        connection_update_pairing_state(PairingState::Unpaired);
        connection_update_state(ConnectionState::Disconnected);
    } else {
        publish_default_vehicle();
    }
    save_pairing_data();
    true
}
pub fn get_paired_device_count() -> u8 {
    settings_get_pairing().device_count
}
pub fn get_default_device_index() -> i8 {
    settings_get_pairing().default_index
}
pub fn get_paired_device(index: u8) -> Option<PairedDevice> {
    paired_device(&settings_get_pairing(), i8::try_from(index).ok()?)
}
pub fn set_active_paired_device(index: u8) -> bool {
    if get_paired_device(index).is_none() {
        return false;
    }
    set_default_device_index(index as i8);
    save_pairing_data();
    true
}
pub fn set_current_default_device_secret(secret: u32) -> bool {
    settings_set_saved_secret(secret)
}

/// 0: never.
pub fn get_auto_off_ms() -> u64 {
    let minutes = match settings_get_device().auto_off_time {
        AutoOff::Disabled => 0,
        AutoOff::Minutes2 => 2,
        AutoOff::Minutes5 => 5,
        AutoOff::Minutes10 => 10,
        AutoOff::Minutes20 => 20,
        AutoOff::Minutes30 => 30,
    };
    minutes * 60 * 1000
}
pub fn is_pocket_mode_enabled() -> bool {
    settings_get_device().pocket_mode == PocketMode::Enabled
}

pub fn settings_double_press_options() -> SettingOptions {
    const LABELS: [&str; DoublePressAction::COUNT] = ["None", "Open menu"];
    &LABELS
}
pub fn settings_rotation_options() -> SettingOptions {
    const LABELS: [&str; ScreenRotation::COUNT] = ["None", "90 degrees", "180 degrees", "270 degrees"];
    &LABELS
}
pub fn settings_auto_off_options() -> SettingOptions {
    const LABELS: [&str; AutoOff::COUNT] =
        ["Disabled", "2 minutes", "5 minutes", "10 minutes", "20 minutes", "30 minutes"];
    &LABELS
}
pub fn settings_temp_units_options() -> SettingOptions {
    const LABELS: [&str; TempUnits::COUNT] = ["Celsius", "Fahrenheit"];
    &LABELS
}
pub fn settings_distance_units_options() -> SettingOptions {
    const LABELS: [&str; DistanceUnits::COUNT] = ["Kilometers", "Miles"];
    &LABELS
}
pub fn settings_startup_sound_options() -> SettingOptions {
    const LABELS: [&str; StartupSound::COUNT] = ["Disabled", "Beep", "Melody"];
    &LABELS
}

pub fn save_device_settings() -> EspResult {
    reset_sleep_timer();
    settings_api::settings_save_device_preferences().inspect_err(|e| loge!(TAG, "Failed to save device settings: {e}"))
}
pub fn save_wifi_ssid(ssid: &str) -> EspResult {
    settings_api::settings_save_string("wifi_ssid", ssid)
}
pub fn save_wifi_password(password: &str) -> EspResult {
    settings_api::settings_save_string("wifi_password", password)
}
/// Reads a string whose length is stored under a second key. Empty if there is none.
fn read_wifi_string(length_key: &str, key: &str, max: usize, name: &str) -> String {
    let length = match nvs_read_int(length_key) {
        Ok(0) | Err(EspErr::NVS_NOT_FOUND) => return String::new(),
        Ok(length) if length as usize <= max => length as usize,
        result => {
            let error = result.err().unwrap_or(EspErr(0));
            loge!(TAG, "Error reading {name} length: {error}");
            return String::new();
        }
    };
    match nvs_read_str(key, length + 1) {
        Ok(value) => {
            logi!(TAG, "Retrieved Wi-Fi {name} successfully.");
            value
        }
        Err(e) => {
            loge!(TAG, "Error reading {name}: {e}");
            String::new()
        }
    }
}
/// Empty if none is saved.
pub fn get_wifi_ssid() -> String {
    read_wifi_string("wifi_ssid_l", "wifi_ssid", WIFI_SSID_MAX_BYTES, "SSID")
}
/// Empty if none is saved.
pub fn get_wifi_password() -> String {
    read_wifi_string("wifi_key_l", "wifi_password", WIFI_PASSWORD_MAX_BYTES, "password")
}

/// Layout of one entry of the `paired_devices` blob: MAC, channel, 1 unused byte, secret (u32, little-endian),
/// vehicle type, 3 unused bytes. All [`MAX_PAIRED_DEVICES`] entries are stored.
const PAIRED_DEVICE_SIZE: usize = 16;
const PAIRED_BLOB_SIZE: usize = PAIRED_DEVICE_SIZE * MAX_PAIRED_DEVICES;

fn encode_devices(devices: &[PairedDevice; MAX_PAIRED_DEVICES]) -> [u8; PAIRED_BLOB_SIZE] {
    let mut blob = [0; PAIRED_BLOB_SIZE];
    for (entry, device) in blob.chunks_exact_mut(PAIRED_DEVICE_SIZE).zip(devices) {
        entry[..6].copy_from_slice(&device.mac);
        entry[6] = device.channel;
        entry[8..12].copy_from_slice(&device.secret_code.to_le_bytes());
        entry[12] = device.vehicle_type;
    }
    blob
}
fn decode_devices(stored: &[u8]) -> [PairedDevice; MAX_PAIRED_DEVICES] {
    // The end of a shorter blob counts as zero.
    let mut blob = [0; PAIRED_BLOB_SIZE];
    blob[..stored.len()].copy_from_slice(stored);
    core::array::from_fn(|i| {
        let e = &blob[i * PAIRED_DEVICE_SIZE..][..PAIRED_DEVICE_SIZE];
        PairedDevice {
            mac: [e[0], e[1], e[2], e[3], e[4], e[5]],
            channel: e[6],
            secret_code: u32::from_le_bytes([e[8], e[9], e[10], e[11]]),
            vehicle_type: e[12],
        }
    })
}
/// What [`save_pairing_data`] saves next. A newer request replaces one that has not started.
static UNSAVED_PAIRING: Mutex<Option<PairingSettings>> = Mutex::new(None);
static SAVE_PAIRING: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Saves the paired devices and the current peer soon. Never waits: [`settings_save_task`] writes the flash and
/// logs its errors.
pub fn save_pairing_data() {
    logi!(TAG, "Saving pairing data...");
    // The device list must contain the current peer.
    settings_remember_active_peer();
    publish_default_vehicle();
    *UNSAVED_PAIRING.lock() = Some(settings_get_pairing());
    SAVE_PAIRING.signal(());
}
/// Writes what [`save_pairing_data`] left. Runs on `Worker`, where all settings are written.
fn write_unsaved_pairing() -> EspResult {
    let pairing = UNSAVED_PAIRING.lock().take();
    pairing.map_or(Ok(()), |pairing| write_pairing(&pairing))
}
/// Runs on `Worker` for good.
pub async fn settings_save_task() {
    loop {
        SAVE_PAIRING.wait().await;
        let _ = write_unsaved_pairing(); // logs its errors
    }
}
/// Returns when every save requested so far is in flash. Wait for it before deep sleep, a restart or an erase.
pub async fn settings_flush() {
    // `Worker` runs its jobs in order, so those queued before are done as well.
    let _ = exec::on_worker(write_unsaved_pairing).await; // logs its errors
}
fn write_pairing(pairing: &PairingSettings) -> EspResult {
    nvs_write_int("paired_count", pairing.device_count as u32)
        .inspect_err(|_| loge!(TAG, "Error saving paired device count!"))?;
    nvs_write_int("default_index", pairing.default_index as i32 as u32)
        .inspect_err(|_| loge!(TAG, "Error saving default device index!"))?;
    nvs_write_int("paired_blob_ver", PAIRED_BLOB_VERSION)
        .inspect_err(|_| loge!(TAG, "Error saving paired devices blob version!"))?;
    nvs_write_blob("paired_devices", &encode_devices(&pairing.devices))
        .inspect_err(|_| loge!(TAG, "Error saving paired devices blob!"))?;
    logi!(TAG, "Pairing data saved successfully.");
    Ok(())
}

pub fn save_input_calibration() -> EspResult {
    let snapshot = settings_snapshot();
    settings_store_input_state(&snapshot.pins, &snapshot.calibration)
        .inspect_err(|e| loge!(TAG, "Failed to save input calibration: {e}"))
}
/// The assignment baked in at build time.
pub fn input_pins_load_defaults() -> InputPinSettings {
    let gpio = |pin: Option<i32>| pin.map_or(INPUT_PIN_DISABLED, |p| p as i8);
    InputPinSettings {
        js_x_gpio: gpio(board::JOYSTICK_X),
        js_y_gpio: gpio(board::JOYSTICK_Y),
        btn1_gpio: gpio(board::PRIMARY_BUTTON),
        btn1_active_level: board::JOYSTICK_BUTTON_LEVEL as u8,
    }
}
/// Restores the default range for axes whose pin changed.
pub fn reset_axis_calibration(reset_x: bool, reset_y: bool) {
    let mut calibration = settings_get_calibration();
    settings_reset_calibration(&mut calibration, reset_x, reset_y);
    settings_set_calibration(&calibration);
}
pub fn save_imu_calibration() -> EspResult {
    let imu = settings_get_imu();
    let thousandths = |v: f32| (v * 1000.0) as i32 as u32;
    nvs_write_int("imu_off_x", thousandths(imu.accel_x_offset))?;
    nvs_write_int("imu_off_y", thousandths(imu.accel_y_offset))?;
    nvs_write_int("imu_off_z", thousandths(imu.accel_z_offset))?;
    nvs_write_int("imu_inv_x", imu.invert_x as u32)?;
    nvs_write_int("imu_inv_y", imu.invert_y as u32)?;
    nvs_write_int("imu_inv_z", imu.invert_z as u32)?;
    nvs_write_int("imu_swap_xy", imu.swap_xy as u32)
}
pub fn settings_apply_imu_calibration(imu: &ImuCalibrationSettings) {
    if settings_set_imu(imu) {
        let _ = save_imu_calibration();
    }
}

/// Saves new paired boards and reconnects to the default one. Call it on `Worker`. The reconnect goes on after the
/// return, because it waits for the radio.
pub fn settings_replace_pairing(devices: &[PairedDevice], default_index: i8) -> EspResult {
    let count = devices.len();
    if count > MAX_PAIRED_DEVICES || !(-1..count as i8).contains(&default_index) {
        return Err(EspErr::INVALID_ARG);
    }
    let mut pairing = settings_get_pairing();
    for old in &pairing.devices[..pairing.device_count as usize] {
        if !devices.iter().any(|d| d.mac == old.mac) {
            esp_now_del_peer(&old.mac);
        }
    }
    pairing.devices = Default::default();
    pairing.devices[..count].copy_from_slice(devices);
    pairing.device_count = count as u8;
    select_loaded_device(&mut pairing, default_index);
    if !settings_publish_pairing(&pairing) {
        return Err(EspErr::INVALID_ARG);
    }
    if let Some(device) = paired_device(&pairing, default_index) {
        stats_set_vehicle_type(device.vehicle_type);
    }
    save_pairing_data();
    let result = write_unsaved_pairing();
    connection_refresh_pairing_state();
    if connection_get_pairing_state() == PairingState::Paired {
        let reconnect = radio_session_run(Box::pin(reconnect()), Box::new(|_| ()));
        if let Err(e) = reconnect {
            loge!(TAG, "Failed to reconnect: {e}");
        }
    } else {
        connection_update_state(ConnectionState::Disconnected);
    }
    result
}
async fn reconnect() -> EspResult {
    let result = connection_switch_comms_mode(settings_get_active_comms_mode()).await;
    // Also after a failure, as in C. It reports the state to the user.
    connection_connect_to_default_peer();
    result
}
/// Makes a device the active peer, or none if the index is not valid.
fn select_loaded_device(pairing: &mut PairingSettings, index: i8) {
    match paired_device(pairing, index) {
        Some(device) => {
            pairing.default_index = index;
            pairing.remote_addr = device.mac;
            pairing.channel = device.channel;
            pairing.secret_code = device.secret_code;
        }
        None => {
            pairing.default_index = -1;
            pairing.remote_addr = DEFAULT_PEER_ADDR;
            pairing.channel = 1;
            pairing.secret_code = DEFAULT_PAIRING_SECRET_CODE;
        }
    }
}

fn init_nvs() {
    let mut result = nvs::init();
    if let Err(EspErr::NVS_NO_FREE_PAGES | EspErr::NVS_NEW_VERSION_FOUND) = result {
        // Not readable by this firmware. Start again with an empty partition.
        if let Err(e) = nvs::erase_all() {
            panic!("nvs_flash_erase failed: {e}");
        }
        result = nvs::init();
    }
    // The C++ firmware restarts here too (ESP_ERROR_CHECK).
    if let Err(e) = result {
        panic!("nvs_flash_init failed: {e}");
    }
}

/// Answers of other modules that decide which stored values are used.
pub struct SettingsChecks {
    pub dimming_mode_supported: fn(DimmingMode) -> bool,
    /// The text is the reason for the log.
    pub validate_pins: fn(&InputPinSettings) -> Result<(), String>,
}

/// A stored enum value, or `default` if there is none. The C++ firmware uses unknown numbers unchecked, which
/// is only possible after a downgrade from a firmware with more choices. `unknown` is the value that looks the
/// same to the user.
fn read_enum<T>(key: &str, from_raw: fn(i32) -> Option<T>, default: T, unknown: T) -> T {
    match nvs_read_int(key) {
        Ok(raw) => from_raw(raw as i32).unwrap_or(unknown),
        Err(_) => default,
    }
}
fn read_bool(key: &str, default: bool) -> bool {
    nvs_read_int(key).map_or(default, |v| v != 0)
}
fn load_device(checks: &SettingsChecks) -> DeviceSettings {
    let default = DEFAULT_DEVICE_SETTINGS;
    let mut device = DeviceSettings {
        bl_level: nvs_read_int("bl_level").map_or(default.bl_level, |v| v as u8),
        // Only the low byte counts.
        screen_rotation: read_enum(
            "screen_rotation",
            |raw| ScreenRotation::from_raw(raw & 0xff),
            default.screen_rotation,
            ScreenRotation::R0,
        ),
        auto_off_time: read_enum("auto_off_time", AutoOff::from_raw, default.auto_off_time, AutoOff::Disabled),
        temp_units: read_enum("temp_units", TempUnits::from_raw, default.temp_units, TempUnits::Celsius),
        distance_units: read_enum(
            "distance_units",
            DistanceUnits::from_raw,
            default.distance_units,
            DistanceUnits::Metric,
        ),
        startup_sound: read_enum(
            "startup_sound",
            StartupSound::from_raw,
            default.startup_sound,
            StartupSound::Disabled,
        ),
        theme_color: nvs_read_int("theme_color").unwrap_or(default.theme_color),
        battery_display: read_enum(
            "battery_display",
            BatteryDisplay::from_raw,
            default.battery_display,
            BatteryDisplay::Percent,
        ),
        secondary_stat_display: read_enum(
            "sec_stat_disp",
            SecondaryStat::from_raw,
            default.secondary_stat_display,
            SecondaryStat::Duty,
        ),
        pocket_mode: if read_bool("pocket_mode", false) { PocketMode::Enabled } else { PocketMode::Disabled },
        double_press_action: read_enum(
            "stats_dp",
            DoublePressAction::from_raw,
            default.double_press_action,
            DoublePressAction::None,
        ),
        dimming_mode: read_enum("dimming_mode", DimmingMode::from_raw, default.dimming_mode, DimmingMode::Off),
        ..default
    };
    if !(checks.dimming_mode_supported)(device.dimming_mode) {
        device.dimming_mode = DimmingMode::Off;
    }
    device.led_mode = read_enum("led_mode", LedMode::from_raw, default.led_mode, default.led_mode);
    device
}
fn load_input(checks: &SettingsChecks) -> (InputPinSettings, CalibrationSettings) {
    let mut calibration = CalibrationSettings {
        expo: STICK_EXPO,
        invert_x: INVERT_X_AXIS,
        invert_y: INVERT_Y_AXIS,
        ..SettingsSnapshot::ZERO.calibration
    };
    settings_reset_calibration(&mut calibration, true, true);
    let mut pins = input_pins_load_defaults();
    let mut stored_pins = pins;
    if let Ok(stored) = settings_load_input_state() {
        (stored_pins, calibration) = stored;
    }
    // Use a stored assignment only if it is still valid, so an old mapping cannot leave the remote without inputs.
    match (checks.validate_pins)(&stored_pins) {
        Ok(()) => pins = stored_pins,
        Err(reason) => {
            loge!(TAG, "Stored input pins rejected ({reason}) - using board defaults");
            settings_reset_calibration(&mut calibration, true, true);
        }
    }
    logi!(
        TAG,
        "Input pins: js_x={} js_y={} btn={} (level {})",
        pins.js_x_gpio,
        pins.js_y_gpio,
        pins.btn1_gpio,
        pins.btn1_active_level
    );
    (pins, calibration)
}
fn load_imu() -> ImuCalibrationSettings {
    let offset = |key| nvs_read_int(key).map_or(0.0, |v| v as i32 as f32 / 1000.0);
    ImuCalibrationSettings {
        accel_x_offset: offset("imu_off_x"),
        accel_y_offset: offset("imu_off_y"),
        accel_z_offset: offset("imu_off_z"),
        invert_x: read_bool("imu_inv_x", board::IMU_INVERT_X),
        invert_y: read_bool("imu_inv_y", board::IMU_INVERT_Y),
        invert_z: read_bool("imu_inv_z", board::IMU_INVERT_Z),
        swap_xy: read_bool("imu_swap_xy", board::IMU_SWAP_XY),
    }
}
fn load_pairing() -> PairingSettings {
    let mut pairing = SettingsSnapshot::ZERO.pairing;
    if let Ok(count) = nvs_read_int("paired_count")
        && count as usize <= MAX_PAIRED_DEVICES
    {
        pairing.device_count = count as u8;
    }
    let mut index = match nvs_read_int("default_index") {
        Ok(index) => index as i8,
        Err(_) if pairing.device_count > 0 => 0,
        Err(_) => -1,
    };
    // Older blob versions are not migrated: pair again.
    let blob = match nvs_read_int("paired_blob_ver") {
        Ok(PAIRED_BLOB_VERSION) => nvs_read_blob("paired_devices", PAIRED_BLOB_SIZE).ok(),
        _ => None,
    };
    match blob {
        Some(blob) => pairing.devices = decode_devices(&blob),
        None => (pairing.device_count, index) = (0, -1),
    }
    select_loaded_device(&mut pairing, index);
    pairing
}
/// Reads all settings. NVS must be initialized.
pub fn settings_load(checks: &SettingsChecks) -> SettingsSnapshot {
    // Migrate stored settings here when the settings version changes.
    if nvs_read_int(SETTINGS_VERSION_KEY) != Ok(SETTINGS_VERSION) {
        let _ = nvs_write_int(SETTINGS_VERSION_KEY, SETTINGS_VERSION);
    }
    let device = load_device(checks);
    let (pins, calibration) = load_input(checks);
    let imu = load_imu();
    let pairing = load_pairing();
    SettingsSnapshot { device, pins, calibration, imu, pairing }
}

/// Starts NVS and publishes the stored settings.
pub fn settings_init() -> EspResult {
    settings_init_with(&SettingsChecks {
        dimming_mode_supported: |mode| pose_brightness_mode_supported(mode, board::IMU_ENABLED, display_supports_hbm()),
        validate_pins: |pins| input_pins_validate(pins).map_err(|(_, reason)| reason),
    })
}
#[doc(hidden)]
pub fn settings_init_with(checks: &SettingsChecks) -> EspResult {
    comms_bind_channel_config(Some(|| settings_get_pairing().channel), Some(settings_set_channel));
    logi!(TAG, "Initializing settings...");
    init_nvs();
    let initial = settings_load(checks);
    if let Some(device) = paired_device(&initial.pairing, initial.pairing.default_index) {
        stats_set_vehicle_type(device.vehicle_type);
    }
    settings_state_init(&initial);
    Ok(())
}

/// Bit 7 of the channel marks a Bluetooth board.
fn comms_mode(pairing: &PairingSettings, index: i8) -> CommsType {
    match paired_device(pairing, index) {
        Some(device) if device.channel & 0x80 != 0 => CommsType::Ble,
        _ => CommsType::Espnow,
    }
}
pub fn settings_get_board_comms_mode(index: i8) -> CommsType {
    comms_mode(&settings_get_pairing(), index)
}
pub fn settings_get_active_comms_mode() -> CommsType {
    let pairing = settings_get_pairing();
    comms_mode(&pairing, pairing.default_index)
}
