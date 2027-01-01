//! The charge page: opens for a new charger, blanks after 30 seconds and turns
//! the remote off when the cable that woke it is unplugged.
use crate::{
    display::{display_set_bl_level, display_set_hbm},
    ui::{screen_status::is_charge_screen_active, slint_window::get_slint_window},
    ui_operation::ui_processing_active,
};
use alloc::format;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use pm_control::{
    connection::{ConnectionState, connection_get_state},
    stats::stats_snapshot,
};
use pm_core::charge_screen_state::{ChargeScreenIdleState, ChargeScreenState};
use pm_core::telemetry_types::RemoteChargeState;
use pm_hal::{logi, sync::Critical, time};
use pm_services::{
    charge::charge_time::charge_time_remaining_seconds,
    imu::{ImuGesture, imu_register_gesture_callback, imu_unregister_gesture_callback},
    led::{LedChargingState, led_set_effect_charging},
    powermanagement::{enter_sleep, power_management_is_power_connected, power_management_woke_for_charging},
    sleep_timer::reset_sleep_timer,
};
use pm_settings::{state::settings_get_device, types::HbmMode};
use pm_ui::{Screen, UiState, slint, slint::ComponentHandle};

const TAG: &core::ffi::CStr = c"PUBMOTE-CHARGE_SCREEN";

/// UI task only.
struct State {
    return_screen: Screen,
    boot_complete: bool,
    last_powered: bool,
    display_idle: ChargeScreenIdleState,
    /// Created by the first UI poll, which happens after power management has
    /// accepted the wake.
    charge: Option<ChargeScreenState>,
}
static STATE: Critical<State> = Critical::new(State {
    return_screen: Screen::Stats,
    boot_complete: false,
    last_powered: false,
    display_idle: ChargeScreenIdleState::new(),
    charge: None,
});
/// Counts openings and closings, so queued gestures of an old page are dropped.
static CHARGE_SESSION: AtomicU32 = AtomicU32::new(0);

fn now_ms() -> u64 {
    time::now_ms() as u64
}
fn with_charge<R>(f: impl FnOnce(&mut ChargeScreenState) -> R) -> R {
    let charger_wake = power_management_woke_for_charging();
    STATE.with(|s| f(s.charge.get_or_insert_with(|| ChargeScreenState::new(charger_wake))))
}

fn restore_display_preferences() {
    let preferences = settings_get_device();
    display_set_bl_level(preferences.bl_level);
    display_set_hbm(preferences.hbm_mode == HbmMode::Always);
}
fn wake_charge_display(event_ms: u64) -> bool {
    // Ignore events queued before this screen became dark.
    if !STATE.with(|s| s.display_idle.wake_for_event(now_ms(), event_ms)) {
        return false;
    }
    restore_display_preferences();
    reset_sleep_timer();
    logi!(TAG, "Charge display awakened");
    true
}
/// Runs on the IMU task.
pub fn handle_charge_imu_gesture(gesture: ImuGesture) {
    if gesture != ImuGesture::Moved {
        return;
    }
    let session = CHARGE_SESSION.load(SeqCst);
    let event_ms = now_ms();
    let _ = slint::invoke_from_event_loop(move || {
        if session == CHARGE_SESSION.load(SeqCst) && is_charge_screen_active() && get_slint_window().is_some() {
            wake_charge_display(event_ms);
        }
    });
}
/// UI task only; preference refreshes must preserve a blanked charge page.
pub fn charge_screen_display_blanked() -> bool {
    STATE.with(|s| s.display_idle.is_blanked())
}
fn update_charging_led(state: RemoteChargeState) {
    led_set_effect_charging(match state {
        RemoteChargeState::Done => LedChargingState::Complete,
        RemoteChargeState::Charging | RemoteChargeState::SlowWarm => LedChargingState::Active,
        _ => LedChargingState::Powered,
    });
}

pub fn setup_charge_properties() {
    if let Some(window) = get_slint_window() {
        window.global::<UiState>().set_charge_current("".into());
        window.global::<UiState>().set_charge_time_estimate("".into());
    }
    CHARGE_SESSION.fetch_add(1, SeqCst);
    STATE.with(|s| s.display_idle.enter(now_ms()));
    let _ = imu_register_gesture_callback(handle_charge_imu_gesture);
    restore_display_preferences();
    update_charging_led(stats_snapshot().charge_state);
}
pub fn teardown_charge_properties() {
    let _ = imu_unregister_gesture_callback(handle_charge_imu_gesture);
    CHARGE_SESSION.fetch_add(1, SeqCst);
    STATE.with(|s| s.display_idle.exit());
    restore_display_preferences();
    led_set_effect_charging(LedChargingState::None);
}

