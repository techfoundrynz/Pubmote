//! The Stats page: shows the telemetry of the board, and dims the display by the pose of the remote.
use crate::screens::ui_access::{global, on_ui, open_screen, set_screen};
use crate::{
    display::*,
    screens::{board_lights_screen::show_board_lights, charge_screen::charge_screen_finish_boot},
    ui::{screen_status::is_stats_screen_active, slint_window::get_slint_window},
    ui_operation::*,
};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::SeqCst},
};
use pm_board::IMU_ENABLED;
use pm_control::{
    bms::bms_available,
    connection::{ConnectionState, connection_get_state},
    input_router::*,
    receiver::RSSI_NONE,
    stats::*,
};
use pm_core::cformat::{Text, Value, printf};
use pm_core::{
    conversion_utils::{convert_c_to_f, convert_km_to_mi, convert_kph_to_mph},
    gauge::{Gauge, speed_digit},
    imu::brightness_switch::BrightnessSwitch,
    telemetry_types::*,
};
use pm_hal::{sync::Critical, time};
use pm_services::{
    imu::{ImuGesture, imu_register_gesture_callback, imu_unregister_gesture_callback},
    preferences::save_device_settings,
    restart::take_pairing_request,
    sleep_timer::reset_sleep_timer,
};
use pm_settings::{
    dimming::{pose_brightness_hbm, pose_brightness_level},
    records::is_pocket_mode_enabled,
    state::*,
    types::*,
};
use pm_ui::{
    Haptics, Screen, UiState,
    slint::{ComponentHandle, SharedString, platform::Key, platform::WindowEvent},
};

const TAG: &CStr = c"PUBMOTE-STATS_SCREEN";
static POSE_BRIGHTNESS_SWITCH: Critical<BrightnessSwitch> =
    Critical::new(BrightnessSwitch { changed_ms: 0, initialized: false });
/// UI task only.
static STATS_RAISED: AtomicBool = AtomicBool::new(false);
static STATS_SESSION: AtomicU32 = AtomicU32::new(0);

/// An `f32` that several tasks may use.
struct SharedF32(AtomicU32);
impl SharedF32 {
    const fn new(value: f32) -> Self {
        SharedF32(AtomicU32::new(value.to_bits()))
    }
    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(SeqCst))
    }
    fn set(&self, value: f32) {
        self.0.store(value.to_bits(), SeqCst);
    }
}
static MAX_SPEED: SharedF32 = SharedF32::new(40.0);
static LAST_SPEED_FRACTION: SharedF32 = SharedF32::new(-1.0);
static LAST_UTILIZATION_FRACTION: SharedF32 = SharedF32::new(-1.0);

// The dials are full-screen-sized items and Slint tracks dirty regions per item
// bounding box, so any change to an arc's value repaints most of the panel. At 466px
// across with a 260deg sweep, one degree of arc is only ~4px of travel, so telemetry
// jitter far below that buys a full repaint while being invisible.
//
// Quantise to 1/256 - just over a degree - and only push when the arc would actually
// move. The quantised value is what gets pushed, so the arc also lands on stable
// positions rather than drifting sub-pixel.
const ARC_QUANT_STEPS: f32 = 256.0;

/// The new quantised fraction, only if it moved.
fn arc_fraction_moved(value: f32, last: &SharedF32) -> Option<f32> {
    let quantised = libm::roundf(value.clamp(0.0, 1.0) * ARC_QUANT_STEPS) / ARC_QUANT_STEPS;
    if quantised == last.get() {
        return None;
    }
    last.set(quantised);
    Some(quantised)
}

/// printf keeps the sign of anything that rounds to zero, so a reading a hair below it - which is
/// where the board parks speed, temps and trip at rest - prints as "-0.0". `threshold` is half the
/// last displayed digit, i.e. the point below which the sign is the only thing left.
fn snap_zero(value: f32, threshold: f32) -> f32 {
    if libm::fabsf(value) < threshold { 0.0 } else { value }
}

fn connection_state_label(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::Connected => "Connected",
        ConnectionState::Connecting => "Connecting",
        ConnectionState::Reconnecting => "Reconnecting",
        ConnectionState::Disconnected => "Disconnected",
    }
}

