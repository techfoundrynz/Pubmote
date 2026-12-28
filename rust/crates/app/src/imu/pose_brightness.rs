use crate::modules::settings_types::DimmingMode;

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
        DimmingMode::Off | DimmingMode::Hbm | DimmingMode::HbmAlways => normal,
        DimmingMode::Dim => normal / 2,
        DimmingMode::ScreenOff => 0,
    }
}
pub fn pose_brightness_hbm(
    mode: DimmingMode,
    raised: bool,
    pocket: bool,
    dialog: bool,
    imu_supported: bool,
    hbm_supported: bool,
) -> bool {
    match mode {
        DimmingMode::HbmAlways => hbm_supported,
        DimmingMode::Hbm => raised && !pocket && !dialog && imu_supported && hbm_supported,
        _ => false,
    }
}
pub fn pose_brightness_mode_supported(mode: DimmingMode, imu_supported: bool, hbm_supported: bool) -> bool {
    match mode {
        DimmingMode::Off => true,
        DimmingMode::Dim | DimmingMode::ScreenOff => imu_supported,
        DimmingMode::Hbm => imu_supported && hbm_supported,
        DimmingMode::HbmAlways => hbm_supported,
    }
}
