//! Battery and charger supervision, power off, deep sleep and wake checks.
//!
//! The order of the steps matters: rails go off last, wake sources are armed
//! after the charger is quiet, and a rejected wake must not start the charger.
use crate::charge::{
    charge_driver::{
        battery_mv_to_percent, charge_driver_deinit, charge_driver_enter_shipping_mode, charge_driver_init,
        charge_driver_probe_wake_power, charge_driver_supports_shipping_mode, enter_protection_mode, get_power_state,
    },
    charge_time::{charge_time_init, charge_time_sample},
};
use crate::{
    buzzer::{buzzer_deinit, buzzer_set_tone},
    haptic::{haptic_deinit, haptic_vibrate},
    imu::imu_deinit,
    led::{led_deinit, led_set_effect_none},
    restart::restart_remote,
    sleep_timer::{reset_sleep_timer, sleep_timer_init},
    wake_button_sampler::{WakeButtonSample, wake_button_sampler_prepare, wake_button_sampler_result},
};
use alloc::boxed::Box;
use core::{
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    task::Poll,
};
use embassy_futures::{poll_once, select::select};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_board as board;
use pm_control::stats::{stats_publish_power, stats_snapshot, stats_update};
use pm_control::{
    connection::{ConnectionState, connection_update_state},
    remoteinputs::{ButtonEvent, input_pins_button_enabled, register_primary_button_cb, unregister_primary_button_cb},
};
use pm_core::battery::EmptyBattery;
use pm_core::tones::{NOTE_ERROR, NOTE_SUCCESS};
use pm_core::wake::{PowerChange, WakeCause, WakeSources, power_change, wake_cause};
use pm_core::{haptic::HapticFeedbackPattern, telemetry_types::BoardState};
use pm_hal::console::usb_connected;
use pm_hal::{
    Edge, EspErr, EspResult, Mode, Pull, ResetReason, Retained, check, exec, gpio, logd, loge, logi, logw, pwm, sleep,
    sync::Critical, system, task::Wdt, time, wakeup,
};
use pm_settings::records::settings_flush;
use pm_settings::{state::settings_get_pins, types::INPUT_PIN_DISABLED};

#[cfg(not(target_os = "none"))] // For the table of the tests.
use {
    crate::charge::charge_driver::RemotePowerState,
    pm_control::{remoteinputs::ButtonCallback, stats::RemoteStats},
    pm_core::telemetry_types::RemoteChargeState,
    pm_settings::types::InputPinSettings,
};

const TAG: &core::ffi::CStr = c"PUBMOTE-POWERMANAGEMENT";

const INT_SETTLE_TIME_MS: i32 = 200;
const ERROR_NOTE_DURATION: u32 = 500;
const PMU_INT_NOTE_DURATION: u32 = 100;
/// Shorter than the 5 s of the task watchdog.
const SAVE_TIMEOUT: Duration = Duration::from_secs(2);
const SHIPPING_ERROR_MARKER: u32 = 0x5348_4950;

