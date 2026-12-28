//! The serial console: its commands, and a task that runs only while someone is
//! listening.
use super::{
    command_line::{self, print},
    line_editor::{self, LineEditor},
    powermanagement::enter_sleep,
    radio_session::{radio_session_reset_settings, radio_session_run},
    settings_console::{console_get_settings, console_save_settings},
};
pub use super::command_line::{Command, console_register};
use crate::modules::{
    diagnostic_log::{diagnostic_log_clear, diagnostic_log_snapshot},
    game_store::game_store_register_console,
    json::json_text,
};
use alloc::{boxed::Box, string::String};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};
use pm_hal::{
    ConsolePort, EspErr, EspResult, FOREVER, Pool, console, coredump, heap, logi,
    sync::Semaphore,
    system,
    task::{self, TaskConfig},
    time,
};

const TAG: &CStr = c"PUBREMOTE-CONSOLE";
/// JSON parse and print.
const STACK_BYTES: u32 = 6144;
const SMART_PROMPT: &str = "\x1b[0;32mpubconsole> \x1b[0m";
const DUMB_PROMPT: &str = "pubconsole> ";

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
/// Given by the console task when it ends.
static ENDED: Semaphore = Semaphore::new();

fn diagnostics_command(argv: &[&str]) -> i32 {
    match argv {
        [_, "clear"] => {
            let cleared = diagnostic_log_clear();
            print!("{{\"kind\":\"diagnostics_clear\",\"ok\":{cleared}}}\n");
            return !cleared as i32;
        }
        [_] => {}
        _ => {
            print!("{{\"kind\":\"diagnostics\",\"ok\":false,\"error\":\"Usage: diagnostics [clear]\"}}\n");
            return 1;
        }
    }
    let snapshot = diagnostic_log_snapshot();
    let (overwritten, truncated, dropped) =
        snapshot.as_ref().map_or((0, 0, 0), |s| (s.overwritten, s.truncated, s.dropped));
    let log = snapshot.as_ref().map_or(String::new().into(), |s| String::from_utf8_lossy(s.text()));
    let uptime_ms = time::now_us() as f64 / 1000.0;
    let sizes = [
        ("internal_free", heap::free_size(Pool::Internal)),
        ("internal_min", heap::minimum_free(Pool::Internal)),
        ("internal_largest", heap::largest_block(Pool::Internal)),
        ("psram_free", heap::free_size(Pool::Psram)),
    ];
    // Written straight to the port: a second copy of the log would need 16 KB more.
    let reply = json_text(|json| {
        json.open('{')?;
        json.member_string("kind", "diagnostics")?;
        json.member_number("version", 1.0)?;
        json.member_bool("ok", true)?;
        json.member_bool("capture_available", snapshot.is_some())?;
        json.member_string("build_id", pm_board::BUILD_ID)?;
        json.member_string("hardware", pm_board::BOARD)?;
        json.member_number("uptime_ms", uptime_ms)?;
        for (name, size) in sizes {
            json.member_number(name, size as f64)?;
        }
        json.member_number("overwritten", overwritten as f64)?;
        json.member_number("truncated", truncated as f64)?;
        json.member_number("dropped", dropped as f64)?;
        json.member_string("log", &log)?;
        json.close('}')
    });
    print!("{reply}\n");
    0
}

fn get_render_stats(_argv: &[&str]) -> i32 {
    print!(
        "render_stats frames={} time_us={}\n",
        super::display::display_get_frame_count(),
        time::now_us()
    );
    print!(
        "render_memory internal_free={} internal_min={} psram_free={} psram_largest={}\n",
        heap::free_size(Pool::Internal),
        heap::minimum_free(Pool::Internal),
        heap::free_size(Pool::Psram),
        heap::largest_block(Pool::Psram)
    );
    0
}

fn get_version(_argv: &[&str]) -> i32 {
    use pm_board::*;
    print!("version: {VERSION_MAJOR}.{VERSION_MINOR}.{VERSION_PATCH}\n");
    print!("variant: {RELEASE_VARIANT}\n");
    print!("hardware: {BOARD}\n");
    print!("build_date: {BUILD_DATE}\n");
    print!("build_id: {BUILD_ID}\n");
    0
}

fn reboot_command(_argv: &[&str]) -> i32 {
    logi!(TAG, "Rebooting...");
    system::restart()
}

