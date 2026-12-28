//! `firmware/src/screens/menu_screen.cpp`
use super::ui_access::{global, on_ui, open_screen, set_screen};
use crate::{
    imu::pose_brightness::pose_brightness_mode_supported,
    modules::{
        comms::{comms_disconnect_peer, comms_get_active_type},
        settings_state::*,
        settings_types::*,
        stats::{stats_register_update_cb, stats_unregister_update_cb},
    },
    remote::{
        connection::*,
        display::{display_set_hbm, display_supports_hbm},
        led::{led_apply_mode, led_is_supported, led_mode_label},
        powermanagement::enter_sleep,
        preferences::save_device_settings,
        settings::is_pocket_mode_enabled,
    },
    ui::{device_preferences::ui_dimming_mode_label, slint_window::ui_display_ready},
    utilities::ui_operation::*,
};
use alloc::boxed::Box;
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst},
};
use pm_board::IMU_ENABLED;
use pm_ui::{Screen, UiState, slint::ComponentHandle};

const TAG: &CStr = c"PUBREMOTE-MENU_SCREEN";

/// The shutdown dialog is open and nothing else will use its answer.
static PENDING_SHUTDOWN: AtomicBool = AtomicBool::new(false);

// stats_update() fires at telemetry rate (20Hz+) while connected. Posting to
// the Slint event loop on every tick invalidates and re-renders the menu (and
// any dialog overlaying it) continuously, starving touch input - the
// shutdown/reset dialog buttons stop responding. Only post on actual
// connection-state changes, with a pending guard as backstop.
static MENU_UPDATE_PENDING: AtomicBool = AtomicBool::new(false);
static MENU_LAST_CONNECTION_STATE: AtomicI32 = AtomicI32::new(-1);

/// Only DISCONNECTED offers to connect; the other states (including CONNECTING)
/// offer to tear the attempt down.
fn menu_connect_label() -> &'static str {
    if connection_get_state() == ConnectionState::Disconnected { "Connect" } else { "Disconnect" }
}

fn menu_update_display() {
    if !ui_display_ready() {
        return;
    }
    let state = connection_get_state() as i32;
    if MENU_LAST_CONNECTION_STATE.swap(state, SeqCst) == state {
        return;
    }
    if MENU_UPDATE_PENDING.swap(true, SeqCst) {
        return;
    }
    on_ui(|ui| {
        MENU_UPDATE_PENDING.store(false, SeqCst);
        let state = ui.global::<UiState>();
        state.set_connection_state(connection_get_state() as i32);
        state.set_menu_connect_label(menu_connect_label().into());
    });
}

fn hide_confirm_dialog() {
    on_ui(|ui| ui.global::<UiState>().set_show_confirm_dialog(false));
}

pub fn setup_menu_properties() {
    let ready = global(|state| {
        PENDING_SHUTDOWN.store(false, SeqCst);
        MENU_LAST_CONNECTION_STATE.store(-1, SeqCst); // Force a repaint on (re)entry.
        MENU_UPDATE_PENDING.store(false, SeqCst);

        state.on_confirm_dialog_accepted(|| {
            hide_confirm_dialog();
            if PENDING_SHUTDOWN.swap(false, SeqCst) {
                ui_operation_start(
                    "Shutting down...",
                    Box::pin(async { Ok(()) }),
                    Some(Box::new(|| {
                        ui_processing_begin("Shutting down...");
                        enter_sleep();
                    })),
                );
            }
        });
        state.on_confirm_dialog_rejected(|| {
            hide_confirm_dialog();
            PENDING_SHUTDOWN.store(false, SeqCst);
        });

        state.set_menu_show_connect(connection_get_pairing_state() == PairingState::Paired);
        state.set_pocket_mode_active(is_pocket_mode_enabled());
        state.set_dimming_mode_label(ui_dimming_mode_label(settings_get_device().dimming_mode).into());
        state.set_dimming_mode_supported(IMU_ENABLED || display_supports_hbm());
        state.set_led_mode_label(led_mode_label(settings_get_device().led_mode).into());
        state.set_led_mode_supported(led_is_supported());
    });
    if ready.is_none() {
        return;
    }
    stats_register_update_cb(menu_update_display);
    menu_update_display();
}

