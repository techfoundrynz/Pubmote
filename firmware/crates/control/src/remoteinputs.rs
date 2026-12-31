//! The stick and the button. The stick is part of the vehicle control path.
use crate::{
    events,
    input_router::{InputAction, input_router_dispatch, input_router_is_claimed},
};
use alloc::format;
use core::{
    ffi::CStr,
    future::pending,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use embassy_futures::select::{Either3, select3};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex, signal::Signal};
use embassy_time::{Duration, Instant, Ticker, Timer};
use pm_board as board;
use pm_core::haptic::HapticFeedbackPattern;
use pm_core::{
    button::{Button, Event, SHORT_PRESS_MS, TICK_MS},
    stick::{AxisCalibration, convert_adc_to_axis},
    stick_guard::StickGuard,
};
use pm_hal::{
    AdcUnit, Edge, EspErr, Mode, Pull, adc, exec, gpio, loge, logi, logw, sleep, sync::Critical, task::Wdt, time,
};
use pm_settings::input_pins::{input_pins_validate, settings_save_input_pins};
use pm_settings::{
    input_state::settings_reset_calibration,
    state::{settings_get_calibration, settings_get_device, settings_get_pins, settings_publish_input},
    types::{DoublePressAction, INPUT_PIN_DISABLED, InputPinSettings},
};

pub use alloc::string::String;
pub use pm_core::input_types::RemoteData;

const TAG: &CStr = c"PUBMOTE-REMOTEINPUTS";

/// Raw ADC values.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct JoystickData {
    pub x: u16,
    pub y: u16,
}
static REMOTE_DATA: Critical<RemoteData> =
    Critical::new(RemoteData { js_y: 0.0, js_x: 0.0, bt_c: false, bt_z: false, is_rev: false });
static JOYSTICK_DATA: Critical<JoystickData> = Critical::new(JoystickData { x: 0, y: 0 });

/// Latest values for the board.
pub fn remote_data() -> RemoteData {
    REMOTE_DATA.get()
}
/// Latest raw ADC values.
pub fn joystick_data() -> JoystickData {
    JOYSTICK_DATA.get()
}

pub fn input_pins_x_enabled() -> bool {
    settings_get_pins().js_x_gpio > INPUT_PIN_DISABLED
}
pub fn input_pins_y_enabled() -> bool {
    settings_get_pins().js_y_gpio > INPUT_PIN_DISABLED
}
pub fn input_pins_joystick_enabled() -> bool {
    input_pins_x_enabled() || input_pins_y_enabled()
}
pub fn input_pins_button_enabled() -> bool {
    settings_get_pins().btn1_gpio > INPUT_PIN_DISABLED
}

// ─── Stick ───────────────────────────────────────────────────────────────────

/// `STICK_SHOULD_RUN` requests a stop; the task clears `STICK_RUNNING` as it ends.
static STICK_SHOULD_RUN: AtomicBool = AtomicBool::new(false);
static STICK_RUNNING: AtomicBool = AtomicBool::new(false);
static STICK_START: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static STICK_STOPPED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

type AdcInput = (AdcUnit, i32);

/// The ADC channel of an axis that has a pin.
fn resolve_axis(gpio: i8) -> Option<AdcInput> {
    if gpio <= INPUT_PIN_DISABLED {
        return None;
    }
    let input = adc::channel_of(gpio as i32);
    if input.is_none() {
        loge!(TAG, "GPIO {} is not an ADC input", gpio);
    }
    input
}
fn config_axis(input: Option<AdcInput>, name: &str) -> Option<AdcInput> {
    let (unit, channel) = input?;
    if adc::config_channel(unit, channel).is_err() {
        loge!(TAG, "Failed to configure {} axis channel", name);
        return None;
    }
    input
}
enum Reading {
    /// No new value: the axis has no pin, or a read failed a short time ago.
    Hold,
    Value(i32),
    /// Reads have failed for too long, so the last value may be wrong.
    Stale,
}
fn read_axis(input: Option<AdcInput>, name: &str, guard: &mut StickGuard, now_ms: i64) -> Reading {
    let Some((unit, channel)) = input else { return Reading::Hold };
    match adc::read(unit, channel) {
        Ok(value) => {
            guard.read_ok();
            Reading::Value(value)
        }
        Err(e) => {
            loge!(TAG, "Error reading {} axis: {}", name, e.0);
            if guard.read_failed(now_ms) { Reading::Hold } else { Reading::Stale }
        }
    }
}