/// Declares what this file uses from the other modules: functions that return at
/// once, then functions that wait. On the device each name is a direct call. The
/// tests can replace them through `fake`.
macro_rules! deps {
    (now { $($name:ident($($arg:ident: $t:ty),*) $(-> $r:ty)?;)* }
     wait { $($slow:ident() -> $s:ty;)* }) => {
        #[cfg(target_os = "none")]
        mod dep {
            pub(super) use super::{$($name,)* $($slow,)*};
            /// The interrupt pin of the charger chip, if the board has one.
            pub(super) fn pmu_int() -> Option<i32> { pm_board::PMU_INT }
        }
        #[cfg(not(target_os = "none"))]
        mod dep {
            use super::{*, fake::DEPS};
            pub(super) fn pmu_int() -> Option<i32> { DEPS.get().pmu_int }
            $(pub(super) fn $name($($arg: $t),*) $(-> $r)? { (DEPS.get().$name)($($arg),*) })*
            $(pub(super) async fn $slow() -> $s { (DEPS.get().$slow)().await })*
        }
        #[cfg(not(target_os = "none"))]
        #[derive(Clone, Copy)]
        pub struct Deps {
            pub pmu_int: Option<i32>,
            $(pub $name: fn($($t),*) $(-> $r)?,)*
            $(pub $slow: fn() -> fake::Wait<$s>,)*
        }
        #[cfg(not(target_os = "none"))]
        const REAL: Deps =
            Deps { pmu_int: board::PMU_INT, $($name,)* $($slow: || alloc::boxed::Box::pin($slow()),)* };
    };
}
deps! {
    now {
        battery_mv_to_percent(voltage: u16) -> u8;
        buzzer_set_tone(frequency: u16, duration: i32);
        charge_driver_supports_shipping_mode() -> bool;
        charge_time_init();
        charge_time_sample(power: &RemotePowerState);
        connection_update_state(state: ConnectionState);
        haptic_vibrate(pattern: HapticFeedbackPattern);
        input_pins_button_enabled() -> bool;
        led_set_effect_none();
        register_primary_button_cb(event: ButtonEvent, callback: ButtonCallback);
        reset_sleep_timer();
        settings_get_pins() -> InputPinSettings;
        stats_publish_power(voltage: u16, percentage: u8, state: RemoteChargeState, current: u16);
        stats_snapshot() -> RemoteStats;
        stats_update();
        unregister_primary_button_cb(event: ButtonEvent);
        wake_button_sampler_result() -> WakeButtonSample;
    }
    wait {
        buzzer_deinit() -> ();
        charge_driver_deinit() -> ();
        charge_driver_enter_shipping_mode() -> EspResult;
        charge_driver_init() -> EspResult;
        charge_driver_probe_wake_power() -> Option<bool>;
        display_off() -> ();
        enter_protection_mode() -> ();
        get_power_state() -> RemotePowerState;
        haptic_deinit() -> ();
        imu_deinit() -> ();
        led_deinit() -> ();
        settings_flush() -> ();
        usb_connected() -> bool;
    }
}

/// Turns the panel off and returns when that is done. The display belongs to a higher layer, so boot passes it in.
pub type DisplayOff = fn() -> Pin<Box<dyn Future<Output = ()>>>;
static DISPLAY_OFF: Critical<Option<DisplayOff>> = Critical::new(None);
pub fn power_management_set_display_off(display_off: DisplayOff) {
    DISPLAY_OFF.set(Some(display_off));
}
async fn display_off() {
    if let Some(display_off) = DISPLAY_OFF.get() {
        display_off().await;
    }
}

/// Readable from any task; the word in RTC memory belongs to the power task.
static POWER_CONNECTED_SNAPSHOT: AtomicBool = AtomicBool::new(false);
static WOKE_FOR_CHARGING: AtomicBool = AtomicBool::new(false);
static SUPPRESS_SLEEP_FEEDBACK: AtomicBool = AtomicBool::new(false);
/// Starts the shutdown sequence on the power task.
static SHUTDOWN_INITIATED: AtomicBool = AtomicBool::new(false);
static SHIPPING_REQUESTED: AtomicBool = AtomicBool::new(false);
static SHIPPING_ERROR: AtomicBool = AtomicBool::new(false);
/// Ends the pause of the power task, so that it sees a request at once.
static REQUESTED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

fn request(flag: &AtomicBool) {
    flag.store(true, SeqCst);
    REQUESTED.signal(());
}

/// The last known charger state. Survives deep sleep.
fn is_power_connected() -> bool {
    sleep::retained(Retained::PowerConnected) != 0
}
fn set_power_connected(connected: bool) {
    sleep::set_retained(Retained::PowerConnected, connected as u32);
    POWER_CONNECTED_SNAPSHOT.store(connected, SeqCst);
}

pub fn power_management_is_power_connected() -> bool {
    POWER_CONNECTED_SNAPSHOT.load(SeqCst)
}
pub fn power_management_woke_for_charging() -> bool {
    WOKE_FOR_CHARGING.load(SeqCst)
}

