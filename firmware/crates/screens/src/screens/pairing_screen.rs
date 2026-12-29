//! The Pairing page: searches a board over ESP-NOW or BLE.
use crate::screens::boards_screen::{active_board_needs_restart, active_board_protocol};
use crate::screens::ui_access::{global, on_ui, open_screen, screen_from_raw, set_screen};
use crate::{
    display::event_loop::invoke_from_event_loop,
    ui::{screen_status::is_pairing_screen_active, ui_local::ui_local},
    ui_operation::{ui_operation_start, ui_restart},
};
use alloc::{boxed::Box, string::String, vec::Vec};
use core::{
    cell::RefCell,
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_control::{boards::get_default_device_index, comms::*, connection::*};
use pm_hal::EspErr;
use pm_services::led::{led_apply_mode, led_set_effect_rainbow};
use pm_settings::{state::settings_get_pairing, types::Mac};
use pm_ui::{DiscoveredDevice, Screen, UiState, slint::ComponentHandle};

const TAG: &CStr = c"PUBREMOTE-PAIRING_SCREEN";

struct DiscoveredBleDevice {
    mac: Mac,
    name: String,
}
ui_local! { static DISCOVERED: RefCell<Vec<DiscoveredBleDevice>> = RefCell::default(); }
fn discovered<R>(f: impl FnOnce(&mut Vec<DiscoveredBleDevice>) -> R) -> R {
    DISCOVERED.with(|devices| f(&mut devices.borrow_mut()))
}
/// The exit work ran, so the next request may leave the screen.
static EXIT_RESTORED: AtomicBool = AtomicBool::new(false);

fn on_device_discovered(mac: &Mac, name: &str, _rssi: i32) {
    let mac = *mac;
    let name = String::from(name);
    invoke_from_event_loop(move || {
        if !is_pairing_screen_active() {
            return;
        }
        let model = discovered(|devices| {
            if devices.iter().any(|device| device.mac == mac) {
                return None;
            }
            devices.push(DiscoveredBleDevice { mac, name });
            Some(
                devices
                    .iter()
                    .enumerate()
                    .map(|(i, device)| DiscoveredDevice { name: device.name.as_str().into(), index: i as i32 })
                    .collect::<Vec<_>>(),
            )
        });
        if let Some(model) = model {
            global(|state| state.set_discovered_devices(model.as_slice().into()));
        }
    });
}

/// (Re)initialize the radio if needed and start BLE discovery, reflecting the
/// outcome in the scan view: an init failure shows an error + Retry button
/// instead of a silently-empty device list. The driver switch for a pairing
/// attempt can fail under memory pressure (the BLE controller needs large
/// contiguous internal RAM right after a WiFi deinit).
fn start_ble_scan() {
    discovered(Vec::clear);
    global(|state| {
        state.set_discovered_devices(Default::default());
        state.set_ble_scan_error("Scan stopped. Tap Retry.".into());
    });
    ui_operation_start(
        "Starting Bluetooth scan...",
        Box::pin(async {
            let _ = comms_disconnect_peer(&settings_get_pairing().remote_addr);
            comms_init().await?;
            comms_register_discovery_cb(Some(on_device_discovered))
        }),
        Some(Box::new(|| {
            global(|state| state.set_ble_scan_error("".into()));
        })),
    );
}

fn select_device(index: i32) {
    let device = discovered(|devices| {
        let device = usize::try_from(index).ok().and_then(|i| devices.get(i))?;
        Some((device.mac, device.name.clone()))
    });
    let Some((mac, name)) = device else { return };

    // Stop scan.
    let _ = comms_register_discovery_cb(None);
    pm_hal::logi!(TAG, "Selected BLE device: {}, connecting...", name);

    // Connect to the device to trigger pairing handshake.
    let _ = comms_connect_peer(&mac, 1);

    // Turn off BLE scan view to show pairing PIN display.
    on_ui(|ui| {
        let state = ui.global::<UiState>();
        state.set_is_ble_scan(false);
        state.set_pairing_code("----".into()); // Show dashed while waiting for PIN handshake.
        state.set_pairing_status("Connecting to board...".into());
    });
}

pub fn setup_pairing_properties() {
    pm_hal::logi!(TAG, "Setting up pairing screen properties");
    led_set_effect_rainbow();
    EXIT_RESTORED.store(false, SeqCst);
    connection_update_state(ConnectionState::Disconnected);
    connection_update_pairing_state(PairingState::Unpaired);
    let is_ble = comms_get_active_type() == CommsType::Ble;
    global(|state| {
        state.set_pairing_code("----".into());
        state.set_pairing_action_text("Cancel".into());
        state.set_pairing_status("Searching for board...".into());
        state.set_ble_scan_error("".into());
        state.set_is_ble_scan(is_ble);
        if is_ble {
            // Shown when the radio failed to start.
            state.on_retry_ble_scan(start_ble_scan);
            state.on_select_device(select_device);
        }
    });

    if is_ble {
        start_ble_scan();
        return;
    }
    ui_operation_start(
        "Starting board search...",
        Box::pin(async {
            match comms_disconnect_peer(&settings_get_pairing().remote_addr) {
                // First-time pairing has no previous peer to remove.
                Ok(()) | Err(EspErr::INVALID_STATE | EspErr::NOT_FOUND) => comms_init().await,
                error => error,
            }
        }),
        None,
    );
}

pub fn handle_pairing_action() {
    pm_hal::logi!(TAG, "Pairing cancel action");
    open_screen(Screen::Boards);
}

pub fn teardown_pairing_properties() {
    pm_hal::logi!(TAG, "Tearing down pairing screen properties");
    led_apply_mode();
    if comms_get_active_type() == CommsType::Ble {
        let _ = comms_register_discovery_cb(None);
    }
    discovered(Vec::clear);
}

/// Restores the board connection before the screen changes. True if the exit has
/// to wait for that; it then repeats the request for `destination`.
pub fn pairing_screen_prepare_exit(destination: i32) -> bool {
    if EXIT_RESTORED.load(SeqCst) {
        return false;
    }
    if active_board_needs_restart() {
        let _ = comms_register_discovery_cb(None);
        ui_restart();
        return true;
    }
    ui_operation_start(
        "Restoring board connection...",
        Box::pin(async {
            let _ = comms_register_discovery_cb(None);
            let _ = comms_disconnect_peer(&settings_get_pairing().remote_addr);
            if get_default_device_index() >= 0 {
                connection_switch_comms_mode(active_board_protocol()).await?;
            }
            connection_refresh_pairing_state();
            if connection_get_pairing_state() == PairingState::Paired && connection_get_auto_reconnect() {
                connection_connect_to_default_peer();
            }
            Ok(())
        }),
        Some(Box::new(move || {
            EXIT_RESTORED.store(true, SeqCst);
            if let Some(screen) = screen_from_raw(destination) {
                set_screen(screen);
            }
        })),
    );
    true
}
