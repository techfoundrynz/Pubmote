//! The current settings in RAM. Every function is atomic, so readers never see half of an update.
use crate::types::*;
use pm_hal::sync::Critical;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SettingsSnapshot {
    pub device: DeviceSettings,
    pub pins: InputPinSettings,
    pub calibration: CalibrationSettings,
    pub imu: ImuCalibrationSettings,
    pub pairing: PairingSettings,
}
impl SettingsSnapshot {
    /// All zero but the haptics, as the state is before `settings_init` runs.
    pub const ZERO: Self = SettingsSnapshot {
        device: DeviceSettings {
            bl_level: 0,
            screen_rotation: ScreenRotation::R0,
            auto_off_time: AutoOff::Disabled,
            temp_units: TempUnits::Celsius,
            distance_units: DistanceUnits::Metric,
            startup_sound: StartupSound::Disabled,
            haptics: Haptics::On,
            connection_alerts: ConnectionAlerts::Off,
            theme_color: 0,
            battery_display: BatteryDisplay::Percent,
            secondary_stat_display: SecondaryStat::Duty,
            pocket_mode: PocketMode::Disabled,
            double_press_action: DoublePressAction::None,
            double_hold_action: ButtonRole::None,
            button_roles: [[ButtonRole::None; 4]; 2],
            dimming_mode: DimmingMode::Off,
            hbm_mode: HbmMode::Off,
            led_mode: LedMode::Off,
        },
        pins: InputPinSettings { js_x_gpio: 0, js_y_gpio: 0, btn1_gpio: 0, btn1_active_level: 0 },
        calibration: CalibrationSettings {
            x_min: 0,
            x_max: 0,
            y_min: 0,
            y_max: 0,
            x_center: 0,
            y_center: 0,
            deadband: 0,
            invert_y: false,
            invert_x: false,
            expo: 0.0,
        },
        imu: ImuCalibrationSettings {
            accel_x_offset: 0.0,
            accel_y_offset: 0.0,
            accel_z_offset: 0.0,
            invert_x: false,
            invert_y: false,
            invert_z: false,
            swap_xy: false,
        },
        pairing: PairingSettings {
            secret_code: 0,
            remote_addr: [0; 6],
            channel: 0,
            devices: [PairedDevice { mac: [0; 6], channel: 0, secret_code: 0, vehicle_type: 0 }; MAX_PAIRED_DEVICES],
            device_count: 0,
            default_index: 0,
        },
    };
}
static STATE: Critical<SettingsSnapshot> = Critical::new(SettingsSnapshot::ZERO);

/// Boot composition only: publish loaded records before starting workers.
pub fn settings_state_init(initial: &SettingsSnapshot) {
    STATE.set(*initial);
}
pub fn settings_snapshot() -> SettingsSnapshot {
    STATE.get()
}
pub fn settings_get_device() -> DeviceSettings {
    STATE.with(|s| s.device)
}
pub fn settings_get_pins() -> InputPinSettings {
    STATE.with(|s| s.pins)
}
pub fn settings_get_calibration() -> CalibrationSettings {
    STATE.with(|s| s.calibration)
}
pub fn settings_get_imu() -> ImuCalibrationSettings {
    STATE.with(|s| s.imu)
}
pub fn settings_get_pairing() -> PairingSettings {
    STATE.with(|s| s.pairing)
}