pub fn power_management_enter_shipping_mode() -> EspResult {
    if !dep::charge_driver_supports_shipping_mode() {
        return Err(EspErr::NOT_SUPPORTED);
    }
    if power_management_is_power_connected() || SHUTDOWN_INITIATED.load(SeqCst) {
        return Err(EspErr::INVALID_STATE);
    }
    request(&SHIPPING_REQUESTED);
    Ok(())
}
/// The remote is on its way to sleep. There is no way back.
pub fn power_management_is_shutting_down() -> bool {
    SHUTDOWN_INITIATED.load(SeqCst)
}
/// UI task only.
pub fn power_management_take_shipping_error() -> bool {
    static CHECKED_RESTART: AtomicBool = AtomicBool::new(false);
    let mut failed = SHIPPING_ERROR.swap(false, SeqCst);
    if !CHECKED_RESTART.swap(true, SeqCst) {
        // The marker survives a software restart if cutoff failed after peripheral shutdown.
        failed |= system::reset_reason() == ResetReason::Software
            && sleep::retained(Retained::ShippingError) == SHIPPING_ERROR_MARKER;
        sleep::set_retained(Retained::ShippingError, 0);
    }
    failed
}

async fn power_state_update() {
    let state = dep::get_power_state().await;
    dep::charge_time_sample(&state);
    let percentage = dep::battery_mv_to_percent(state.voltage);
    dep::stats_publish_power(state.voltage, percentage, state.charge_state, state.current);
    logd!(TAG, "Battery volts: {} {percentage}", state.voltage);
    if is_power_connected() != state.is_powered {
        logi!(TAG, "Charger {}", if state.is_powered { "connected" } else { "disconnected" });
    }
    set_power_connected(state.is_powered);
    dep::stats_update();
}

fn get_button_pressed() -> bool {
    let pins = dep::settings_get_pins();
    pins.btn1_gpio != INPUT_PIN_DISABLED && gpio::level(pins.btn1_gpio as i32) as u8 == pins.btn1_active_level
}
fn check_button_press() -> bool {
    let confirmed = dep::wake_button_sampler_result() == WakeButtonSample::Confirmed;
    if !confirmed {
        SUPPRESS_SLEEP_FEEDBACK.store(true, SeqCst);
    }
    logi!(TAG, "ULP wake-button hold: {}", if confirmed { "confirmed" } else { "rejected" });
    confirmed
}

fn enable_wake() -> EspResult {
    let pins = dep::settings_get_pins();
    let mut ext1_pins = 0u64;
    let mut any_high = false;

    if pins.btn1_gpio != INPUT_PIN_DISABLED {
        let button = pins.btn1_gpio as i32;
        if !gpio::is_rtc(button) {
            return Err(EspErr::INVALID_ARG);
        }
        ext1_pins = 1 << button;
        any_high = pins.btn1_active_level != 0;
        sleep::rtc_pull(button, if any_high { Pull::Down } else { Pull::Up });
    }
    if let Some(pmu_int) = dep::pmu_int() {
        // A low interrupt at entry would immediately wake again. Only arm after
        // charger shutdown operations have finished and the interrupt has settled.
        if gpio::level(pmu_int) && gpio::is_rtc(pmu_int) {
            sleep::rtc_pull(pmu_int, Pull::Up);
            if any_high {
                // ESP32-S3 EXT1 pins share polarity; preserve active-high button mappings.
                check(sleep::enable_ext0(pmu_int, false));
                logi!(TAG, "Charger wake armed on GPIO {pmu_int} using EXT0 (active-high button)");
            } else {
                ext1_pins |= 1 << pmu_int;
                logi!(TAG, "Charger wake armed on GPIO {pmu_int} using EXT1");
            }
        } else {
            logw!(TAG, "Charger interrupt is active or not RTC capable; charger wake not armed");
        }
    }
    if ext1_pins != 0 { sleep::enable_ext1(ext1_pins, any_high) } else { Ok(()) }
}