fn shutdown_command(_argv: &[&str]) -> i32 {
    enter_sleep();
    0
}

fn erase_finished(result: EspResult) {
    if let Err(error) = result {
        pm_hal::loge!(TAG, "Failed to erase flash: {error}");
        return;
    }
    logi!(TAG, "Flash memory erased successfully.");
    system::restart()
}

fn erase_command(_argv: &[&str]) -> i32 {
    logi!(TAG, "Erasing flash memory...");
    if let Err(error) = radio_session_run(Box::new(radio_session_reset_settings), Some(Box::new(erase_finished))) {
        pm_hal::loge!(TAG, "Failed to queue flash erase: {error}");
        return -1;
    }
    0
}

fn crash_command(_argv: &[&str]) -> i32 {
    print!("Forcing a crash for testing backtrace decoding...\n");
    // Without optimisation of what the compiler may assume about null.
    let null = core::hint::black_box(core::ptr::null_mut::<i32>());
    // SAFETY: not valid on purpose. Address 0 is not writable, so the CPU raises
    // an exception, as in the C version.
    unsafe { null.write_volatile(42) };
    0
}

/// Erases a damaged dump, so that the next crash can be stored.
fn check_and_validate_coredump() -> EspResult {
    let result = coredump::image_check();
    if let Err(error @ (EspErr::INVALID_SIZE | EspErr::INVALID_CRC)) = result {
        print!("coredump: corrupt (err={}), erasing...\n", error.0);
        let _ = coredump::image_erase();
    }
    result
}

fn coredump_info_command(_argv: &[&str]) -> i32 {
    let found = check_and_validate_coredump().is_ok() && coredump::get_summary().is_ok();
    print!("coredump: {}\n", if found { "found" } else { "none" });
    0
}

fn coredump_print_command(_argv: &[&str]) -> i32 {
    if check_and_validate_coredump().is_err() {
        print!("coredump: none\n");
        return 0;
    }
    match coredump::get_summary() {
        Ok(summary) => {
            print!("coredump_task: {}\n", summary.exc_task);
            print!("coredump_backtrace:\n");
            print!("Backtrace:");
            for address in &summary.backtrace {
                print!(" 0x{address:x}");
            }
            print!("\n");
        }
        Err(error) => print!("No core dump found or failed to parse (err={})\n", error.0),
    }
    0
}

fn coredump_erase_command(_argv: &[&str]) -> i32 {
    match coredump::image_erase() {
        Ok(()) => print!("Core dump erased successfully\n"),
        Err(error) => print!("Failed to erase core dump (err={})\n", error.0),
    }
    0
}

fn complete_command(argv: &[&str]) -> i32 {
    let [_, prefix] = argv else {
        pm_hal::loge!(TAG, "Usage: complete <prefix>");
        return -1;
    };
    for name in command_line::completions(prefix) {
        print!("{name}\n");
    }
    0
}

/// In the order of the C firmware, which `help` and completion show. Its console
/// component moves `help` to the end.
fn register_commands() {
    let add = |command, help, func: fn(&[&str]) -> i32| {
        console_register(Command { command, help: Some(help), hint: None, func })
    };
    add(
        "version",
        "Get information about the current firmware build.\n\
         This command returns the version number, build date, and build ID.",
        get_version,
    );
    add(
        "diagnostics",
        "Read recent radio/OTA logs and memory metrics as JSON, or clear the capture.",
        diagnostics_command,
    );
    if pm_board::TEST_MODE {
        add("render_stats", "Read the rendered frame counter and uptime in microseconds.", get_render_stats);
    }
    add("reboot", "Reboot the device", reboot_command);
    add("shutdown", "Shutdown the device and enter sleep mode", shutdown_command);
    add("erase", "Erase the flash memory", erase_command);
    add(
        "settings",
        "Get settings values and metadata as one JSON object, echoing an optional request id",
        console_get_settings,
    );
    add(
        "save_settings",
        "Save a JSON object of changed settings (one escaped, quoted argument) with an optional request id",
        console_save_settings,
    );
    add("crash", "Force a crash to test backtrace decoding", crash_command);
    add("coredump_info", "Check for existence of a core dump", coredump_info_command);
    add("coredump_print", "Print the backtrace from the stored core dump", coredump_print_command);
    add("coredump_erase", "Erase the stored core dump", coredump_erase_command);
    add("complete", "Get autocompletion for a prefix", complete_command);
    game_store_register_console();
    command_line::register_help();
}

