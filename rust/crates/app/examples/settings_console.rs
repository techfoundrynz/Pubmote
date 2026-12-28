//! Stands in for `settings_console_test` of the C++ firmware in the test suite of
//! `firmware_tool`: set `SETTINGS_CONSOLE_TEST_BIN` to this program.
//! `metadata` prints the settings. `command` runs the `save_settings` line from the
//! input and prints both replies.
#[path = "../tests/settings_platform/mod.rs"]
mod settings_platform;
use pm_app::remote::settings_console::{get_settings_reply, save_settings_reply};
use pm_core::command_line::split_arguments;
use settings_platform::{STUBS, reset};
use std::process::ExitCode;

fn main() -> ExitCode {
    let _g = pm_hal::fake::start();
    reset();
    let mut request = vec!["settings".to_string()];
    match std::env::args().nth(1).as_deref() {
        Some("metadata") => {}
        Some("command") => {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).unwrap();
            let command = split_arguments(line.trim_end_matches(['\r', '\n']));
            let argv: Vec<_> = command.iter().map(String::as_str).collect();
            let (reply, code) = pm_hal::exec::block_on(save_settings_reply(&argv, &STUBS));
            println!("{reply}");
            if code != 0 {
                return ExitCode::FAILURE;
            }
            request.extend(command.into_iter().nth(2));
        }
        _ => {
            eprintln!("usage: settings_console metadata|command");
            return ExitCode::FAILURE;
        }
    }
    println!("{}", get_settings_reply(&request.iter().map(String::as_str).collect::<Vec<_>>(), &STUBS).0);
    ExitCode::SUCCESS
}
