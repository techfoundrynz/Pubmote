//! QMI8658 IMU driver. The register sequences are those of SensorLib 0.5.2 (`SensorQMI8658`), which
//! the C++ firmware used, with its additions for sleep.
use crate::registers::Registers;
use core::ffi::CStr;
use embedded_hal_async::i2c::I2c;
use pm_core::imu::types::{ImuData, ImuEvent};
use pm_hal::{
    loge, logi, logw,
    time::{self, delay_ticks},
};

const TAG: &CStr = c"PUBREMOTE-IMU_DRIVER_QMI8658";
const SENSORLIB_TAG: &CStr = c"SensorLib";

const WHO_AM_I_VALUE: u8 = 0x05;
const RESET_VALUE: u8 = 0xB0;

const REG_WHO_AM_I: u8 = 0x00;
const REG_CTRL1: u8 = 0x02;
const REG_CTRL2: u8 = 0x03;
const REG_CTRL3: u8 = 0x04;
const REG_CTRL5: u8 = 0x06;
const REG_CTRL7: u8 = 0x08;
const REG_CTRL8: u8 = 0x09;
const REG_CTRL9: u8 = 0x0A;
const REG_CAL1_L: u8 = 0x0B;
const REG_CAL1_H: u8 = 0x0C;
const REG_CAL2_L: u8 = 0x0D;
const REG_CAL2_H: u8 = 0x0E;
const REG_CAL3_L: u8 = 0x0F;
const REG_CAL3_H: u8 = 0x10;
const REG_CAL4_H: u8 = 0x12;
const REG_STATUS_INT: u8 = 0x2D;
const REG_STATUS1: u8 = 0x2F;
const REG_AX_L: u8 = 0x35;
const REG_GX_L: u8 = 0x3B;
const REG_DQW_L: u8 = 0x49;
const REG_RST_RESULT: u8 = 0x4D;
const REG_DVX_L: u8 = 0x51;
const REG_TAP_STATUS: u8 = 0x59;
const REG_RESET: u8 = 0x60;

// Bits of CTRL1, CTRL5, CTRL7 and CTRL8.
const BIT_SENSOR_DISABLE: u8 = 0;
const BIT_INT1_ENABLE: u8 = 3;
const BIT_ADDR_AUTO_INCREMENT: u8 = 6;
const BIT_ACCEL_LPF: u8 = 0;
const BIT_GYRO_LPF: u8 = 4;
const BIT_ACCEL: u8 = 0;
const BIT_GYRO: u8 = 1;
const BIT_SYNC_MODE: u8 = 7;
const BIT_TAP: u8 = 0;
const BIT_ACTIVITY_INT1: u8 = 6;

const STATUS_COMMAND_DONE: u8 = 0x80;
const STATUS_RESET_DONE: u8 = 0x80;
const STATUS_TAP_EVENT: u8 = 0x02;
const STATUS_WOM_EVENT: u8 = 0x04;

const CMD_ACK: u8 = 0x00;
const CMD_CONFIGURE_TAP: u8 = 0x0C;
const CMD_COPY_USID: u8 = 0x10;
const CMD_SET_RPU: u8 = 0x11;
const COMMAND_TIMEOUT_MS: u32 = 1000;

/// 4 g range, 224.2 Hz.
const CTRL2_4G_224HZ: u8 = 0x15;
/// 512 dps range, 224.2 Hz.
const CTRL3_512DPS_224HZ: u8 = 0x55;
const ACCEL_SCALE_4G: f32 = 4.0 / 32768.0;
const GYRO_SCALE_512DPS: f32 = 512.0 / 32768.0;

// Tap detection: windows in samples, thresholds in 0.001 g^2, filter factors in 1/128.
const TAP_PRIORITY_X_Y_Z: u8 = 0;
const TAP_PEAK_WINDOW: u8 = 15;
const TAP_WINDOW: u16 = 40;
const DOUBLE_TAP_WINDOW: u16 = 200;
const TAP_ALPHA: u8 = 8;
const TAP_GAMMA: u8 = 32;
const TAP_PEAK_THRESHOLD: u16 = 600;
/// 0.25 g^2. The C++ float calculation gives 249, not 250.
const TAP_QUIET_THRESHOLD: u16 = 249;

fn millis() -> u32 {
    time::now_ms() as u32
}

/// The sensor did not start. The reason is in the log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InitFailed;