/// "About 25 min remaining", or nothing for 0. Deliberately coarse: this is a
/// learned approximation, not a countdown.
pub fn charge_time_label(seconds: u32) -> alloc::string::String {
    if seconds == 0 {
        return Default::default();
    }
    let minutes = (seconds.wrapping_add(299) / 300) * 5;
    format!("About {minutes} min remaining")
}

/// UI task only, including the initial boot sample.
pub fn poll_charge_screen() {
    let Some(window) = get_slint_window() else { return };
    let powered = power_management_is_power_connected();
    if STATE.with(|s| core::mem::replace(&mut s.last_powered, powered)) != powered {
        logi!(TAG, "UI detected charger {}", if powered { "connection" } else { "disconnection" });
    }
    with_charge(|charge| charge.update(powered));
    let state = window.global::<UiState>();
    let screen = state.get_screen();
    // Leaving Stats releases board-control forwarding. Defer for the entire
    // control session, including connection/reconnection and idle telemetry.
    let board_control_active = screen == Screen::Stats && connection_get_state() != ConnectionState::Disconnected;
    let boot_complete = STATE.with(|s| s.boot_complete);
    if !powered && screen == Screen::Charge {
        if with_charge(|charge| charge.should_power_off()) {
            logi!(TAG, "Charger-only wake ended: powering off after unplug");
            enter_sleep();
            return;
        }
        state.set_screen(STATE.with(|s| s.return_screen));
    } else if with_charge(|charge| charge.should_show(board_control_active, boot_complete))
        && !ui_processing_active()
        && !state.get_show_confirm_dialog()
        && matches!(screen, Screen::Splash | Screen::Stats | Screen::Menu)
    {
        STATE.with(|s| s.return_screen = if screen == Screen::Splash { Screen::Stats } else { screen });
        state.set_screen(Screen::Charge);
        if state.get_screen() == Screen::Charge {
            with_charge(|charge| charge.presented());
            logi!(TAG, "Charger connected: showing charge screen");
        }
    }
    if state.get_screen() != Screen::Charge {
        return;
    }
    let stats = stats_snapshot();
    update_charging_led(stats.charge_state);
    if STATE.with(|s| s.display_idle.update(now_ms())) {
        display_set_bl_level(0);
        display_set_hbm(false);
        logi!(TAG, "Charge display blanked after 30 seconds");
    }
    state.set_charge_percent(stats.remote_battery_percentage as i32);
    let label = match stats.charge_state {
        RemoteChargeState::Done => "Charged",
        RemoteChargeState::Charging => "Charging",
        RemoteChargeState::SlowWarm => "Charging slowly",
        RemoteChargeState::PausedWarm | RemoteChargeState::PausedCold => "Charging paused",
        RemoteChargeState::NoBattery => "Battery not detected",
        _ => "Power connected",
    };
    state.set_charge_label(label.into());
    let charging = powered && matches!(stats.charge_state, RemoteChargeState::Charging | RemoteChargeState::SlowWarm);
    let current =
        if charging && stats.charge_current > 0 { format!("{} mA", stats.charge_current) } else { Default::default() };
    state.set_charge_current(current.into());
    let note = match stats.charge_state {
        RemoteChargeState::SlowWarm | RemoteChargeState::PausedWarm => "Remote is warm".into(),
        RemoteChargeState::PausedCold => "Remote is cold".into(),
        _ => charge_time_label(if charging { charge_time_remaining_seconds() } else { 0 }),
    };
    state.set_charge_time_estimate(note.into());
}
pub fn charge_screen_finish_boot() {
    STATE.with(|s| s.boot_complete = true);
    poll_charge_screen();
}
pub fn handle_charge_tapped() {
    let Some(window) = get_slint_window() else { return };
    let state = window.global::<UiState>();
    if state.get_screen() != Screen::Charge || wake_charge_display(now_ms()) {
        return;
    }
    with_charge(|charge| charge.dismiss());
    reset_sleep_timer();
    state.set_screen(STATE.with(|s| s.return_screen));
    logi!(TAG, "Charge screen dismissed");
}
