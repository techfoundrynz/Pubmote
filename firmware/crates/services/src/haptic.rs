use crate::startup::register_startup_cb;
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use embassy_futures::select::{Either3, select3};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex, signal::Signal};
use pm_board::{HAPTIC_EN, HAPTIC_ENABLED};
use pm_core::haptic::HapticFeedbackPattern;
use pm_drivers::drv2605::Drv2605;
use pm_hal::{
    bus::{I2cBus, Output},
    logi,
    time::{delay_ticks, now_ms},
};
use pm_settings::{state::settings_get_device, types::Haptics};

const TAG: &CStr = c"PUBMOTE-HAPTIC";

enum Command {
    Play { pattern: HapticFeedbackPattern, alert: bool },
    Stop,
}
/// Only the last command counts: a pattern replaces the one before in the chip too.
static COMMAND: Signal<CriticalSectionRawMutex, Command> = Signal::new();
/// The last tap, and a tick. Apart from [`COMMAND`], because they must not replace an alert that still waits there.
static TAP: Signal<CriticalSectionRawMutex, HapticFeedbackPattern> = Signal::new();
static TICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Lets commands through only between a successful start and the end.
static INITIALIZED: AtomicBool = AtomicBool::new(false);
/// Empty before the start and after the end.
static DRIVER: Mutex<CriticalSectionRawMutex, Option<Drv2605<I2cBus, Output>>> = Mutex::new(None);

/// Everything but [`haptic_alert`] asks here.
fn is_wanted() -> bool {
    INITIALIZED.load(SeqCst) && settings_get_device().haptics == Haptics::On
}
fn play(pattern: HapticFeedbackPattern, alert: bool) {
    logi!(TAG, "Vibrating with pattern: {}", pattern as i32);
    COMMAND.signal(Command::Play { pattern, alert });
}
pub fn haptic_vibrate(pattern: HapticFeedbackPattern) {
    if is_wanted() {
        play(pattern, false);
    }
}
/// Warns the rider, also if the user has turned haptics off. Until it ends, taps and ticks stay silent, because they
/// would cut it off. Connection alerts use it too, but wait for a riding alert to end.
pub fn haptic_alert(pattern: HapticFeedbackPattern) {
    if INITIALIZED.load(SeqCst) {
        play(pattern, true);
    }
}
/// The answer to a finger or to the button. Any other vibration at the same moment takes its place. Not in the log,
/// because it can come many times a second.
pub fn haptic_tap(pattern: HapticFeedbackPattern) {
    if is_wanted() {
        TAP.signal(pattern);
    }
}
/// A step of the stick. Dropped while anything else vibrates, so that ticks never become a buzz. Not in the log either.
pub fn haptic_tick() {
    if is_wanted() {
        TICK.signal(());
    }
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
/// The chip only tells the length of the two alerts. The others are generous guesses.
fn length_ms(pattern: HapticFeedbackPattern) -> i64 {
    use HapticFeedbackPattern::*;
    match pattern {
        None => 0,
        Alert1000ms => 1000,
        Alert750ms => 750,
        SharpTick => 40,
        SingleClick | SoftBump => 60,
        DoubleClick | TripleClick | SoftBuzz | StrongBuzz => 300,
    }
}
/// Sends the commands to the chip. Permanent, on `System`.
pub async fn haptic_task() {
    let (mut ends_ms, mut alert_ends_ms) = (0, 0);
    loop {
        // In this order when several wait. The weaker ones are dropped: one action gives one vibration.
        let request = select3(COMMAND.wait(), TAP.wait(), TICK.wait()).await;
        TICK.reset();
        match request {
            Either3::First(_) => TAP.reset(),
            Either3::Second(_) if now_ms() < alert_ends_ms => continue,
            Either3::Third(()) if now_ms() < ends_ms => continue,
            _ => {}
        }
        // The lock also keeps `haptic_deinit` from cutting a transfer in two.
        let mut driver = DRIVER.lock().await;
        let Some(driver) = driver.as_mut() else { continue };
        let (pattern, alert) = match request {
            Either3::First(Command::Play { pattern, alert }) => {
                logi!(TAG, "Playing vibration pattern: {}", pattern as i32);
                driver.play_vibration(pattern).await;
                (pattern, alert)
            }
            Either3::First(Command::Stop) => {
                logi!(TAG, "Stopping vibration");
                driver.stop().await;
                (HapticFeedbackPattern::None, false)
            }
            Either3::Second(pattern) => {
                driver.play_quietly(pattern).await;
                (pattern, false)
            }
            Either3::Third(()) => {
                driver.play_quietly(HapticFeedbackPattern::SharpTick).await;
                (HapticFeedbackPattern::SharpTick, false)
            }
        };
        ends_ms = now_ms() + length_ms(pattern);
        alert_ends_ms = if alert { ends_ms } else { 0 };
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
