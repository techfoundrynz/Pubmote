//! The Boards page: the paired boards, the choice of the active one, and the start of a pairing.
use crate::screens::ui_access::{global, on_ui, open_screen, set_screen};
use crate::ui_operation::{ui_operation_start, ui_restart};
use alloc::{boxed::Box, string::String, vec::Vec};
use core::ffi::CStr;
use pm_control::{
    boards::*,
    comms::{CommsType, comms_disconnect_peer, comms_get_active_type, comms_has_memory_for},
    connection::*,
};
use pm_hal::{EspErr, EspResult};
use pm_services::restart::pair_after_restart;
use pm_ui::{PairedBoard, Screen, UiState, slint::ComponentHandle};

const TAG: &CStr = c"PUBREMOTE-BOARDS_SCREEN";

/// The protocol of the active board. Without one, the radio stays as it is.
pub(super) fn active_board_protocol() -> CommsType {
    if get_default_device_index() >= 0 { settings_get_active_comms_mode() } else { comms_get_active_type() }
}
/// Whether the radio can only change to the protocol of the active board with a restart.
pub(super) fn active_board_needs_restart() -> bool {
    !comms_has_memory_for(active_board_protocol())
}
async fn connect_active_board() -> EspResult {
    if active_board_needs_restart() {
        return Ok(()); // The next start connects.
    }
    connection_switch_comms_mode(active_board_protocol()).await?;
    connection_connect_to_default_peer();
    Ok(())
}
fn protocol_name(kind: CommsType) -> &'static str {
    match kind {
        CommsType::Espnow => "ESP-NOW",
        CommsType::Ble => "Bluetooth",
    }
}
fn close_dialog() {
    on_ui(|ui| ui.global::<UiState>().set_show_confirm_dialog(false));
}
/// `prepare` runs before the restart. False: it failed, and nothing restarts.
fn ask_for_restart(message: String, prepare: impl Fn() -> bool + Send + 'static) {
    on_ui(move |ui| {
        let state = ui.global::<UiState>();
        state.on_confirm_dialog_accepted(move || {
            close_dialog();
            if prepare() {
                ui_restart();
            }
        });
        state.on_confirm_dialog_rejected(close_dialog);
        state.set_confirm_dialog_title("Restart Remote".into());
        state.set_confirm_dialog_message(message.into());
        state.set_confirm_dialog_confirm_text("Restart".into());
        state.set_confirm_dialog_cancel_text("Cancel".into());
        state.set_confirm_dialog_cancel_variant("secondary".into());
        state.set_confirm_dialog_variant("standard".into());
        state.set_show_confirm_dialog(true);
    });
}

pub fn setup_boards_properties() {
    pm_hal::logi!(TAG, "Setting up boards screen properties");
    on_ui(|ui| {
        let state = ui.global::<UiState>();
        let default_idx = i32::from(get_default_device_index());
        let boards: Vec<PairedBoard> = (0..get_paired_device_count())
            .filter_map(|i| {
                let device = get_paired_device(i)?;
                // Show only the last three octets - the full MAC doesn't fit a row at
                // display scale (the delete confirmation still shows it in full).
                let [_, _, _, d, e, f] = device.mac;
                Some(PairedBoard {
                    mac: alloc::format!("{d:02X}:{e:02X}:{f:02X}").into(),
                    index: i.into(),
                    is_active: i32::from(i) == default_idx,
                    is_ble: settings_get_board_comms_mode(i as i8) == CommsType::Ble,
                })
            })
            .collect();
        state.set_paired_boards(boards.as_slice().into());
    });
}

pub fn handle_select_board(index: i32) {
    pm_hal::logi!(TAG, "Selected board at index {}", index);
    let kind = settings_get_board_comms_mode(index as i8);
    if get_paired_device(index as u8).is_some() && !comms_has_memory_for(kind) {
        let message = alloc::format!("This board uses {}. Restart the remote to connect to it?", protocol_name(kind));
        return ask_for_restart(message, move || set_active_paired_device(index as u8));
    }
    ui_operation_start(
        "Connecting to board...",
        Box::pin(async move {
            if !set_active_paired_device(index as u8) {
                return Err(EspErr::INVALID_ARG);
            }
            connect_active_board().await
        }),
        Some(Box::new(|| set_screen(Screen::Menu))),
    );
}

