//! Settings records. Enum values are stored in NVS: append, never renumber.
pub const SETTINGS_VERSION: u32 = 1;
pub const WIFI_SSID_MAX_BYTES: usize = 32;
pub const WIFI_PASSWORD_MAX_BYTES: usize = 64;
pub const INPUT_PIN_DISABLED: i8 = -1;
pub const MAX_PAIRED_DEVICES: usize = 5;
pub const DEFAULT_PAIRING_SECRET_CODE: u32 = u32::MAX;
pub type Mac = [u8; 6];

/// Runtime input pins, defaulting to the board's build flags.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InputPinSettings {
    /// GPIO for the X axis; must be ADC capable.
    pub js_x_gpio: i8,
    /// GPIO for the Y axis; must be ADC capable.
    pub js_y_gpio: i8,
    /// GPIO for the primary button.
    pub btn1_gpio: i8,
    /// 0: active low (switch), 1: active high (PS5).
    pub btn1_active_level: u8,
}
pm_core::c_enum! { pub enum ScreenRotation { R0 = 0, R90 = 1, R180 = 2, R270 = 3, } }
pm_core::c_enum! {
    /// On Stats, while the remote is lowered. Up to 0.13, 3 and 4 were the high brightness.
    pub enum DimmingMode { Off = 0, Dim = 1, ScreenOff = 2, }
}
pm_core::c_enum! {
    /// The high brightness mode of the panel: on Stats while the remote is raised, or on all pages.
    pub enum HbmMode { Off = 0, Raised = 1, Always = 2, }
}
pm_core::c_enum! {
    /// In the order of the presses on the Display page.
    pub enum LedMode { Off = 0, Solid = 1, Alerts = 2, }
}
pm_core::c_enum! {
    pub enum AutoOff {
        Disabled = 0, Minutes2 = 1, Minutes5 = 2, Minutes10 = 3, Minutes20 = 4, Minutes30 = 5,
    }
}
pm_core::c_enum! { pub enum TempUnits { Celsius = 0, Fahrenheit = 1, } }
pm_core::c_enum! { pub enum DistanceUnits { Metric = 0, Imperial = 1, } }
pm_core::c_enum! { pub enum StartupSound { Disabled = 0, Beep = 1, Melody = 2, } }
pm_core::c_enum! {
    /// Riding alerts vibrate with both.
    pub enum Haptics { Off = 0, On = 1, }
}
pm_core::c_enum! { pub enum ConnectionAlerts { Off = 0, On = 1, } }
pm_core::c_enum! { pub enum BatteryDisplay { Percent = 0, Voltage = 1, } }
pm_core::c_enum! { pub enum SecondaryStat { Duty = 0, Temps = 1, Distance = 2, } }
pm_core::c_enum! { pub enum PocketMode { Disabled = 0, Enabled = 1, } }
pm_core::c_enum! { pub enum DoublePressAction { None = 0, OpenMenu = 1, ButtonZ = 2, } }
pm_core::c_enum! {
    /// What `button2` or `button3` does. The names in the board files are in `board_file.rs`.
    pub enum ButtonRole {
        None = 0,
        /// Opens the menu on Stats and goes back on the other pages.
        Menu = 1,
        /// Shows the next secondary statistic on Stats.
        NextStat = 2,
        /// The board gets this button for as long as it is held.
        ButtonZ = 3,
        /// As a press of the primary button, but the board does not get it.
        Select = 4,
        ButtonC = 5,
    }
}
/// For a press, a double press, a double press that is held, and a long press.
pub type ButtonRoles = [ButtonRole; 4];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DeviceSettings {
    pub bl_level: u8,
    pub screen_rotation: ScreenRotation,
    pub auto_off_time: AutoOff,
    pub temp_units: TempUnits,
    pub distance_units: DistanceUnits,
    pub startup_sound: StartupSound,
    pub haptics: Haptics,
    pub connection_alerts: ConnectionAlerts,
    pub theme_color: u32,
    pub battery_display: BatteryDisplay,
    pub secondary_stat_display: SecondaryStat,
    pub pocket_mode: PocketMode,
    pub double_press_action: DoublePressAction,
    /// When the second press of the primary button is held.
    pub double_hold_action: ButtonRole,
    /// In the order of `EXTRA_BUTTONS`.
    pub button_roles: [ButtonRoles; 2],
    pub dimming_mode: DimmingMode,
    pub hbm_mode: HbmMode,
    pub led_mode: LedMode,
}
/// Labels of a settings dropdown, indexed by the setting's enum value.
pub type SettingOptions = &'static [&'static str];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CalibrationSettings {
    pub x_min: u16,
    pub x_max: u16,
    pub y_min: u16,
    pub y_max: u16,
    pub x_center: u16,
    pub y_center: u16,
    pub deadband: u16,
    pub invert_y: bool,
    pub invert_x: bool,
    pub expo: f32,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct PairedDevice {
    pub mac: Mac,
    /// Bit 7 set: BLE.
    pub channel: u8,
    pub secret_code: u32,
    pub vehicle_type: u8,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PairingSettings {
    pub secret_code: u32,
    /// The selected device.
    pub remote_addr: Mac,
    pub channel: u8,
    pub devices: [PairedDevice; MAX_PAIRED_DEVICES],
    /// Number of valid entries in `devices`.
    pub device_count: u8,
    /// -1 if none is selected.
    pub default_index: i8,
}
impl PairingSettings {
    /// Index in the list.
    pub fn find_peer(&self, mac: &Mac) -> Option<usize> {
        self.devices[..self.device_count as usize].iter().position(|d| d.mac == *mac)
    }
    /// Makes a listed device the active one.
    pub fn select_peer(&mut self, index: usize) {
        let peer = &self.devices[index];
        self.default_index = index as i8;
        self.remote_addr = peer.mac;
        self.channel = peer.channel;
        self.secret_code = peer.secret_code;
    }
    /// The selected device, if there is a valid one.
    pub fn selected(&self) -> Option<usize> {
        usize::try_from(self.default_index).ok().filter(|i| *i < self.device_count as usize)
    }
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct ImuCalibrationSettings {
    pub accel_x_offset: f32,
    pub accel_y_offset: f32,
    pub accel_z_offset: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    pub invert_z: bool,
    pub swap_xy: bool,
}
