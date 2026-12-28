//! The one way to restart the remote after which every saved setting is still there.
use core::ffi::CStr;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_hal::{logw, system};
use pm_settings::records::settings_flush;

const TAG: &CStr = c"PUBREMOTE-RESTART";
/// A flash write takes far less. A stuck `Worker` must not prevent the restart, which may be the cure.
const SAVE_TIMEOUT: Duration = Duration::from_secs(2);

/// Restarts when every save requested so far is in flash. In C the writes were done before `esp_restart`, because
/// the caller did them itself. Do not use it after a factory reset, which must not save anything again.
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