fn delete_board(index: i32) {
    on_ui(move |ui| {
        ui.global::<UiState>().set_show_confirm_dialog(false);
        ui_operation_start(
            "Removing board...",
            Box::pin(async move {
                let linked = get_paired_device(index as u8).filter(|_| index == i32::from(get_default_device_index()));
                if !delete_paired_device_index(index as u8) {
                    return Err(EspErr::INVALID_ARG);
                }
                if let Some(board) = linked {
                    let _ = comms_disconnect_peer(&board.mac); // Fails if there is no link.
                }
                connect_active_board().await
            }),
            Some(Box::new(|| {
                setup_boards_properties();
                if active_board_needs_restart() {
                    ui_restart();
                }
            })),
        );
    });
}

pub fn handle_delete_board(index: i32) {
    pm_hal::logi!(TAG, "Request to delete board at index {}", index);

    let name = match get_paired_device(index as u8) {
        Some(device) => {
            let [a, b, c, d, e, f] = device.mac;
            alloc::format!("{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}")
        }
        None => String::from("this board"),
    };
    let message = alloc::format!("Are you sure you want to delete board {name}?");
    on_ui(move |ui| {
        let state = ui.global::<UiState>();
        // Set for each dialog: "Pair New Board" uses the same one with other actions
        state.on_confirm_dialog_accepted(move || delete_board(index));
        state.on_confirm_dialog_rejected(|| on_ui(|ui| ui.global::<UiState>().set_show_confirm_dialog(false)));

        state.set_confirm_dialog_title("Delete Board".into());
        state.set_confirm_dialog_message(message.into());
        state.set_confirm_dialog_confirm_text("Delete".into());
        state.set_confirm_dialog_variant("danger".into());
        state.set_show_confirm_dialog(true);
    });
}

pub fn handle_boards_back() {
    pm_hal::logi!(TAG, "Boards screen back action");
    open_screen(Screen::Menu);
}

/// Closes the dialog, moves the radio to the chosen protocol and opens the Pairing page.
fn pair_with(kind: CommsType) {
    if !comms_has_memory_for(kind) {
        let message = alloc::format!("Pairing over {} needs a restart. Restart now?", protocol_name(kind));
        return ask_for_restart(message, move || {
            pair_after_restart(kind);
            true
        });
    }
    let (log, message) = match kind {
        CommsType::Espnow => ("User selected ESP-NOW pairing", "Starting ESP-NOW..."),
        CommsType::Ble => ("User selected BLE pairing", "Starting Bluetooth..."),
    };
    on_ui(move |ui| {
        ui.global::<UiState>().set_show_confirm_dialog(false);
        pm_hal::logi!(TAG, "{}", log);
        ui_operation_start(
            message,
            Box::pin(connection_switch_comms_mode(kind)),
            Some(Box::new(|| set_screen(Screen::Pairing))),
        );
    });
}

pub fn handle_boards_pair_new() {
    pm_hal::logi!(TAG, "Boards screen pair new action - showing selection dialog");
    on_ui(|ui| {
        let state = ui.global::<UiState>();
        state.on_confirm_dialog_accepted(|| pair_with(CommsType::Espnow));
        state.on_confirm_dialog_rejected(|| pair_with(CommsType::Ble));

        state.set_confirm_dialog_title("Pair New Board".into());
        state.set_confirm_dialog_message("Select the wireless protocol to pair a new board:".into());
        state.set_confirm_dialog_confirm_text("ESP-NOW".into());
        state.set_confirm_dialog_cancel_text("BLE".into());
        state.set_confirm_dialog_cancel_variant("primary".into());
        state.set_show_confirm_dialog(true);
    });
}

pub fn teardown_boards_properties() {
    pm_hal::logi!(TAG, "Tearing down boards screen properties");
    // Synchronously: teardown runs on the UI thread just before the next screen's
    // setup, and a deferred clear would wipe the handlers that setup registers.
    global(|state| {
        state.on_confirm_dialog_accepted(|| {});
        state.on_confirm_dialog_rejected(|| {});
    });
}
