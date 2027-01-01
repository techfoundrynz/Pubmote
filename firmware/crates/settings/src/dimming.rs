use crate::types::{DimmingMode, HbmMode};

/// Temporary Stats-screen brightness; never changes the saved preference.
pub fn pose_brightness_level(
    mode: DimmingMode,
    normal: u8,
    raised: bool,
    pocket: bool,
    dialog: bool,
    imu_supported: bool,
) -> u8 {
    if !imu_supported || raised || pocket || dialog {
        return normal;
    }
    match mode {
        DimmingMode::Off => normal,
        DimmingMode::Dim => normal / 2,
        DimmingMode::ScreenOff => 0,
    }
}
pub fn pose_brightness_hbm(
    mode: HbmMode,
    raised: bool,
    pocket: bool,
    dialog: bool,
    imu_supported: bool,
    hbm_supported: bool,
) -> bool {
    match mode {
        HbmMode::Off => false,
        HbmMode::Raised => raised && !pocket && !dialog && imu_supported && hbm_supported,
        HbmMode::Always => hbm_supported,
    }
}
pub fn dimming_mode_supported(mode: DimmingMode, imu_supported: bool) -> bool {
    mode == DimmingMode::Off || imu_supported
}
pub fn hbm_mode_supported(mode: HbmMode, imu_supported: bool, hbm_supported: bool) -> bool {
    match mode {
        HbmMode::Off => true,
        HbmMode::Raised => imu_supported && hbm_supported,
        HbmMode::Always => hbm_supported,
    }
}