pub struct Qmi8658<I> {
    device: Registers<I>,
    /// The address to try first; the other one follows.
    address: u8,
    // Kept when the sensor is started again, because the library object lived for ever.
    accel_enabled: bool,
    gyro_enabled: bool,
    initialized: bool,
    last_warn_time: u32,
}
impl<I: I2c> Qmi8658<I> {
    pub const fn new(i2c: I, address: u8) -> Self {
        Qmi8658 {
            device: Registers::new(i2c, address),
            address,
            accel_enabled: false,
            gyro_enabled: false,
            initialized: false,
            last_warn_time: 0,
        }
    }
    /// Polls until the command flag has the wanted state. A failed read, or 0xFF, does not count.
    async fn wait_command_flag(&mut self, done: bool, timeout_ms: u32) -> bool {
        let start = millis();
        while millis().wrapping_sub(start) < timeout_ms {
            let status = self.device.read(REG_STATUS_INT).await.unwrap_or(0xFF);
            if status != 0xFF && (status & STATUS_COMMAND_DONE != 0) == done {
                return true;
            }
            delay_ticks(1).await;
        }
        false
    }
    /// Runs a CTRL9 command and acknowledges it. A command that does not finish in time is
    /// acknowledged anyway.
    async fn write_command(&mut self, cmd: u8, timeout_ms: u32) -> bool {
        if !self.device.write(REG_CTRL9, cmd).await {
            return false;
        }
        self.wait_command_flag(true, timeout_ms).await;
        self.device.write(REG_CTRL9, CMD_ACK).await && self.wait_command_flag(false, timeout_ms).await
    }
    async fn reset(&mut self) -> bool {
        // The sensor ignores a reset while it is suspended, and the library then sees the
        // result of the previous reset. Without this the IMU stays off after deep sleep.
        if !self.device.clear_bit(REG_CTRL1, BIT_SENSOR_DISABLE).await {
            return false;
        }
        self.device.write(REG_RESET, RESET_VALUE).await;
        delay_ticks(2).await; // The chip NACKs while it is resetting. https://github.com/lewisxhe/SensorLib/issues/46
        let start = millis();
        while millis().wrapping_sub(start) < 500 {
            let value = self.device.read(REG_RST_RESULT).await.unwrap_or(0xFF);
            if value != 0xFF && value & STATUS_RESET_DONE != 0 {
                self.device.set_bit(REG_CTRL1, BIT_ADDR_AUTO_INCREMENT).await;
                return true;
            }
            delay_ticks(10).await;
        }
        loge!(SENSORLIB_TAG, "QMI8658 reset timeout");
        false
    }
    async fn chip_id(&mut self) -> u8 {
        self.device.read(REG_WHO_AM_I).await.unwrap_or(0xFF)
    }
    async fn begin(&mut self, addr: u8) -> bool {
        self.device.addr = addr;
        if !self.reset().await {
            return false;
        }
        let id = self.chip_id().await;
        if id != WHO_AM_I_VALUE {
            loge!(SENSORLIB_TAG, "QMI8658 ID mismatch: expected 0x{:02X}, got 0x{:02X}", WHO_AM_I_VALUE, id);
            return false;
        }
        self.device.write(REG_CTRL8, 0x80).await;
        if !self.write_command(CMD_COPY_USID, 100).await {
            loge!(SENSORLIB_TAG, "Failed to copy USID");
            return false;
        }
        // The firmware version and unique ID. Nobody uses them, but the reads stay as they were.
        self.device.read_buf(REG_DQW_L, &mut [0; 3]).await;
        if !self.device.read_buf(REG_DVX_L, &mut [0; 6]).await {
            loge!(SENSORLIB_TAG, "Failed to read USID");
            return false;
        }
        true
    }
    async fn enable(&mut self, bit: u8, on: bool) -> bool {
        self.device.update(REG_CTRL7, 1 << bit, (on as u8) << bit).await
    }
    async fn enable_accel(&mut self, on: bool) -> bool {
        let ok = self.enable(BIT_ACCEL, on).await;
        if ok {
            self.accel_enabled = on;
        }
        ok
    }
    async fn enable_gyro(&mut self, on: bool) -> bool {
        let ok = self.enable(BIT_GYRO, on).await;
        if ok {
            self.gyro_enabled = on;
        }
        ok
    }
    /// 4 g at 224 Hz with the narrowest low-pass filter (2.66 % of the data rate).
    async fn config_accel(&mut self) -> bool {
        let was_enabled = self.accel_enabled;
        if was_enabled {
            self.enable_accel(false).await;
        }
        if !self.device.write(REG_CTRL2, CTRL2_4G_224HZ).await {
            return false;
        }
        self.device.update(REG_CTRL5, 0x06, 0).await;
        self.device.set_bit(REG_CTRL5, BIT_ACCEL_LPF).await;
        if was_enabled {
            self.enable_accel(true).await;
        }
        true
    }
    /// 512 dps at 224 Hz with the narrowest low-pass filter.
    async fn config_gyro(&mut self) -> bool {
        let was_enabled = self.gyro_enabled;
        if was_enabled {
            self.enable_gyro(false).await;
        }
        if !self.device.write(REG_CTRL3, CTRL3_512DPS_224HZ).await {
            return false;
        }
        self.device.update(REG_CTRL5, 0x60, 0).await;
        self.device.set_bit(REG_CTRL5, BIT_GYRO_LPF).await;
        if was_enabled {
            self.enable_gyro(true).await;
        }
        true
    }
    /// The library reports no errors from here.
    async fn config_tap(&mut self) {
        self.device.clear_bit(REG_CTRL7, BIT_SYNC_MODE).await;
        let gyro = self.gyro_enabled;
        let accel = self.accel_enabled;
        if gyro {
            self.enable_gyro(false).await;
        }
        if accel {
            self.enable_accel(false).await;
        }

        let [tap_l, tap_h] = TAP_WINDOW.to_le_bytes();
        let [double_l, double_h] = DOUBLE_TAP_WINDOW.to_le_bytes();
        for (reg, value) in [
            (REG_CAL1_L, TAP_PEAK_WINDOW),
            (REG_CAL1_H, TAP_PRIORITY_X_Y_Z),
            (REG_CAL2_L, tap_l),
            (REG_CAL2_H, tap_h),
            (REG_CAL3_L, double_l),
            (REG_CAL3_H, double_h),
            (REG_CAL4_H, 0x01), // first page
        ] {
            self.device.write(reg, value).await;
        }
        self.write_command(CMD_CONFIGURE_TAP, COMMAND_TIMEOUT_MS).await;

        let [peak_l, peak_h] = TAP_PEAK_THRESHOLD.to_le_bytes();
        let [quiet_l, quiet_h] = TAP_QUIET_THRESHOLD.to_le_bytes();
        for (reg, value) in [
            (REG_CAL1_L, TAP_ALPHA),
            (REG_CAL1_H, TAP_GAMMA),
            (REG_CAL2_L, peak_l),
            (REG_CAL2_H, peak_h),
            (REG_CAL3_L, quiet_l),
            (REG_CAL3_H, quiet_h),
            (REG_CAL4_H, 0x02), // second page
        ] {
            self.device.write(reg, value).await;
        }
        self.write_command(CMD_CONFIGURE_TAP, COMMAND_TIMEOUT_MS).await;

        if gyro {
            self.enable_gyro(true).await;
        }
        if accel {
            self.enable_accel(true).await;
        }
    }
    async fn enable_tap(&mut self) -> bool {
        if !self.accel_enabled {
            return false;
        }
        self.device.set_bit(REG_CTRL1, BIT_INT1_ENABLE).await;
        self.device.set_bit(REG_CTRL8, BIT_ACTIVITY_INT1).await;
        self.device.set_bit(REG_CTRL8, BIT_TAP).await
    }
    /// The sensor stays powered in deep sleep. If the I2C pull-ups are on a switched
    /// rail, its internal 200k SDA/SCL pull-ups back-feed that rail. Must be called
    /// before suspending; undone by the reset in `begin`.
    async fn disable_i2c_pullups(&mut self) -> bool {
        self.device.write(REG_CAL1_L, 0x08).await && self.write_command(CMD_SET_RPU, 50).await
    }
    async fn suspend(&mut self) -> bool {
        self.enable_accel(false).await;
        self.enable_gyro(false).await;
        self.device.set_bit(REG_CTRL1, BIT_SENSOR_DISABLE).await
    }
    async fn start(&mut self) -> Result<(), InitFailed> {
        if !self.begin(self.address).await {
            let fallback = if self.address == 0x6A { 0x6B } else { 0x6A };
            logw!(
                TAG,
                "Failed to initialize QMI8658 at 0x{:02X}, trying fallback at 0x{:02X}...",
                self.address,
                fallback
            );
            if !self.begin(fallback).await {
                loge!(TAG, "Failed to initialize QMI8658 sensor at both addresses (0x6A/0x6B)");
                return Err(InitFailed);
            }
        }
        logi!(TAG, "QMI8658 I2C communication established. Device ID: 0x{:02X}", self.chip_id().await);

        if !self.config_accel().await {
            loge!(TAG, "Failed to configure accelerometer");
            return Err(InitFailed);
        }
        if !self.enable_accel(true).await {
            loge!(TAG, "Failed to enable accelerometer");
            return Err(InitFailed);
        }
        logi!(TAG, "Accelerometer configured and enabled");

        if !self.config_gyro().await {
            loge!(TAG, "Failed to configure gyroscope");
            return Err(InitFailed);
        }
        if !self.enable_gyro(true).await {
            loge!(TAG, "Failed to enable gyroscope");
            return Err(InitFailed);
        }
        logi!(TAG, "Gyroscope configured and enabled");

        // Skip Wake-On-Motion configuration to avoid co-processor timeouts and reset issues
        logw!(TAG, "Skipping QMI8658 Wake-On-Motion configuration to prevent reset timeout bugs");

        self.config_tap().await;
        if self.enable_tap().await {
            logi!(TAG, "Tap detection configured and enabled on INT1");
        } else {
            loge!(TAG, "Failed to enable tap detection");
        }
        Ok(())
    }
    pub async fn init(&mut self) -> Result<(), InitFailed> {
        logi!(TAG, "Initializing QMI8658 IMU driver");
        let result = self.start().await;
        self.initialized = result.is_ok();
        if result.is_err() {
            loge!(TAG, "QMI8658 initialization failed");
        } else {
            logi!(TAG, "QMI8658 IMU driver initialized successfully");
        }
        result
    }
    pub async fn deinit(&mut self) {
        if !self.is_active() {
            logi!(TAG, "QMI8658 IMU driver not initialized, skipping deinit");
            return;
        }
        logi!(TAG, "Deinitializing QMI8658 IMU driver");
        if !self.disable_i2c_pullups().await {
            loge!(TAG, "Failed to disable QMI8658 I2C pull-ups");
        }
        if !self.suspend().await {
            loge!(TAG, "Failed to power down QMI8658");
        }
        self.initialized = false;
        logi!(TAG, "QMI8658 IMU driver deinitialized");
    }
    pub fn is_active(&self) -> bool {
        self.initialized
    }
    /// Three little-endian values, scaled. `None` when the sensor is off or did not answer.
    async fn read_axes(&mut self, enabled: bool, reg: u8, scale: f32) -> Option<[f32; 3]> {
        let mut raw = [0; 6];
        if !enabled || !self.device.read_buf(reg, &mut raw).await {
            return None;
        }
        Some([0, 2, 4].map(|i| i16::from_le_bytes([raw[i], raw[i + 1]]) as f32 * scale))
    }
    /// Acceleration in g, rotation in deg/s and the last event.
    pub async fn get_data(&mut self) -> ImuData {
        let mut data = ImuData::default();
        if !self.is_active() {
            let now = millis();
            if now.wrapping_sub(self.last_warn_time) > 5000 {
                self.last_warn_time = now;
                logw!(TAG, "IMU not initialized");
            }
            return data;
        }

        let status = self.device.read(REG_STATUS1).await.unwrap_or(0xFF);
        if status & STATUS_TAP_EVENT != 0 {
            data.event = match self.device.read(REG_TAP_STATUS).await.unwrap_or(0xFF) & 0x03 {
                1 => ImuEvent::Tap,
                2 => ImuEvent::DoubleTap,
                _ => ImuEvent::None,
            };
        } else if status & STATUS_WOM_EVENT != 0 {
            data.event = ImuEvent::WomMotion;
        }
        if let Some([x, y, z]) = self.read_axes(self.accel_enabled, REG_AX_L, ACCEL_SCALE_4G).await {
            (data.accel_x, data.accel_y, data.accel_z, data.accel_valid) = (x, y, z, true);
        }
        if let Some([x, y, z]) = self.read_axes(self.gyro_enabled, REG_GX_L, GYRO_SCALE_512DPS).await {
            (data.gyro_x, data.gyro_y, data.gyro_z, data.gyro_valid) = (x, y, z, true);
        }
        data
    }
}
