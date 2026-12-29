//! The paired boards: which one is active, and what a change does to the link.
use crate::connection::*;
use crate::{
    comms::CommsType,
    stats::{VehicleType, stats_reset, stats_set_vehicle_type, stats_update},
};
use core::ffi::CStr;
use pm_hal::{EspErr, EspResult, logi};
use pm_settings::records::*;
use pm_settings::{state::*, types::*};

const TAG: &CStr = c"PUBREMOTE-SETTINGS";

/// Shows the type of the active board. Call it once the settings are loaded.
pub fn boards_init() {
    let pairing = settings_get_pairing();
    if let Some(device) = paired_device(&pairing, pairing.default_index) {
        stats_set_vehicle_type(device.vehicle_type);
    }
}
/// Forgets an ESP-NOW peer. Fails without an effect while ESP-NOW is off.
fn esp_now_del_peer(mac: &Mac) {
    let _ = pm_hal::espnow::del_peer(mac);
}

pub fn is_paired_mac(mac: &Mac) -> bool {
    let pairing = settings_get_pairing();
    pairing.devices[..pairing.device_count as usize].iter().any(|d| d.mac == *mac)
}
/// Selects a paired device: its address, channel and secret become the active ones.
pub fn set_default_device_index(index: i8) {
    if settings_select_device(index) {
        if let Some(device) = paired_device(&settings_get_pairing(), index) {
            stats_set_vehicle_type(device.vehicle_type);
        }
        stats_update();
    }
}
fn publish_default_vehicle() {
    let pairing = settings_get_pairing();
    if let Some(device) = paired_device(&pairing, pairing.default_index) {
        stats_set_vehicle_type(device.vehicle_type);
        stats_update();
    }
}
pub fn delete_paired_device_index(index: u8) -> bool {
    let Some(device) = get_paired_device(index) else { return false };
    if !settings_remove_device(index) {
        return false;
    }
    esp_now_del_peer(&device.mac);
    if get_paired_device_count() == 0 {
        connection_update_pairing_state(PairingState::Unpaired);
        connection_update_state(ConnectionState::Disconnected);
    } else {
        publish_default_vehicle();
    }
    save_pairing_data();
    true
}
pub fn get_paired_device_count() -> u8 {
    settings_get_pairing().device_count
}
pub fn get_default_device_index() -> i8 {
    settings_get_pairing().default_index
}
pub fn get_paired_device(index: u8) -> Option<PairedDevice> {
    paired_device(&settings_get_pairing(), i8::try_from(index).ok()?)
}
pub fn set_active_paired_device(index: u8) -> bool {
    if get_paired_device(index).is_none() {
        return false;
    }
    set_default_device_index(index as i8);
    save_pairing_data();
    true
}
pub fn set_current_default_device_secret(secret: u32) -> bool {
    settings_set_saved_secret(secret)
}

/// Saves the paired devices and the current peer soon. Never waits.
pub fn save_pairing_data() {
    logi!(TAG, "Saving pairing data...");
    // The device list must contain the current peer.
    settings_remember_active_peer();
    publish_default_vehicle();
    settings_queue_pairing_save();
}
/// Saves new paired boards. Call it on `Worker`. True: the caller must now start a reconnect to the default board,
/// also after a failed save.
pub fn replace_paired_devices(devices: &[PairedDevice], default_index: i8) -> (EspResult, bool) {
    let count = devices.len();
    if count > MAX_PAIRED_DEVICES || !(-1..count as i8).contains(&default_index) {
        return (Err(EspErr::INVALID_ARG), false);
    }
    let mut pairing = settings_get_pairing();
    for old in &pairing.devices[..pairing.device_count as usize] {
        if !devices.iter().any(|d| d.mac == old.mac) {
            esp_now_del_peer(&old.mac);
        }
    }
    pairing.devices = Default::default();
    pairing.devices[..count].copy_from_slice(devices);
    pairing.device_count = count as u8;
    select_loaded_device(&mut pairing, default_index);
    if !settings_publish_pairing(&pairing) {
        return (Err(EspErr::INVALID_ARG), false);
    }
    if let Some(device) = paired_device(&pairing, default_index) {
        stats_set_vehicle_type(device.vehicle_type);
    }
    save_pairing_data();
    let result = write_unsaved_pairing();
    connection_refresh_pairing_state();
    let reconnect = connection_get_pairing_state() == PairingState::Paired;
    if !reconnect {
        connection_update_state(ConnectionState::Disconnected);
    }
    (result, reconnect)
}
/// Bit 7 of the channel marks a Bluetooth board.
fn comms_mode(pairing: &PairingSettings, index: i8) -> CommsType {
    match paired_device(pairing, index) {
        Some(device) if device.channel & 0x80 != 0 => CommsType::Ble,
        _ => CommsType::Espnow,
    }
}
pub fn settings_get_board_comms_mode(index: i8) -> CommsType {
    comms_mode(&settings_get_pairing(), index)
}
pub fn settings_get_active_comms_mode() -> CommsType {
    let pairing = settings_get_pairing();
    comms_mode(&pairing, pairing.default_index)
}

/// Boot and disconnect policy: resets board data to the selected vehicle.
pub fn stats_init() {
    let device = u8::try_from(get_default_device_index()).ok().and_then(get_paired_device);
    stats_reset(device.map_or(VehicleType::Unspecified as u8, |d| d.vehicle_type));
    stats_update();
}
