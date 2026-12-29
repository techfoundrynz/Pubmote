//! The Extras page. Factory reset and shipping mode ask first.
use crate::screens::ui_access::{global, set_screen};
use crate::ui_operation::ui_operation_start;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicU8, Ordering::SeqCst};
use pm_core::haptic::HapticFeedbackPattern;
use pm_services::{
    charge::charge_driver::charge_driver_supports_shipping_mode, haptic::haptic_vibrate, powermanagement::*,
    radio_session::radio_session_reset_settings,
};
use pm_ui::{Screen, UiState};

const NONE: u8 = 0;
const FACTORY_RESET: u8 = 1;
const SHIPPING: u8 = 2;
/// What the open dialog confirms.
static PENDING_ACTION: AtomicU8 = AtomicU8::new(NONE);

/// Runs `f` only while the Extras screen is shown.
fn while_active(f: impl FnOnce(UiState)) {
    global(|state| {
        if state.get_screen() == Screen::Extras {
            f(state);
        }
    });
}

pub fn update_extras_properties() {
    while_active(|state| {
        state.set_shipping_mode_supported(charge_driver_supports_shipping_mode());
        state.set_shipping_mode_available(!power_management_is_power_connected());
        if power_management_take_shipping_error() {
            state.set_boot_notice("Shipping mode failed. Unplug USB and try again.".into());
        }
    });
}

fn confirm() {
    let action = PENDING_ACTION.swap(NONE, SeqCst);
    global(|state| state.set_show_confirm_dialog(false));
    while_active(|_| match action {
        FACTORY_RESET => {
            ui_operation_start(
                "Resetting settings...",
                Box::pin(radio_session_reset_settings()),
                Some(Box::new(|| pm_hal::system::restart())),
            );
        }
        SHIPPING => {
            ui_operation_start(
                "Preparing for storage...",
                Box::pin(async { Ok(()) }),
                Some(Box::new(|| {
                    if power_management_enter_shipping_mode().is_err() {
                        global(|state| state.set_boot_notice("Unplug USB before entering shipping mode.".into()));
                    }
                })),
            );
        }
        _ => {}
    });
}

pub fn setup_extras_properties() {
    PENDING_ACTION.store(NONE, SeqCst);
    update_extras_properties();
    global(|state| {
        state.on_confirm_dialog_accepted(confirm);
        state.on_confirm_dialog_rejected(|| {
            PENDING_ACTION.store(NONE, SeqCst);
            global(|state| state.set_show_confirm_dialog(false));
        });
    });
}

pub fn teardown_extras_properties() {
    PENDING_ACTION.store(NONE, SeqCst);
    global(|state| {
        state.on_confirm_dialog_accepted(|| {});
        state.on_confirm_dialog_rejected(|| {});
        state.set_show_confirm_dialog(false);
    });
}

pub fn handle_open_extras() {
    if global(|state| state.get_screen()) != Some(Screen::About) {
        return;
    }
    haptic_vibrate(HapticFeedbackPattern::DoubleClick);
    set_screen(Screen::Extras);
}

pub fn handle_extras_back() {
    while_active(|state| state.set_screen(Screen::About));
}

pub fn handle_extras_factory_reset() {
    while_active(|state| {
        PENDING_ACTION.store(FACTORY_RESET, SeqCst);
        state.set_confirm_dialog_title("Factory reset".into());
        state.set_confirm_dialog_message("This will wipe all settings. Proceed?".into());
        state.set_confirm_dialog_confirm_text("Reset".into());
        state.set_confirm_dialog_variant("danger".into());
        state.set_show_confirm_dialog(true);
    });
}

pub fn handle_extras_shipping_mode() {
    while_active(|state| {
        if !charge_driver_supports_shipping_mode() {
            return;
        }
        if power_management_is_power_connected() {
            state.set_boot_notice("Unplug USB before entering shipping mode.".into());
            return;
        }
        PENDING_ACTION.store(SHIPPING, SeqCst);
        state.set_confirm_dialog_title("Shipping mode".into());
        state.set_confirm_dialog_message(
            "Disconnect battery power for long-term storage? The remote will turn off. Connect USB to wake it again."
                .into(),
        );
        state.set_confirm_dialog_confirm_text("Enter".into());
        state.set_confirm_dialog_variant("standard".into());
        state.set_show_confirm_dialog(true);
    });
}