/// A speed in the unit of the user.
fn format_speed(speed: f32) -> Text<16> {
    let speed = snap_zero(speed, 0.05);
    printf(if speed_digit(speed) == 1.0 { "%.0f" } else { "%.1f" }, Value::Float(speed.into()))
}

/// What the Stats screen shows for one reading.
pub struct StatsText {
    pub speed: Text<16>,
    pub speed_unit: &'static str,
    pub board_battery: Text<32>,
    pub secondary_value: Text<32>,
    pub secondary_label: &'static str,
}
/// The texts for one reading, in the units of the user.
pub fn stats_format(telemetry: &RemoteStats, preferences: &DeviceSettings) -> StatsText {
    let imperial = preferences.distance_units == DistanceUnits::Imperial;
    let float = |value: f32| Value::Float(value.into());

    let speed = if imperial { convert_kph_to_mph(telemetry.speed) } else { telemetry.speed };

    let board_battery = match preferences.battery_display {
        BatteryDisplay::Voltage => printf("%.1fV", float(telemetry.battery_voltage)),
        BatteryDisplay::Percent => Text::new(format_args!("{}%", telemetry.battery_percentage)),
    };

    let (secondary_value, secondary_label) = match preferences.secondary_stat_display {
        SecondaryStat::Duty => (Text::new(format_args!("{}%", telemetry.duty_cycle)), "DUTY"),
        SecondaryStat::Temps => {
            let fahrenheit = preferences.temp_units == TempUnits::Fahrenheit;
            let show = |celsius| -> Text<32> {
                let value = snap_zero(if fahrenheit { convert_c_to_f(celsius) } else { celsius }, 0.5);
                printf(if fahrenheit { "%.0fF" } else { "%.0fC" }, float(value))
            };
            let (motor, controller) = (show(telemetry.motor_temp), show(telemetry.controller_temp));
            (Text::new(format_args!("{motor}|{controller}")), "TEMP")
        }
        SecondaryStat::Distance => {
            let km = telemetry.trip_distance / 1000.0;
            let distance = snap_zero(if imperial { convert_km_to_mi(km) } else { km }, 0.05);
            (printf(if imperial { "%.1fmi" } else { "%.1fkm" }, float(distance)), "TRIP")
        }
    };
    StatsText {
        speed: format_speed(speed),
        speed_unit: if imperial { "MPH" } else { "KPH" },
        board_battery,
        secondary_value,
        secondary_label,
    }
}

/// Adaptive frame dropper: prevents event queue saturation.
static UI_UPDATE_PENDING: AtomicBool = AtomicBool::new(false);
/// The reading that the pending update shows. Kept here so that the event has no data and posting it needs no
/// allocation.
static NEXT_UPDATE: Critical<Option<StatsUpdate>> = Critical::new(None);
#[derive(Clone, Copy)]
struct StatsUpdate {
    telemetry: RemoteStats,
    gauge: Gauge,
    preferences: DeviceSettings,
    connection: ConnectionState,
    pocket_mode: bool,
}

static GAUGE: Critical<Gauge> = Critical::new(Gauge::NEW);

/// Stats update callback. Runs on the task that received the data, so it only takes a snapshot.
pub fn stats_update_screen_display() {
    if !crate::ui::slint_window::ui_display_ready() {
        return;
    }
    let telemetry = stats_snapshot();
    let preferences = settings_get_device();
    let connection = connection_get_state();
    // Also for a frame that is dropped below, so that a short peak is not lost.
    let gauge = GAUGE.with(|gauge| {
        // Without a link there is no next sample that would finish a movement.
        if connection != ConnectionState::Connected {
            *gauge = Gauge::NEW;
        }
        let imperial = preferences.distance_units == DistanceUnits::Imperial;
        gauge.update(stats_utilization(&telemetry), telemetry.speed, imperial, time::now_us());
        *gauge
    });

    // Drop the frame if the UI event loop is still processing the last update.
    // This automatically limits the framerate to exactly what the ESP32 can handle,
    // preventing queue growth, memory exhaustion, and touch lag.
    static DROPPED_UPDATES: AtomicI32 = AtomicI32::new(0);
    if UI_UPDATE_PENDING.swap(true, SeqCst) {
        if DROPPED_UPDATES.fetch_add(1, SeqCst) + 1 == 5 {
            pm_hal::logw!(TAG, "stats updates dropped: UI event loop not draining");
        }
        return;
    }
    DROPPED_UPDATES.store(0, SeqCst);

    NEXT_UPDATE.set(Some(StatsUpdate {
        telemetry,
        gauge,
        preferences,
        connection,
        pocket_mode: is_pocket_mode_enabled(),
    }));
    on_ui(|ui| {
        UI_UPDATE_PENDING.store(false, SeqCst);
        if let Some(update) = NEXT_UPDATE.with(Option::take) {
            show_stats(&ui.global(), &update);
        }
    });
}

