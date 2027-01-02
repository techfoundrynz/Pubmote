//! The Menu page: connect and disconnect, quick settings, power off, and the way to the other pages.
use crate::screens::ui_access::{global, on_ui, open_screen, set_screen};
use crate::{
    screens::stats_screen::stats_screen_refresh_brightness, ui::slint_window::ui_display_ready, ui_operation::*,
};
use alloc::boxed::Box;
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::SeqCst},
};
use pm_control::{
    comms::{comms_disconnect_peer, comms_get_active_type},
    connection::*,
    input_router::input_router_set_overlay,
    lock::*,
    stats::{stats_register_update_cb, stats_snapshot, stats_unregister_update_cb},
};
use pm_core::{
    control::lock::{LockPage, is_locked},
    protocol::lock,
    telemetry_types::BoardState,
};
use pm_hal::time::now_ms;
use pm_services::{powermanagement::enter_sleep, preferences::save_device_settings, sleep_timer::reset_sleep_timer};
use pm_settings::{records::is_pocket_mode_enabled, state::*, types::*};
use pm_ui::{Screen, UiState, slint::ComponentHandle};

const TAG: &CStr = c"PUBMOTE-MENU_SCREEN";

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
    });
    handle_board_lock_refresh();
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

pub fn handle_menu_board_lock() {
    pm_hal::logi!(TAG, "Board lock pressed");
    lock_toggle();
    handle_board_lock_refresh();
}
/// Since when, in ms. 0: it is not disabled.
static DISABLED_SINCE: AtomicU32 = AtomicU32::new(0);
static DISABLED_PAGE_CLOSED: AtomicBool = AtomicBool::new(false);
/// Whether its page is due. The lock disables Refloat too, and its state can come a bit later.
fn refloat_disabled() -> bool {
    let connected = connection_get_state() == ConnectionState::Connected;
    if !connected || stats_snapshot().state != BoardState::Disabled as i32 {
        DISABLED_SINCE.store(0, SeqCst);
        DISABLED_PAGE_CLOSED.fetch_and(!connected, SeqCst);
        return false;
    }
    let now = now_ms() as u32;
    _ = DISABLED_SINCE.compare_exchange(0, now, SeqCst, SeqCst);
    now.wrapping_sub(DISABLED_SINCE.load(SeqCst)) >= 2000
        && matches!(lock_state(), None | Some(lock::DISABLED))
        && !lock_changing()
        && !DISABLED_PAGE_CLOSED.load(SeqCst)
}
pub fn handle_lock_page_closed() {
    let disabled = global(|state| state.get_lock_page()) == Some(LockPage::Disabled as i32);
    if disabled {
        DISABLED_PAGE_CLOSED.store(true, SeqCst);
    } else {
        lock_close_page();
    }
    handle_board_lock_refresh();
}
/// Shows what is known about the lock of the board, in the menu and on the page that covers all others.
pub fn handle_board_lock_refresh() {
    global(|state| {
        let disabled = refloat_disabled();
        let page = match lock_page() {
            LockPage::None if disabled => LockPage::Disabled,
            page => page,
        };
        let page = match page {
            LockPage::Locked | LockPage::Disabled if state.get_screen() == Screen::Charge => LockPage::None,
            page => page,
        };
        let message = match lock_state() {
            _ if page == LockPage::Alarm => "Someone is moving your board.",
            _ if page == LockPage::Disabled => "Enable it in VESC Tool.",
            _ if lock_had_alarm() => "Its alarm went off.",
            Some(lock::MOVED) => "It was moved.",
            _ => "",
        };
        if state.get_lock_message() != message {
            state.set_lock_message(message.into());
        }
        if state.get_lock_page() != page as i32 {
            state.set_lock_page(page as i32);
            input_router_set_overlay(page != LockPage::None);
            if page == LockPage::Alarm {
                reset_sleep_timer();
            }
            stats_screen_refresh_brightness();
        }
        state.set_lock_changing(lock_changing());
        let board = lock_state();
        state.set_menu_show_lock(board.is_some_and(|state| state != lock::NO_VEHICLE));
        let label = match board {
            _ if lock_changing() => "...",
            Some(lock::ALARM) => "Alarm",
            Some(state) if is_locked(state) => "On",
            _ => "Off",
        };
        if state.get_menu_lock_label() != label {
            state.set_menu_lock_label(label.into());
        }
        if let Some(on) = lock_take_failed() {
            let text = match board {
                Some(lock::RIDING) => "Get off the board first.",
                _ if on => "The board could not be locked.",
                _ => "The board could not be unlocked.",
            };
            state.set_operation_error(text.into());
        }
    });
}

pub fn handle_open_settings() {
    pm_hal::logi!(TAG, "Open settings pressed");
    open_screen(Screen::Settings);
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
