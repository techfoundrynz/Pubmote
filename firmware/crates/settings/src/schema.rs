//! The settings as the console and the web tool see them: one table with names,
//! limits and storage, its description as JSON, and patches.
//!
//! [`settings_apply_json`] runs on `System` and sends its flash writes to `Worker`. The other functions here read
//! or write flash themselves: call them on `Worker`.
use crate::{dimming::hbm_mode_supported, state::*, store::*, types::*};
use crate::{input_state::settings_store_input_state, records::*};
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::{fmt, pin::Pin};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use pm_core::json::{Json, JsonWriter};
use pm_hal::{EspErr, EspResult, exec::on_worker, sync::Mutex};

/// Longest patch, and longest error text, with the terminating zero of C.
const PATCH_SIZE: usize = 2048;
const ERROR_SIZE: usize = 128;
const NOT_SAVED: &str = "Failed to persist settings; reload to check applied values";

/// Its error text is shown to the user.
pub type PinsApplied<'a> = Pin<Box<dyn Future<Output = Result<(), (EspErr, String)>> + 'a>>;
/// Parts of the firmware that decide what is allowed or that react to a change.
/// Tests replace them.
pub struct SettingsPlatform {
    pub supports_hbm: fn() -> bool,
    pub supports_led: fn() -> bool,
    /// GPIOs for a stick axis and for the button, as bits.
    pub axis_pins: fn() -> u64,
    pub button_pins: fn() -> u64,
    pub pin_warnings: fn(&InputPinSettings) -> String,
    pub validate_pins: fn(&InputPinSettings) -> Result<(), (EspErr, String)>,
    /// Runs on `System`: it waits for the input tasks and for its own flash write on `Worker`.
    pub apply_pins: fn(&InputPinSettings) -> PinsApplied<'_>,
    /// These two write flash, so they run on `Worker`.
    pub apply_imu_calibration: fn(&ImuCalibrationSettings),
    pub replace_pairing: fn(&[PairedDevice], i8) -> EspResult,
    pub reset_sleep_timer: fn(),
}
static CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The preferences before the oldest change that nobody has handled yet.
static CHANGED_FROM: Mutex<Option<DeviceSettings>> = Mutex::new(None);

/// Waits until a patch changed device preferences. Returns the values before it, so
/// that the UI can refresh what differs (`ui_refresh_device_settings`).
pub async fn settings_device_changed() -> DeviceSettings {
    loop {
        CHANGED.wait().await;
        if let Some(previous) = CHANGED_FROM.lock().take() {
            return previous;
        }
    }
}
fn publish_device_change(previous: &DeviceSettings) {
    CHANGED_FROM.lock().get_or_insert(*previous);
    CHANGED.signal(());
}

struct Records {
    calibration: CalibrationSettings,
    imu: ImuCalibrationSettings,
}
/// Which numbers are allowed.
#[derive(Clone, Copy)]
enum Choice {
    Options(fn() -> SettingOptions),
    /// Not every mode works on every board.
    Dimming,
    Hbm,
    Led,
    Range(i64, i64),
    Color,
}
use Choice::*;
enum Kind {
    Text {
        max_bytes: usize,
        secret: bool,
        read: fn() -> String,
        length_key: &'static str,
    },
    Preference {
        choice: Choice,
        read: fn(&DeviceSettings) -> u32,
        apply: fn(u32),
    },
    /// Part of a calibration. A user does not edit these one by one.
    Record {
        choice: Choice,
        imu: bool,
        read: fn(&Records) -> i64,
        write: fn(&mut Records, i64),
    },
    /// `choices`: the usable GPIOs. The active level has none.
    Pin {
        choices: Option<fn(&SettingsPlatform) -> u64>,
        pin: fn(&mut InputPinSettings) -> PinValue<'_>,
    },
    PairedBoards,
    DefaultBoard,
}
struct Field {
    key: &'static str,
    label: &'static str,
    group: &'static str,
    description: &'static str,
    kind: Kind,
}
enum PinValue<'a> {
    Gpio(&'a mut i8),
    Level(&'a mut u8),
}
impl PinValue<'_> {
    fn get(&self) -> i32 {
        match self {
            PinValue::Gpio(pin) => **pin as i32,
            PinValue::Level(level) => **level as i32,
        }
    }
    fn set(self, value: i32) {
        match self {
            PinValue::Gpio(pin) => *pin = value as i8,
            PinValue::Level(level) => *level = value as u8,
        }
    }
}

const LED_LABELS: [&str; LedMode::COUNT] = ["Off", "Solid", "Alerts"];
fn battery_options() -> SettingOptions {
    const LABELS: [&str; BatteryDisplay::COUNT] = ["Percentage", "Voltage"];
    &LABELS
}
fn secondary_options() -> SettingOptions {
    const LABELS: [&str; SecondaryStat::COUNT] = ["Duty cycle", "Temperatures", "Distance"];
    &LABELS
}
fn pocket_options() -> SettingOptions {
    const LABELS: [&str; PocketMode::COUNT] = ["Disabled", "Enabled"];
    &LABELS
}
fn off_on_options() -> SettingOptions {
    &["Off", "On"]
}
const TRANSPORT_LABELS: SettingOptions = &["ESP-NOW", "BLE"];
const VEHICLE_LABELS: SettingOptions = &["Unspecified", "Onewheel", "E-skate", "Scooter", "EUC"];