/// Reads and runs lines until [`console_stop`].
fn console_repl_task(dumb: bool) {
    print!(
        "\r\n\
         Type 'help' to get the list of commands.\r\n\
         Use UP/DOWN arrows to navigate through command history.\r\n\
         Press TAB when typing command name to auto-complete.\r\n"
    );
    if dumb {
        print!(
            "\r\n\
             Your terminal application does not support escape sequences.\n\n\
             Line editing and history features are disabled.\n\n\
             On Windows, try using Windows Terminal or Putty instead.\r\n"
        );
    }
    let prompt = if dumb { DUMB_PROMPT } else { SMART_PROMPT };
    let mut editor = LineEditor::new(prompt, dumb, command_line::completions, command_line::hint);
    while !STOP.load(SeqCst) {
        let Some(line) = editor.read_line() else {
            // Avoid spinning when the port has no input.
            task::delay_ms(10);
            continue;
        };
        editor.add_history(line.as_bytes());
        command_line::run(&line);
    }
    drop(editor);
    ENDED.give();
}

/// Installs the port driver and starts the task. Returns with neither on failure.
fn start_repl() -> EspResult {
    let uart = console::port() == ConsolePort::Uart0;
    if uart {
        console::install()?;
    }
    // On USB the terminal cannot answer: there is no input before the driver.
    let dumb = !line_editor::probe();
    if !uart {
        console::install()?;
    }
    STOP.store(false, SeqCst);
    let config = TaskConfig { name: c"console_repl", stack: STACK_BYTES, priority: 2, core: None };
    task::spawn(config, move || console_repl_task(dumb)).map(|_| ()).map_err(|_| {
        console::uninstall();
        EspErr::FAIL
    })
}

fn console_start() {
    // Wait until the task stack and the driver's buffers fit. console_poll_usb()
    // keeps trying.
    static LOW_MEMORY: AtomicBool = AtomicBool::new(false);
    let largest = heap::largest_block(Pool::Internal);
    if largest < STACK_BYTES as usize + 3072 {
        if !LOW_MEMORY.swap(true, SeqCst) {
            pm_hal::logw!(TAG, "Console waiting for memory (largest free block: {largest})");
        }
        return;
    }
    LOW_MEMORY.store(false, SeqCst);
    logi!(TAG, "Initializing console");
    register_commands();
    if let Err(error) = start_repl() {
        command_line::clear_commands();
        pm_hal::loge!(TAG, "Failed to initialize console REPL (err: {error}). Insufficient memory?");
        return;
    }
    RUNNING.store(true, SeqCst);
    logi!(TAG, "Console initialized");
}

/// Frees the task, the commands and the port driver. Waits for a command that is
/// still running.
fn console_stop() {
    if !RUNNING.swap(false, SeqCst) {
        return;
    }
    STOP.store(true, SeqCst);
    console::cancel_read();
    ENDED.take(FOREVER);
    command_line::clear_commands();
    console::uninstall();
    logi!(TAG, "Console stopped (err: ESP_OK)");
}

/// The console is worth its internal RAM only while something is listening. SOF
/// packets come from a real host, so a charger or power bank reads as
/// disconnected.
pub fn console_poll_usb() {
    static AGREE: AtomicU32 = AtomicU32::new(0);
    if console::port() != ConsolePort::UsbSerialJtag {
        return;
    }
    let connected = console::usb_connected();
    if connected == RUNNING.load(SeqCst) {
        AGREE.store(0, SeqCst);
        return;
    }
    // Debounced, so a cable settling does not install and uninstall the driver.
    if AGREE.fetch_add(1, SeqCst) + 1 < 4 {
        return;
    }
    AGREE.store(0, SeqCst);
    if connected {
        console_start();
    } else {
        console_stop();
    }
}

pub fn console_init() {
    // Straight to console_start, not through the debounce: at boot there is
    // nothing to settle.
    if console::port() != ConsolePort::UsbSerialJtag || console::usb_connected() {
        console_start();
    } else {
        logi!(TAG, "No USB host attached; console deferred");
    }
}
