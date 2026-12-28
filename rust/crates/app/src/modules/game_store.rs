//! The console command of [`pm_storage::game_store`].
use crate::remote::console::{Command, console_write};
use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};
use pm_hal::exec;
pub use pm_storage::game_store::*;

/// `scripts/install_game.py` waits for the answer.
async fn run(argv: &[&str]) -> i32 {
    let argv: Vec<String> = argv.iter().map(|argument| argument.to_string()).collect();
    let command = move || game_command(&argv.iter().map(String::as_str).collect::<Vec<_>>());
    match exec::on_worker(command).await {
        Ok(()) => {
            console_write("GAME OK\n".into()).await;
            0
        }
        Err(message) => {
            console_write(alloc::format!("GAME ERROR {message}\n")).await;
            1
        }
    }
}
/// `game_store_register_console` in C. The console gets it through `ConsoleHooks::commands`.
pub fn game_store_console_command() -> Command {
    Command {
        command: "game",
        help: Some("Install games using scripts/install_game.py"),
        hint: None,
        func: |argv| Box::pin(run(argv)),
    }
}
