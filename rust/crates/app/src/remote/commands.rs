use super::{
    connection::{ConnectionState, connection_get_state},
    sleep_timer::reset_sleep_timer,
    time::get_current_time_ms,
};
use crate::modules::{
    protocol::protocol_decode_board,
    settings_state::settings_get_pairing,
    stats::{stats_publish_board, stats_update},
};
use pm_hal::logd;

/// Publishes telemetry of the board. False if it was ignored.
pub fn process_board_data(data: &[u8]) -> bool {
    if connection_get_state() == ConnectionState::Disconnected {
        return false;
    }
    let Some(reading) = protocol_decode_board(data, settings_get_pairing().secret_code) else {
        logd!(c"PUBREMOTE-COMMANDS", "Ignoring invalid board telemetry");
        return false;
    };
    reset_sleep_timer();
    stats_publish_board(&reading, get_current_time_ms());
    stats_update();
    true
}