impl Choice {
    /// The value and label of each allowed option. `None` for ranges.
    fn options(self, platform: &SettingsPlatform) -> Option<Vec<(i32, &'static str)>> {
        let labels: SettingOptions = match self {
            Options(options) => options(),
            Dimming if pm_board::IMU_ENABLED => settings_dimming_options(),
            Dimming => &settings_dimming_options()[..1],
            Hbm => settings_hbm_options(),
            Led if (platform.supports_led)() => &LED_LABELS,
            Led => &LED_LABELS[..1],
            Range(..) | Color => return None,
        };
        let options = labels.iter().enumerate().map(|(value, label)| (value as i32, *label));
        Some(match self {
            Hbm => options.filter(|(value, _)| hbm_supported(*value, platform)).collect(),
            _ => options.collect(),
        })
    }
    fn range(self) -> (i64, i64) {
        match self {
            Range(min, max) => (min, max),
            _ => (0, 0xFF_FFFF),
        }
    }
    fn allows(self, value: i64, platform: &SettingsPlatform) -> bool {
        match self.options(platform) {
            Some(options) => options.iter().any(|(known, _)| *known as i64 == value),
            None => (self.range().0..=self.range().1).contains(&value),
        }
    }
    /// Unsupported optional hardware has no effect, but its stored mode is kept.
    fn may_be_stored(self, value: i64) -> bool {
        let count = match self {
            Options(options) => options().len(),
            Dimming => settings_dimming_options().len(),
            Hbm => settings_hbm_options().len(),
            Led => LED_LABELS.len(),
            Range(..) | Color => return (self.range().0..=self.range().1).contains(&value),
        };
        (0..count as i64).contains(&value)
    }
}
fn hbm_supported(value: i32, platform: &SettingsPlatform) -> bool {
    HbmMode::from_raw(value)
        .is_some_and(|mode| hbm_mode_supported(mode, pm_board::IMU_ENABLED, (platform.supports_hbm)()))
}

const DISPLAY: &str = "Display";
const POWER: &str = "Power";
const UNITS: &str = "Units";
const PINS: &str = "Input pins";
const PAIRING: &str = "Pairing";

fn preference(
    key: &'static str,
    label: &'static str,
    group: &'static str,
    description: &'static str,
    choice: Choice,
    read: fn(&DeviceSettings) -> u32,
    apply: fn(u32),
) -> Field {
    Field { key, label, group, description, kind: Kind::Preference { choice, read, apply } }
}
/// Passes a stored number to the setter of an enum. Only allowed numbers get here.
macro_rules! apply {
    ($type:ident, $setter:ident) => {
        |value| {
            $type::from_raw(value as i32).map($setter);
        }
    };
}
macro_rules! record {
    (stick, $key:literal, $label:literal, $choice:expr, $read:expr, $write:expr) => {
        record!($key, $label, "Joystick calibration", "Set by joystick calibration", false, $choice, $read, $write)
    };
    (imu, $key:literal, $label:literal, $choice:expr, $read:expr, $write:expr) => {
        record!($key, $label, "IMU calibration", "Set by IMU calibration", true, $choice, $read, $write)
    };
    ($key:expr, $label:expr, $group:expr, $text:expr, $imu:expr, $choice:expr, $read:expr, $write:expr) => {
        Field {
            key: $key,
            label: $label,
            group: $group,
            description: $text,
            kind: Kind::Record { choice: $choice, imu: $imu, read: $read, write: $write },
        }
    };
}
/// A stick value of 16 bits.
macro_rules! stick {
    ($key:literal, $label:literal, $member:ident) => {
        record!(stick, $key, $label, Range(0, u16::MAX as i64), |r| r.calibration.$member as i64, |r, value| r
            .calibration
            .$member =
            value as u16)
    };
}
macro_rules! imu_offset {
    ($key:literal, $label:literal, $member:ident) => {
        record!(imu, $key, $label, Range(-1_000_000, 1_000_000), |r| scaled(r.imu.$member, 1000.0), |r, value| r
            .imu
            .$member =
            value as f32 / 1000.0)
    };
}
macro_rules! switch {
    ($part:ident, $key:literal, $label:literal, $record:ident.$member:ident) => {
        record!($part, $key, $label, Options(off_on_options), |r| r.$record.$member as i64, |r, value| r
            .$record
            .$member =
            value != 0)
    };
}
/// Fractions travel as integers in units of 1/scale.
fn scaled(value: f32, scale: f32) -> i64 {
    libm::roundf(value * scale) as i64
}

