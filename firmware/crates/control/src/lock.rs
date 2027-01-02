//! The lock of the board. The transmitter sends the requests when it has nothing else to send.
use pm_core::{
    control::lock::{Lock, LockPage},
    protocol::*,
};
use pm_hal::sync::Critical;
use pm_settings::state::settings_get_pairing;

static LOCK: Critical<Lock> = Critical::new(Lock::new());

pub fn lock_page_opened() {
    LOCK.with(Lock::page_opened);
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
pub fn lock_page() -> LockPage {
    LOCK.with(|lock| lock.page())
}
pub fn lock_had_alarm() -> bool {
    LOCK.with(|lock| lock.had_alarm())
}
pub fn lock_is_ringing() -> bool {
    LOCK.with(|lock| lock.is_ringing())
}
pub fn lock_close_page() {
    LOCK.with(Lock::close_page);
}
pub fn lock_take_warned() -> bool {
    LOCK.with(Lock::take_warned)
}
pub(crate) fn lock_link_lost() {
    LOCK.with(Lock::link_lost);
}
pub(crate) fn lock_next(now: i64, secret: u32) -> Option<[u8; PROTOCOL_LOCK_PACKET_BYTES]> {
    let (sequence, change) = LOCK.with(|lock| lock.next(now, secret))?;
    Some(protocol_encode_lock(secret, sequence, change))
}
pub(crate) fn lock_received(data: &[u8]) {
    if let Some((sequence, state)) = protocol_decode_lock(data, settings_get_pairing().secret_code) {
        LOCK.with(|lock| lock.received(sequence, state));
    }
}
/// Test controls.
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    pub fn reset() {
        LOCK.with(|lock| *lock = Lock::new());
    }
    /// The board answers a request with this state.
    pub fn answer(state: u8) {
        LOCK.with(|lock| {
            lock.page_opened();
            if let Some((sequence, _)) = lock.next(pm_hal::time::now_ms(), 0) {
                lock.received(sequence, state);
            }
        });
    }
}