pub const SETTINGS_DEVICE_BL_LEVEL: u32 = 1 << 0;
pub const SETTINGS_DEVICE_SCREEN_ROTATION: u32 = 1 << 1;
pub const SETTINGS_DEVICE_AUTO_OFF_TIME: u32 = 1 << 2;
pub const SETTINGS_DEVICE_TEMP_UNITS: u32 = 1 << 3;
pub const SETTINGS_DEVICE_DISTANCE_UNITS: u32 = 1 << 4;
pub const SETTINGS_DEVICE_STARTUP_SOUND: u32 = 1 << 5;
pub const SETTINGS_DEVICE_THEME_COLOR: u32 = 1 << 6;
pub const SETTINGS_DEVICE_BATTERY_DISPLAY: u32 = 1 << 7;
pub const SETTINGS_DEVICE_SECONDARY_STAT_DISPLAY: u32 = 1 << 8;
pub const SETTINGS_DEVICE_POCKET_MODE: u32 = 1 << 9;
pub const SETTINGS_DEVICE_DOUBLE_PRESS_ACTION: u32 = 1 << 10;
pub const SETTINGS_DEVICE_DIMMING_MODE: u32 = 1 << 11;
pub const SETTINGS_DEVICE_LED_MODE: u32 = 1 << 12;
pub const SETTINGS_DEVICE_HAPTICS: u32 = 1 << 13;
pub const SETTINGS_DEVICE_CONNECTION_ALERTS: u32 = 1 << 14;
pub const SETTINGS_DEVICE_BUTTON_ROLES: u32 = 1 << 15;
pub const SETTINGS_DEVICE_DOUBLE_HOLD_ACTION: u32 = 1 << 16;
pub const SETTINGS_DEVICE_HBM_MODE: u32 = 1 << 17;

/// Changes one member, or several with a mask in [`settings_update_device`].
macro_rules! device_settings {
    ($($setter:ident, $mask:ident, $member:ident, $type:ty;)*) => {
        /// Masked updates preserve preferences changed by another task. False if the mask has unknown bits.
        pub fn settings_update_device(patch: &DeviceSettings, mask: u32) -> bool {
            if mask & !($($mask)|*) != 0 {
                return false;
            }
            STATE.with(|s| {
                $(if mask & $mask != 0 {
                    s.device.$member = patch.$member;
                })*
            });
            true
        }
        $(pub fn $setter(value: $type) -> bool {
            STATE.with(|s| s.device.$member = value);
            true
        })*
    };
}
device_settings! {
    settings_set_bl_level, SETTINGS_DEVICE_BL_LEVEL, bl_level, u8;
    settings_set_screen_rotation, SETTINGS_DEVICE_SCREEN_ROTATION, screen_rotation, ScreenRotation;
    settings_set_auto_off_time, SETTINGS_DEVICE_AUTO_OFF_TIME, auto_off_time, AutoOff;
    settings_set_temp_units, SETTINGS_DEVICE_TEMP_UNITS, temp_units, TempUnits;
    settings_set_distance_units, SETTINGS_DEVICE_DISTANCE_UNITS, distance_units, DistanceUnits;
    settings_set_startup_sound, SETTINGS_DEVICE_STARTUP_SOUND, startup_sound, StartupSound;
    settings_set_theme_color, SETTINGS_DEVICE_THEME_COLOR, theme_color, u32;
    settings_set_battery_display, SETTINGS_DEVICE_BATTERY_DISPLAY, battery_display, BatteryDisplay;
    settings_set_secondary_stat_display, SETTINGS_DEVICE_SECONDARY_STAT_DISPLAY, secondary_stat_display, SecondaryStat;
    settings_set_pocket_mode, SETTINGS_DEVICE_POCKET_MODE, pocket_mode, PocketMode;
    settings_set_double_press_action, SETTINGS_DEVICE_DOUBLE_PRESS_ACTION, double_press_action, DoublePressAction;
    settings_set_dimming_mode, SETTINGS_DEVICE_DIMMING_MODE, dimming_mode, DimmingMode;
    settings_set_hbm_mode, SETTINGS_DEVICE_HBM_MODE, hbm_mode, HbmMode;
    settings_set_led_mode, SETTINGS_DEVICE_LED_MODE, led_mode, LedMode;
    settings_set_haptics, SETTINGS_DEVICE_HAPTICS, haptics, Haptics;
    settings_set_connection_alerts, SETTINGS_DEVICE_CONNECTION_ALERTS, connection_alerts, ConnectionAlerts;
    settings_set_button_roles, SETTINGS_DEVICE_BUTTON_ROLES, button_roles, [ButtonRoles; 2];
    settings_set_double_hold_action, SETTINGS_DEVICE_DOUBLE_HOLD_ACTION, double_hold_action, ButtonRole;
}

