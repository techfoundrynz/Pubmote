//! DRV2605 haptic driver for an LRA motor. The register sequence follows SensorLib 0.5.2.
use crate::registers::Registers;
use core::ffi::CStr;
use embassy_time::{Duration, Instant, Timer};
use embedded_hal::digital::OutputPin;
use embedded_hal_async::i2c::I2c;
use pm_core::haptic::HapticFeedbackPattern;
use pm_hal::{loge, logi, logw, time::delay_ticks};

const TAG: &CStr = c"PUBMOTE-HAPTIC_DRIVER_DRV2605";

const DRV2605_ADDR: u8 = 0x5A;
const DRV2605_BEGIN_ATTEMPTS: u32 = 3;
const DRV2605_MAX_INIT_WAIT_MS: u32 = 300;
const DRV2605_INIT_POLL_INTERVAL_MS: u32 = 20;
const CALIBRATION: Duration = Duration::from_millis(100);

const REG_STATUS: u8 = 0x00;
const REG_MODE: u8 = 0x01;
const REG_RTPIN: u8 = 0x02;
const REG_LIBRARY: u8 = 0x03;
const REG_WAVESEQ1: u8 = 0x04;
const REG_WAVESEQ2: u8 = 0x05;
const REG_GO: u8 = 0x0C;
const REG_OVERDRIVE: u8 = 0x0D;
const REG_SUSTAINPOS: u8 = 0x0E;
const REG_SUSTAINNEG: u8 = 0x0F;
const REG_BREAK: u8 = 0x10;
const REG_AUDIOMAX: u8 = 0x13;
const REG_FEEDBACK: u8 = 0x1A;
const REG_CONTROL3: u8 = 0x1D;

const STATUS_CALIBRATION_FAILED: u8 = 0x08;
const MODE_INTERNAL_TRIGGER: u8 = 0x00;
const MODE_AUTO_CALIBRATE: u8 = 0x07;
const LIBRARY_LRA: u8 = 6;
const FEEDBACK_LRA: u8 = 0x80;

/// The chip did not start. The reason is in the log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InitFailed;