/// Where the roles of `button2` and `button3` are stored.
pub(crate) const ROLE_KEYS: [[&str; 4]; 2] = [
    ["btn2_press", "btn2_double", "btn2_dblhold", "btn2_long"],
    ["btn3_press", "btn3_double", "btn3_dblhold", "btn3_long"],
];
/// Reads and sets one role.
type RoleAccess = (fn(&DeviceSettings) -> u32, fn(u32));
const fn role<const BUTTON: usize, const PRESS: usize>() -> RoleAccess {
    (
        |device| device.button_roles[BUTTON][PRESS] as u32,
        |value| {
            if let Some(role) = ButtonRole::from_raw(value as i32) {
                let mut roles = settings_get_device().button_roles;
                roles[BUTTON][PRESS] = role;
                settings_set_button_roles(roles);
            }
        },
    )
}
/// The roles of the buttons that this board has.
fn role_fields() -> impl Iterator<Item = Field> {
    const ACCESS: [[RoleAccess; 4]; 2] = [
        [role::<0, 0>(), role::<0, 1>(), role::<0, 2>(), role::<0, 3>()],
        [role::<1, 0>(), role::<1, 1>(), role::<1, 2>(), role::<1, 3>()],
    ];
    const TEXTS: [(&str, &str); 4] = [
        ("Press", "Action of a press. It waits for the end of the press if another kind of press has an action"),
        ("Double press", "Action when pressing the button twice"),
        ("Double press and hold", "Action when holding the second press"),
        ("Long press", "Action when holding the button for a second"),
    ];
    pm_board::EXTRA_BUTTONS.into_iter().enumerate().filter_map(|(index, button)| Some((index, button?))).flat_map(
        |(index, button)| {
            (0..4).map(move |press| {
                let ((label, text), (read, apply)) = (TEXTS[press], ACCESS[index][press]);
                let options = Options(settings_button_role_options);
                preference(ROLE_KEYS[index][press], label, button.name, text, options, read, apply)
            })
        },
    )
}

