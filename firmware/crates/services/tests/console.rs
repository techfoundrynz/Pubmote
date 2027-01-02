//! The console commands, and the start and stop of the USB console.
use pm_control::boards::save_pairing_data;
use pm_hal::{
    ConsolePort, CoredumpSummary, EspErr, console,
    fake::{self, console as port, exec, time},
    time::{delay_ticks, now_ms},
};
use pm_services::{
    console::{Command, ConsoleHooks, Reply, console_task},
    settings_console::CHECKS,
};
use pm_settings::{records::settings_init, store::nvs_read_int};
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering::SeqCst};

static SPLASH_LOOKS: AtomicU32 = AtomicU32::new(0);
static SPLASH_LOOKS_LEFT: AtomicU32 = AtomicU32::new(0);
static LAST_LOOK_MS: AtomicI64 = AtomicI64::new(0);

/// Visible for the first `SPLASH_LOOKS_LEFT` looks.
fn splash_visible() -> bool {
    SPLASH_LOOKS.fetch_add(1, SeqCst);
    LAST_LOOK_MS.store(now_ms(), SeqCst);
    SPLASH_LOOKS_LEFT.fetch_update(SeqCst, SeqCst, |left| left.checked_sub(1)).is_ok()
}

/// Takes 2 seconds, then fails with code 1.
fn slow<'a>(argv: &'a [&'a str]) -> Reply<'a> {
    Box::pin(async move {
        delay_ticks(2000).await;
        console::write(format!("slow {argv:?}\n").as_bytes()).await;
        1
    })
}
fn start(splash_looks: u32) {
    SPLASH_LOOKS.store(0, SeqCst);
    SPLASH_LOOKS_LEFT.store(splash_looks, SeqCst);
    let slow = Command { command: "slow", help: Some("Waits"), hint: None, func: slow };
    exec::spawn(console_task(ConsoleHooks { splash_visible, frame_count: || 7, commands: vec![slow] }));
}
fn output() -> String {
    String::from_utf8(port::take_output()).unwrap()
}
/// The texts of the console's log lines since the last call.
fn logged() -> Vec<String> {
    let lines = fake::log::lines();
    fake::log::reset();
    lines.iter().filter_map(|line| Some(line.split_once("PUBMOTE-CONSOLE: ")?.1.trim_end().into())).collect()
}
/// Starts the console as at boot with a host attached, and skips the banner.
fn open() {
    port::set_connected(true);
    start(0);
    exec::run_for_ms(600);
    assert!(output().ends_with("Putty instead.\r\npubconsole> "));
    logged();
}
fn command(line: &str) -> String {
    port::send(&format!("{line}\n"));
    exec::run_until_idle();
    let output = output();
    // The terminal gets its own input back, then the answer and a prompt.
    let answer = output.strip_prefix(&format!("{line}\n")).unwrap_or_else(|| panic!("no echo: {output:?}"));
    answer.strip_suffix("pubconsole> ").unwrap_or_else(|| panic!("no prompt: {output:?}")).into()
}

#[test]
fn starts_once_and_only_after_the_splash_screen() {
    for initially_visible in [false, true] {
        let _g = fake::start();
        port::set_connected(true);
        start(if initially_visible { 3 } else { 0 });
        exec::run_for_ms(59);
        if initially_visible {
            // Every 20 ms, and nothing has started yet.
            assert_eq!((SPLASH_LOOKS.load(SeqCst), logged()), (3, vec![]));
        }
        exec::run_for_ms(10_000);
        let waits = if initially_visible { 3 } else { 0 };
        assert_eq!(SPLASH_LOOKS.load(SeqCst), waits + 1);
        assert_eq!(LAST_LOOK_MS.load(SeqCst), 20 * waits as i64);
        // Exactly one start, and the polls that follow see nothing to do.
        assert_eq!(logged(), ["Initializing console", "Console initialized"]);
    }
}

#[test]
fn banner_and_prompt() {
    let _g = fake::start();
    port::set_connected(true);
    start(0);
    exec::run_for_ms(499);
    // The terminal gets half a second to answer. On USB nobody reads the answer.
    assert_eq!(output(), "\x1b[5n");
    port::send("\x1b[0n");
    exec::run_for_ms(1);
    let expected = "\r\nType 'help' to get the list of commands.\r\n\
                    Use UP/DOWN arrows to navigate through command history.\r\n\
                    Press TAB when typing command name to auto-complete.\r\n\
                    \r\nYour terminal application does not support escape sequences.\n\n\
                    Line editing and history features are disabled.\n\n\
                    On Windows, try using Windows Terminal or Putty instead.\r\npubconsole> ";
    assert!(output().starts_with(expected));
}

#[test]
fn the_uart_console_knows_its_terminal() {
    let _g = fake::start();
    console::set_port(ConsolePort::Uart0);
    start(0);
    exec::run_until_idle();
    assert_eq!(output(), "\x1b[5n");
    port::send("\x1b[0n");
    exec::run_until_idle();
    // The simple terminal's hint is missing. The editor asks for the width.
    let text = output();
    assert!(text.ends_with("auto-complete.\r\n\x1b[6n\0"), "{text:?}");
    port::send("\x1b[1;1R\x1b[1;80R");
    exec::run_until_idle();
    assert!(output().contains("\x1b[0;32mpubconsole> \x1b[0m"));
    port::set_key_delay(50);
    port::send("compl\t co\n");
    exec::run_until_idle();
    assert!(output().contains("\ncoredump_info\ncoredump_print\ncoredump_erase\ncomplete\n"));
    // Without USB the console never stops.
    exec::run_for_ms(60_000);
    assert_eq!(logged(), ["Initializing console", "Console initialized"]);
}

#[test]
fn waits_for_a_host_and_ignores_a_settling_cable() {
    let _g = fake::start();
    start(0);
    exec::run_until_idle();
    assert_eq!(logged(), ["No USB host attached; console deferred"]);
    // Three polls of 250 ms agree, the fourth does not.
    for _ in 0..5 {
        port::set_connected(true);
        exec::run_for_ms(750);
        port::set_connected(false);
        exec::run_for_ms(250);
    }
    assert!(logged().is_empty());
    port::set_connected(true);
    exec::run_for_ms(750);
    assert!(logged().is_empty());
    exec::run_for_ms(250);
    assert_eq!(logged(), ["Initializing console"]);
}

#[test]
fn stops_a_waiting_read_and_starts_again() {
    let _g = fake::start();
    open();
    for _ in 0..3 {
        port::send("half a li");
        port::set_connected(false);
        exec::run_for_ms(740);
        assert!(logged().is_empty());
        exec::run_for_ms(260);
        assert_eq!(logged(), ["Console stopped (err: ESP_OK)"]);
        // Nobody reads while it is stopped.
        output();
        port::send("x");
        exec::run_for_ms(5000);
        assert_eq!((port::input_left(), output().as_str()), (1, ""));

        port::set_connected(true);
        exec::run_for_ms(1600);
        assert_eq!(logged(), ["Initializing console", "Console initialized"]);
        assert!(output().ends_with("pubconsole> x"));
        // The half line is gone, and the new console works.
        port::send("\n");
        exec::run_until_idle();
        assert_eq!(output(), "\nUnrecognized command\npubconsole> ");
    }
}

#[test]
fn a_running_command_ends_before_the_console_stops() {
    let _g = fake::start();
    open();
    port::send("slow \"a b\"\n");
    exec::run_for_ms(10);
    port::set_connected(false);
    exec::run_for_ms(1900);
    assert!(logged().is_empty());
    output();
    exec::run_for_ms(100);
    assert_eq!(output(), "slow [\"slow\", \"a b\"]\nCommand returned non-zero error code: 0x1 (ERROR)\npubconsole> ");
    assert_eq!(logged(), ["Console stopped (err: ESP_OK)"]);
    exec::run_for_ms(10_000);
    assert!(logged().is_empty());
}

#[test]
fn plain_commands() {
    let _g = fake::start();
    open();
    assert_eq!(command(""), "");
    assert_eq!(command("nothing"), "Unrecognized command\n");
    let version = command("version");
    let lines: Vec<&str> = version.lines().collect();
    assert_eq!(lines.len(), 5);
    for (line, start) in lines.iter().zip(["version: ", "variant: ", "hardware: ", "build_date: ", "build_id: "]) {
        assert!(line.starts_with(start) && line.len() > start.len(), "{line:?}");
    }
    assert_eq!(command("complete co"), "coredump_info\ncoredump_print\ncoredump_erase\ncomplete\n");
    assert_eq!(command("complete"), "Command returned non-zero error code: 0xffffffff (ESP_FAIL)\n");
    assert_eq!(logged(), ["Usage: complete <prefix>"]);
    let names: String =
        command("help -v 0").lines().filter(|l| !l.is_empty()).map(|l| format!("{} ", l.trim())).collect();
    assert_eq!(
        names,
        "version diagnostics stacks reboot shutdown erase settings save_settings crash coredump_info \
         coredump_print coredump_erase complete slow help  [<string>] [-v <0|1>] "
    );
    time::advance_ms(400);
    port::send("reboot\n");
    let restart = std::panic::catch_unwind(std::panic::AssertUnwindSafe(exec::run_until_idle));
    assert!(restart.is_err() && fake::system::restarts() == 1);
    assert_eq!(logged(), ["Rebooting..."]);
}

/// `save_pairing_data` returns before the paired boards are in flash: `Worker` writes them later.
#[test]
fn a_restart_waits_for_the_paired_boards() {
    let _g = fake::start();
    open();
    settings_init(&CHECKS);
    // `settings_save_task` does not run here, as if `Worker` was busy.
    save_pairing_data();
    exec::run_until_idle();
    assert_eq!(nvs_read_int("paired_count"), Err(EspErr::NVS_NOT_FOUND));
    port::send("reboot\n");
    let restart = std::panic::catch_unwind(std::panic::AssertUnwindSafe(exec::run_until_idle));
    assert!(restart.is_err() && fake::system::restarts() == 1);
    assert_eq!(nvs_read_int("paired_count"), Ok(0));
}

#[test]
fn core_dump_commands() {
    let _g = fake::start();
    open();
    let summary = CoredumpSummary { exc_task: "ui".into(), backtrace: vec![0x4037_1234, 0x4200_0001] };
    fake::coredump::set_image(Ok(summary));
    assert_eq!(command("coredump_info"), "coredump: found\n");
    assert_eq!(command("coredump_print"), "coredump_task: ui\ncoredump_backtrace:\nBacktrace: 0x40371234 0x42000001\n");
    assert_eq!(command("coredump_erase"), "Core dump erased successfully\n");
    assert_eq!(command("coredump_info"), "coredump: none\n");
    assert_eq!(command("coredump_print"), "coredump: none\n");
    // A damaged dump is erased, so that the next crash can be stored.
    fake::coredump::set_image(Err(EspErr::INVALID_CRC));
    assert_eq!(command("coredump_info"), "coredump: corrupt (err=265), erasing...\ncoredump: none\n");
    assert_eq!(command("coredump_info"), "coredump: none\n");
}

#[test]
fn stacks_are_listed() {
    let _g = fake::start();
    open();
    assert_eq!(command("stacks"), "ui         33792 bytes, 18960 never used\n");
}

#[test]
fn diagnostics_reply() {
    let _g = fake::start();
    open();
    let reply = command("diagnostics");
    let keys = [
        "{\"kind\":\"diagnostics\",\"version\":1,\"ok\":true,\"capture_available\":",
        ",\"build_id\":\"",
        ",\"hardware\":\"",
        ",\"uptime_ms\":600,\"internal_free\":",
        ",\"internal_min\":",
        ",\"internal_largest\":",
        ",\"psram_free\":",
        ",\"overwritten\":",
        ",\"truncated\":",
        ",\"dropped\":",
        ",\"signal_dbm\":-255,\"packets_delivered\":0,\"packets_lost\":0,\"send_time_us\":0",
        ",\"log\":\"",
    ];
    let mut at = 0;
    for key in keys {
        at += reply[at..].find(key).unwrap_or_else(|| panic!("{key} not in order in {reply}"));
    }
    assert!(reply.ends_with("\"}\n"));
    assert_eq!(
        command("diagnostics x"),
        "{\"kind\":\"diagnostics\",\"ok\":false,\"error\":\"Usage: diagnostics [clear]\"}\n\
         Command returned non-zero error code: 0x1 (ERROR)\n"
    );
}
