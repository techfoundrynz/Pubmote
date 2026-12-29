use crate::display::event_loop::invoke_from_event_loop;
use crate::ui::slint_window::get_slint_window;
use alloc::format;
use pm_control::events::PairingEvent;
use pm_ui::{Screen, UiState, slint::ComponentHandle};

fn with_state(change: impl FnOnce(UiState) + Send + 'static) {
    invoke_from_event_loop(move || {
        if let Some(window) = get_slint_window() {
            change(window.global::<UiState>());
        }
    });
}
fn close_dialog() {
    with_state(|state| state.set_show_confirm_dialog(false));
}

/// Shows what the control path reports. Any task.
pub fn pairing_feedback(event: PairingEvent) {
    match event {
        PairingEvent::SecretReceived(secret) => secret_received(secret),
        PairingEvent::Completed => with_state(|state| state.set_screen(Screen::Stats)),
        PairingEvent::IncompatibleReceiver { version, minimum } => incompatible_receiver(version, minimum),
    }
}
fn secret_received(secret: u32) {
    // Shown as a signed number, like the receiver prints it.
    let code = format!("{}", secret as i32);
    with_state(move |state| {
        state.set_pairing_code(code.into());
        state.set_pairing_status("Code received! Waiting for confirmation...".into());
    });
}
fn incompatible_receiver(version: u8, minimum: u8) {
    let message = format!(
        "The pubmote API version ({version}) on the receiver is below the minimum required version ({minimum}).\n\n\
         Please update your receiver."
    );
    with_state(move |state| {
        state.on_confirm_dialog_accepted(close_dialog);
        state.on_confirm_dialog_rejected(close_dialog);
        state.set_confirm_dialog_title("Update Required".into());
        state.set_confirm_dialog_message(message.into());
        state.set_confirm_dialog_confirm_text("OK".into());
        state.set_confirm_dialog_variant("danger".into());
        state.set_show_confirm_dialog(true);
    });
}
