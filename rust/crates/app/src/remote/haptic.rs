use super::startup::register_startup_cb;
use crate::haptic::haptic_patterns::HapticFeedbackPattern;
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex, signal::Signal};
use pm_board::{HAPTIC_EN, HAPTIC_ENABLED};
use pm_drivers::drv2605::Drv2605;
use pm_hal::{
    bus::{I2cBus, Output},
    logi,
    time::delay_ticks,
};

const TAG: &CStr = c"PUBREMOTE-HAPTIC";

enum Command {
    Play(HapticFeedbackPattern),
    Stop,
}
/// Only the last command counts: a pattern replaces the one before in the chip too.
static COMMAND: Signal<CriticalSectionRawMutex, Command> = Signal::new();
/// Lets commands through only between a successful start and the end.
static INITIALIZED: AtomicBool = AtomicBool::new(false);
/// Empty before the start and after the end.
static DRIVER: Mutex<CriticalSectionRawMutex, Option<Drv2605<I2cBus, Output>>> = Mutex::new(None);

pub fn haptic_vibrate(pattern: HapticFeedbackPattern) {
    if !INITIALIZED.load(SeqCst) {
        return;
    }
    logi!(TAG, "Vibrating with pattern: {}", pattern as i32);
    COMMAND.signal(Command::Play(pattern));
}
pub fn haptic_stop_vibration() {
    if !INITIALIZED.load(SeqCst) {
        return;
    }
    logi!(TAG, "Stopping vibration");
    COMMAND.signal(Command::Stop);
}
fn haptic_play_startup_effect() {
    haptic_vibrate(HapticFeedbackPattern::Alert750ms);
}
/// Sends the commands to the chip. Permanent, on `System`.
pub async fn haptic_task() {
    loop {
        let command = COMMAND.wait().await;
        // The lock also keeps `haptic_deinit` from cutting a transfer in two.
        let mut driver = DRIVER.lock().await;
        let Some(driver) = driver.as_mut() else { continue };
        match command {
            Command::Play(pattern) => {
                logi!(TAG, "Playing vibration pattern: {}", pattern as i32);
                driver.play_vibration(pattern).await;
            }
            Command::Stop => {
                logi!(TAG, "Stopping vibration");
                driver.stop().await;
            }
        }
    }
}
/// Takes about 170 ms, mostly for the calibration of the motor.
pub async fn haptic_init() {
    let mut slot = DRIVER.lock().await;
    if !HAPTIC_ENABLED || slot.is_some() {
        return;
    }
    logi!(TAG, "Initializing DRV2605 haptic driver");
    let enable = HAPTIC_EN.and_then(|pin| Output::new(pin).ok());
    let mut driver = Drv2605::new(I2cBus { timeout_ms: 500 }, enable);
    if driver.init().await.is_err() {
        return;
    }
    *slot = Some(driver);
    INITIALIZED.store(true, SeqCst);
    register_startup_cb(haptic_play_startup_effect);
}
pub async fn haptic_deinit() {
    if !INITIALIZED.swap(false, SeqCst) {
        return;
    }
    let Some(mut driver) = DRIVER.lock().await.take() else { return };
    logi!(TAG, "Stopping vibration");
    driver.stop().await;
    delay_ticks(10).await; // Small delay to ensure stop command is processed
    logi!(TAG, "Deinitializing DRV2605 haptic driver");
    driver.deinit().await;
}
