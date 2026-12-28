//! QMI8658 IMU driver. The register sequences are those of SensorLib 0.5.2 (`SensorQMI8658`), which
//! the C++ firmware used, with its additions for sleep.
use super::imu_datatypes::{ImuData, ImuEvent};
use crate::remote::register_bus::{Device, RegisterBus, SharedI2c};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::SeqCst},
};

use pm_hal::{EspErr, EspResult, loge, logi, logw, task::delay_ms, time};

const TAG: &CStr = c"PUBREMOTE-IMU_DRIVER_QMI8658";
const SENSORLIB_TAG: &CStr = c"SensorLib";
const QMI8658_ADDR: u8 = pm_board::QMI8658_ADDR as u8;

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

/// The driver on a bus. The IMU task and the calibration screen both read samples, each with its own
/// transfers, so there is no lock around a sample, as in C++.
pub struct Qmi8658<B> {
    bus: B,
    /// The address that last answered.
    addr: AtomicU8,
    // Kept when the sensor is started again, because the library object lived for ever.
    accel_enabled: AtomicBool,
    gyro_enabled: AtomicBool,
    initialized: AtomicBool,
    last_warn_time: AtomicU32,
}
impl<B: RegisterBus> Qmi8658<B> {
    pub const fn new(bus: B) -> Self {
        Qmi8658 {
            bus,
            addr: AtomicU8::new(QMI8658_ADDR),
            accel_enabled: AtomicBool::new(false),
            gyro_enabled: AtomicBool::new(false),
            initialized: AtomicBool::new(false),
            last_warn_time: AtomicU32::new(0),
        }
    }
    fn device(&self) -> Device<'_, B> {
        Device { bus: &self.bus, addr: self.addr.load(SeqCst) }
    }
    /// Polls until the command flag has the wanted state. A failed read, or 0xFF, does not count.
    fn wait_command_flag(&self, done: bool, timeout_ms: u32) -> bool {
        let start = millis();
        while millis().wrapping_sub(start) < timeout_ms {
            let status = self.device().read(REG_STATUS_INT).unwrap_or(0xFF);
            if status != 0xFF && (status & STATUS_COMMAND_DONE != 0) == done {
                return true;
            }
            delay_ms(1);
        }
        false
    }
    /// Runs a CTRL9 command and acknowledges it. A command that does not finish in time is
    /// acknowledged anyway.
    fn write_command(&self, cmd: u8, timeout_ms: u32) -> bool {
        if !self.device().write(REG_CTRL9, cmd) {
            return false;
        }
        self.wait_command_flag(true, timeout_ms);
        self.device().write(REG_CTRL9, CMD_ACK) && self.wait_command_flag(false, timeout_ms)
    }
    fn reset(&self) -> bool {
        let device = self.device();
        // The sensor ignores a reset while it is suspended, and the library then sees the
        // result of the previous reset. Without this the IMU stays off after deep sleep.
        if !device.clear_bit(REG_CTRL1, BIT_SENSOR_DISABLE) {
            return false;
        }
        device.write(REG_RESET, RESET_VALUE);
        delay_ms(2); // The chip NACKs while it is resetting. https://github.com/lewisxhe/SensorLib/issues/46
        let start = millis();
        while millis().wrapping_sub(start) < 500 {
            let value = device.read(REG_RST_RESULT).unwrap_or(0xFF);
            if value != 0xFF && value & STATUS_RESET_DONE != 0 {
                device.set_bit(REG_CTRL1, BIT_ADDR_AUTO_INCREMENT);
                return true;
            }
            delay_ms(10);
        }
        loge!(SENSORLIB_TAG, "QMI8658 reset timeout");
        false
    }
    fn chip_id(&self) -> u8 {
        self.device().read(REG_WHO_AM_I).unwrap_or(0xFF)
    }
    fn begin(&self, addr: u8) -> bool {
        self.addr.store(addr, SeqCst);
        if !self.reset() {
            return false;
        }
        let id = self.chip_id();
        if id != WHO_AM_I_VALUE {
            loge!(SENSORLIB_TAG, "QMI8658 ID mismatch: expected 0x{:02X}, got 0x{:02X}", WHO_AM_I_VALUE, id);
            return false;
        }
        let device = self.device();
        device.write(REG_CTRL8, 0x80);
        if !self.write_command(CMD_COPY_USID, 100) {
            loge!(SENSORLIB_TAG, "Failed to copy USID");
            return false;
        }
        // The firmware version and unique ID. Nobody uses them, but the reads stay as they were.
        device.read_buf(REG_DQW_L, &mut [0; 3]);
        if !device.read_buf(REG_DVX_L, &mut [0; 6]) {
            loge!(SENSORLIB_TAG, "Failed to read USID");
            return false;
        }
        true
    }
    fn enable(&self, bit: u8, flag: &AtomicBool, on: bool) -> bool {
        let device = self.device();
        let ok = if on { device.set_bit(REG_CTRL7, bit) } else { device.clear_bit(REG_CTRL7, bit) };
        if ok {
            flag.store(on, SeqCst);
        }
        ok
    }
    fn enable_accel(&self, on: bool) -> bool {
        self.enable(BIT_ACCEL, &self.accel_enabled, on)
    }
    fn enable_gyro(&self, on: bool) -> bool {
        self.enable(BIT_GYRO, &self.gyro_enabled, on)
    }
    /// 4 g at 224 Hz with the narrowest low-pass filter (2.66 % of the data rate).
    fn config_accel(&self) -> bool {
        let device = self.device();
        let was_enabled = self.accel_enabled.load(SeqCst);
        if was_enabled {
            self.enable_accel(false);
        }
        if !device.write(REG_CTRL2, CTRL2_4G_224HZ) {
            return false;
        }
        device.update(REG_CTRL5, 0x06, 0);
        device.set_bit(REG_CTRL5, BIT_ACCEL_LPF);
        if was_enabled {
            self.enable_accel(true);
        }
        true
    }
    /// 512 dps at 224 Hz with the narrowest low-pass filter.
    fn config_gyro(&self) -> bool {
        let device = self.device();
        let was_enabled = self.gyro_enabled.load(SeqCst);
        if was_enabled {
            self.enable_gyro(false);
        }
        if !device.write(REG_CTRL3, CTRL3_512DPS_224HZ) {
            return false;
        }
        device.update(REG_CTRL5, 0x60, 0);
        device.set_bit(REG_CTRL5, BIT_GYRO_LPF);
        if was_enabled {
            self.enable_gyro(true);
        }
        true
    }
    /// The library reports no errors from here.
    fn config_tap(&self) {
        let device = self.device();
        device.clear_bit(REG_CTRL7, BIT_SYNC_MODE);
        let gyro = self.gyro_enabled.load(SeqCst);
        let accel = self.accel_enabled.load(SeqCst);
        if gyro {
            self.enable_gyro(false);
        }
        if accel {
            self.enable_accel(false);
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
            device.write(reg, value);
        }
        self.write_command(CMD_CONFIGURE_TAP, COMMAND_TIMEOUT_MS);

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
            device.write(reg, value);
        }
        self.write_command(CMD_CONFIGURE_TAP, COMMAND_TIMEOUT_MS);

        if gyro {
            self.enable_gyro(true);
        }
        if accel {
            self.enable_accel(true);
        }
    }
    fn enable_tap(&self) -> bool {
        if !self.accel_enabled.load(SeqCst) {
            return false;
        }
        let device = self.device();
        device.set_bit(REG_CTRL1, BIT_INT1_ENABLE);
        device.set_bit(REG_CTRL8, BIT_ACTIVITY_INT1);
        device.set_bit(REG_CTRL8, BIT_TAP)
    }
    /// The sensor stays powered in deep sleep. If the I2C pull-ups are on a switched
    /// rail, its internal 200k SDA/SCL pull-ups back-feed that rail. Must be called
    /// before suspending; undone by the reset in `begin`.
    fn disable_i2c_pullups(&self) -> bool {
        self.device().write(REG_CAL1_L, 0x08) && self.write_command(CMD_SET_RPU, 50)
    }
    fn suspend(&self) -> bool {
        self.enable_accel(false);
        self.enable_gyro(false);
        self.device().set_bit(REG_CTRL1, BIT_SENSOR_DISABLE)
    }
    fn start(&self) -> EspResult {
        if !self.begin(QMI8658_ADDR) {
            let fallback = if QMI8658_ADDR == 0x6A { 0x6B } else { 0x6A };
            logw!(
                TAG,
                "Failed to initialize QMI8658 at 0x{:02X}, trying fallback at 0x{:02X}...",
                QMI8658_ADDR,
                fallback
            );
            if !self.begin(fallback) {
                loge!(TAG, "Failed to initialize QMI8658 sensor at both addresses (0x6A/0x6B)");
                return Err(EspErr::FAIL);
            }
        }
        logi!(TAG, "QMI8658 I2C communication established. Device ID: 0x{:02X}", self.chip_id());

        if !self.config_accel() {
            loge!(TAG, "Failed to configure accelerometer");
            return Err(EspErr::FAIL);
        }
        if !self.enable_accel(true) {
            loge!(TAG, "Failed to enable accelerometer");
            return Err(EspErr::FAIL);
        }
        logi!(TAG, "Accelerometer configured and enabled");

        if !self.config_gyro() {
            loge!(TAG, "Failed to configure gyroscope");
            return Err(EspErr::FAIL);
        }
        if !self.enable_gyro(true) {
            loge!(TAG, "Failed to enable gyroscope");
            return Err(EspErr::FAIL);
        }
        logi!(TAG, "Gyroscope configured and enabled");

        // Skip Wake-On-Motion configuration to avoid co-processor timeouts and reset issues
        logw!(TAG, "Skipping QMI8658 Wake-On-Motion configuration to prevent reset timeout bugs");

        self.config_tap();
        if self.enable_tap() {
            logi!(TAG, "Tap detection configured and enabled on INT1");
        } else {
            loge!(TAG, "Failed to enable tap detection");
        }
        Ok(())
    }
    pub fn init(&self) -> EspResult {
        logi!(TAG, "Initializing QMI8658 IMU driver");
        let result = self.start();
        self.initialized.store(result.is_ok(), SeqCst);
        if result.is_err() {
            loge!(TAG, "QMI8658 initialization failed");
        } else {
            logi!(TAG, "QMI8658 IMU driver initialized successfully");
        }
        result
    }
    pub fn deinit(&self) {
        if !self.is_active() {
            logi!(TAG, "QMI8658 IMU driver not initialized, skipping deinit");
            return;
        }
        logi!(TAG, "Deinitializing QMI8658 IMU driver");
        if !self.disable_i2c_pullups() {
            loge!(TAG, "Failed to disable QMI8658 I2C pull-ups");
        }
        if !self.suspend() {
            loge!(TAG, "Failed to power down QMI8658");
        }
        self.initialized.store(false, SeqCst);
        logi!(TAG, "QMI8658 IMU driver deinitialized");
    }
    pub fn is_active(&self) -> bool {
        self.initialized.load(SeqCst)
    }
    /// Three little-endian values, scaled. `None` when the sensor is off or did not answer.
    fn read_axes(&self, enabled: &AtomicBool, reg: u8, scale: f32) -> Option<[f32; 3]> {
        let mut raw = [0; 6];
        if !enabled.load(SeqCst) || !self.device().read_buf(reg, &mut raw) {
            return None;
        }
        Some([0, 2, 4].map(|i| i16::from_le_bytes([raw[i], raw[i + 1]]) as f32 * scale))
    }
    /// Acceleration in g, rotation in deg/s and the last event.
    pub fn get_data(&self) -> ImuData {
        let mut data = ImuData::default();
        if !self.is_active() {
            let now = millis();
            if now.wrapping_sub(self.last_warn_time.load(SeqCst)) > 5000 {
                self.last_warn_time.store(now, SeqCst);
                logw!(TAG, "IMU not initialized");
            }
            return data;
        }

        let status = self.device().read(REG_STATUS1).unwrap_or(0xFF);
        if status & STATUS_TAP_EVENT != 0 {
            data.event = match self.device().read(REG_TAP_STATUS).unwrap_or(0xFF) & 0x03 {
                1 => ImuEvent::Tap,
                2 => ImuEvent::DoubleTap,
                _ => ImuEvent::None,
            };
        } else if status & STATUS_WOM_EVENT != 0 {
            data.event = ImuEvent::WomMotion;
        }
        if let Some([x, y, z]) = self.read_axes(&self.accel_enabled, REG_AX_L, ACCEL_SCALE_4G) {
            (data.accel_x, data.accel_y, data.accel_z, data.accel_valid) = (x, y, z, true);
        }
        if let Some([x, y, z]) = self.read_axes(&self.gyro_enabled, REG_GX_L, GYRO_SCALE_512DPS) {
            (data.gyro_x, data.gyro_y, data.gyro_z, data.gyro_valid) = (x, y, z, true);
        }
        data
    }
}

static IMU: Qmi8658<SharedI2c> = Qmi8658::new(SharedI2c);

pub fn qmi8658_imu_driver_init() -> EspResult {
    IMU.init()
}
pub fn qmi8658_imu_driver_deinit() {
    IMU.deinit();
}
pub fn qmi8658_is_active() -> bool {
    IMU.is_active()
}
pub fn qmi8658_get_data() -> ImuData {
    IMU.get_data()
}
