//! The `game` command through the console, as `scripts/install_game.py` uses it.
use pm_app::{
    modules::game_store::*,
    remote::console::{ConsoleHooks, console_task},
};
use pm_hal::fake::{self, console as port, exec};
use sha2::{Digest, Sha256};

fn command(line: &str) -> String {
    port::send(&format!("{line}\n"));
    exec::run_until_idle();
    let output = String::from_utf8(port::take_output()).unwrap();
    let answer = output.strip_prefix(&format!("{line}\n")).unwrap_or_else(|| panic!("no echo: {output:?}"));
    answer.strip_suffix("pubconsole> ").unwrap_or_else(|| panic!("no prompt: {output:?}")).into()
}
fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn installs_a_game() {
    let _g = fake::start();
    port::set_connected(true);
    let commands = vec![game_store_console_command()];
    exec::spawn(console_task(ConsoleHooks { splash_visible: || false, frame_count: || 0, commands }));
    exec::run_for_ms(600);
    port::take_output();

    // The console itself adds the second line, as in ESP-IDF.
    let error =
        "GAME ERROR Invalid command or unformatted LittleFS\nCommand returned non-zero error code: 0x1 (ERROR)\n";
    assert_eq!(command("game abort"), error);
    assert_eq!(command("game format ERASE_LITTLEFS"), "GAME OK\n");
    let source = std::fs::read("../../../fs/games/flappy.lua").unwrap();
    assert_eq!(command(&format!("game begin flappy {} {}", source.len(), hex(&Sha256::digest(&source)))), "GAME OK\n");
    for (i, part) in source.chunks(64).enumerate() {
        assert_eq!(command(&format!("game chunk {} {}", i * 64, hex(part))), "GAME OK\n");
    }
    assert_eq!(command("game commit"), "GAME OK\n");
    assert!(game_store_read("flappy").unwrap() == source);
    assert!(command("help").contains("Install games using scripts/install_game.py"));
}
