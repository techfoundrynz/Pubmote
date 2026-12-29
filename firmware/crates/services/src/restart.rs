//! The one way to restart the remote after which every saved setting is still there.
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_control::comms::CommsType;
use pm_hal::{logw, system};
use pm_settings::records::settings_flush;

const TAG: &CStr = c"PUBREMOTE-RESTART";
/// A flash write takes far less. A stuck `Worker` must not prevent the restart, which may be the cure.
const SAVE_TIMEOUT: Duration = Duration::from_secs(2);

/// Restarts when every save requested so far is in flash: `Worker` writes them some time after the request. Do not
/// use it after a factory reset, which must not save anything again.
pub async fn restart_remote() -> ! {
    settings_saved().await;
    system::restart()
}
/// Returns when every save requested so far is in flash, or after [`SAVE_TIMEOUT`].
pub async fn settings_saved() {
    if with_timeout(SAVE_TIMEOUT, settings_flush()).await.is_err() {
        logw!(TAG, "Restarting although the settings are not saved after {} s", SAVE_TIMEOUT.as_secs());
    }
}
/// Notes for the next start: open the Pairing page with this protocol. Any other value means nothing.
const PAIR_ESPNOW: u32 = 0x5041_4900;
const PAIR_BLE: u32 = PAIR_ESPNOW + 1;
static PAIRING: AtomicBool = AtomicBool::new(false);

/// The next start opens the Pairing page and uses `kind`.
pub fn pair_after_restart(kind: CommsType) {
    system::set_restart_note(match kind {
        CommsType::Espnow => PAIR_ESPNOW,
        CommsType::Ble => PAIR_BLE,
    });
}
/// The protocol of a pairing that goes on after this restart. Call it once, when the radio starts.
pub(crate) fn pairing_protocol() -> Option<CommsType> {
    let kind = match system::take_restart_note()? {
        PAIR_ESPNOW => CommsType::Espnow,
        PAIR_BLE => CommsType::Ble,
        _ => return None,
    };
    PAIRING.store(true, SeqCst);
    Some(kind)
}
/// Whether the UI must open the Pairing page now. True only once.
pub fn take_pairing_request() -> bool {
    PAIRING.swap(false, SeqCst)
}
static REQUESTED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// [`restart_remote`] for callers that cannot wait, such as the UI.
pub fn request_restart() {
    REQUESTED.signal(());
}
/// Runs on `System` for good.
pub async fn restart_task() {
    REQUESTED.wait().await;
    restart_remote().await
}