pub fn handle_menu_connect() {
    pm_hal::logi!(TAG, "Connect button pressed");
    let connecting = connection_get_state() == ConnectionState::Disconnected;
    ui_operation_start(
        if connecting { "Connecting to board..." } else { "Disconnecting..." },
        Box::pin(async move {
            if connecting {
                connection_switch_comms_mode(comms_get_active_type()).await?;
                connection_set_auto_reconnect(true);
                connection_connect_to_default_peer();
                return Ok(());
            }
            connection_set_auto_reconnect(false);
            connection_update_state(ConnectionState::Disconnected);
            comms_disconnect_peer(&settings_get_pairing().remote_addr)
        }),
        Some(Box::new(|| set_screen(Screen::Stats))),
    );
}

pub fn handle_menu_pocket_mode() {
    pm_hal::logi!(TAG, "Pocket mode button pressed");
    settings_set_pocket_mode(match settings_get_device().pocket_mode {
        PocketMode::Disabled => PocketMode::Enabled,
        PocketMode::Enabled => PocketMode::Disabled,
    });
    setup_menu_properties();
    ui_save_quietly(save_device_settings);
}

pub fn handle_menu_toggle_dimming() {
    if !IMU_ENABLED && !display_supports_hbm() {
        return;
    }
    pm_hal::logi!(TAG, "Dimming button pressed");
    let mut mode = settings_get_device().dimming_mode;
    loop {
        mode = DimmingMode::ALL[(mode as usize + 1) % DimmingMode::COUNT];
        if pose_brightness_mode_supported(mode, IMU_ENABLED, display_supports_hbm()) {
            break;
        }
    }
    settings_set_dimming_mode(mode);
    display_set_hbm(mode == DimmingMode::HbmAlways);
    setup_menu_properties();
    ui_save_quietly(save_device_settings);
}

pub fn handle_menu_toggle_led() {
    if !led_is_supported() {
        return;
    }
    settings_set_led_mode(LedMode::ALL[(settings_get_device().led_mode as usize + 1) % LedMode::COUNT]);
    pm_hal::logi!(TAG, "LED mode button pressed - now {}", led_mode_label(settings_get_device().led_mode));
    led_apply_mode();
    setup_menu_properties();
    ui_save_quietly(save_device_settings);
}

pub fn handle_open_settings() {
    pm_hal::logi!(TAG, "Open settings pressed");
    open_screen(Screen::Settings);
}

pub fn handle_open_input_calibration() {
    pm_hal::logi!(TAG, "Open input calibration pressed");
    open_screen(Screen::InputCalibration);
}

pub fn handle_open_pairing() {
    pm_hal::logi!(TAG, "Open pairing pressed");
    open_screen(Screen::Boards);
}

pub fn handle_open_about() {
    pm_hal::logi!(TAG, "Open about pressed");
    open_screen(Screen::About);
}

pub fn handle_menu_shutdown() {
    pm_hal::logi!(TAG, "Shutdown button pressed");
    on_ui(|ui| {
        let state = ui.global::<UiState>();
        PENDING_SHUTDOWN.store(true, SeqCst);
        state.set_confirm_dialog_title("Power Off".into());
        state.set_confirm_dialog_message("Are you sure you want to turn off the remote?".into());
        state.set_confirm_dialog_confirm_text("Shutdown".into());
        state.set_show_confirm_dialog(true);
    });
}

pub fn teardown_menu_properties() {
    pm_hal::logi!(TAG, "Tearing down menu screen properties");
    ui_save_quietly_flush();
    stats_unregister_update_cb(menu_update_display);
    // Synchronously, for the same reason as teardown_boards_properties.
    global(|state| {
        state.on_confirm_dialog_accepted(|| {});
        state.on_confirm_dialog_rejected(|| {});
    });
}