fn empty_long_press_hold() -> bool {
    true
}
/// Somebody rides the board. The state is reset when the link is given up.
pub fn board_is_running() -> bool {
    use BoardState::*;
    let state = dep::stats_snapshot().state;
    [Running, RunningFlywheel, RunningTiltback, RunningUpsidedown, RunningWheelslip].iter().any(|s| *s as i32 == state)
}
/// As [`board_is_running`], but false once the board is silent, also while its last state is still "running".
fn ride_is_live() -> bool {
    board_is_running() && time::now_us() / 1000 - dep::stats_snapshot().last_updated <= LIVE_TELEMETRY_MS
}
fn power_button_long_press_hold() -> bool {
    if board_is_running() {
        logi!(TAG, "Power button long press hold detected. Ignoring.");
        return false;
    }
    request(&SHUTDOWN_INITIATED);
    true
}
fn bind_power_button() {
    dep::register_primary_button_cb(ButtonEvent::LongPressHold, power_button_long_press_hold);
}
/// Binds an empty handler, which marks the event as handled.
fn unbind_power_button() {
    dep::register_primary_button_cb(ButtonEvent::LongPressHold, empty_long_press_hold);
}
fn power_button_initial_release() -> bool {
    dep::unregister_primary_button_cb(ButtonEvent::Up);
    bind_power_button();
    true
}

async fn await_pmu_int_reset(pmu_int: i32) {
    let mut timeout = INT_SETTLE_TIME_MS;
    while !gpio::level(pmu_int) && timeout > 0 {
        time::delay_ticks(10).await;
        timeout -= 10;
        logd!(TAG, "Waiting for PMU_INT to go high...");
    }
    if timeout <= 0 {
        loge!(TAG, "PMU_INT did not go high within the expected time.");
    }
}

pub fn acc1_power_set_level(enable: bool) {
    static READY: AtomicBool = AtomicBool::new(false);
    let Some(pin) = board::ACC1_POWER else { return };
    if !READY.swap(true, SeqCst) {
        let _ = gpio::config(pin, Mode::Output, Pull::None, Edge::None);
    }
    gpio::set_level(pin, enable == (board::ACC1_POWER_ON_LEVEL != 0));
}

const POWER_CHANNEL: u8 = 3;
const POWER_TIMER: u8 = 3;
const POWER_RESOLUTION: u8 = 8;
// Full scale is 2^resolution: one count less leaves a pulse every period at 0%.
const POWER_MAX_DUTY: u32 = 1 << POWER_RESOLUTION;
/// Brightness of ACC2 by PWM, from 0 (off) to 100 (full power).
pub fn acc2_power_set_level(level: u8) {
    static READY: AtomicBool = AtomicBool::new(false);
    let Some(pin) = board::ACC2_POWER else { return };
    if !READY.swap(true, SeqCst) {
        let _ = pwm::timer_config(POWER_TIMER, 1000, POWER_RESOLUTION);
        // Inverted in hardware, not in the duty: a new duty only applies from the
        // next PWM period, and an active-low output would be on until then.
        let _ = pwm::channel_config(POWER_CHANNEL, POWER_TIMER, pin, 0, board::ACC2_POWER_ON_LEVEL == 0);
    }
    let _ = pwm::set_duty(POWER_CHANNEL, level.min(100) as u32 * POWER_MAX_DUTY / 100);
}

/// Safe from any task; the power task does the work.
pub fn enter_sleep() {
    request(&SHUTDOWN_INITIATED);
}

