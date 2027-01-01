//! The `settings` and `save_settings` commands: one JSON line for each reply.
use crate::console::console_write;
use crate::{led::led_is_supported, radio_session::settings_replace_pairing, sleep_timer};
use alloc::string::{String, ToString};
use alloc::{boxed::Box, vec::Vec};
use core::fmt;
use pm_control::remoteinputs::input_pins_apply;
use pm_core::json::JsonWriter;
use pm_drivers::panel::PANEL;
use pm_hal::exec;
use pm_settings::schema::{SettingsPlatform, settings_apply_json, settings_describe_json};
use pm_settings::{
    dimming::{dimming_mode_supported, hbm_mode_supported},
    types::SETTINGS_VERSION,
};
use pm_settings::{
    input_pins::*,
    records::{SettingsChecks, settings_apply_imu_calibration},
};

pub const PLATFORM: SettingsPlatform = SettingsPlatform {
    supports_hbm: || PANEL.supports_hbm(),
    supports_led: led_is_supported,
    axis_pins: || input_pins_adc_capable_mask() & input_pins_assignable_mask(),
    button_pins: input_pins_button_capable_mask,
    pin_warnings: input_pins_warnings,
    validate_pins: input_pins_validate,
    apply_pins: |pins| Box::pin(input_pins_apply(pins)),
    apply_imu_calibration: settings_apply_imu_calibration,
    replace_pairing: settings_replace_pairing,
    reset_sleep_timer: sleep_timer::reset_sleep_timer,
};

/// Decides which stored values this board can use.
pub const CHECKS: SettingsChecks = SettingsChecks {
    dimming_mode_supported: |mode| dimming_mode_supported(mode, pm_board::IMU_ENABLED),
    hbm_mode_supported: |mode| hbm_mode_supported(mode, pm_board::IMU_ENABLED, PANEL.supports_hbm()),
    validate_pins: |pins| input_pins_validate(pins).map_err(|(_, reason)| reason),
};

/// Replies echo the id of the request, so that a late one is never taken for a
/// newer request.
fn valid_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn result(error: Option<&str>, id: Option<&str>) -> String {
    let mut text = String::new();
    let mut write = || -> fmt::Result {
        let mut json = JsonWriter::new(&mut text);
        json.open('{')?;
        json.member_string("kind", "settings_result")?;
        json.member_number("version", SETTINGS_VERSION as f64)?;
        json.member_bool("ok", error.is_none())?;
        if let Some(error) = error {
            json.member_string("error", error)?;
        }
        if let Some(id) = id {
            json.member_string("id", id)?;
        }
        json.close('}')
    };
    // Writing to a String cannot fail.
    let _ = write();
    text
}

/// The reply to `settings [id]`, and the exit code. Reads flash, so it runs on `Worker`.
pub fn get_settings_reply(argv: &[&str], platform: &SettingsPlatform) -> (String, i32) {
    let id = match argv {
        [_] => None,
        [_, id] if valid_id(id) => Some(*id),
        [_, _] => return (result(Some("Invalid request id"), None), -1),
        _ => return (result(Some("Usage: settings [id]"), None), -1),
    };
    (settings_describe_json(platform, id), 0)
}
/// The reply to `save_settings <json> [id]`, and the exit code.
pub async fn save_settings_reply(argv: &[&str], platform: &SettingsPlatform) -> (String, i32) {
    let (json, id) = match argv {
        [_, json] => (json, None),
        [_, json, id] if valid_id(id) => (json, Some(*id)),
        [_, _, _] => return (result(Some("Invalid request id"), None), -1),
        _ => return (result(Some("Expected one quoted JSON object and an optional id"), None), -1),
    };
    match settings_apply_json(json, platform).await {
        Ok(()) => (result(None, id), 0),
        Err(error) => (result(Some(&error), id), -1),
    }
}

async fn answer((mut text, code): (String, i32)) -> i32 {
    text.push('\n');
    console_write(text).await;
    code
}
pub async fn console_get_settings(argv: &[&str]) -> i32 {
    let argv: Vec<String> = argv.iter().map(|argument| argument.to_string()).collect();
    let run = move || get_settings_reply(&argv.iter().map(String::as_str).collect::<Vec<_>>(), &PLATFORM);
    answer(exec::on_worker(run).await).await
}
pub async fn console_save_settings(argv: &[&str]) -> i32 {
    answer(save_settings_reply(argv, &PLATFORM).await).await
}