/// All settings, in the order of the reply and in which a patch is applied.
fn fields() -> Vec<Field> {
    let mut fields = Vec::with_capacity(48);
    fields.extend([
        Field {
            key: "wifi_ssid",
            label: "Network name",
            group: "Wi-Fi",
            description: "Leave blank to keep the remote offline",
            kind: Kind::Text {
                max_bytes: WIFI_SSID_MAX_BYTES,
                secret: false,
                read: get_wifi_ssid,
                length_key: "wifi_ssid_l",
            },
        },
        Field {
            key: "wifi_password",
            label: "Password",
            group: "Wi-Fi",
            description: "Used for over-the-air firmware updates",
            kind: Kind::Text {
                max_bytes: WIFI_PASSWORD_MAX_BYTES,
                secret: true,
                read: get_wifi_password,
                length_key: "wifi_key_l",
            },
        },
        Field {
            key: "js_x_gpio",
            label: "Joystick X",
            group: PINS,
            description: "Changing this pin clears X-axis calibration",
            kind: Kind::Pin { choices: Some(|p| (p.axis_pins)()), pin: |pins| PinValue::Gpio(&mut pins.js_x_gpio) },
        },
        Field {
            key: "js_y_gpio",
            label: "Joystick Y",
            group: PINS,
            description: "Changing this pin clears Y-axis calibration",
            kind: Kind::Pin { choices: Some(|p| (p.axis_pins)()), pin: |pins| PinValue::Gpio(&mut pins.js_y_gpio) },
        },
        Field {
            key: "btn1_gpio",
            label: "Primary button",
            group: PINS,
            description: "With no button, waking from deep sleep requires a reset",
            kind: Kind::Pin { choices: Some(|p| (p.button_pins)()), pin: |pins| PinValue::Gpio(&mut pins.btn1_gpio) },
        },
        Field {
            key: "btn1_level",
            label: "Button active level",
            group: PINS,
            description: "Electrical level when the button is pressed",
            kind: Kind::Pin { choices: None, pin: |pins| PinValue::Level(&mut pins.btn1_active_level) },
        },
        preference(
            "bl_level",
            "Brightness",
            DISPLAY,
            "Screen brightness from 10 to 255",
            Range(10, 255),
            |device| device.bl_level as u32,
            |value| {
                settings_set_bl_level(value as u8);
            },
        ),
        preference(
            "screen_rotation",
            "Screen rotation",
            DISPLAY,
            "Orientation of the display",
            Options(settings_rotation_options),
            |device| device.screen_rotation as u32,
            apply!(ScreenRotation, settings_set_screen_rotation),
        ),
        preference(
            "theme_color",
            "Theme colour",
            DISPLAY,
            "Accent colour used by the display and LEDs",
            Color,
            |device| device.theme_color,
            |value| {
                settings_set_theme_color(value);
            },
        ),
        preference(
            "battery_display",
            "Board battery display",
            DISPLAY,
            "Show the board battery as a percentage or voltage",
            Options(battery_options),
            |device| device.battery_display as u32,
            apply!(BatteryDisplay, settings_set_battery_display),
        ),
        preference(
            "sec_stat_disp",
            "Secondary statistic",
            DISPLAY,
            "Additional information shown on the stats screen",
            Options(secondary_options),
            |device| device.secondary_stat_display as u32,
            apply!(SecondaryStat, settings_set_secondary_stat_display),
        ),
        preference(
            "dimming_mode",
            "Dimming",
            DISPLAY,
            "On the Stats page, while the remote is lowered",
            Dimming,
            |device| device.dimming_mode as u32,
            apply!(DimmingMode, settings_set_dimming_mode),
        ),
        preference(
            "hbm_mode",
            "HBM mode",
            DISPLAY,
            "On the Stats page while the remote is raised, or always",
            Hbm,
            |device| device.hbm_mode as u32,
            apply!(HbmMode, settings_set_hbm_mode),
        ),
        preference(
            "auto_off_time",
            "Auto-off timeout",
            POWER,
            "Shut down after this period of inactivity",
            Options(settings_auto_off_options),
            |device| device.auto_off_time as u32,
            apply!(AutoOff, settings_set_auto_off_time),
        ),
        preference(
            "pocket_mode",
            "Pocket mode",
            POWER,
            "Enable pocket mode",
            Options(pocket_options),
            |device| device.pocket_mode as u32,
            apply!(PocketMode, settings_set_pocket_mode),
        ),
        preference(
            "temp_units",
            "Temperature units",
            UNITS,
            "Temperature display units",
            Options(settings_temp_units_options),
            |device| device.temp_units as u32,
            apply!(TempUnits, settings_set_temp_units),
        ),
        preference(
            "distance_units",
            "Distance units",
            UNITS,
            "Distance display units",
            Options(settings_distance_units_options),
            |device| device.distance_units as u32,
            apply!(DistanceUnits, settings_set_distance_units),
        ),
        preference(
            "startup_sound",
            "Startup sound",
            "Sound",
            "Sound played the next time the remote starts",
            Options(settings_startup_sound_options),
            |device| device.startup_sound as u32,
            apply!(StartupSound, settings_set_startup_sound),
        ),
        preference(
            "stats_dp",
            "Double-press action",
            "Buttons",
            "Action when double-pressing the button on the stats screen",
            Options(settings_double_press_options),
            |device| device.double_press_action as u32,
            apply!(DoublePressAction, settings_set_double_press_action),
        ),
        preference(
            "btn1_dblhold",
            "Double press and hold",
            "Buttons",
            "Action when holding the second press of the button",
            Options(settings_double_hold_options),
            |device| device.double_hold_action as u32,
            apply!(ButtonRole, settings_set_double_hold_action),
        ),
    ]);
    fields.extend(role_fields());
    fields.extend([
        preference(
            "led_mode",
            "LED behaviour",
            "LEDs",
            "LED behaviour between temporary alerts and animations",
            Led,
            |device| device.led_mode as u32,
            apply!(LedMode, settings_set_led_mode),
        ),
        preference(
            "haptics",
            "UI haptics",
            "UI haptics",
            "Vibrate for touches, the button, the stick and games. Riding alerts always vibrate",
            Options(off_on_options),
            |device| device.haptics as u32,
            apply!(Haptics, settings_set_haptics),
        ),
        preference(
            "conn_alerts",
            "Connection alerts",
            "Connection alerts",
            "Sound and vibration when the board connects, stops answering or disconnects",
            Options(off_on_options),
            |device| device.connection_alerts as u32,
            apply!(ConnectionAlerts, settings_set_connection_alerts),
        ),
        stick!("stick_x_min", "X minimum", x_min),
        stick!("stick_x_max", "X maximum", x_max),
        stick!("stick_x_center", "X centre", x_center),
        stick!("stick_y_min", "Y minimum", y_min),
        stick!("stick_y_max", "Y maximum", y_max),
        stick!("stick_y_center", "Y centre", y_center),
        stick!("stick_deadband", "Deadband", deadband),
        record!(
            stick,
            "stick_expo",
            "Expo (hundredths)",
            Range(0, 10_000),
            |r| scaled(r.calibration.expo, 100.0),
            |r, value| r.calibration.expo = value as f32 / 100.0
        ),
        switch!(stick, "stick_invert_x", "Invert X", calibration.invert_x),
        switch!(stick, "stick_invert_y", "Invert Y", calibration.invert_y),
    ]);
    if pm_board::IMU_ENABLED {
        fields.extend([
            imu_offset!("imu_offset_x", "X offset (thousandths)", accel_x_offset),
            imu_offset!("imu_offset_y", "Y offset (thousandths)", accel_y_offset),
            imu_offset!("imu_offset_z", "Z offset (thousandths)", accel_z_offset),
            switch!(imu, "imu_invert_x", "Invert X", imu.invert_x),
            switch!(imu, "imu_invert_y", "Invert Y", imu.invert_y),
            switch!(imu, "imu_invert_z", "Invert Z", imu.invert_z),
            switch!(imu, "imu_swap_xy", "Swap X and Y", imu.swap_xy),
        ]);
    }
    fields.extend([
        Field {
            key: "paired_boards",
            label: "Paired boards",
            group: PAIRING,
            description: "Boards this remote can connect to",
            kind: Kind::PairedBoards,
        },
        Field {
            key: "default_board",
            label: "Default board",
            group: PAIRING,
            description: "Index of the board to connect to, or -1 for none",
            kind: Kind::DefaultBoard,
        },
    ]);
    fields
}
const DEFAULT_BOARD: Choice = Range(-1, MAX_PAIRED_DEVICES as i64 - 1);

