//! Saves the preferences of the user, which counts as use of the remote.
use super::{settings_api::settings_save_device_preferences, sleep_timer::reset_sleep_timer};
use pm_hal::{EspResult, loge};

pub fn save_device_settings() -> EspResult {
    reset_sleep_timer();
    settings_save_device_preferences().inspect_err(|e| loge!(c"PUBREMOTE-SETTINGS", "Failed to save device settings: {e}"))
}
