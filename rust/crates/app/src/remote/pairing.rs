use super::{
    connection::{
        ConnectionState, PairingState, connection_connect_to_default_peer, connection_get_pairing_state,
        connection_set_auto_reconnect, connection_update_pairing_state, connection_update_state,
    },
    receiver::receiver_lock_channel,
    boards::save_pairing_data,
    control_events::{self, PairingEvent},
};
use crate::modules::{
    comms::*,
    protocol::*,
    settings_state::{settings_get_pairing, settings_set_pairing_secret, settings_set_peer},
};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_board::MIN_RCV_API_VERSION;
use pm_hal::{EspErr, loge, logi, logw};

const TAG: &CStr = c"PUBREMOTE-PAIRING";

/// A board is only paired while the user has the pairing screen open.
static SCREEN_OPEN: AtomicBool = AtomicBool::new(false);
pub fn pairing_set_screen_open(open: bool) {
    SCREEN_OPEN.store(open, SeqCst);
}
pub fn pairing_is_screen_open() -> bool {
    SCREEN_OPEN.load(SeqCst)
}

pub fn pairing_process_init_event(data: &[u8], event: &CommsEvent) -> bool {
    let ble = comms_get_active_type() == CommsType::Ble;
    let Some(channel) = protocol_decode_pair_init(data, &event.mac_addr, ble, event.chan) else {
        loge!(TAG, "Invalid pairing init packet (length or sender MAC)");
        return false;
    };
    logi!(TAG, "Got Pairing request from VESC Express");
    if !ble {
        logi!(TAG, "Board reports channel {} (heard on {})", data[6], event.chan);
    }
    settings_set_peer(&event.mac_addr, channel);
    let mut result = Err(EspErr::FAIL);
    if let Some(_lock) = receiver_lock_channel() {
        // Only the send decides, as in C.
        if !ble {
            let _ = comms_set_channel(channel);
        }
        let _ = comms_connect_peer(&event.mac_addr, channel);
        logi!(TAG, "Sending PAIR_BOND response on channel {channel}");
        result = comms_send(&event.mac_addr, &protocol_encode_pair_response());
    }
    if let Err(error) = result {
        loge!(TAG, "Error sending pairing data: {}", error.0);
        return false;
    }
    connection_update_pairing_state(PairingState::Pairing);
    true
}
pub fn pairing_process_bond_event(data: &[u8]) -> bool {
    if connection_get_pairing_state() != PairingState::Pairing {
        return false;
    }
    let Some(secret) = protocol_decode_pair_secret(data) else { return false };
    settings_set_pairing_secret(secret);
    logi!(TAG, "Code received; waiting for pairing confirmation");
    control_events::pairing(PairingEvent::SecretReceived(secret));
    connection_update_pairing_state(PairingState::Pending);
    true
}
pub fn pairing_process_completion_event(data: &[u8]) -> bool {
    if connection_get_pairing_state() != PairingState::Pending {
        return false;
    }
    let Some(accepted) = protocol_decode_pair_complete(data) else { return false };
    if !accepted {
        logi!(TAG, "Pairing failed");
        connection_update_pairing_state(PairingState::Unpaired);
        return false;
    }
    connection_update_pairing_state(PairingState::Paired);
    logi!(TAG, "Pairing confirmed");
    save_pairing_data();
    connection_connect_to_default_peer();
    control_events::pairing(PairingEvent::Completed);
    true
}
pub fn handle_receiver_api_version_too_low(version: u8) {
    logw!(TAG, "Receiver API version too low: {version}. Disconnecting.");
    connection_set_auto_reconnect(false);
    connection_update_state(ConnectionState::Disconnected);
    let _ = comms_disconnect_peer(&settings_get_pairing().remote_addr);
    control_events::pairing(PairingEvent::IncompatibleReceiver { version, minimum: MIN_RCV_API_VERSION as u8 });
}
