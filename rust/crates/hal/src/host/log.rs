use core::{ffi::CStr, fmt};
use std::{format, println, string::String, sync::Mutex, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    None = 0,
    Error,
    Warn,
    Info,
    Debug,
    Verbose,
}
static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn enabled(level: Level, _tag: &CStr) -> bool {
    level <= Level::Info
}
/// `tag` "*" sets the default level.
pub fn set_level(_tag: &CStr, _level: Level) {}
pub fn write(level: Level, tag: &CStr, args: fmt::Arguments) {
    let letter = ["", "E", "W", "I", "D", "V"][level as usize];
    let line = format!("{letter} ({}) {}: {args}\n", super::time::now_ms(), tag.to_str().unwrap());
    if std::env::var_os("PUBMOTE_LOG").is_some() {
        std::print!("{line}");
    }
    LINES.lock().unwrap().push(line);
}
/// Plain console output, without a log prefix.
pub fn print(args: fmt::Arguments) {
    let _ = println!("{args}");
}
/// Writes the queued lines to the console. The fake has no queue.
pub async fn writer() -> ! {
    core::future::pending().await
}
/// Writes the queued lines now.
pub fn flush() {}
pub mod fake {
    use super::*;
    pub fn reset() {
        LINES.lock().unwrap().clear();
    }
    /// All log lines since the last reset.
    pub fn lines() -> Vec<String> {
        LINES.lock().unwrap().clone()
    }
}
