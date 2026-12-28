//! Battery and charger supervision, power off, deep sleep and wake checks.
//!
//! The order of the steps matters: rails go off last, wake sources are armed
//! after the charger is quiet, and a rejected wake must not start the charger.
use super::{
    buzzer::{buzzer_deinit, buzzer_set_tone},
    connection::{ConnectionState, connection_update_state},
    display::display_off,
    haptic::{haptic_deinit, haptic_vibrate},
    imu::imu_deinit,
    led::{led_deinit, led_set_effect_none},
    remoteinputs::{
        ButtonCallback, ButtonEvent, input_pins_button_enabled, register_primary_button_cb,
        unregister_primary_button_cb,
    },
    sleep_timer::{reset_sleep_timer, sleep_timer_init},
    tones::{NOTE_ERROR, NOTE_SUCCESS},
    wake_button_sampler::{WakeButtonSample, wake_button_sampler_prepare, wake_button_sampler_result},
};
use crate::{
    boot::check,
    charge::{
        charge_driver::{
            RemotePowerState, battery_mv_to_percent, charge_driver_deinit, charge_driver_enter_shipping_mode,
            charge_driver_init, charge_driver_probe_wake_power, charge_driver_supports_shipping_mode,
            enter_protection_mode, get_power_state,
        },
        charge_time::{charge_time_init, charge_time_sample},
    },
    haptic::haptic_patterns::HapticFeedbackPattern,
    modules::{
        settings_state::settings_get_pins,
        settings_types::{INPUT_PIN_DISABLED, InputPinSettings},
        stats::{RemoteStats, stats_publish_power, stats_snapshot, stats_update},
        telemetry_types::{BoardState, RemoteChargeState},
    },
};
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use pm_board as board;
use pm_hal::{
    Edge, EspErr, EspResult, Mode, Pull, ResetReason, Retained, gpio, logd, loge, logi, logw, pwm, sleep,
    sync::Queue,
    system,
    task::{self, TaskConfig},
    time, wakeup,
};

const TAG: &core::ffi::CStr = c"PUBREMOTE-POWERMANAGEMENT";

const INT_SETTLE_TIME_MS: i32 = 200;
const ERROR_NOTE_DURATION: u32 = 500;
const PMU_INT_NOTE_DURATION: u32 = 100;
const SHIPPING_ERROR_MARKER: u32 = 0x5348_4950;