/// Permanent, on `Control`. Samples the stick from `thumbstick_start` to `thumbstick_stop`. `activity` runs after
/// every change, to start the auto-off time again.
pub async fn thumbstick_task(activity: fn()) {
    loop {
        STICK_START.wait().await;
        sample_stick(activity).await;
        STICK_RUNNING.store(false, SeqCst);
        STICK_STOPPED.signal(());
    }
}
/// Keeps the old value when both compare equal, so that a zero keeps its sign in the packets.
fn store_if_changed(stored: &mut f32, axis: f32) -> bool {
    let changed = axis != *stored;
    if changed {
        *stored = axis;
    }
    changed
}
/// The stick while `thumbstick_task` samples it. Both users are on `Control` and never await while they hold the lock.
static STICK: Mutex<CriticalSectionRawMutex, Option<Stick>> = Mutex::new(None);

struct Stick {
    x: Option<AdcInput>,
    y: Option<AdcInput>,
    x_guard: StickGuard,
    y_guard: StickGuard,
    activity: fn(),
}
impl Stick {
    /// Reads both axes into `REMOTE_DATA`.
    fn sample(&mut self) {
        let now_ms = time::now_ms();
        let mut changed = false;
        let c = settings_get_calibration();

        match read_axis(self.x, "X", &mut self.x_guard, now_ms) {
            Reading::Value(value) => {
                JOYSTICK_DATA.with(|j| j.x = value as u16);
                let calibration = AxisCalibration {
                    min: c.x_min as i16 as i32,
                    mid: c.x_center as i16 as i32,
                    max: c.x_max as i16 as i32,
                    deadband: c.deadband as i16 as i32,
                    expo: c.expo,
                    invert: c.invert_x,
                };
                let axis = convert_adc_to_axis(value, &calibration);
                changed |= REMOTE_DATA.with(|r| store_if_changed(&mut r.js_x, axis));
            }
            Reading::Stale => REMOTE_DATA.with(|r| r.js_x = 0.0),
            Reading::Hold => {}
        }
        match read_axis(self.y, "Y", &mut self.y_guard, now_ms) {
            Reading::Value(value) => {
                JOYSTICK_DATA.with(|j| j.y = value as u16);
                let calibration = AxisCalibration {
                    min: c.y_min as i16 as i32,
                    mid: c.y_center as i16 as i32,
                    max: c.y_max as i16 as i32,
                    deadband: c.deadband as i16 as i32,
                    expo: c.expo,
                    invert: c.invert_y,
                };
                let axis = convert_adc_to_axis(value, &calibration);
                changed |= REMOTE_DATA.with(|r| store_if_changed(&mut r.js_y, axis));
            }
            Reading::Stale => REMOTE_DATA.with(|r| r.js_y = 0.0),
            Reading::Hold => {}
        }
        if changed {
            (self.activity)();
        }
    }
}
/// Reads the stick now, for a packet that is about to go out. Without it the position would be up to one sampling
/// period old. Does nothing while the stick is not sampled.
pub fn thumbstick_sample_now() {
    if let Ok(mut stick) = STICK.try_lock()
        && let Some(stick) = stick.as_mut()
    {
        stick.sample();
    }
}
async fn sample_stick(activity: fn()) {
    // Read once: input_pins_apply() starts this again to change the assignment
    let pins = settings_get_pins();
    let (x, y) = (resolve_axis(pins.js_x_gpio), resolve_axis(pins.js_y_gpio));
    let (x, y) = (config_axis(x, "X"), config_axis(y, "Y"));
    let (x_guard, y_guard) = (StickGuard::default(), StickGuard::default());
    *STICK.lock().await = Some(Stick { x, y, x_guard, y_guard, activity });

    // A stuck input task then resets the remote (recoverable) instead of
    // silently dropping control input
    let watchdog = Wdt::new(c"thumbstick_task");

    while STICK_SHOULD_RUN.load(SeqCst) {
        watchdog.feed();
        let start_ms = time::now_ms();
        thumbstick_sample_now();
        let elapsed = time::now_ms() - start_ms;
        let rate = board::INPUT_RATE_MS as i64;
        // Never skip the delay: the task would then starve the rest of core 0
        let ticks = if (0..rate).contains(&elapsed) { rate - elapsed } else { 1 };
        time::delay_ticks(ticks as u32).await;
    }
    // Before the pins change
    *STICK.lock().await = None;
    logi!(TAG, "Thumbstick task ended");
}
fn thumbstick_start() {
    if !input_pins_joystick_enabled() {
        logi!(TAG, "No joystick axes configured - input task not started");
        return;
    }
    if STICK_RUNNING.swap(true, SeqCst) {
        logw!(TAG, "Thumbstick task already running");
        return;
    }
    STICK_SHOULD_RUN.store(true, SeqCst);
    STICK_START.signal(());
}
/// Waits for the end of the sampling, at most one period. Then the stick is neutral.
async fn thumbstick_stop() {
    STICK_SHOULD_RUN.store(false, SeqCst);
    if !STICK_RUNNING.load(SeqCst) {
        return;
    }
    STICK_STOPPED.wait().await;
    REMOTE_DATA.with(|r| (r.js_x, r.js_y) = (0.0, 0.0));
}
pub fn thumbstick_init() {
    thumbstick_start();
}