/// Saves a string together with its length.
pub fn settings_save_string(key: &str, value: &str) -> EspResult {
    let field = fields().into_iter().find(|field| field.key == key);
    let Some(Kind::Text { max_bytes, length_key, .. }) = field.map(|field| field.kind) else {
        return Err(EspErr::INVALID_ARG);
    };
    if value.len() > max_bytes {
        return Err(EspErr::INVALID_ARG);
    }
    nvs_write_str(key, value)?;
    nvs_write_int(length_key, value.len() as u32)
}

/// Saves the preferences in use. Saves nothing if one of them is not valid.
pub fn settings_save_device_preferences() -> EspResult {
    let device = settings_get_device();
    let fields = fields();
    let preferences = || {
        fields.iter().filter_map(|field| match field.kind {
            Kind::Preference { choice, read, .. } => Some((field.key, choice, read(&device))),
            _ => None,
        })
    };
    if preferences().any(|(_, choice, value)| !choice.may_be_stored(value as i64)) {
        return Err(EspErr::INVALID_ARG);
    }
    for (key, _, value) in preferences() {
        nvs_write_int(key, value)?;
    }
    Ok(())
}

/// The paired boards, and the index of the default one or -1.
fn current_boards(pairing: &PairingSettings) -> (&[PairedDevice], i8) {
    let count = (pairing.device_count as usize).min(MAX_PAIRED_DEVICES);
    let default = if (0..count as i8).contains(&pairing.default_index) { pairing.default_index } else { -1 };
    (&pairing.devices[..count], default)
}

/// The reply of `settings`: fields, values and warnings, with the id of the request.
pub fn settings_describe_json(platform: &SettingsPlatform, id: Option<&str>) -> String {
    let mut text = String::with_capacity(12 * 1024);
    // Writing to a String cannot fail.
    let _ = describe(&mut JsonWriter::new(&mut text), platform, id);
    text
}
fn describe(json: &mut JsonWriter, platform: &SettingsPlatform, id: Option<&str>) -> fmt::Result {
    let snapshot = settings_snapshot();
    let mut fields = fields();
    // A choice of one is not worth a line in the web tool.
    fields.retain(|field| match field.kind {
        Kind::Preference { choice: Dimming, .. } => pm_board::IMU_ENABLED,
        Kind::Preference { choice: Hbm, .. } => (platform.supports_hbm)(),
        Kind::Preference { choice: Led, .. } => (platform.supports_led)(),
        _ => match field.key {
            "haptics" => pm_board::HAPTIC_ENABLED,
            "conn_alerts" => pm_board::BUZZER_ENABLED || pm_board::HAPTIC_ENABLED,
            _ => true,
        },
    });
    json.open('{')?;
    json.member_string("kind", "settings")?;
    json.member_number("version", SETTINGS_VERSION as f64)?;
    json.member_open("fields", '[')?;
    for field in &fields {
        describe_field(json, field, platform)?;
    }
    json.close(']')?;
    json.member_open("values", '{')?;
    let records = Records { calibration: snapshot.calibration, imu: snapshot.imu };
    let mut pins = snapshot.pins;
    let (boards, default_board) = current_boards(&snapshot.pairing);
    for Field { key, kind, .. } in &fields {
        match kind {
            Kind::Text { read, .. } => json.member_string(key, &read())?,
            Kind::Preference { read, .. } => json.member_number(key, read(&snapshot.device) as f64)?,
            Kind::Record { read, .. } => json.member_number(key, read(&records) as f64)?,
            Kind::Pin { pin, .. } => json.member_number(key, pin(&mut pins).get() as f64)?,
            Kind::DefaultBoard => json.member_number(key, default_board as f64)?,
            Kind::PairedBoards => {
                json.member_open(key, '[')?;
                for board in boards {
                    describe_board(json, board)?;
                }
                json.close(']')?;
            }
        }
    }
    json.close('}')?;
    json.member_string("warning", &(platform.pin_warnings)(&snapshot.pins))?;
    if let Some(id) = id {
        json.member_string("id", id)?;
    }
    json.close('}')
}
fn write_options<'a>(json: &mut JsonWriter, options: impl Iterator<Item = (i32, &'a str)>) -> fmt::Result {
    json.member_open("options", '[')?;
    for (value, label) in options {
        json.open('{')?;
        json.member_number("value", value as f64)?;
        json.member_string("label", label)?;
        json.close('}')?;
    }
    json.close(']')
}
fn write_range(json: &mut JsonWriter, (min, max): (i64, i64), color: bool) -> fmt::Result {
    json.member_number("min", min as f64)?;
    json.member_number("max", max as f64)?;
    json.member_bool("color", color)
}
fn describe_field(json: &mut JsonWriter, field: &Field, platform: &SettingsPlatform) -> fmt::Result {
    let number = match field.kind {
        Kind::Preference { choice, .. } | Kind::Record { choice, .. } => Some(choice),
        Kind::DefaultBoard => Some(DEFAULT_BOARD),
        _ => None,
    };
    let type_name = match (&field.kind, number) {
        (Kind::Text { .. }, _) => "string",
        (Kind::PairedBoards, _) => "list",
        (_, Some(Range(..) | Color)) => "range",
        _ => "integer",
    };
    let read_only = matches!(field.kind, Kind::Record { .. } | Kind::PairedBoards | Kind::DefaultBoard);
    json.open('{')?;
    json.member_string("key", field.key)?;
    json.member_string("label", field.label)?;
    json.member_string("group", field.group)?;
    json.member_string("description", field.description)?;
    json.member_string("type", type_name)?;
    json.member_bool("readOnly", read_only)?;
    match field.kind {
        Kind::Text { max_bytes, secret, .. } => {
            json.member_number("maxBytes", max_bytes as f64)?;
            json.member_bool("secret", secret)?;
        }
        Kind::PairedBoards => {
            json.member_open("items", '[')?;
            for field in &BOARD_FIELDS {
                describe_board_field(json, field)?;
            }
            json.close(']')?;
            json.member_number("maxItems", MAX_PAIRED_DEVICES as f64)?;
        }
        Kind::Pin { choices: None, .. } => {
            write_options(json, [(0, "Active low"), (1, "Active high")].into_iter())?;
        }
        Kind::Pin { choices: Some(choices), .. } => {
            let mask = choices(platform);
            let pins: Vec<_> =
                (0..64).filter(|pin| mask >> pin & 1 != 0).map(|pin| (pin, format!("GPIO {pin}"))).collect();
            let none = (INPUT_PIN_DISABLED as i32, "Not used");
            write_options(json, [none].into_iter().chain(pins.iter().map(|(pin, label)| (*pin, label.as_str()))))?;
        }
        _ => {
            let choice = number.unwrap_or(DEFAULT_BOARD);
            match choice.options(platform) {
                Some(options) => write_options(json, options.into_iter())?,
                None => write_range(json, choice.range(), matches!(choice, Color))?,
            }
        }
    }
    json.close('}')
}