/// The external control pins and their level when the remote is off.
const SLEEP_PINS: [(Option<i32>, bool); 6] = [
    // Panel enable / backlight (LCD_EN on AMOLED boards): only ever driven high
    // by the display driver, so force it off for sleep.
    (board::DISP_BL, board::DISP_BL_HIGH_LEVEL == 0),
    (board::HAPTIC_EN, false),
    (board::LED_DATA, false),
    (board::BUZZER_PWM, board::BUZZER_LEVEL == 0),
    (board::ACC1_POWER, board::ACC1_POWER_ON_LEVEL == 0),
    (board::ACC2_POWER, board::ACC2_POWER_ON_LEVEL == 0),
];
/// Latches every external control pin at its off level for deep sleep. Without
/// this the pads float when the digital power domain shuts down, which can leave
/// the panel rail, haptic driver, LED strip or buzzer partially energized.
fn configure_sleep_pins() {
    for (pin, level) in SLEEP_PINS {
        let Some(pin) = pin else { continue };
        gpio::set_level(pin, level);
        // Reclaims pins still routed to a peripheral (LEDC/RMT). No pulls, so no
        // resistor fights the driven level through sleep.
        let _ = gpio::config(pin, Mode::Output, Pull::None, Edge::None);
        gpio::set_level(pin, level);
        gpio::hold(pin, true);
    }
    // Required for holds on non-RTC pads to survive deep sleep.
    gpio::deep_sleep_hold(true);
}
/// Releases the pin holds from the previous deep sleep so drivers can
/// reconfigure their pins. Must run before any peripheral init.
pub fn power_management_preinit() {
    if let Some(pmu_int) = dep::pmu_int() {
        // Release the EXT1 pad hold before restoring digital GPIO for charger checks.
        if gpio::is_rtc(pmu_int) {
            sleep::rtc_hold_release(pmu_int);
            sleep::rtc_release(pmu_int);
        }
        check(gpio::config(pmu_int, Mode::Input, Pull::Up, Edge::None));
    }
    gpio::deep_sleep_hold(false);
    for pin in SLEEP_PINS.iter().filter_map(|(pin, _)| *pin) {
        gpio::hold(pin, false);
    }
}

async fn begin_deep_sleep() -> ! {
    if let Some(pmu_int) = dep::pmu_int() {
        await_pmu_int_reset(pmu_int).await;
    }
    // No `await` from here on, so nothing else runs on this executor.
    check(enable_wake());
    configure_sleep_pins();
    let pins = dep::settings_get_pins();
    check(wake_button_sampler_prepare(pins.btn1_gpio as i32, pins.btn1_active_level as i32));
    logi!(TAG, "Entering deep sleep mode");
    // EXT1 pad holds retain the pulls; only the EXT0 fallback keeps RTC peripherals on.
    sleep::deep_sleep()
}

fn read_wake_cause() -> WakeCause {
    let causes = sleep::wakeup_causes();
    let sources = WakeSources {
        ext0: causes & wakeup::EXT0 != 0,
        ext1: causes & wakeup::EXT1 != 0,
        ext1_pins: sleep::ext1_wakeup_status(),
    };
    let button = dep::input_pins_button_enabled().then(|| dep::settings_get_pins().btn1_gpio as i32);
    wake_cause(sources, button, dep::pmu_int())
}
/// May go straight back to sleep before the charger or accessories start. For
/// early boot: it blocks the calling thread.
pub fn power_management_check_early_wake(wdt: &Wdt) {
    exec::block_on(check_early_wake(wdt));
}
async fn check_early_wake(wdt: &Wdt) {
    let cause = read_wake_cause();
    match cause {
        WakeCause::Button if dep::wake_button_sampler_result() == WakeButtonSample::Confirmed => return,
        WakeCause::Button | WakeCause::Charger => {}
        WakeCause::OtherPad | WakeCause::None => return,
    }
    let Some(connected) = dep::charge_driver_probe_wake_power().await else { return };
    let change = power_change(is_power_connected(), connected);
    if cause == WakeCause::Charger && change == PowerChange::Connected {
        return;
    }
    set_power_connected(connected);
    logi!(TAG, "Rejected wake: returning to sleep without charger initialization");
    while get_button_pressed() {
        wdt.feed();
        time::delay_ticks(10).await;
    }
    begin_deep_sleep().await
}