// ─── Button ──────────────────────────────────────────────────────────────────

pm_core::c_enum! { pub enum ButtonEvent { Down = 0, Up = 1, LongPressHold = 2, } }
/// Power management only; screens use the input router. Returns true if it handled the event.
pub type ButtonCallback = fn() -> bool;
static CALLBACKS: Critical<[Option<ButtonCallback>; ButtonEvent::COUNT]> = Critical::new([None; ButtonEvent::COUNT]);

pub fn register_primary_button_cb(event: ButtonEvent, cb: ButtonCallback) {
    CALLBACKS.with(|c| c[event as usize] = Some(cb));
}
pub fn unregister_primary_button_cb(event: ButtonEvent) {
    CALLBACKS.with(|c| c[event as usize] = None);
}
/// Called without the lock, so a callback may register or unregister.
fn run_callback(event: ButtonEvent) -> bool {
    CALLBACKS.get()[event as usize].is_some_and(|cb| cb())
}

/// What the button needs from other modules.
#[derive(Clone, Copy)]
pub struct ButtonHooks {
    /// The remote is in use.
    pub activity: fn(),
    /// Plays a vibration.
    pub vibrate: fn(HapticFeedbackPattern),
    /// A single click, for the UI.
    pub activate: fn(),
    /// The press (true) and the release of a click that need not wait for a double click, for the UI.
    pub activate_edge: fn(bool),
}

/// A press starting within the double-click window of a release, held this long, is a
/// double-hold. Kept well short of the long press, which powers off.
const DOUBLE_HOLD: Duration = Duration::from_millis(400);

