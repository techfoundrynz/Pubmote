//! DRV2605 haptic driver for an LRA motor. The register sequence is that of SensorLib 0.5.2
//! (`HapticDriver_DRV2605`), which the C++ firmware used.
use super::haptic_patterns::HapticFeedbackPattern;
use crate::remote::register_bus::{Device, RegisterBus, SharedI2c};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_board::HAPTIC_EN;
use pm_hal::{EspErr, EspResult, Mode, gpio, loge, logi, logw, sync::Mutex, task::delay_ms, timer::Timer};

const TAG: &CStr = c"PUBREMOTE-HAPTIC_DRIVER_DRV2605";

const DRV2605_ADDR: u8 = 0x5A;
const DRV2605_BEGIN_ATTEMPTS: u32 = 3;
const DRV2605_MAX_INIT_WAIT_MS: u32 = 300;
const DRV2605_INIT_POLL_INTERVAL_MS: u32 = 20;
const CALIBRATION_US: u64 = 100 * 1000;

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

/// The driver on a bus. Calls come from several tasks and from the timer task. Each call is a few
/// independent transfers, so there is no lock around them, as in C++.
pub struct Drv2605<B: 'static> {
    bus: B,
    enable_pin: Option<i32>,
    /// A failed begin drops the connection. Then nothing is sent any more.
    connected: AtomicBool,
    initialized: AtomicBool,
    calibration_timer: Mutex<Option<Timer>>,
}
impl<B: RegisterBus> Drv2605<B> {
    pub const fn new(bus: B, enable_pin: Option<i32>) -> Self {
        Drv2605 {
            bus,
            enable_pin,
            connected: AtomicBool::new(false),
            initialized: AtomicBool::new(false),
            calibration_timer: Mutex::new(None),
        }
    }
    fn device(&self) -> Device<'_, B> {
        Device { bus: &self.bus, addr: DRV2605_ADDR }
    }
    fn write(&self, reg: u8, value: u8) -> bool {
        self.connected.load(SeqCst) && self.device().write(reg, value)
    }
    fn go(&self, on: bool) {
        self.write(REG_GO, on as u8);
    }
    /// `begin()` of SensorLib.
    fn begin(&self) -> bool {
        let ready = self.setup_chip().is_some();
        self.connected.store(ready, SeqCst);
        ready
    }
    fn setup_chip(&self) -> Option<()> {
        let device = self.device();
        // IDs of the DRV2605, DRV2604, DRV2605X, DRV2604L and DRV2605L.
        if !matches!(device.read(REG_STATUS)? >> 5, 3..=7) {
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
            device.write(reg, value);
        }
        let feedback = device.read(REG_FEEDBACK)?;
        device.write(REG_FEEDBACK, feedback & !FEEDBACK_LRA);
        let control3 = device.read(REG_CONTROL3)?;
        device.write(REG_CONTROL3, control3 | 0x20);
        Some(())
    }
    fn calibration_done(&self) {
        let status = self.device().read(REG_STATUS).unwrap_or(0);
        if status & STATUS_CALIBRATION_FAILED != 0 {
            loge!(TAG, "Calibration failed");
            return;
        }
        logi!(TAG, "Calibration complete");
        self.write(REG_MODE, MODE_INTERNAL_TRIGGER);
        self.initialized.store(true, SeqCst);
    }
    fn schedule_calibration_cb(&'static self) {
        let mut slot = self.calibration_timer.lock();
        *slot = None;
        if let Ok(timer) = Timer::new(c"haptic_calibration", || self.calibration_done()) {
            let _ = timer.start_once(CALIBRATION_US);
            *slot = Some(timer);
        }
    }
    fn set_enable_pin(&self, on: bool) {
        if let Some(pin) = self.enable_pin {
            gpio::set_level(pin, on);
        }
    }
    fn start(&'static self) -> EspResult {
        if let Some(pin) = self.enable_pin {
            gpio::reset_pin(pin);
            gpio::set_mode(pin, Mode::Output);
            gpio::set_level(pin, true);
            logi!(TAG, "Haptic enable pin configured and activated");
            // Small delay to allow power stabilization
            delay_ms(50);
        }

        // Retry so one bad transfer can't disable haptics until reboot.
        let started = (0..DRV2605_BEGIN_ATTEMPTS).any(|attempt| {
            if attempt > 0 {
                delay_ms(10);
            }
            self.begin()
        });
        if !started {
            loge!(TAG, "DRV2605 did not respond");
            self.set_enable_pin(false);
            return Err(EspErr::FAIL);
        }
        self.write(REG_LIBRARY, LIBRARY_LRA);
        self.device().update(REG_FEEDBACK, FEEDBACK_LRA, FEEDBACK_LRA);
        self.write(REG_MODE, MODE_AUTO_CALIBRATE);

        // Wait for calibration in timer to speed up boot
        self.schedule_calibration_cb();
        Ok(())
    }
    pub fn init(&'static self) -> EspResult {
        logi!(TAG, "Initializing DRV2605 haptic driver");
        if let Err(err) = self.start() {
            loge!(TAG, "DRV2605 initialization failed");
            self.initialized.store(false, SeqCst);
            return Err(err);
        }
        let mut waited_ms = 0;
        while !self.is_active() {
            if waited_ms >= DRV2605_MAX_INIT_WAIT_MS {
                loge!(TAG, "DRV2605 calibration timeout");
                break;
            }
            logi!(TAG, "Waiting for DRV2605 calibration to complete...");
            waited_ms += DRV2605_INIT_POLL_INTERVAL_MS;
            delay_ms(DRV2605_INIT_POLL_INTERVAL_MS);
        }
        logi!(TAG, "DRV2605 haptic driver initialized successfully. Took {} ms", waited_ms);
        Ok(())
    }
    pub fn deinit(&self) {
        logi!(TAG, "Deinitializing DRV2605 haptic driver");
        self.go(false);
        delay_ms(10); // Small delay to ensure stop command is processed
        self.initialized.store(false, SeqCst);
        self.set_enable_pin(false);
        logi!(TAG, "DRV2605 haptic driver deinitialized");
    }
    pub fn play_vibration(&self, pattern: HapticFeedbackPattern) {
        if !self.is_active() {
            loge!(TAG, "DRV2605 not initialized");
            return;
        }
        logi!(TAG, "Playing vibration pattern: {}", pattern as i32);

        // Clear any existing waveforms
        self.go(false);

        // Effect number in the chip's LRA library.
        let effect = match pattern {
            HapticFeedbackPattern::None => {
                self.go(false);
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
        };
        self.write(REG_WAVESEQ1, effect);
        self.go(true);
        logi!(TAG, "Vibration pattern {} played successfully", pattern as i32);
    }
    pub fn stop(&self) {
        if !self.is_active() {
            logw!(TAG, "DRV2605 not initialized");
            return;
        }
        self.go(false);
    }
    pub fn is_active(&self) -> bool {
        self.initialized.load(SeqCst)
    }
}

static DRV: Drv2605<SharedI2c> = Drv2605::new(SharedI2c, HAPTIC_EN);

pub fn drv2605_haptic_driver_init() -> EspResult {
    DRV.init()
}
pub fn drv2605_haptic_driver_deinit() {
    DRV.deinit();
}
pub fn drv2605_haptic_play_vibration(pattern: HapticFeedbackPattern) {
    DRV.play_vibration(pattern);
}
pub fn drv2605_haptic_stop() {
    DRV.stop();
}
