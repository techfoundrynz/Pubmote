//! The serial console: its commands, and the task that runs it while someone is
//! listening.
use crate::diagnostic_log::{diagnostic_log_clear, diagnostic_log_snapshot};
use crate::{
    powermanagement::enter_sleep,
    radio_session::{radio_session_reset_settings, radio_session_run},
    restart::restart_remote,
    settings_console::{console_get_settings, console_save_settings},
};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::{ffi::CStr, fmt, pin::Pin};
use embassy_futures::{
    join::join,
    select::{Either, select},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_core::{
    command_line::{self, Commands, HELP_HINT, HELP_TEXT, split_arguments},
    json::JsonWriter,
    line_editor::{Event, LineEditor, Names, PROBE, PROBE_TIMEOUT_MS, probe_answered},
};
use pm_hal::{
    ConsolePort, EspErr, EspResult, Pool, console, coredump, exec, heap, log, loge, logi, system, task,
    time::{self, delay_ticks},
};

const TAG: &CStr = c"PUBMOTE-CONSOLE";
const SMART_PROMPT: &str = "\x1b[0;32mpubconsole> \x1b[0m";
const DUMB_PROMPT: &str = "pubconsole> ";
/// How often the console looks for a USB host.
const POLL_MS: u32 = 250;
/// So many polls must agree, so that a cable that settles does not start and stop
/// the console.
const AGREEING_POLLS: u32 = 4;

/// Gets the arguments, with the command name first, and returns the exit code.
pub type Handler = for<'a> fn(&'a [&'a str]) -> Reply<'a>;
/// Not `Send`: the console driver of the device stays on one core.
pub type Reply<'a> = Pin<Box<dyn Future<Output = i32> + 'a>>;
pub type Command = command_line::Command<Handler>;

/// What the console needs from the crates above it.
pub struct ConsoleHooks {
    /// The console starts after the splash screen, because it can wait for a terminal.
    pub splash_visible: fn() -> bool,
    /// Frames drawn since boot, for `render_stats`.
    pub frame_count: fn() -> u32,
    /// Listed behind the console's own commands.
    pub commands: Vec<Command>,
}

#[derive(Clone, Copy)]
enum Action {
    Run(Handler),
    RenderStats,
    Complete,
    Help,
}
struct Shell {
    commands: Commands<Action>,
    frame_count: fn() -> u32,
}

/// Prints to the console, behind all log lines that came before.
pub async fn console_write(text: String) {
    log::flush().await;
    console::write(text.as_bytes()).await;
}
/// `printf` for console commands. Waits until the text is sent.
#[macro_export]
macro_rules! console_print {
    ($($text:tt)*) => { $crate::console::console_write(alloc::format!($($text)*)).await };
}
use console_print as print;

async fn diagnostics_command(argv: &[&str]) -> i32 {
    match argv {
        [_, "clear"] => {
            let cleared = diagnostic_log_clear();
            print!("{{\"kind\":\"diagnostics_clear\",\"ok\":{cleared}}}\n");
            !cleared as i32
        }
        [_] => {
            // Formats up to 16 KB of log.
            console_write(exec::on_worker(diagnostics_reply).await).await;
            0
        }
        _ => {
            print!("{{\"kind\":\"diagnostics\",\"ok\":false,\"error\":\"Usage: diagnostics [clear]\"}}\n");
            1
        }
    }
}
/// The only way to know the real need: `tools/stack_check.py` cannot follow calls through pointers.
async fn stacks_command() -> i32 {
    for stack in exec::on_worker(task::stack_use).await {
        print!("{:<10} {:5} bytes, {:5} never used\n", stack.name.to_str().unwrap_or(""), stack.size, stack.unused);
    }
    0
}
fn diagnostics_reply() -> String {
    let snapshot = diagnostic_log_snapshot();
    let (overwritten, truncated, dropped) =
        snapshot.as_ref().map_or((0, 0, 0), |s| (s.overwritten, s.truncated, s.dropped));
    let log = snapshot.as_ref().map_or("".into(), |s| String::from_utf8_lossy(s.text()));
    let link = pm_control::link::link_stats();
    let numbers = [
        ("uptime_ms", time::now_us() as f64 / 1000.0),
        ("internal_free", heap::free_size(Pool::Internal) as f64),
        ("internal_min", heap::minimum_free(Pool::Internal) as f64),
        ("internal_largest", heap::largest_block(Pool::Internal) as f64),
        ("psram_free", heap::free_size(Pool::Psram) as f64),
        ("overwritten", overwritten as f64),
        ("truncated", truncated as f64),
        ("dropped", dropped as f64),
        ("signal_dbm", pm_control::stats::stats_snapshot().signal_strength as f64),
        ("packets_delivered", link.delivered as f64),
        ("packets_lost", link.lost as f64),
        ("send_time_us", link.send_us as f64),
    ];
    let mut text = String::with_capacity(log.len() + 512);
    let mut write = || -> fmt::Result {
        let mut json = JsonWriter::new(&mut text);
        json.open('{')?;
        json.member_string("kind", "diagnostics")?;
        json.member_number("version", 1.0)?;
        json.member_bool("ok", true)?;
        json.member_bool("capture_available", snapshot.is_some())?;
        json.member_string("build_id", pm_board::BUILD_ID)?;
        json.member_string("hardware", pm_board::BOARD)?;
        for (name, value) in numbers {
            json.member_number(name, value)?;
        }
        json.member_string("log", &log)?;
        json.close('}')
    };
    // Writing to a String cannot fail.
    let _ = write();
    text.push('\n');
    text
}

async fn get_render_stats(frames: u32) -> i32 {
    print!(
        "render_stats frames={frames} time_us={}\n\
         render_memory internal_free={} internal_min={} psram_free={} psram_largest={}\n",
        time::now_us(),
        heap::free_size(Pool::Internal),
        heap::minimum_free(Pool::Internal),
        heap::free_size(Pool::Psram),
        heap::largest_block(Pool::Psram)
    );
    0
}

async fn get_version(_argv: &[&str]) -> i32 {
    use pm_board::{
        BOARD, BUILD_DATE, BUILD_ID, RELEASE_VARIANT, VERSION_MAJOR as major, VERSION_MINOR as minor,
        VERSION_PATCH as patch,
    };
    print!(
        "version: {major}.{minor}.{patch}\nvariant: {RELEASE_VARIANT}\nhardware: {BOARD}\nbuild_date: {BUILD_DATE}\n\
         build_id: {BUILD_ID}\n"
    );
    0
}

async fn reboot_command(_argv: &[&str]) -> i32 {
    logi!(TAG, "Rebooting...");
    restart_remote().await
}

async fn shutdown_command(_argv: &[&str]) -> i32 {
    enter_sleep();
    0
}

fn erase_finished(result: EspResult) {
    if let Err(error) = result {
        loge!(TAG, "Failed to erase flash: {error}");
        return;
    }
    logi!(TAG, "Flash memory erased successfully.");
    // Not `restart_remote`: nothing may be saved after the erase.
    system::restart()
}
/// `radio_session_reset_settings` waits for unsaved settings before it erases.
async fn erase_command(_argv: &[&str]) -> i32 {
    logi!(TAG, "Erasing flash memory...");
    if let Err(error) = radio_session_run(Box::pin(radio_session_reset_settings()), Box::new(erase_finished)) {
        loge!(TAG, "Failed to queue flash erase: {error}");
        return -1;
    }
    0
}

async fn crash_command(_argv: &[&str]) -> i32 {
    print!("Forcing a crash for testing backtrace decoding...\n");
    // Hidden from the compiler, which may assume that nobody writes to null.
    let null = core::hint::black_box(core::ptr::null_mut::<i32>());
    // SAFETY: not valid on purpose. Address 0 is not writable, so the CPU raises an exception.
    unsafe { null.write_volatile(42) };
    0
}

/// Erases a damaged dump, so that the next crash can be stored.
async fn check_and_validate_coredump() -> EspResult {
    let result = exec::on_worker(coredump::image_check).await;
    if let Err(error @ (EspErr::INVALID_SIZE | EspErr::INVALID_CRC)) = result {
        print!("coredump: corrupt (err={}), erasing...\n", error.0);
        let _ = exec::on_worker(coredump::image_erase).await;
    }
    result
}
async fn coredump_info_command(_argv: &[&str]) -> i32 {
    let found = check_and_validate_coredump().await.is_ok() && exec::on_worker(coredump::get_summary).await.is_ok();
    print!("coredump: {}\n", if found { "found" } else { "none" });
    0
}
async fn coredump_print_command(_argv: &[&str]) -> i32 {
    if check_and_validate_coredump().await.is_err() {
        print!("coredump: none\n");
        return 0;
    }
    match exec::on_worker(coredump::get_summary).await {
        Ok(summary) => {
            let backtrace: String = summary.backtrace.iter().map(|address| format!(" 0x{address:x}")).collect();
            print!("coredump_task: {}\ncoredump_backtrace:\nBacktrace:{backtrace}\n", summary.exc_task);
        }
        Err(error) => print!("No core dump found or failed to parse (err={})\n", error.0),
    }
    0
}
async fn coredump_erase_command(_argv: &[&str]) -> i32 {
    match exec::on_worker(coredump::image_erase).await {
        Ok(()) => print!("Core dump erased successfully\n"),
        Err(error) => print!("Failed to erase core dump (err={})\n", error.0),
    }
    0
}

impl Shell {
    /// `help` and completion show the commands in this order.
    fn new(hooks: ConsoleHooks) -> Shell {
        let mut list = Vec::new();
        let mut add =
            |command, help, func| list.push(command_line::Command { command, help: Some(help), hint: None, func });
        let run = |handler: Handler| Action::Run(handler);
        add(
            "version",
            "Get information about the current firmware build.\n\
             This command returns the version number, build date, and build ID.",
            run(|argv| Box::pin(get_version(argv))),
        );
        add(
            "diagnostics",
            "Read recent radio/OTA logs and memory metrics as JSON, or clear the capture.",
            run(|argv| Box::pin(diagnostics_command(argv))),
        );
        add("stacks", "Show how much of each stack was never used", run(|_| Box::pin(stacks_command())));
        if pm_board::TEST_MODE {
            let help = "Read the rendered frame counter and uptime in microseconds.";
            add("render_stats", help, Action::RenderStats);
        }
        add("reboot", "Reboot the device", run(|argv| Box::pin(reboot_command(argv))));
        add("shutdown", "Shutdown the device and enter sleep mode", run(|argv| Box::pin(shutdown_command(argv))));
        add("erase", "Erase the flash memory", run(|argv| Box::pin(erase_command(argv))));
        add(
            "settings",
            "Get settings values and metadata as one JSON object, echoing an optional request id",
            run(|argv| Box::pin(console_get_settings(argv))),
        );
        add(
            "save_settings",
            "Save a JSON object of changed settings (one escaped, quoted argument) with an optional request id",
            run(|argv| Box::pin(console_save_settings(argv))),
        );
        add("crash", "Force a crash to test backtrace decoding", run(|argv| Box::pin(crash_command(argv))));
        add("coredump_info", "Check for existence of a core dump", run(|argv| Box::pin(coredump_info_command(argv))));
        add(
            "coredump_print",
            "Print the backtrace from the stored core dump",
            run(|argv| Box::pin(coredump_print_command(argv))),
        );
        add("coredump_erase", "Erase the stored core dump", run(|argv| Box::pin(coredump_erase_command(argv))));
        add("complete", "Get autocompletion for a prefix", Action::Complete);
        let others = hooks.commands.into_iter();
        list.extend(others.map(|Command { command, help, hint, func }| command_line::Command {
            command,
            help,
            hint,
            func: Action::Run(func),
        }));
        list.push(command_line::Command {
            command: "help",
            help: Some(HELP_TEXT),
            hint: Some(HELP_HINT),
            func: Action::Help,
        });
        Shell { commands: Commands(list), frame_count: hooks.frame_count }
    }

    async fn complete_command(&self, argv: &[&str]) -> i32 {
        let [_, prefix] = argv else {
            loge!(TAG, "Usage: complete <prefix>");
            return -1;
        };
        let names = self.commands.complete(prefix);
        print!("{}", names.iter().map(|name| format!("{name}\n")).collect::<String>());
        0
    }

    async fn run(&self, line: &str) {
        let argv = split_arguments(line);
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        let Some(name) = argv.first() else {
            return;
        };
        let Some(command) = self.commands.find(name) else {
            return print!("Unrecognized command\n");
        };
        let result = match command.func {
            Action::Run(handler) => handler(&argv).await,
            Action::RenderStats => get_render_stats((self.frame_count)()).await,
            Action::Complete => self.complete_command(&argv).await,
            Action::Help => {
                let (text, result) = self.commands.help(&argv);
                console_write(text).await;
                result
            }
        };
        if result != 0 {
            print!("Command returned non-zero error code: 0x{result:x} ({})\n", EspErr(result).name());
        }
    }

    /// Reads and runs lines until `stop`. A command that runs then is finished first.
    async fn repl(&self, stop: &Signal<CriticalSectionRawMutex, ()>) {
        let dumb = !probe().await;
        logi!(TAG, "Console initialized");
        print!(
            "\r\n\
             Type 'help' to get the list of commands.\r\n\
             Use UP/DOWN arrows to navigate through command history.\r\n\
             Press TAB when typing command name to auto-complete.\r\n{}",
            if dumb {
                "\r\n\
                 Your terminal application does not support escape sequences.\n\n\
                 Line editing and history features are disabled.\n\n\
                 On Windows, try using Windows Terminal or Putty instead.\r\n"
            } else {
                ""
            }
        );
        let mut editor = LineEditor::new(if dumb { DUMB_PROMPT } else { SMART_PROMPT }, dumb);
        loop {
            log::flush().await;
            editor.start();
            let event = loop {
                console::write(&editor.take_output()).await;
                let asked = time::now_ms();
                let Either::Second(byte) = select(stop.wait(), console::read()).await else {
                    return;
                };
                let event = editor.key(byte, (time::now_ms() - asked) as u32, &self.commands);
                if event != Event::Editing {
                    break event;
                }
            };
            console::write(&editor.take_output()).await;
            if let Event::Line(line) = event {
                editor.add_history(line.as_bytes());
                self.run(&line).await;
            }
        }
    }
}

/// Whether the terminal knows escape sequences.
async fn probe() -> bool {
    console::write(PROBE).await;
    let answer = async {
        if console::port() == ConsolePort::UsbSerialJtag {
            // As in ESP-IDF, nobody reads USB input at this point. So the answer goes to the first command line,
            // and every terminal gets the simple mode.
            return core::future::pending().await;
        }
        let mut read = 0;
        while !probe_answered(&mut read, console::read().await) {}
    };
    with_timeout(Duration::from_millis(PROBE_TIMEOUT_MS as u64), answer).await.is_ok()
}

/// Returns when enough polls in a row found this state.
async fn usb_becomes(connected: bool) {
    let mut agree = 0;
    while agree < AGREEING_POLLS {
        delay_ticks(POLL_MS).await;
        agree = if console::usb_connected().await == connected { agree + 1 } else { 0 };
    }
}

/// Permanent, on the `System` executor.
///
/// The console works only while something is listening. Start-of-frame packets come
/// from a real host, so a charger or power bank reads as disconnected.
pub async fn console_task(hooks: ConsoleHooks) {
    while (hooks.splash_visible)() {
        delay_ticks(20).await;
    }
    let shell = Shell::new(hooks);
    let stop = Signal::new();
    if console::port() != ConsolePort::UsbSerialJtag {
        logi!(TAG, "Initializing console");
        join(shell.repl(&stop), console::receive()).await;
        return;
    }
    // At boot there is nothing to settle, so one look is enough.
    if !console::usb_connected().await {
        logi!(TAG, "No USB host attached; console deferred");
        usb_becomes(true).await;
    }
    loop {
        logi!(TAG, "Initializing console");
        let detached = async {
            usb_becomes(false).await;
            stop.signal(());
        };
        select(join(shell.repl(&stop), detached), console::receive()).await;
        logi!(TAG, "Console stopped (err: {})", EspErr(0).name());
        usb_becomes(true).await;
    }
}