struct PrimaryButton {
    hooks: ButtonHooks,
    /// Return goes out on the press edge unless double-press is claimed, as a single click waits
    /// out the double-click window.
    click_consumed: bool,
    activate_held: bool,
    double_hold_at: Option<Instant>,
    last_release_us: i64,
}
impl PrimaryButton {
    fn handle(&mut self, event: Event) {
        match event {
            Event::PressDown => self.down(),
            Event::PressUp => self.up(),
            Event::SingleClick => {
                logi!(TAG, "BUTTON SINGLE CLICK");
                (self.hooks.activity)();
                if !self.click_consumed {
                    (self.hooks.activate)();
                }
            }
            Event::DoubleClick => {
                logi!(TAG, "BUTTON DOUBLE CLICK");
                (self.hooks.activity)();
                input_router_dispatch(InputAction::DoublePress);
            }
            Event::LongPressHold => {
                logi!(TAG, "BUTTON LONG PRESS HOLD");
                if !run_callback(ButtonEvent::LongPressHold) {
                    (self.hooks.activity)();
                }
            }
        }
    }
    fn down(&mut self) {
        logi!(TAG, "BUTTON DOWN");
        let handled = run_callback(ButtonEvent::Down);
        (self.hooks.vibrate)(HapticFeedbackPattern::SingleClick);
        if !handled {
            REMOTE_DATA.with(|r| r.bt_c = true);
        }
        self.click_consumed = handled || !input_router_is_claimed(InputAction::DoublePress);

        let second = !handled && time::now_us() - self.last_release_us <= SHORT_PRESS_MS as i64 * 1000;
        if second && input_router_is_claimed(InputAction::DoubleHold) {
            self.double_hold_at = Some(Instant::now() + DOUBLE_HOLD);
        }
        if second && settings_get_device().double_press_action == DoublePressAction::Horn {
            // The board sounds the horn while this is set.
            REMOTE_DATA.with(|r| r.bt_z = true);
        }
        if !handled && self.click_consumed {
            self.activate_held = true;
            (self.hooks.activate_edge)(true);
        }
    }
    fn up(&mut self) {
        logi!(TAG, "BUTTON UP");
        if !run_callback(ButtonEvent::Up) {
            REMOTE_DATA.with(|r| r.bt_c = false);
        }
        REMOTE_DATA.with(|r| r.bt_z = false);
        self.last_release_us = time::now_us();
        self.double_hold_at = None;
        if core::mem::take(&mut self.activate_held) {
            (self.hooks.activate_edge)(false);
        }
    }
    async fn double_hold_due(&self) {
        match self.double_hold_at {
            Some(at) => Timer::at(at).await,
            None => pending().await,
        }
    }
    fn double_hold(&mut self) {
        self.double_hold_at = None;
        if input_router_dispatch(InputAction::DoubleHold) {
            (self.hooks.vibrate)(HapticFeedbackPattern::SoftBuzz);
        }
    }
}

struct Sampling {
    pin: i32,
    active_level: bool,
    button: Button,
    ticker: Ticker,
}
impl Sampling {
    async fn next(this: &mut Option<Self>) -> Option<Event> {
        let Some(s) = this else { return pending().await };
        s.ticker.next().await;
        s.button.tick(gpio::level(s.pin) == s.active_level)
    }
}
/// The pin and the active level, or `None` to stop.
static BUTTON_CHANGE: Signal<CriticalSectionRawMutex, Option<(i32, bool)>> = Signal::new();
static BUTTON_STOPPED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static BUTTON_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Permanent, on `System`. Samples the button every 5 ms from `buttons_init` to `buttons_deinit`, and runs the
/// callbacks.
pub async fn buttons_task(hooks: ButtonHooks) {
    let mut primary =
        PrimaryButton { hooks, click_consumed: false, activate_held: false, double_hold_at: None, last_release_us: 0 };
    let mut sampling = None;
    loop {
        // The sample comes first when both are due, because a release then still cancels the double-hold.
        match select3(BUTTON_CHANGE.wait(), Sampling::next(&mut sampling), primary.double_hold_due()).await {
            Either3::First(None) => {
                sampling = None;
                BUTTON_STOPPED.signal(());
            }
            Either3::First(Some((pin, active_level))) => {
                let ticker = Ticker::every(Duration::from_millis(TICK_MS as u64));
                sampling = Some(Sampling { pin, active_level, button: Button::new(), ticker });
            }
            Either3::Second(Some(event)) => primary.handle(event),
            Either3::Second(None) => {}
            Either3::Third(()) => primary.double_hold(),
        }
    }
}
pub fn buttons_init() {
    let pins = settings_get_pins();
    if pins.btn1_gpio <= INPUT_PIN_DISABLED {
        logw!(TAG, "No primary button configured - power off and wake are unavailable");
        return;
    }
    if BUTTON_ACTIVE.swap(true, SeqCst) {
        logw!(TAG, "Initialize called with existing button config. Please deinit before calling init");
        return;
    }
    let pin = pins.btn1_gpio as i32;
    let active_level = pins.btn1_active_level != 0;
    // app_main finishes ULP sampling before releasing the button's RTC configuration.
    if gpio::is_rtc(pin) {
        gpio::hold(pin, false);
    }
    let pull = if active_level { Pull::Down } else { Pull::Up };
    if gpio::config(pin, Mode::Input, pull, Edge::None).is_err() {
        loge!(TAG, "Button create failed");
    }
    logi!(c"button", "IoT Button Version: 4.2.1");
    BUTTON_CHANGE.signal(Some((pin, active_level)));
}
pub async fn buttons_deinit() {
    if !BUTTON_ACTIVE.swap(false, SeqCst) {
        return;
    }
    BUTTON_CHANGE.signal(None);
    BUTTON_STOPPED.wait().await;
    gpio::reset_pin(settings_get_pins().btn1_gpio as i32);
}