/// Records the failure for the next boot and restarts.
async fn restart_after_shipping_error() -> ! {
    sleep::set_retained(Retained::ShippingError, SHIPPING_ERROR_MARKER);
    restart_remote().await
}
async fn enter_sleep_internal(shipping: bool, wdt: &Wdt) -> ! {
    // The whole sleep-entry sequence takes a few seconds - restart the watchdog
    // window so it can't fire mid-shutdown.
    wdt.feed();
    SHUTDOWN_INITIATED.store(true, SeqCst); // Not every way here has set it.

    // Disable some things so they don't run during wake check.
    dep::connection_update_state(ConnectionState::Disconnected);
    unbind_power_button();
    let feedback = !SUPPRESS_SLEEP_FEEDBACK.load(SeqCst);
    if feedback {
        dep::haptic_vibrate(HapticFeedbackPattern::Alert750ms);
    }
    dep::display_off().await;
    dep::led_set_effect_none();

    // Feed the watchdog while waiting - the user can legitimately hold the
    // button longer than the WDT timeout.
    while get_button_pressed() {
        wdt.feed();
        time::delay_ticks(10).await;
        logi!(TAG, "Waiting for button release before sleep...");
    }
    if feedback {
        time::delay_ticks(1000).await; // Allow effects to finish.
    }
    wdt.feed();
    // Saves may still wait for `Worker`. Its jobs run in order, so this waits for those of all modules.
    if with_timeout(SAVE_TIMEOUT, dep::settings_flush()).await.is_err() {
        loge!(TAG, "Saves did not finish before sleep");
    }
    wdt.feed();

    // Each of these waits on a task to exit or talks to an I2C device, and an unresponsive bus
    // costs the full transfer timeout per call - feed between them or shutdown trips the watchdog.
    dep::imu_deinit().await;
    wdt.feed();
    dep::haptic_deinit().await; // Stops the DRV2605 and drives HAPTIC_EN low.
    wdt.feed();
    dep::led_deinit().await; // Releases the RMT channel so LED_DATA can be latched low.
    dep::buzzer_deinit().await;
    wdt.feed();

    if dep::pmu_int().is_some() {
        power_state_update().await;
        wdt.feed();
    }
    // Must come after the last power_state_update - it turns off the PMU ADC.
    dep::charge_driver_deinit().await;
    if shipping {
        // This write normally removes system power immediately. If USB arrived or
        // I2C failed, reboot to restore peripherals and report that storage failed.
        if let Err(error) = dep::charge_driver_enter_shipping_mode().await {
            loge!(TAG, "Shipping mode failed: {}", error.name());
            restart_after_shipping_error().await;
        }
        time::delay_ticks(500).await;
        // A successful BATFET write must actually remove power on supported boards.
        loge!(TAG, "Shipping mode did not remove system power");
        restart_after_shipping_error().await;
    }
    // Keep I2C powered through the final charger status read and shutdown writes.
    acc1_power_set_level(false);
    acc2_power_set_level(0);
    wdt.feed();
    begin_deep_sleep().await
}

/// True once for a falling edge of the charger interrupt since the last call. The
/// first call starts to listen.
fn pmu_event(pmu_int: i32) -> bool {
    poll_once(gpio::wait_for_edge(pmu_int, Edge::Falling)) == Poll::Ready(Ok(()))
}

async fn handle_shipping_request(wdt: &Wdt) {
    if SHIPPING_REQUESTED.swap(false, SeqCst) {
        // Recheck on the owning task before doing any peripheral shutdown.
        power_state_update().await;
        if is_power_connected() {
            SHIPPING_ERROR.store(true, SeqCst);
        } else {
            SHUTDOWN_INITIATED.store(true, SeqCst);
            enter_sleep_internal(true, wdt).await;
        }
    }
}

const POWER_MANAGEMENT_MAX_DELAY_US: i64 = 1000 * 1000;
/// Force-shutdown escape hatch: raw GPIO poll, independent of the button
/// driver / timers / UI, so a wedged firmware can always be powered off. Only
/// a ride with live telemetry puts it off: the button is also a control.
const FORCE_SLEEP_HOLD_US: i64 = 10 * 1000 * 1000;
/// The board sends many times a second. The link counts as stale after the same time.
const LIVE_TELEMETRY_MS: i64 = 1000;

