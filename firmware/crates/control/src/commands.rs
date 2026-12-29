use crate::stats::{stats_publish_board, stats_update};
use crate::{
    connection::{ConnectionState, connection_get_state},
    events,
    pairing::handle_receiver_api_version_too_low,
};
use pm_core::protocol::{protocol_decode_board, protocol_is_board_data_v1};
use pm_hal::logd;
use pm_hal::time::now_ms as get_current_time_ms;
use pm_settings::state::settings_get_pairing;

/// Publishes telemetry of the board. False if it was ignored.
pub fn process_board_data(data: &[u8]) -> bool {
    if connection_get_state() == ConnectionState::Disconnected {
        return false;
    }
    let secret = settings_get_pairing().secret_code;
    let Some(reading) = protocol_decode_board(data, secret) else {
        if protocol_is_board_data_v1(data, secret) {
            // Without telemetry the link never comes up, so nobody asks this board for its version.
            handle_receiver_api_version_too_low(1);
        }
        logd!(c"PUBREMOTE-COMMANDS", "Ignoring invalid board telemetry");
        return false;
    };
    events::activity();
    stats_publish_board(&reading, get_current_time_ms());
    stats_update();
    true
}
