//! The lock of the board. The transmitter sends the requests when it has nothing else to send.
use pm_core::{control::lock::Lock, protocol::*};
use pm_hal::sync::Critical;
use pm_settings::state::settings_get_pairing;

static LOCK: Critical<Lock> = Critical::new(Lock::new());

pub fn lock_set_read_interval(ms: i64) {
    LOCK.with(|lock| lock.set_read_interval(ms));
}
pub fn lock_toggle() {
    LOCK.with(Lock::toggle);
}
/// See [`pm_core::protocol::lock`]. `None`: the board has not answered, or is too old.
pub fn lock_state() -> Option<u8> {
    LOCK.with(|lock| lock.state())
}
pub fn lock_changing() -> bool {
    LOCK.with(|lock| lock.changing())
}
pub fn lock_take_failed() -> Option<bool> {
    LOCK.with(Lock::take_failed)
}
pub(crate) fn lock_link_lost() {
    LOCK.with(Lock::link_lost);
}
pub(crate) fn lock_next(now: i64, secret: u32) -> Option<[u8; PROTOCOL_LOCK_PACKET_BYTES]> {
    let (sequence, on) = LOCK.with(|lock| lock.next(now, secret))?;
    Some(protocol_encode_lock(secret, sequence, on))
}
pub(crate) fn lock_received(data: &[u8]) {
    if let Some((sequence, state)) = protocol_decode_lock(data, settings_get_pairing().secret_code) {
        LOCK.with(|lock| lock.received(sequence, state));
    }
}