/// Sets a text property. An equal text is not copied again.
macro_rules! set_text {
    ($state:ident, $get:ident, $set:ident, $text:expr) => {
        let text: &str = $text;
        if $state.$get() != text {
            $state.$set(text.into());
        }
    };
}
fn show_stats(state: &UiState, update: &StatsUpdate) {
    let StatsUpdate { telemetry, gauge, preferences, .. } = update;
    update_stats_brightness(false);

    if gauge.speed > MAX_SPEED.get() {
        MAX_SPEED.set(gauge.speed);
    }
    let speed_fraction = gauge.speed / MAX_SPEED.get();
    let utilization_fraction = gauge.utilization / 100.0;
    let text = stats_format(telemetry, preferences);

    let switch = SwitchState::from_raw(telemetry.switch_state);
    let connected = update.connection == ConnectionState::Connected;
    let board_state_message = match BoardState::from_raw(telemetry.state) {
        _ if !connected => "",
        Some(BoardState::RunningFlywheel) => "FLYWHEEL",
        Some(BoardState::RunningTiltback) => "TILTBACK",
        Some(BoardState::RunningWheelslip) => "WHEELSLIP",
        Some(BoardState::RunningUpsidedown) => "UPSIDEDOWN",
        _ => "",
    };

    set_text!(state, get_speed, set_speed, &format_speed(gauge.shown_speed));
    set_text!(state, get_speed_unit, set_speed_unit, text.speed_unit);
    if let Some(fraction) = arc_fraction_moved(speed_fraction, &LAST_SPEED_FRACTION) {
        state.set_speed_fraction(fraction);
    }
    if let Some(fraction) = arc_fraction_moved(utilization_fraction, &LAST_UTILIZATION_FRACTION) {
        state.set_utilization_fraction(fraction);
    }
    state.set_left_pad(matches!(switch, Some(SwitchState::Left | SwitchState::Both)));
    state.set_right_pad(matches!(switch, Some(SwitchState::Right | SwitchState::Both)));
    state.set_remote_battery(telemetry.remote_battery_percentage.into());
    use RemoteChargeState::*;
    state.set_remote_charging(matches!(telemetry.charge_state, Charging | SlowWarm | Done));
    state.set_is_connected(connected);
    state.set_connection_state(connection_get_state() as i32);
    set_text!(state, get_connection_state_label, set_connection_state_label, connection_state_label(update.connection));
    set_text!(state, get_secondary_stat_left_value, set_secondary_stat_left_value, &text.secondary_value);
    set_text!(state, get_secondary_stat_left_label, set_secondary_stat_left_label, text.secondary_label);
    set_text!(state, get_board_battery, set_board_battery, &text.board_battery);
    state.set_rssi(if connected { telemetry.signal_strength } else { RSSI_NONE });
    state.set_pocket_mode_active(update.pocket_mode);
    show_board_lights(state);
    set_text!(state, get_board_state_message, set_board_state_message, board_state_message);
    state.set_vehicle_type(telemetry.vehicle_type.into());
}

