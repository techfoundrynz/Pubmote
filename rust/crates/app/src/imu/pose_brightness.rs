use crate::modules::settings_types::DimmingMode;
pub fn pose_brightness_level(
    _mode: DimmingMode, _normal: u8, _raised: bool, _pocket: bool, _dialog: bool, _imu_supported: bool,
) -> u8 { todo!() }
pub fn pose_brightness_hbm(
    _mode: DimmingMode, _raised: bool, _pocket: bool, _dialog: bool, _imu_supported: bool, _hbm_supported: bool,
) -> bool { todo!() }
pub fn pose_brightness_mode_supported(_mode: DimmingMode, _imu_supported: bool, _hbm_supported: bool) -> bool { todo!() }
