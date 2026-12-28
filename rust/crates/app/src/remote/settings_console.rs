//! The `settings` and `save_settings` commands: one JSON line for each reply.
use super::{
    console::console_write,
    settings_api::{SettingsPlatform, settings_apply_json, settings_describe_json},
};
use super::{
    input_pins::*, led::led_is_supported, radio_session::settings_replace_pairing, remoteinputs::input_pins_apply,
    settings::settings_apply_imu_calibration, sleep_timer,
};
use crate::modules::settings_types::SETTINGS_VERSION;
use pm_drivers::panel::PANEL;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use pm_core::json::JsonWriter;
use pm_hal::exec;

pub const PLATFORM: SettingsPlatform = SettingsPlatform {
    supports_hbm: || PANEL.supports_hbm(),
    supports_led: led_is_supported,
    axis_pins: || input_pins_adc_capable_mask() & input_pins_assignable_mask(),
    button_pins: input_pins_button_capable_mask,
    pin_warnings: input_pins_warnings,
    validate_pins: input_pins_validate,
    // DEADLOCK: this runs on Worker and waits for a Worker job. Area console makes the caller async.
    apply_pins: |pins| pm_hal::exec::block_on(input_pins_apply(pins)),
    apply_imu_calibration: settings_apply_imu_calibration,
    replace_pairing: settings_replace_pairing,
    reset_sleep_timer: sleep_timer::reset_sleep_timer,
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

/// The reply to `settings [id]`, and the exit code.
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
pub fn save_settings_reply(argv: &[&str], platform: &SettingsPlatform) -> (String, i32) {
    let (json, id) = match argv {
        [_, json] => (json, None),
        [_, json, id] if valid_id(id) => (json, Some(*id)),
        [_, _, _] => return (result(Some("Invalid request id"), None), -1),
        _ => return (result(Some("Expected one quoted JSON object and an optional id"), None), -1),
    };
    match settings_apply_json(json, platform) {
        Ok(()) => (result(None, id), 0),
        Err(error) => (result(Some(&error), id), -1),
    }
}

/// Runs a command on `Worker`, because it reads or writes flash.
async fn answer(argv: &[&str], reply: fn(&[&str], &SettingsPlatform) -> (String, i32)) -> i32 {
    let argv: Vec<String> = argv.iter().map(|argument| argument.to_string()).collect();
    let run = move || reply(&argv.iter().map(String::as_str).collect::<Vec<_>>(), &PLATFORM);
    let (mut text, code) = exec::on_worker(run).await;
    text.push('\n');
    console_write(text).await;
    code
}
pub async fn console_get_settings(argv: &[&str]) -> i32 {
    answer(argv, get_settings_reply).await
}
pub async fn console_save_settings(argv: &[&str]) -> i32 {
    answer(argv, save_settings_reply).await
}