/// Double press follows the saved action.
fn double_press_handler() {
    dismiss_or_menu(settings_get_device().double_press_action == DoublePressAction::OpenMenu);
}
/// Overlays receive Escape/back. Without one, the menu opens if `open_menu` is set.
fn dismiss_or_menu(open_menu: bool) {
    on_ui(move |ui| {
        if ui_processing_active() {
            return;
        }
        let state = ui.global::<UiState>();
        if state.get_show_confirm_dialog()
            || state.get_calibration_prompt()
            || !state.get_boot_notice().is_empty()
            || !state.get_operation_error().is_empty()
        {
            let text = SharedString::from(Key::Escape);
            ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            ui.window().dispatch_event(WindowEvent::KeyReleased { text });
        } else if open_menu && state.get_screen() == Screen::Stats {
            state.set_screen(Screen::Menu);
        }
    });
}

fn next_secondary_stat() {
    let next = (settings_get_device().secondary_stat_display as i32 + 1) % SecondaryStat::COUNT as i32;
    if let Some(next) = SecondaryStat::from_raw(next) {
        settings_set_secondary_stat_display(next);
    }
    stats_update_screen_display();
    ui_save_quietly(save_device_settings);
}

fn follows_pose(preferences: &DeviceSettings) -> bool {
    preferences.dimming_mode != DimmingMode::Off || preferences.hbm_mode == HbmMode::Raised
}
fn update_stats_brightness(immediate: bool) {
    let Some(ui) = get_slint_window() else { return };
    let state = ui.global::<UiState>();
    if state.get_screen() != Screen::Stats {
        return;
    }
    let preferences = settings_get_device();
    let dialog = state.get_show_confirm_dialog() || ui_processing_active();
    let raised = STATS_RAISED.load(SeqCst);
    let (dimming, hbm_mode) = (preferences.dimming_mode, preferences.hbm_mode);
    let pocket = is_pocket_mode_enabled();
    let level = pose_brightness_level(dimming, preferences.bl_level, raised, pocket, dialog, IMU_ENABLED);
    let dimmed = level != preferences.bl_level;
    let hbm = !dimmed && pose_brightness_hbm(hbm_mode, raised, pocket, dialog, IMU_ENABLED, display_supports_hbm());
    // Dialogs, explicit setting changes and disabling dimming must restore normal
    // brightness immediately rather than waiting out the pose bounce guard.
    if immediate || dialog || pocket || !follows_pose(&preferences) {
        POSE_BRIGHTNESS_SWITCH.with(|s| s.reset());
    }
    // 256 represents panel HBM, outside the normal 0..255 brightness range.
    let current = if display_get_hbm() { 256 } else { u16::from(display_get_bl_level()) };
    let requested = if hbm { 256 } else { u16::from(level) };
    let now = (time::now_us() / 1000) as u64;
    if POSE_BRIGHTNESS_SWITCH.with(|s| s.should_change(current, requested, now))
        || (current == requested && display_get_bl_level() != level)
    {
        display_set_bl_level(level);
        if display_get_hbm() != hbm {
            display_set_hbm(hbm);
        }
    }
}

/// UI-task preference refresh; preserves current Stats pose and mode.
pub fn stats_screen_refresh_brightness() {
    update_stats_brightness(true);
}

fn apply_imu_pose(raised: bool) {
    STATS_RAISED.store(raised, SeqCst);
    update_stats_brightness(false);
    let dialog = global(|state| state.get_show_confirm_dialog()).unwrap_or(false);
    if raised && follows_pose(&settings_get_device()) && !is_pocket_mode_enabled() && !dialog && !ui_processing_active()
    {
        reset_sleep_timer();
    }
}

/// IMU callbacks run on the sensor worker. Apply display/UI policy on the
/// event loop and discard work queued before leaving the Stats screen.
pub fn handle_imu_gesture(gesture: ImuGesture) {
    if gesture == ImuGesture::DoubleTap {
        reset_sleep_timer();
        return;
    }
    if gesture != ImuGesture::Raised && gesture != ImuGesture::Lowered {
        return;
    }
    static LATEST_RAISED: AtomicBool = AtomicBool::new(false);
    static PENDING: AtomicBool = AtomicBool::new(false);
    let session = STATS_SESSION.load(SeqCst);
    LATEST_RAISED.store(gesture == ImuGesture::Raised, SeqCst);
    if PENDING.swap(true, SeqCst) {
        return;
    }
    crate::display::event_loop::invoke_from_event_loop(move || {
        PENDING.store(false, SeqCst);
        if session != STATS_SESSION.load(SeqCst) || !is_stats_screen_active() || get_slint_window().is_none() {
            return;
        }
        apply_imu_pose(LATEST_RAISED.load(SeqCst));
    });
}

