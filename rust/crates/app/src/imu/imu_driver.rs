use super::{imu_datatypes::ImuData, qmi8658};
use crate::modules::{settings_state::settings_get_imu, settings_types::ImuCalibrationSettings};
use core::{ffi::CStr, mem::swap};
use pm_board::IMU_QMI8658;
use pm_hal::{EspErr, EspResult, loge, logi};

const TAG: &CStr = c"PUBREMOTE-IMU";

pub fn imu_driver_init() -> EspResult {
    if IMU_QMI8658 {
        logi!(TAG, "Initializing QMI8658 IMU driver");
        return qmi8658::qmi8658_imu_driver_init();
    }
    loge!(TAG, "No IMU driver defined");
    Err(EspErr::NOT_SUPPORTED)
}
pub fn imu_driver_deinit() -> EspResult {
    if IMU_QMI8658 {
        qmi8658::qmi8658_imu_driver_deinit();
        return Ok(());
    }
    Err(EspErr::NOT_SUPPORTED)
}
/// A reading in the axes of the chip.
pub fn imu_driver_get_raw_data() -> ImuData {
    if IMU_QMI8658 { qmi8658::qmi8658_get_data() } else { ImuData::default() }
}
/// A reading in the axes of the remote, with the calibration applied.
pub fn imu_driver_get_data() -> ImuData {
    let data = imu_driver_get_raw_data();
    if data.accel_valid { calibrate(data, &settings_get_imu()) } else { data }
}
pub fn calibrate(mut data: ImuData, calibration: &ImuCalibrationSettings) -> ImuData {
    data.accel_x -= calibration.accel_x_offset;
    data.accel_y -= calibration.accel_y_offset;
    data.accel_z -= calibration.accel_z_offset;
    if calibration.swap_xy {
        swap(&mut data.accel_x, &mut data.accel_y);
        swap(&mut data.gyro_x, &mut data.gyro_y);
    }
    if calibration.invert_x {
        data.accel_x = -data.accel_x;
        data.gyro_x = -data.gyro_x;
    }
    if calibration.invert_y {
        data.accel_y = -data.accel_y;
        data.gyro_y = -data.gyro_y;
    }
    if calibration.invert_z {
        data.accel_z = -data.accel_z;
        data.gyro_z = -data.gyro_z;
    }
    data
}
pub fn imu_driver_is_initialized() -> bool {
    IMU_QMI8658 && qmi8658::qmi8658_is_active()
}