struct BoardField {
    key: &'static str,
    label: &'static str,
    secret: bool,
    kind: BoardKind,
}
enum BoardKind {
    Mac,
    Options(SettingOptions),
    /// The largest number.
    Range(u32),
}
const BOARD_FIELDS: [BoardField; 5] = [
    BoardField { key: "mac", label: "MAC address", secret: false, kind: BoardKind::Mac },
    BoardField { key: "transport", label: "Connection", secret: false, kind: BoardKind::Options(TRANSPORT_LABELS) },
    BoardField { key: "channel", label: "Channel", secret: false, kind: BoardKind::Range(127) },
    BoardField { key: "secret", label: "Pairing code", secret: true, kind: BoardKind::Range(u32::MAX) },
    BoardField { key: "vehicle", label: "Vehicle", secret: false, kind: BoardKind::Options(VEHICLE_LABELS) },
];
const MAC_CHARS: usize = 17;

fn describe_board_field(json: &mut JsonWriter, field: &BoardField) -> fmt::Result {
    let type_name = match field.kind {
        BoardKind::Mac => "string",
        BoardKind::Options(_) => "integer",
        BoardKind::Range(_) => "range",
    };
    json.open('{')?;
    json.member_string("key", field.key)?;
    json.member_string("label", field.label)?;
    json.member_string("type", type_name)?;
    json.member_bool("secret", field.secret)?;
    match field.kind {
        BoardKind::Mac => json.member_number("maxBytes", MAC_CHARS as f64)?,
        BoardKind::Options(labels) => {
            write_options(json, labels.iter().enumerate().map(|(value, label)| (value as i32, *label)))?
        }
        BoardKind::Range(max) => write_range(json, (0, max as i64), false)?,
    }
    json.close('}')
}
fn describe_board(json: &mut JsonWriter, board: &PairedDevice) -> fmt::Result {
    let [a, b, c, d, e, f] = board.mac;
    let vehicle = if (board.vehicle_type as usize) < VEHICLE_LABELS.len() { board.vehicle_type } else { 0 };
    json.open('{')?;
    json.member_string("mac", &format!("{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}"))?;
    json.member_number("transport", (board.channel >> 7) as f64)?;
    json.member_number("channel", (board.channel & 0x7F) as f64)?;
    json.member_number("secret", board.secret_code as f64)?;
    json.member_number("vehicle", vehicle as f64)?;
    json.close('}')
}