pub fn settings_set_calibration(calibration: &CalibrationSettings) -> bool {
    // False for NaN and infinity too.
    let valid = (0.0..=100.0).contains(&calibration.expo);
    if valid {
        STATE.with(|s| s.calibration = *calibration);
    }
    valid
}
pub fn settings_set_imu(imu: &ImuCalibrationSettings) -> bool {
    let offsets = [imu.accel_x_offset, imu.accel_y_offset, imu.accel_z_offset];
    let valid = offsets.iter().all(|v| (-1000.0..=1000.0).contains(v));
    if valid {
        STATE.with(|s| s.imu = *imu);
    }
    valid
}
pub fn settings_publish_input(pins: &InputPinSettings, calibration: &CalibrationSettings) {
    STATE.with(|s| {
        s.pins = *pins;
        s.calibration = *calibration;
    });
}
pub fn settings_publish_pairing(pairing: &PairingSettings) -> bool {
    let valid = pairing.device_count as usize <= MAX_PAIRED_DEVICES
        && (-1..pairing.device_count as i8).contains(&pairing.default_index);
    if valid {
        STATE.with(|s| s.pairing = *pairing);
    }
    valid
}

pub fn settings_select_device(index: i8) -> bool {
    STATE.with(|s| {
        let valid = index >= 0 && index < s.pairing.device_count as i8;
        if valid {
            s.pairing.select_peer(index as usize);
        }
        valid
    })
}
pub fn settings_remove_device(index: u8) -> bool {
    STATE.with(|s| {
        let p = &mut s.pairing;
        if index >= p.device_count {
            return false;
        }
        // Like memmove: the entry after the last one keeps its old content, also in the saved blob.
        p.devices.copy_within(index as usize + 1..p.device_count as usize, index as usize);
        p.device_count -= 1;
        if p.default_index == index as i8 {
            if p.device_count > 0 {
                p.select_peer(0);
            } else {
                p.default_index = -1;
                p.remote_addr = [0xff; 6];
                p.channel = 1;
                p.secret_code = DEFAULT_PAIRING_SECRET_CODE;
            }
        } else if p.default_index > index as i8 {
            p.default_index -= 1;
        }
        true
    })
}
/// Adds the active peer to the paired devices, or updates its entry, and selects it.
pub fn settings_remember_active_peer() {
    STATE.with(|s| {
        let p = &mut s.pairing;
        if p.remote_addr == [0xff; 6] {
            return;
        }
        let index = p.find_peer(&p.remote_addr).unwrap_or_else(|| {
            // A full list loses its first device.
            let index = if (p.device_count as usize) < MAX_PAIRED_DEVICES {
                p.device_count += 1;
                p.device_count as usize - 1
            } else {
                0
            };
            p.devices[index].mac = p.remote_addr;
            p.devices[index].vehicle_type = 0;
            index
        });
        p.devices[index].secret_code = p.secret_code;
        p.devices[index].channel = p.channel;
        p.select_peer(index);
    });
}
pub fn settings_set_peer(mac: &Mac, channel: u8) {
    STATE.with(|s| {
        s.pairing.remote_addr = *mac;
        s.pairing.channel = channel;
    });
}
pub fn settings_set_channel(channel: u8) {
    STATE.with(|s| s.pairing.channel = channel);
}
pub fn settings_set_pairing_secret(secret: u32) {
    STATE.with(|s| s.pairing.secret_code = secret);
}
pub fn settings_set_saved_secret(secret: u32) -> bool {
    STATE.with(|s| {
        let p = &mut s.pairing;
        let index = p.selected().or_else(|| p.find_peer(&p.remote_addr));
        if let Some(index) = index {
            p.devices[index].secret_code = secret;
            p.secret_code = secret;
        }
        index.is_some()
    })
}
/// True if this changed a saved device.
pub fn settings_set_saved_vehicle(mac: &Mac, vehicle: u8) -> bool {
    STATE.with(|s| {
        let p = &mut s.pairing;
        match p.find_peer(mac) {
            Some(index) if p.devices[index].vehicle_type != vehicle => {
                p.devices[index].vehicle_type = vehicle;
                true
            }
            _ => false,
        }
    })
}