/// Declares what this file uses from the other modules. On the device each name
/// is a direct call. The tests can replace them through `fake`.
macro_rules! deps {
    ($($name:ident($($arg:ident: $t:ty),*) $(-> $r:ty)?;)*) => {
        #[derive(Clone, Copy)]
        pub struct Deps {
            /// The interrupt pin of the charger chip, if the board has one.
            pub pmu_int: Option<i32>,
            $(pub $name: fn($($t),*) $(-> $r)?,)*
        }
        const REAL: Deps = Deps { pmu_int: board::PMU_INT, $($name,)* };
        /// The same names, but through `deps()`.
        mod dep {
            use super::*;
            $(#[inline(always)] pub fn $name($($arg: $t),*) $(-> $r)? { (deps().$name)($($arg),*) })*
        }
    };
}
deps! {
    battery_mv_to_percent(voltage: u16) -> u8;
    buzzer_deinit();
    buzzer_set_tone(frequency: u16, duration: i32);
    charge_driver_deinit();
    charge_driver_enter_shipping_mode() -> EspResult;
    charge_driver_init() -> EspResult;
    charge_driver_probe_wake_power() -> Option<bool>;
    charge_driver_supports_shipping_mode() -> bool;
    charge_time_init();
    charge_time_sample(power: &RemotePowerState);
    connection_update_state(state: ConnectionState);
    display_off();
    enter_protection_mode();
    get_power_state() -> RemotePowerState;
    haptic_deinit();
    haptic_vibrate(pattern: HapticFeedbackPattern);
    imu_deinit();
    input_pins_button_enabled() -> bool;
    led_deinit();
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
#[cfg(target_os = "none")]
#[inline(always)]
fn deps() -> &'static Deps {
    &REAL
}
#[cfg(not(target_os = "none"))]
fn deps() -> Deps {
    fake::DEPS.get()
}

/// Readable from any task; the word in RTC memory belongs to the power task.
static POWER_CONNECTED_SNAPSHOT: AtomicBool = AtomicBool::new(false);
static WOKE_FOR_CHARGING: AtomicBool = AtomicBool::new(false);
static SUPPRESS_SLEEP_FEEDBACK: AtomicBool = AtomicBool::new(false);
/// Starts the shutdown sequence on the power task.
static SHUTDOWN_INITIATED: AtomicBool = AtomicBool::new(false);
static SHIPPING_REQUESTED: AtomicBool = AtomicBool::new(false);
static SHIPPING_ERROR: AtomicBool = AtomicBool::new(false);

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
    SHIPPING_REQUESTED.store(true, SeqCst);
    Ok(())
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

fn power_state_update() {
    let state = dep::get_power_state();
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
    if let Some(pmu_int) = deps().pmu_int {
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
fn power_button_long_press_hold() -> bool {
    use BoardState::*;
    let state = dep::stats_snapshot().state;
    if [Running, RunningFlywheel, RunningTiltback, RunningUpsidedown, RunningWheelslip]
        .iter()
        .any(|s| *s as i32 == state)
    {
        logi!(TAG, "Power button long press hold detected. Ignoring.");
        return false;
    }
    SHUTDOWN_INITIATED.store(true, SeqCst);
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

fn await_pmu_int_reset(pmu_int: i32) {
    let mut timeout = INT_SETTLE_TIME_MS;
    while !gpio::level(pmu_int) && timeout > 0 {
        task::delay_ms(10);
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
    SHUTDOWN_INITIATED.store(true, SeqCst);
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
    if let Some(pmu_int) = deps().pmu_int {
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

fn begin_deep_sleep() -> ! {
    if let Some(pmu_int) = deps().pmu_int {
        await_pmu_int_reset(pmu_int);
    }
    check(enable_wake());
    configure_sleep_pins();
    let pins = dep::settings_get_pins();
    check(wake_button_sampler_prepare(pins.btn1_gpio as i32, pins.btn1_active_level as i32));
    logi!(TAG, "Entering deep sleep mode");
    // EXT1 pad holds retain the pulls; only the EXT0 fallback keeps RTC peripherals on.
    sleep::deep_sleep()
}

fn has_pin(mask: u64, pin: i32) -> bool {
    (0..64).contains(&pin) && mask >> pin & 1 != 0
}
/// May go straight back to sleep before the charger or accessories start.
pub fn power_management_check_early_wake() {
    let causes = sleep::wakeup_causes();
    let button = dep::settings_get_pins().btn1_gpio as i32;
    let wake_pins = sleep::ext1_wakeup_status();
    let ext1 = causes & wakeup::EXT1 != 0;
    let button_wake = ext1 && dep::input_pins_button_enabled() && has_pin(wake_pins, button);
    if button_wake && dep::wake_button_sampler_result() == WakeButtonSample::Confirmed {
        return;
    }
    let pmu_wake = deps().pmu_int.is_some_and(|pin| causes & wakeup::EXT0 != 0 || ext1 && has_pin(wake_pins, pin));
    if !button_wake && !pmu_wake {
        return;
    }
    let Some(connected) = dep::charge_driver_probe_wake_power() else { return };
    if !button_wake && connected && !is_power_connected() {
        return; // A new cable.
    }
    set_power_connected(connected);
    logi!(TAG, "Rejected wake: returning to sleep without charger initialization");
    while get_button_pressed() {
        task::wdt_reset();
        task::delay_ms(10);
    }
    begin_deep_sleep()
}

/// Records the failure for the next boot and restarts.
fn restart_after_shipping_error() -> ! {
    sleep::set_retained(Retained::ShippingError, SHIPPING_ERROR_MARKER);
    system::restart()
}
fn enter_sleep_internal(shipping: bool) -> ! {
    // The whole sleep-entry sequence takes a few seconds - restart the watchdog
    // window so it can't fire mid-shutdown (no-op if caller unsubscribed).
    task::wdt_reset();

    // Disable some things so they don't run during wake check.
    dep::connection_update_state(ConnectionState::Disconnected);
    unbind_power_button();
    let feedback = !SUPPRESS_SLEEP_FEEDBACK.load(SeqCst);
    if feedback {
        dep::haptic_vibrate(HapticFeedbackPattern::Alert750ms);
    }
    dep::display_off();
    dep::led_set_effect_none();

    // Feed the watchdog while waiting - the user can legitimately hold the
    // button longer than the WDT timeout.
    while get_button_pressed() {
        task::wdt_reset();
        task::delay_ms(10);
        logi!(TAG, "Waiting for button release before sleep...");
    }
    if feedback {
        task::delay_ms(1000); // Allow effects to finish.
    }
    task::wdt_reset();

    // Each of these waits on a task to exit or talks to an I2C device, and an unresponsive bus
    // costs the full transfer timeout per call - feed between them or shutdown trips the watchdog.
    dep::imu_deinit();
    task::wdt_reset();
    dep::haptic_deinit(); // Stops the DRV2605 and drives HAPTIC_EN low.
    task::wdt_reset();
    dep::led_deinit(); // Releases the RMT channel so LED_DATA can be latched low.
    dep::buzzer_deinit();
    task::wdt_reset();

    if deps().pmu_int.is_some() {
        power_state_update();
        task::wdt_reset();
    }
    // Must come after the last power_state_update - it turns off the PMU ADC.
    dep::charge_driver_deinit();
    if shipping {
        // This write normally removes system power immediately. If USB arrived or
        // I2C failed, reboot to restore peripherals and report that storage failed.
        if let Err(error) = dep::charge_driver_enter_shipping_mode() {
            loge!(TAG, "Shipping mode failed: {}", error.name());
            restart_after_shipping_error();
        }
        task::delay_ms(500);
        // A successful BATFET write must actually remove power on supported boards.
        loge!(TAG, "Shipping mode did not remove system power");
        restart_after_shipping_error();
    }
    // Keep I2C powered through the final charger status read and shutdown writes.
    acc1_power_set_level(false);
    acc2_power_set_level(0);
    task::wdt_reset();
    begin_deep_sleep()
}

fn sleep_timer_expired() {
    SHUTDOWN_INITIATED.store(true, SeqCst);
}

/// Pin numbers from the interrupt of the charger chip.
fn pmu_events() -> &'static Queue<i32> {
    // One slot: a second event while one waits needs no second read.
    static EVENTS: pm_hal::sync::Mutex<Option<&'static Queue<i32>>> = pm_hal::sync::Mutex::new(None);
    *EVENTS
        .lock()
        .get_or_insert_with(|| alloc::boxed::Box::leak(alloc::boxed::Box::new(Queue::new(1).expect("PMU event queue"))))
}

fn handle_shipping_request() {
    if SHIPPING_REQUESTED.swap(false, SeqCst) {
        // Recheck on the owning task before doing any peripheral shutdown.
        power_state_update();
        if is_power_connected() {
            SHIPPING_ERROR.store(true, SeqCst);
        } else {
            SHUTDOWN_INITIATED.store(true, SeqCst);
            enter_sleep_internal(true);
        }
    }
}

const POWER_MANAGEMENT_MAX_DELAY_US: i64 = 1000 * 1000;
/// Force-shutdown escape hatch: raw GPIO poll, independent of the button
/// driver / timers / UI, so a wedged firmware can always be powered off.
const FORCE_SLEEP_HOLD_US: i64 = 10 * 1000 * 1000;

fn power_management_task() {
    let mut last_time = 0;
    let mut force_sleep_hold_start = 0;

    // If this task ever hangs, nothing could act on the shutdown flag and the
    // remote could not be turned off - panic and reboot instead.
    check(task::wdt_add());

    loop {
        task::wdt_reset();
        handle_shipping_request();

        if SHUTDOWN_INITIATED.load(SeqCst) {
            logi!(TAG, "Shutdown initiated. Entering sleep.");
            enter_sleep_internal(false);
        }

        // If the button driver or UI is wedged, the normal long-press path never
        // sets the shutdown flag - a sustained raw hold forces shutdown anyway.
        if get_button_pressed() {
            if force_sleep_hold_start == 0 {
                force_sleep_hold_start = time::now_us();
            } else if time::now_us() - force_sleep_hold_start > FORCE_SLEEP_HOLD_US {
                logw!(TAG, "Button held for {} s. Forcing shutdown.", FORCE_SLEEP_HOLD_US / 1_000_000);
                enter_sleep_internal(false);
            }
        } else {
            force_sleep_hold_start = 0;
        }

        // Handle interrupts so we can react to power state changes almost immediately.
        if let Some(pmu_int) = deps().pmu_int {
            while let Some(pin) = pmu_events().receive(0) {
                if pin != pmu_int {
                    continue;
                }
                logd!(TAG, "PMU interrupt received on GPIO {pin}");
                let was_connected = is_power_connected();
                power_state_update();
                last_time = time::now_us();
                if is_power_connected() != was_connected {
                    dep::buzzer_set_tone(if is_power_connected() { NOTE_SUCCESS } else { NOTE_ERROR }, 300);
                }
            }
        }

        let now = time::now_us();
        if now - last_time > POWER_MANAGEMENT_MAX_DELAY_US {
            power_state_update();
            last_time = now;
        }

        let voltage = dep::stats_snapshot().remote_battery_voltage;
        if voltage < board::MIN_BATTERY_VOLTAGE && !is_power_connected() {
            logw!(TAG, "Battery voltage too low: {voltage} mV");
            dep::buzzer_set_tone(NOTE_ERROR, ERROR_NOTE_DURATION as i32);
            task::delay_ms(ERROR_NOTE_DURATION); // Allow time for the note to play.
            dep::enter_protection_mode();
        }

        task::delay_ms(100);
    }
}

/// Returns only for a newly connected charger; else the remote sleeps again.
fn check_pmu_should_wake(pmu_int: i32, last_powered: bool) {
    await_pmu_int_reset(pmu_int);
    power_state_update();
    let powered = is_power_connected();
    // Only a new cable wakes the UI; charge-status/fault IRQs must preserve power-off.
    if powered && !last_powered {
        WOKE_FOR_CHARGING.store(true, SeqCst);
        dep::buzzer_set_tone(NOTE_SUCCESS, PMU_INT_NOTE_DURATION as i32);
        return; // Input power is good - continue to the charge screen.
    }
    if powered && last_powered {
        logi!(TAG, "Ignoring charger interrupt: USB was already connected before sleep");
        SUPPRESS_SLEEP_FEEDBACK.store(true, SeqCst);
    }
    if !powered && last_powered {
        dep::buzzer_set_tone(NOTE_ERROR, PMU_INT_NOTE_DURATION as i32);
        task::delay_ms(PMU_INT_NOTE_DURATION); // Allow time for the note to play.
    }
    enter_sleep_internal(false)
}

pub fn power_management_init() {
    start_power_management();
    let config = TaskConfig { name: c"power_management_task", stack: 4 * 1024, priority: 2, core: None };
    check(task::spawn(config, power_management_task).map(|_| ()));
}
/// Starts the charger, and sleeps again after a wake that was not meant.
fn start_power_management() {
    let power_was_connected = is_power_connected();
    check(dep::charge_driver_init());
    dep::charge_time_init();
    sleep_timer_init(sleep_timer_expired);
    task::delay_ms(50); // Allow time for peripherals to initialize.
    let causes = sleep::wakeup_causes();
    let wake_pins = sleep::ext1_wakeup_status();
    power_state_update();

    logi!(TAG, "Wake-up sources: {causes:#x}");
    let ext1 = causes & wakeup::EXT1 != 0;
    let button = dep::settings_get_pins().btn1_gpio as i32;
    let pmu_wake = deps().pmu_int.filter(|pin| causes & wakeup::EXT0 != 0 || ext1 && has_pin(wake_pins, *pin));
    // A deliberate button wake takes priority over a simultaneous PMU interrupt.
    if ext1 && dep::input_pins_button_enabled() && has_pin(wake_pins, button) {
        logi!(TAG, "Woken up by power button.");
        if !check_button_press() {
            enter_sleep_internal(false);
        }
    } else if let Some(pmu_int) = pmu_wake {
        logi!(TAG, "Woken up by PMU interrupt.");
        check_pmu_should_wake(pmu_int, power_was_connected);
    } else if ext1 {
        enter_sleep_internal(false);
    } else {
        logi!(TAG, "Not a deep sleep wakeup or other wake-up sources.");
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

    if let Some(pmu_int) = deps().pmu_int {
        let _ = gpio::config(pmu_int, Mode::Input, Pull::Up, Edge::Falling);
        let events = pmu_events();
        let _ = gpio::isr_add(pmu_int, move || {
            let _ = events.send_from_isr(pmu_int);
        });
    }
}

/// Test controls: replaceable dependencies and the private steps.
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    pub(super) static DEPS: pm_hal::sync::Critical<Deps> = pm_hal::sync::Critical::new(REAL);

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
    }
    pub fn real_deps() -> Deps {
        REAL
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
    pub fn check_pmu_should_wake(pmu_int: i32, last_powered: bool) {
        super::check_pmu_should_wake(pmu_int, last_powered);
    }
    pub fn enter_sleep_internal(shipping: bool) {
        super::enter_sleep_internal(shipping)
    }
    pub fn handle_shipping_request() {
        super::handle_shipping_request();
    }
    pub fn init_without_task() {
        start_power_management();
    }
    pub fn power_management_task() {
        super::power_management_task()
    }
}
