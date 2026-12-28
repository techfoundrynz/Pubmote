//! The `settings` and `save_settings` commands: one JSON line for each reply.
use super::{
    console::console_write,
    settings_api::{PLATFORM, SettingsPlatform, settings_apply_json, settings_describe_json},
};
use crate::modules::settings_types::SETTINGS_VERSION;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use pm_core::json::JsonWriter;
use pm_hal::exec;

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
