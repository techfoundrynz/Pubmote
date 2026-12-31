//! The lights of the board. The transmitter asks for them when it has nothing else to send.
use pm_core::control::lights::Lights;
use pm_core::protocol::*;
use pm_hal::sync::Critical;
use pm_settings::state::settings_get_pairing;

static LIGHTS: Critical<Lights> = Critical::new(Lights::new());

pub fn lights_set_read_interval(ms: i64) {
    LIGHTS.with(|lights| lights.set_read_interval(ms));
}
pub fn lights_change(change: &LightsChange) {
    LIGHTS.with(|lights| lights.change(change));
}
pub fn lights_view() -> Option<BoardLights> {
    LIGHTS.with(|lights| lights.view())
}
pub(crate) fn lights_link_lost() {
    LIGHTS.with(Lights::link_lost);
}
pub(crate) fn lights_next(now: i64, secret: u32) -> Option<[u8; PROTOCOL_LIGHTS_PACKET_BYTES]> {
    let (sequence, change) = LIGHTS.with(|lights| lights.next(now, secret))?;
    Some(protocol_encode_lights(secret, sequence, &change))
}
pub(crate) fn lights_received(data: &[u8]) {
    if let Some((sequence, state)) = protocol_decode_lights(data, settings_get_pairing().secret_code) {
        LIGHTS.with(|lights| lights.received(sequence, state));
    }
}
