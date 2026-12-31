//! Compile-time board configuration, generated from
//! `firmware/boards/<board>.toml`. `docs/adding-a-board.md` explains it.
//!
//! Pick the board with the `PUBMOTE_BOARD` environment variable. A pin that the
//! board does not have is `None`; feature checks are plain `const` booleans, so
//! every board's code is type-checked in every build.
#![no_std]
include!(concat!(env!("OUT_DIR"), "/board.rs"));

/// A button next to the primary one: `button2` or `button3` of the board file.
#[derive(Clone, Copy)]
pub struct ExtraButton {
    pub pin: i32,
    pub active_level: i32,
    pub name: &'static str,
    /// The defaults of a press, a double press and a long press, as numbers of `ButtonRole`.
    pub roles: [i32; 4],
}

/// Shows made-up telemetry, for work on the UI without a board.
pub const TEST_MODE: bool = false;
/// Time between two control packets, and between two readings of the stick.
pub const TX_RATE_MS: i32 = 20;
pub const INPUT_RATE_MS: i32 = 10;
pub const TARGET_FPS: i32 = 60;
/// Wake-only hold; the normal long press (power off) is separate.
pub const POWER_ON_HOLD_MS: u32 = 500;
/// Oldest receiver API the remote accepts.
pub const MIN_RCV_API_VERSION: u16 = 2;
pub const MIN_BATTERY_VOLTAGE: u16 = 3000;
pub const MAX_BATTERY_VOLTAGE: u16 = 4200;
pub const I2C_SCL_FREQ_HZ: u32 = 100_000;
pub const JOYSTICK_BUTTON_ENABLED: bool = PRIMARY_BUTTON.is_some();
pub const JOYSTICK_X_ENABLED: bool = JOYSTICK_X.is_some();
pub const JOYSTICK_Y_ENABLED: bool = JOYSTICK_Y.is_some();
pub const JOYSTICK_ENABLED: bool = JOYSTICK_X_ENABLED || JOYSTICK_Y_ENABLED;
pub const TOUCH_ENABLED: bool = TP_CST816S || TP_FT3168 || TP_CST9217;
pub const LED_ENABLED: bool = LED_DATA.is_some();
pub const BUZZER_ENABLED: bool = BUZZER_PWM.is_some();
pub const HAPTIC_ENABLED: bool = HAPTIC_DRV2605;
pub const IMU_ENABLED: bool = IMU_QMI8658;