pub struct Drv2605<I, P> {
    device: Registers<I>,
    enable: Option<P>,
    /// A failed begin drops the connection. Then nothing is sent any more.
    connected: bool,
    initialized: bool,
}
impl<I: I2c, P: OutputPin> Drv2605<I, P> {
    /// `enable` is the pin that powers the chip, if the board has one.
    pub const fn new(i2c: I, enable: Option<P>) -> Self {
        Drv2605 { device: Registers::new(i2c, DRV2605_ADDR), enable, connected: false, initialized: false }
    }
    async fn write(&mut self, reg: u8, value: u8) {
        if self.connected {
            self.device.write(reg, value).await;
        }
    }
    async fn go(&mut self, on: bool) {
        self.write(REG_GO, on as u8).await;
    }
    async fn begin(&mut self) -> bool {
        self.connected = self.setup_chip().await.is_some();
        self.connected
    }
    async fn setup_chip(&mut self) -> Option<()> {
        // IDs of the DRV2605, DRV2604, DRV2605X, DRV2604L and DRV2605L.
        if !matches!(self.device.read(REG_STATUS).await? >> 5, 3..=7) {
            return None;
        }
        // Failed writes are ignored here, as in the library.
        for (reg, value) in [
            (REG_MODE, MODE_INTERNAL_TRIGGER),
            (REG_RTPIN, 0),
            (REG_WAVESEQ1, 1),
            (REG_WAVESEQ2, 0),
            (REG_OVERDRIVE, 0),
            (REG_SUSTAINPOS, 0),
            (REG_SUSTAINNEG, 0),
            (REG_BREAK, 0),
            (REG_AUDIOMAX, 0x64),
        ] {
            self.device.write(reg, value).await;
        }
        let feedback = self.device.read(REG_FEEDBACK).await?;
        self.device.write(REG_FEEDBACK, feedback & !FEEDBACK_LRA).await;
        let control3 = self.device.read(REG_CONTROL3).await?;
        self.device.write(REG_CONTROL3, control3 | 0x20).await;
        Some(())
    }
    async fn calibration_done(&mut self) {
        let status = self.device.read(REG_STATUS).await.unwrap_or(0);
        if status & STATUS_CALIBRATION_FAILED != 0 {
            loge!(TAG, "Calibration failed");
            return;
        }
        logi!(TAG, "Calibration complete");
        self.write(REG_MODE, MODE_INTERNAL_TRIGGER).await;
        self.initialized = true;
    }
    fn set_enable_pin(&mut self, on: bool) {
        if let Some(pin) = &mut self.enable {
            let _ = pin.set_state(on.into()); // Pins of the ESP32 cannot fail.
        }
    }
    async fn start(&mut self) -> Result<(), InitFailed> {
        if self.enable.is_some() {
            self.set_enable_pin(true);
            logi!(TAG, "Haptic enable pin configured and activated");
            delay_ticks(50).await; // Small delay to allow power stabilization
        }

        // Retry so one bad transfer can't disable haptics until reboot.
        let mut started = false;
        for attempt in 0..DRV2605_BEGIN_ATTEMPTS {
            if attempt > 0 {
                delay_ticks(10).await;
            }
            started = self.begin().await;
            if started {
                break;
            }
        }
        if !started {
            loge!(TAG, "DRV2605 did not respond");
            self.set_enable_pin(false);
            return Err(InitFailed);
        }
        self.write(REG_LIBRARY, LIBRARY_LRA).await;
        self.device.update(REG_FEEDBACK, FEEDBACK_LRA, FEEDBACK_LRA).await;
        self.write(REG_MODE, MODE_AUTO_CALIBRATE).await;
        Ok(())
    }
    /// Takes at least 100 ms, because the chip calibrates itself to the motor.
    pub async fn init(&mut self) -> Result<(), InitFailed> {
        logi!(TAG, "Initializing DRV2605 haptic driver");
        if let Err(err) = self.start().await {
            loge!(TAG, "DRV2605 initialization failed");
            self.initialized = false;
            return Err(err);
        }
        let mut calibrated_at = Some(Instant::now() + CALIBRATION);
        let mut waited_ms = 0;
        while !self.initialized {
            if waited_ms >= DRV2605_MAX_INIT_WAIT_MS {
                loge!(TAG, "DRV2605 calibration timeout");
                break;
            }
            logi!(TAG, "Waiting for DRV2605 calibration to complete...");
            waited_ms += DRV2605_INIT_POLL_INTERVAL_MS;
            let poll_at = Instant::now() + Duration::from_millis(DRV2605_INIT_POLL_INTERVAL_MS as u64);
            if let Some(at) = calibrated_at.take_if(|at| *at <= poll_at) {
                Timer::at(at).await;
                self.calibration_done().await;
            }
            Timer::at(poll_at).await;
        }
        logi!(TAG, "DRV2605 haptic driver initialized successfully. Took {} ms", waited_ms);
        Ok(())
    }
    pub async fn deinit(&mut self) {
        logi!(TAG, "Deinitializing DRV2605 haptic driver");
        self.go(false).await;
        delay_ticks(10).await; // Small delay to ensure stop command is processed
        self.initialized = false;
        self.set_enable_pin(false);
        logi!(TAG, "DRV2605 haptic driver deinitialized");
    }
    pub async fn play_vibration(&mut self, pattern: HapticFeedbackPattern) {
        if !self.is_active() {
            loge!(TAG, "DRV2605 not initialized");
            return;
        }
        logi!(TAG, "Playing vibration pattern: {}", pattern as i32);
        self.play_quietly(pattern).await;
        if pattern != HapticFeedbackPattern::None {
            logi!(TAG, "Vibration pattern {} played successfully", pattern as i32);
        }
    }
    /// Without a log line, for vibrations that come many times a second.
    pub async fn play_quietly(&mut self, pattern: HapticFeedbackPattern) {
        if !self.is_active() {
            return;
        }
        // Clear any existing waveforms
        self.go(false).await;

        // Effect number in the chip's LRA library.
        let effect = match pattern {
            HapticFeedbackPattern::None => {
                self.go(false).await;
                return;
            }
            HapticFeedbackPattern::SingleClick => 1,
            HapticFeedbackPattern::DoubleClick => 10,
            HapticFeedbackPattern::TripleClick => 12,
            HapticFeedbackPattern::SoftBump => 7,
            HapticFeedbackPattern::SoftBuzz => 13,
            HapticFeedbackPattern::StrongBuzz => 14,
            HapticFeedbackPattern::Alert750ms => 15,
            HapticFeedbackPattern::Alert1000ms => 16,
            HapticFeedbackPattern::SharpTick => 26, // The weakest of three. 25 and 24 are stronger.
        };
        self.write(REG_WAVESEQ1, effect).await;
        self.go(true).await;
    }
    pub async fn stop(&mut self) {
        if !self.is_active() {
            logw!(TAG, "DRV2605 not initialized");
            return;
        }
        self.go(false).await;
    }
    pub fn is_active(&self) -> bool {
        self.initialized
    }
}