/// The number, if it has no fraction.
fn integer(value: &Json) -> Option<i64> {
    // Beyond 2^53 a number is outside of every range.
    let value = value.as_number().filter(|value| value.abs() < 9e15)?;
    (value == value as i64 as f64).then_some(value as i64)
}
fn parse_mac(text: &str) -> Option<Mac> {
    let text = text.as_bytes();
    if text.len() != MAC_CHARS || text.iter().skip(2).step_by(3).any(|c| *c != b':') {
        return None;
    }
    let digit = |at: usize| (text[at] as char).to_digit(16).map(|digit| digit as u8);
    let mut mac = Mac::default();
    for (index, byte) in mac.iter_mut().enumerate() {
        *byte = digit(3 * index)? << 4 | digit(3 * index + 1)?;
    }
    Some(mac)
}
fn parse_board(item: &Json) -> Option<PairedDevice> {
    // A duplicate or unknown key leaves a known one missing.
    if !matches!(item, Json::Object(members) if members.len() == BOARD_FIELDS.len()) {
        return None;
    }
    let mac = parse_mac(item.get("mac")?.as_str()?)?;
    let mut numbers = [0; BOARD_FIELDS.len()];
    for (number, field) in numbers.iter_mut().zip(&BOARD_FIELDS) {
        let maximum = match field.kind {
            BoardKind::Mac => continue,
            BoardKind::Options(labels) => labels.len() as i64 - 1,
            BoardKind::Range(maximum) => maximum as i64,
        };
        *number = integer(item.get(field.key)?).filter(|value| (0..=maximum).contains(value))?;
    }
    let [_, transport, channel, secret, vehicle] = numbers;
    Some(PairedDevice {
        mac,
        channel: channel as u8 | (transport as u8) << 7,
        secret_code: secret as u32,
        vehicle_type: vehicle as u8,
    })
}
fn parse_boards(value: &Json) -> Result<Vec<PairedDevice>, &'static str> {
    let items = value.as_array().filter(|items| items.len() <= MAX_PAIRED_DEVICES).ok_or("Invalid paired boards")?;
    let mut boards: Vec<PairedDevice> = Vec::new();
    for item in items {
        let board = parse_board(item).ok_or("Invalid paired board")?;
        if boards.iter().any(|known| known.mac == board.mac) {
            return Err("Duplicate paired board");
        }
        boards.push(board);
    }
    Ok(boards)
}

/// Checks the text before the parser sees it.
fn check_text(json: &str) -> Result<(), &'static str> {
    if json.len() >= PATCH_SIZE {
        return Err("Settings payload too large");
    }
    let text = json.as_bytes();
    let (mut at, mut depth, mut in_string) = (0, 0, false);
    while let Some(c) = text.get(at) {
        match c {
            // No setting may contain a NUL, so an escaped one is an error.
            b'\\' if text[at + 1..].starts_with(b"u0000") => return Err("NUL is not allowed in settings"),
            b'\\' => at += 1,
            b'"' => in_string = !in_string,
            // Lists of flat objects are the deepest a patch gets.
            b'{' | b'[' if !in_string => {
                depth += 1;
                if *c != if depth == 2 { b'[' } else { b'{' } || depth > 3 {
                    return Err("Unsupported settings nesting");
                }
            }
            b'}' | b']' if !in_string && depth > 0 => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    Ok(())
}

/// A patch that passed every check that needs no other module.
struct Patch {
    pins: InputPinSettings,
    pins_changed: bool,
    records: Vec<(Field, i64)>,
    boards: Option<(Vec<PairedDevice>, i8)>,
    /// Wi-Fi texts and preferences, in the order of the table.
    others: Vec<(Field, Json)>,
}
fn check_patch(json: &str, platform: &SettingsPlatform, snapshot: &SettingsSnapshot) -> Result<Patch, &'static str> {
    check_text(json)?;
    let Some(Json::Object(members)) = Json::parse(json) else {
        return Err("Expected a JSON object");
    };
    let mut patch =
        Patch { pins: snapshot.pins, pins_changed: false, records: Vec::new(), boards: None, others: Vec::new() };
    let mut fields: Vec<_> = fields().into_iter().map(|field| (field, None)).collect();
    let (boards, mut default_board) = current_boards(&snapshot.pairing);
    let mut boards = boards.to_vec();
    let (mut pairing_seen, mut default_seen) = (false, false);
    for (key, value) in members {
        let (field, seen) = fields.iter_mut().find(|(field, _)| field.key == key).ok_or("Unknown setting")?;
        if seen.is_some() {
            return Err("Duplicate setting");
        }
        const NOT_ALLOWED: &str = "Invalid setting choice";
        let number = || integer(&value).ok_or(NOT_ALLOWED);
        let allowed = |ok: bool| if ok { Ok(()) } else { Err(NOT_ALLOWED) };
        match &field.kind {
            Kind::Text { max_bytes, .. } => {
                if value.as_str().is_none_or(|text| text.len() > *max_bytes) {
                    return Err("Invalid string or UTF-8 byte length");
                }
            }
            Kind::PairedBoards => {
                boards = parse_boards(&value)?;
                pairing_seen = true;
            }
            Kind::DefaultBoard => {
                allowed(DEFAULT_BOARD.allows(number()?, platform))?;
                default_board = number()? as i8;
                pairing_seen = true;
                default_seen = true;
            }
            Kind::Preference { choice, .. } | Kind::Record { choice, .. } => {
                allowed(choice.allows(number()?, platform))?;
            }
            Kind::Pin { choices, pin } => {
                let value = number()?;
                allowed(match choices {
                    None => (0..=1).contains(&value),
                    Some(choices) => {
                        value == INPUT_PIN_DISABLED as i64
                            || (0..64).contains(&value) && choices(platform) >> value & 1 != 0
                    }
                })?;
                let pin = pin(&mut patch.pins);
                patch.pins_changed |= pin.get() as i64 != value;
                pin.set(value as i32);
            }
        }
        *seen = Some(value);
    }
    if pairing_seen {
        if !default_seen && default_board >= boards.len() as i8 {
            default_board = if boards.is_empty() { -1 } else { 0 };
        }
        if default_board >= boards.len() as i8 {
            return Err("Default board is not in the paired list");
        }
        patch.boards = Some((boards, default_board));
    }
    for (field, value) in fields {
        match (&field.kind, value) {
            (Kind::Record { .. }, Some(value)) => patch.records.push((field, integer(&value).unwrap_or(0))),
            (Kind::Text { .. } | Kind::Preference { .. }, Some(value)) => patch.others.push((field, value)),
            _ => {}
        }
    }
    Ok(patch)
}