// ─── Runtime input pin mapping ───────────────────────────────────────────────

/// Releases a pad an input no longer uses.
fn release_unused_pin(gpio: i8, pins: &InputPinSettings) {
    if gpio <= INPUT_PIN_DISABLED || [pins.js_x_gpio, pins.js_y_gpio, pins.btn1_gpio].contains(&gpio) {
        return;
    }
    logi!(TAG, "Releasing GPIO {}", gpio);
    if gpio::is_rtc(gpio as i32) {
        // enable_wake() sets these pulls, and reset_pin can't reach them.
        sleep::rtc_pull(gpio as i32, Pull::None);
    }
    gpio::reset_pin(gpio as i32);
}
/// Validates, saves and applies live: the inputs start again, no reboot needed. Do not drop the future before
/// its end, or the inputs stay off.
pub async fn input_pins_apply(pins: &InputPinSettings) -> Result<(), (EspErr, String)> {
    static LOCK: Mutex<CriticalSectionRawMutex, ()> = Mutex::new(());
    let _guard = LOCK.lock().await;
    input_pins_validate(pins)?;
    let previous = settings_get_pins();
    if previous == *pins {
        logi!(TAG, "Input pins unchanged");
        return Ok(());
    }

    // Persist before replacing the live inputs so a failed write can be retried.
    let saved = *pins;
    exec::on_worker(move || settings_save_input_pins(&saved))
        .await
        .map_err(|e| (e, format!("Could not save input pins: {}", e.name())))?;

    logi!(
        TAG,
        "Applying input pins: js_x={} js_y={} btn={} (level {})",
        pins.js_x_gpio,
        pins.js_y_gpio,
        pins.btn1_gpio,
        pins.btn1_active_level
    );
    thumbstick_stop().await;
    buttons_deinit().await;

    for gpio in [previous.js_x_gpio, previous.js_y_gpio, previous.btn1_gpio] {
        release_unused_pin(gpio, pins);
    }

    // A moved axis has a different resting range, so its calibration is stale
    let mut calibration = settings_get_calibration();
    let (x_moved, y_moved) = (previous.js_x_gpio != pins.js_x_gpio, previous.js_y_gpio != pins.js_y_gpio);
    settings_reset_calibration(&mut calibration, x_moved, y_moved);
    settings_publish_input(pins, &calibration);

    buttons_init();
    thumbstick_start();
    events::inputs_changed();
    Ok(())
}
/// Test controls.
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    /// As if the stick and the button had been read.
    pub fn set_remote_data(data: RemoteData) {
        REMOTE_DATA.set(data);
    }
    /// The state after a restart.
    pub fn reset() {
        set_remote_data(RemoteData::default());
        JOYSTICK_DATA.set(JoystickData::default());
        for flag in [&STICK_SHOULD_RUN, &STICK_RUNNING, &BUTTON_ACTIVE] {
            flag.store(false, SeqCst);
        }
        for signal in [&STICK_START, &STICK_STOPPED, &BUTTON_STOPPED] {
            signal.reset();
        }
        BUTTON_CHANGE.reset();
        *STICK.try_lock().unwrap() = None;
        CALLBACKS.set([None; ButtonEvent::COUNT]);
    }
    pub async fn thumbstick_stop() {
        super::thumbstick_stop().await
    }
}
