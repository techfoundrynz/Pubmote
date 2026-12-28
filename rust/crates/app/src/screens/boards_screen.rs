//! `firmware/src/screens/boards_screen.cpp`
use super::ui_access::{global, on_ui, open_screen, set_screen};
use crate::{
    modules::comms::CommsType,
    remote::{connection::*, settings::*},
    utilities::ui_operation::ui_operation_start,
};
use alloc::{boxed::Box, string::String, vec::Vec};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicI32, Ordering::SeqCst},
};
use pm_hal::{EspErr, EspResult, exec};
use pm_ui::{PairedBoard, Screen, UiState, slint::ComponentHandle};

const TAG: &CStr = c"PUBREMOTE-BOARDS_SCREEN";

/// UI task only; -1: none.
static PENDING_DELETE_IDX: AtomicI32 = AtomicI32::new(-1);

fn hide_confirm_dialog() {
    on_ui(|ui| ui.global::<UiState>().set_show_confirm_dialog(false));
}

/// Moves the radio to the active board's protocol and connects.
async fn connect_active_board() -> EspResult {
    connection_switch_comms_mode(settings_get_active_comms_mode()).await?;
    connection_connect_to_default_peer();
    Ok(())
}

pub fn setup_boards_properties() {
    pm_hal::logi!(TAG, "Setting up boards screen properties");
    on_ui(|ui| {
        let state = ui.global::<UiState>();
        PENDING_DELETE_IDX.store(-1, SeqCst);

        state.on_confirm_dialog_accepted(|| {
            hide_confirm_dialog();
            let index = PENDING_DELETE_IDX.swap(-1, SeqCst);
            if index >= 0 {
                ui_operation_start(
                    "Removing board...",
                    Box::pin(async move {
                        if !exec::on_worker(move || delete_paired_device_index(index as u8)).await {
                            return Err(EspErr::INVALID_ARG);
                        }
                        connect_active_board().await
                    }),
                    Some(Box::new(setup_boards_properties)),
                );
            }
        });
        state.on_confirm_dialog_rejected(|| {
            hide_confirm_dialog();
            PENDING_DELETE_IDX.store(-1, SeqCst);
        });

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
    ui_operation_start(
        "Connecting to board...",
        Box::pin(async move {
            if !exec::on_worker(move || set_active_paired_device(index as u8)).await {
                return Err(EspErr::INVALID_ARG);
            }
            connect_active_board().await
        }),
        Some(Box::new(|| set_screen(Screen::Menu))),
    );
}

pub fn handle_delete_board(index: i32) {
    pm_hal::logi!(TAG, "Request to delete board at index {}", index);
    PENDING_DELETE_IDX.store(index, SeqCst);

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

/// Closes the dialog and moves the radio to the chosen protocol.
fn pair_with(kind: CommsType) {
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