/// The battery, the charger and every way to turn the remote off. For the `System`
/// executor, from the end of `power_management_init` until deep sleep.
pub async fn power_management_task() {
    let mut last_time = 0;
    let mut force_sleep_hold_start = 0;
    let mut empty_battery = EmptyBattery::default();
    let mut checked_time = 0;

    // If this task ever hangs, nothing could act on the shutdown flag and the
    // remote could not be turned off - panic and reboot instead.
    let wdt = &Wdt::new(c"power_management_task");

    loop {
        wdt.feed();
        handle_shipping_request(wdt).await;

        if SHUTDOWN_INITIATED.load(SeqCst) {
            logi!(TAG, "Shutdown initiated. Entering sleep.");
            enter_sleep_internal(false, wdt).await;
        }

        // If the button driver or UI is wedged, the normal long-press path never
        // sets the shutdown flag - a sustained raw hold forces shutdown anyway.
        if get_button_pressed() {
            if force_sleep_hold_start == 0 {
                force_sleep_hold_start = time::now_us();
            } else if time::now_us() - force_sleep_hold_start > FORCE_SLEEP_HOLD_US && !ride_is_live() {
                logw!(TAG, "Button held for {} s. Forcing shutdown.", FORCE_SLEEP_HOLD_US / 1_000_000);
                enter_sleep_internal(false, wdt).await;
            }
        } else {
            force_sleep_hold_start = 0;
        }

        // Handle interrupts so we can react to power state changes almost immediately.
        if let Some(pmu_int) = dep::pmu_int() {
            while pmu_event(pmu_int) {
                logd!(TAG, "PMU interrupt received on GPIO {pmu_int}");
                let was_connected = is_power_connected();
                power_state_update().await;
                last_time = time::now_us();
                if is_power_connected() != was_connected {
                    dep::buzzer_set_tone(if is_power_connected() { NOTE_SUCCESS } else { NOTE_ERROR }, 300);
                }
            }
        }

        let now = time::now_us();
        if now - last_time > POWER_MANAGEMENT_MAX_DELAY_US {
            power_state_update().await;
            last_time = now;
        }

        let voltage = dep::stats_snapshot().remote_battery_voltage;
        if voltage < board::MIN_BATTERY_VOLTAGE && !is_power_connected() {
            logw!(TAG, "Battery voltage too low: {voltage} mV");
            dep::buzzer_set_tone(NOTE_ERROR, ERROR_NOTE_DURATION as i32);
            time::delay_ticks(ERROR_NOTE_DURATION).await; // Allow time for the note to play.
            dep::enter_protection_mode().await;
        }
        // Only a charger chip that can cut the battery off did so above. The other boards turn off in the normal
        // way, or the battery would run down to the limit of its own protection.
        if last_time != checked_time && !dep::charge_driver_supports_shipping_mode() {
            checked_time = last_time;
            let min_voltage = board::MIN_BATTERY_VOLTAGE;
            // Boards without a charger chip only see a computer on the cable, no plain charger.
            let is_powered = is_power_connected() || voltage < min_voltage && dep::usb_connected().await;
            let empty = empty_battery.update(last_time / 1000, voltage, min_voltage, is_powered);
            // As with the power button, never under a rider. The warning above goes on until the ride ends.
            if empty && !board_is_running() {
                logw!(TAG, "Battery empty: {voltage} mV. Turning off.");
                enter_sleep_internal(false, wdt).await;
            }
        }

        select(time::delay_ticks(100), REQUESTED.wait()).await;
    }
}

/// Returns only for a newly connected charger; else the remote sleeps again.
async fn check_pmu_should_wake(pmu_int: i32, last_powered: bool, wdt: &Wdt) {
    await_pmu_int_reset(pmu_int).await;
    power_state_update().await;
    match power_change(last_powered, is_power_connected()) {
        PowerChange::Connected => {
            WOKE_FOR_CHARGING.store(true, SeqCst);
            dep::buzzer_set_tone(NOTE_SUCCESS, PMU_INT_NOTE_DURATION as i32);
            return; // Input power is good - continue to the charge screen.
        }
        PowerChange::StillConnected => {
            logi!(TAG, "Ignoring charger interrupt: USB was already connected before sleep");
            SUPPRESS_SLEEP_FEEDBACK.store(true, SeqCst);
        }
        PowerChange::Disconnected => {
            dep::buzzer_set_tone(NOTE_ERROR, PMU_INT_NOTE_DURATION as i32);
            time::delay_ticks(PMU_INT_NOTE_DURATION).await; // Allow time for the note to play.
        }
        PowerChange::StillDisconnected => {}
    }
    enter_sleep_internal(false, wdt).await
}