pub fn setup_stats_properties() {
    STATS_SESSION.fetch_add(1, SeqCst);
    STATS_RAISED.store(false, SeqCst);
    POSE_BRIGHTNESS_SWITCH.with(|s| s.reset());
    update_stats_brightness(true);
    // The provisional lowered entry state must not delay the first real pose.
    POSE_BRIGHTNESS_SWITCH.with(|s| s.reset());
    UI_UPDATE_PENDING.store(false, SeqCst);
    GAUGE.set(Gauge::NEW);
    stats_register_update_cb(stats_update_screen_display);
    input_router_claim(InputAction::DoublePress, Some(double_press_handler), INPUT_ONCE);
    input_router_claim(InputAction::Menu, Some(|| dismiss_or_menu(true)), INPUT_ONCE);
    input_router_claim(
        InputAction::NextStat,
        Some(|| {
            on_ui(|_| {
                if is_stats_screen_active() && !ui_processing_active() {
                    next_secondary_stat();
                }
            })
        }),
        INPUT_ONCE,
    );
    // The stick is throttle here, not focus.
    input_router_claim(InputAction::StickUp, None, INPUT_ONCE);
    input_router_claim(InputAction::StickDown, None, INPUT_ONCE);
    input_router_claim(InputAction::StickLeft, None, INPUT_ONCE);
    input_router_claim(InputAction::StickRight, None, INPUT_ONCE);
    input_router_claim_board_forwarding();
    let _ = imu_register_gesture_callback(handle_imu_gesture);

    global(|state| {
        state.on_board_battery_clicked(|| {
            // Cycle board battery format.
            settings_set_battery_display(match settings_get_device().battery_display {
                BatteryDisplay::Percent => BatteryDisplay::Voltage,
                BatteryDisplay::Voltage => BatteryDisplay::Percent,
            });
            stats_update_screen_display();
            ui_save_quietly(save_device_settings);
        });
        state.on_board_battery_long_pressed(|| {
            if bms_available() {
                on_ui(|ui| ui.global::<Haptics>().invoke_hold());
                set_screen(Screen::Bms);
            }
        });
        state.on_secondary_stat_left_clicked(next_secondary_stat);
    });

    stats_update_screen_display();
}

pub fn teardown_stats_properties() {
    STATS_SESSION.fetch_add(1, SeqCst);
    ui_save_quietly_flush();
    stats_unregister_update_cb(stats_update_screen_display);
    let _ = imu_unregister_gesture_callback(handle_imu_gesture);
    display_set_hbm(settings_get_device().hbm_mode == HbmMode::Always);
    display_set_bl_level(settings_get_device().bl_level);
}

pub fn handle_splash_exit() {
    on_ui(|ui| {
        let state = ui.global::<UiState>();
        if state.get_screen() != Screen::Splash || !state.get_boot_ready() || !state.get_splash_minimum_elapsed() {
            return;
        }
        pm_hal::logi!(TAG, "Splash screen finished");
        if take_pairing_request() {
            state.set_screen(Screen::Pairing);
        }
        charge_screen_finish_boot();
        if state.get_screen() == Screen::Splash {
            state.set_screen(Screen::Stats);
        }
    });
}

pub fn handle_menu_back() {
    pm_hal::logi!(TAG, "Menu back pressed");
    open_screen(Screen::Stats);
}

pub fn handle_stats_swiped_down() {
    pm_hal::logi!(TAG, "Stats swiped down");
    open_screen(Screen::Menu);
}

/// Forgets the scale of the dials, for a test with a new window.
#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub fn reset() {
    GAUGE.set(Gauge::NEW);
    MAX_SPEED.set(40.0);
    LAST_SPEED_FRACTION.set(-1.0);
    LAST_UTILIZATION_FRACTION.set(-1.0);
}