/// Checks the whole patch, then saves and applies what it changes. The error text is
/// shown to the user. After a failed write the earlier parts stay changed.
///
/// Runs on `System`. It must not run on `Worker`: it waits for jobs there, which would never start.
pub async fn settings_apply_json(json: &str, platform: &SettingsPlatform) -> Result<(), String> {
    let snapshot = settings_snapshot();
    let patch = check_patch(json, platform, &snapshot)?;
    let pin_error = |(_, text): (EspErr, String)| cut(text);
    if patch.pins_changed {
        (platform.validate_pins)(&patch.pins).map_err(pin_error)?;
        (platform.apply_pins)(&patch.pins)
            .await
            .map_err(pin_error)
            .map_err(|text| if text.is_empty() { "Failed to apply input pins".to_string() } else { text })?;
    }
    apply_records(&patch.records, platform).await?;
    if let Some((boards, default_board)) = patch.boards
        && current_boards(&settings_get_pairing()) != (&boards, default_board)
    {
        let replace = platform.replace_pairing;
        on_worker(move || replace(&boards, default_board)).await.map_err(|_| NOT_SAVED)?;
    }

    let mut changed = false;
    let mut result = Ok(());
    for (field, value) in &patch.others {
        let key = field.key;
        result = match field.kind {
            Kind::Preference { read, apply, .. } => {
                let value = integer(value).unwrap_or(0) as u32;
                if value == read(&snapshot.device) {
                    continue;
                }
                let saved = on_worker(move || nvs_write_int(key, value)).await;
                if saved.is_ok() {
                    apply(value);
                    if key == "auto_off_time" {
                        (platform.reset_sleep_timer)();
                    }
                    changed = true;
                }
                saved
            }
            _ => {
                let text = value.as_str().unwrap_or("").to_string();
                on_worker(move || settings_save_string(key, &text)).await
            }
        };
        if result.is_err() {
            break;
        }
    }
    // Also when a later write failed.
    if changed {
        publish_device_change(&snapshot.device);
    }
    result.map_err(|_| NOT_SAVED.into())
}
/// After the pins, so that a restored calibration replaces the one a remap has reset.
async fn apply_records(values: &[(Field, i64)], platform: &SettingsPlatform) -> Result<(), &'static str> {
    let snapshot = settings_snapshot();
    let mut records = Records { calibration: snapshot.calibration, imu: snapshot.imu };
    let (mut calibration_changed, mut imu_changed) = (false, false);
    for (field, value) in values {
        if let Kind::Record { read, write, imu, .. } = field.kind
            && read(&records) != *value
        {
            write(&mut records, *value);
            if imu { imu_changed = true } else { calibration_changed = true }
        }
    }
    let Records { calibration, imu } = records;
    if calibration_changed {
        let pins = snapshot.pins;
        on_worker(move || settings_store_input_state(&pins, &calibration)).await.map_err(|_| NOT_SAVED)?;
        settings_set_calibration(&calibration);
    }
    if imu_changed {
        let apply = platform.apply_imu_calibration;
        on_worker(move || apply(&imu)).await;
    }
    Ok(())
}
fn cut(mut text: String) -> String {
    let end = (0..ERROR_SIZE.min(text.len() + 1)).rfind(|end| text.is_char_boundary(*end)).unwrap_or(0);
    text.truncate(end);
    text
}