/// Starts the charger, and sleeps again after a wake that was not meant. Start
/// `power_management_task` when it returns.
pub async fn power_management_init(wdt: &Wdt) {
    let power_was_connected = is_power_connected();
    check(dep::charge_driver_init().await);
    dep::charge_time_init();
    sleep_timer_init(enter_sleep);
    time::delay_ticks(50).await; // Allow time for peripherals to initialize.
    let cause = read_wake_cause();
    power_state_update().await;

    logi!(TAG, "Wake-up sources: {:#x}", sleep::wakeup_causes());
    match (cause, dep::pmu_int()) {
        (WakeCause::Button, _) => {
            logi!(TAG, "Woken up by power button.");
            if !check_button_press() {
                enter_sleep_internal(false, wdt).await;
            }
        }
        (WakeCause::Charger, Some(pmu_int)) => {
            logi!(TAG, "Woken up by PMU interrupt.");
            check_pmu_should_wake(pmu_int, power_was_connected, wdt).await;
        }
        (WakeCause::OtherPad, _) => enter_sleep_internal(false, wdt).await,
        _ => logi!(TAG, "Not a deep sleep wakeup or other wake-up sources."),
    }
    // Bind empty long press hold so we can mark event as handled.
    unbind_power_button();

    dep::reset_sleep_timer();
    if get_button_pressed() {
        // Enable the power button once released if it wasn't already.
        dep::register_primary_button_cb(ButtonEvent::Up, power_button_initial_release);
    } else {
        power_button_initial_release();
    }

    if let Some(pmu_int) = dep::pmu_int() {
        let _ = gpio::config(pmu_int, Mode::Input, Pull::Up, Edge::Falling);
        pmu_event(pmu_int);
    }
}

/// Test controls: replaceable dependencies and the private steps.
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    use core::{future::Future, pin::Pin};
    /// What a replaced function returns when the real one waits.
    pub type Wait<T> = Pin<alloc::boxed::Box<dyn Future<Output = T>>>;
    pub(super) static DEPS: pm_hal::sync::Critical<Deps> = pm_hal::sync::Critical::new(REAL);

    /// The functions that the firmware uses.
    pub fn real_deps() -> Deps {
        REAL
    }
    /// Every flag as after power-on, and this table of dependencies.
    pub fn reset(deps: Deps) {
        DEPS.set(deps);
        for flag in [
            &POWER_CONNECTED_SNAPSHOT,
            &WOKE_FOR_CHARGING,
            &SUPPRESS_SLEEP_FEEDBACK,
            &SHUTDOWN_INITIATED,
            &SHIPPING_REQUESTED,
            &SHIPPING_ERROR,
        ] {
            flag.store(false, SeqCst);
        }
        REQUESTED.reset();
    }
    pub fn feedback_suppressed() -> bool {
        SUPPRESS_SLEEP_FEEDBACK.load(SeqCst)
    }
    pub fn check_button_press() -> bool {
        SUPPRESS_SLEEP_FEEDBACK.store(false, SeqCst);
        super::check_button_press()
    }
    pub fn enable_wake() -> EspResult {
        super::enable_wake()
    }
    pub fn configure_sleep_pins() {
        super::configure_sleep_pins();
    }
    pub async fn check_early_wake(wdt: &Wdt) {
        super::check_early_wake(wdt).await;
    }
    pub async fn check_pmu_should_wake(pmu_int: i32, last_powered: bool, wdt: &Wdt) {
        super::check_pmu_should_wake(pmu_int, last_powered, wdt).await;
    }
    pub async fn enter_sleep_internal(shipping: bool, wdt: &Wdt) {
        super::enter_sleep_internal(shipping, wdt).await
    }
    pub async fn handle_shipping_request(wdt: &Wdt) {
        super::handle_shipping_request(wdt).await;
    }
}
