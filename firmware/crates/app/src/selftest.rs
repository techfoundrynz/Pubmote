//! Checks the hardware of a real remote, for builds with the feature `selftest`.
//!
//! The remote boots as usual, but the tasks of the board link do not start, so it never sends a packet that
//! could move a vehicle. When a computer is connected, all checks run once. The console command `selftest` runs
//! them again.
//!
//! Registers of the RTC domain keep their values through most resets, so a driver can work only because another
//! firmware set one of them. So before the checks count, the remote clears that domain with a reset and goes through
//! a deep sleep, see [`selftest_task`].
//!
//! Every check stands alone and has a time limit. Its output starts with its number and name, and ends with one line
//! `selftest <number> <name> PASS|FAIL|SKIP <ms> ms <text>`.
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use core::{
    pin::Pin,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::SeqCst},
};
use embassy_time::{Duration, with_timeout};
use pm_board as board;
use pm_control::{
    comms::{self, CommsType},
    remoteinputs::{joystick_data, remote_data},
    stats::stats_snapshot,
};
use pm_core::haptic::HapticFeedbackPattern;
use pm_hal::{
    ConsolePort, EspErr, EspResult, NvsValue, Pool, ResetReason, adc, console, coredump, exec::on_worker, flash, gpio,
    heap, nvs, poll_time, sleep, sync::Mutex, system, task, time, time::delay_ticks, ulp, wakeup,
};
use pm_net::wifi::{wifi_init, wifi_scan_networks, wifi_uninit};
use pm_screens::{
    display::{display_get_frame_count, perf::measure_full_frame},
    screens::display_test::{display_test_close, display_test_open, display_test_touches},
    ui::screen_status::is_splash_screen_active,
};
use pm_services::{
    buzzer::buzzer_set_tone,
    charge::charge_driver::{ChargeDiagnostics, charge_driver_get_diagnostics},
    console::{Command, Reply, console_write},
    haptic::{haptic_alert, haptic_stop_vibration},
    i2c::i2c_read,
    imu::{imu_driver_get_raw_data, imu_driver_is_initialized},
    led::{led_clear_alert, led_set_alert},
    powermanagement::{enter_sleep, power_management_is_power_connected},
    restart::settings_saved,
    sleep_timer::reset_sleep_timer,
    wake_button_sampler::{
        WakeButtonSample, wake_button_program, wake_button_sampler_prepare, wake_button_sampler_result,
    },
};
use pm_settings::{
    state::{settings_get_calibration, settings_get_device, settings_get_pins},
    types::{INPUT_PIN_DISABLED, LedMode},
};
use pm_storage::fs;

/// Why a check did not pass.
pub enum Stop {
    Fail(String),
    /// This board does not have it.
    Skip(&'static str),
}
impl From<String> for Stop {
    fn from(text: String) -> Self {
        Stop::Fail(text)
    }
}
impl From<&str> for Stop {
    fn from(text: &str) -> Self {
        Stop::Fail(text.into())
    }
}
/// The text for the result line.
type Verdict = Result<String, Stop>;

struct Check {
    name: &'static str,
    about: &'static str,
    limit_s: u32,
    /// Only runs when asked for by name, because it restarts the remote.
    on_request: bool,
    run: fn() -> Pin<Box<dyn Future<Output = Verdict>>>,
}
macro_rules! checks {
    ($($name:ident, $limit:literal, $on_request:literal, $about:literal;)*) => {
        const CHECKS: &[Check] = &[$(Check {
            name: stringify!($name),
            about: $about,
            limit_s: $limit,
            on_request: $on_request,
            run: || Box::pin($name()),
        }),*];
    };
}
checks! {
    boot, 5, false, "why it started, the version, and the result of a restart that a check asked for";
    memory, 10, false, "free memory, a pattern in PSRAM and DMA memory";
    psram, 60, false, "how octal PSRAM reads its data, a pattern in most of it, and the code there compared with the flash";
    clock, 5, false, "length of a pause, and the time to run a job on Worker";
    partitions, 5, false, "flash size, partition table, and which app runs and starts next";
    storage, 10, false, "settings storage: writes, reads back and removes values in its own namespace";
    files, 20, false, "file system: size, and reads every file";
    display, 15, false, "time of five full repaints";
    touch, 20, false, "touch the screen while it shows red, green, blue, white and black";
    stick, 10, false, "move the stick: raw values, voltage, calibration and result";
    button, 20, false, "press the button shortly";
    imu, 10, false, "acceleration at rest is 1 g";
    charger, 10, false, "charger registers and battery voltage";
    haptic, 5, false, "vibrates";
    buzzer, 5, false, "beeps";
    led, 10, false, "shows red, green and blue";
    sampler, 5, false, "program of the wake button sampler in RTC memory";
    espnow, 30, false, "starts ESP-NOW and listens on every channel. Sends nothing";
    ble, 30, false, "starts Bluetooth and looks for boards";
    wifi, 30, false, "starts the Wi-Fi station and looks for networks. Joins none";
    stacks, 10, false, "unused stack of each thread, after all other checks";
    wake, 30, true, "deep sleep of 3 s, then the remote starts again and runs all checks";
    sleep, 30, true, "deep sleep; wake it with the button, then the next start reports the result";
    watchdog, 30, true, "stops feeding the task watchdog, then the next start reports the result";
    crash, 10, true, "crashes, then the next start checks the reason and the core dump";
}

async fn line(text: String) {
    console_write(text + "\n").await;
}
/// A line of the running check.
macro_rules! info {
    ($($text:tt)*) => { line(format!("  {}", format_args!($($text)*))).await };
}
fn failed(what: &'static str) -> impl FnOnce(EspErr) -> String {
    move |error| format!("{what}: {error}")
}
fn must(ok: bool, text: impl FnOnce() -> String) -> Result<(), Stop> {
    if ok { Ok(()) } else { Err(Stop::Fail(text())) }
}

// ─── Runner ──────────────────────────────────────────────────────────────────

/// The result lines of the last run, for `selftest results`.
static RESULTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Ends the run when it is dropped.
struct Running;
impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, SeqCst);
    }
}

async fn run(number: usize, check: &Check) -> bool {
    reset_sleep_timer();
    line(format!("selftest {number:02} {} START {}", check.name, check.about)).await;
    let started = time::now_ms();
    let verdict = with_timeout(Duration::from_secs(check.limit_s as u64), (check.run)()).await;
    let ms = time::now_ms() - started;
    let (word, text) = match verdict {
        Ok(Ok(text)) => ("PASS", text),
        Ok(Err(Stop::Skip(text))) => ("SKIP", text.into()),
        Ok(Err(Stop::Fail(text))) => ("FAIL", text),
        Err(_) => ("FAIL", format!("no result within {} s", check.limit_s)),
    };
    let result = format!("selftest {number:02} {} {word} {ms} ms {text}", check.name);
    RESULTS.lock().push(result.clone());
    line(result).await;
    word != "FAIL"
}
/// Runs the named checks, or all that need no request. Returns false if one failed or is not known.
async fn run_checks(names: &[&str]) -> bool {
    if RUNNING.swap(true, SeqCst) {
        line("selftest is already running".into()).await;
        return false;
    }
    let _running = Running;
    RESULTS.lock().clear();
    let (mut total, mut good) = (0, true);
    for name in names {
        if !CHECKS.iter().any(|check| check.name == *name) {
            line(format!("selftest: no check named {name}, see selftest list")).await;
            good = false;
        }
    }
    let mut failures = 0;
    for (number, check) in CHECKS.iter().enumerate() {
        if if names.is_empty() { !check.on_request } else { names.contains(&check.name) } {
            total += 1;
            failures += !run(number + 1, check).await as u32;
        }
    }
    line(format!("selftest DONE {total} checks, {failures} failed")).await;
    good && failures == 0
}
async fn selftest(argv: &[&str]) -> i32 {
    match argv {
        [_, "list"] => {
            for (number, check) in CHECKS.iter().enumerate() {
                let request = if check.on_request { " (only by name)" } else { "" };
                line(format!("{:02} {:<10} {}{request}", number + 1, check.name, check.about)).await;
            }
            0
        }
        [_, "results"] => {
            let results = RESULTS.lock().clone();
            for result in results {
                line(result).await;
            }
            0
        }
        _ => !run_checks(&argv[1..]).await as i32,
    }
}
/// The console command.
pub fn selftest_command() -> Command {
    fn run<'a>(argv: &'a [&'a str]) -> Reply<'a> {
        Box::pin(selftest(argv))
    }
    Command {
        command: "selftest",
        help: Some("Test the hardware: all checks, or only the named ones. Also: list, results"),
        hint: Some(" [<name>...]"),
        func: run,
    }
}

// ─── First run ───────────────────────────────────────────────────────────────

const NAMESPACE: &str = "selftest";
/// What the check `boot` expects after a restart.
const EXPECTED: &str = "expected";
const EXPECT_WAKE: u8 = 1;
const EXPECT_WATCHDOG: u8 = 2;
const EXPECT_CRASH: u8 = 3;
const EXPECT_RTC_RESET: u8 = 4;
const EXPECT_TIMER_WAKE: u8 = 5;
/// As [`EXPECT_TIMER_WAKE`], but a check failed before the sleep.
const EXPECT_TIMER_WAKE_FAILED: u8 = 6;

/// The checks after the reset of the RTC domain. Nobody has to touch the remote. The last one restarts it.
const BEFORE_SLEEP: &[&str] = &[
    "boot", "memory", "psram", "display", "stick", "imu", "charger", "haptic", "sampler", "espnow", "ble", "wifi",
    "wake",
];
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FirstRun {
    /// Clear the RTC domain. The next start goes on with `BeforeSleep`.
    ResetRtc,
    /// Run [`BEFORE_SLEEP`]. The next start goes on with `All`.
    BeforeSleep,
    All,
    /// After a crash. Another restart would hide its reason, and could go on for ever.
    AllButStale,
}
/// It cannot loop: after a restart, a step that restarts the remote needs the note of the step before or a power-on.
/// `ResetRtc` needs neither, but leads to a note, or without one to the reason `Wdt`.
fn first_run(note: Option<u8>, reason: ResetReason, rtc_is_fresh: bool) -> FirstRun {
    use ResetReason::*;
    match note {
        Some(EXPECT_RTC_RESET) => FirstRun::BeforeSleep,
        Some(_) => FirstRun::All,
        None if matches!(reason, Panic | IntWdt | TaskWdt | Wdt | Brownout | PowerGlitch | CpuLockup) => {
            FirstRun::AllButStale
        }
        None if rtc_is_fresh => FirstRun::BeforeSleep,
        None => FirstRun::ResetRtc,
    }
}
/// Runs the checks once, when the remote has started and a computer listens. On `System`.
///
/// This takes up to three starts: a reset that clears the RTC domain, unless the remote comes from a power-on. Then
/// the checks that need nobody, and a deep sleep. Then all checks.
pub async fn selftest_task() {
    while is_splash_screen_active() || console::port() == ConsolePort::UsbSerialJtag && !console::usb_connected().await
    {
        delay_ticks(250).await;
    }
    delay_ticks(5000).await; // The console starts, and a person opens the port.
    let note = match on_worker(|| nvs::get(NAMESPACE, EXPECTED)).await {
        Ok(NvsValue::U8(note)) => Some(note),
        _ => None,
    };
    let mut step = first_run(note, system::reset_reason(), system::rtc_domain_is_fresh());
    if step == FirstRun::ResetRtc {
        // Without the note, the next start would not know that it must not do this again.
        if expect(EXPECT_RTC_RESET).await.is_ok() {
            line("selftest: restarting once to clear the RTC domain".into()).await;
            settings_saved().await;
            system::reset_rtc_domain();
        }
        step = FirstRun::AllButStale;
    }
    run_checks(if step == FirstRun::BeforeSleep { BEFORE_SLEEP } else { &[] }).await;
    if step == FirstRun::AllButStale {
        line("selftest: the RTC domain was not cleared, so these results do not count. Type reboot".into()).await;
    }
}

// ─── Restart checks ──────────────────────────────────────────────────────────

/// Leaves a note for the check `boot` after the restart.
async fn expect(what: u8) -> Result<(), Stop> {
    let note = move || nvs::set(NAMESPACE, EXPECTED, &NvsValue::U8(what));
    Ok(on_worker(note).await.map_err(failed("cannot store the note for the next start"))?)
}
async fn boot() -> Verdict {
    let (reason, causes) = (system::reset_reason(), sleep::wakeup_causes());
    let chip = system::chip_version();
    info!(
        "version {}.{}.{} build {} from {} for {}",
        board::VERSION_MAJOR,
        board::VERSION_MINOR,
        board::VERSION_PATCH,
        board::BUILD_ID,
        board::BUILD_DATE,
        board::BOARD
    );
    info!("chip revision {}, fuse block {}", chip.revision, chip.block_revision);
    info!(
        "reset {reason:?}, wake causes {causes:#x}, wake pins {:#x}, button sampler {:?}",
        sleep::ext1_wakeup_status(),
        wake_button_sampler_result()
    );
    let expected = on_worker(|| {
        let note = nvs::get(NAMESPACE, EXPECTED);
        if note.is_ok() {
            let _ = nvs::erase_key(NAMESPACE, EXPECTED);
        }
        note
    })
    .await;
    match expected {
        Ok(NvsValue::U8(EXPECT_WAKE)) => {
            must(reason == ResetReason::DeepSleep, || format!("reset {reason:?} instead of a wake from deep sleep"))?;
            must(causes & (wakeup::EXT0 | wakeup::EXT1) != 0, || format!("no pin woke it, causes {causes:#x}"))?;
            let sample = wake_button_sampler_result();
            must(sample == WakeButtonSample::Confirmed, || format!("woke, but the button sampler says {sample:?}"))?;
            Ok("woke from deep sleep with the button".into())
        }
        Ok(NvsValue::U8(EXPECT_RTC_RESET)) => {
            must(system::rtc_domain_is_fresh(), || format!("reset {reason:?} did not clear the RTC domain"))?;
            Ok("the RTC domain is as after a power-on".into())
        }
        Ok(NvsValue::U8(note @ (EXPECT_TIMER_WAKE | EXPECT_TIMER_WAKE_FAILED))) => {
            must(reason == ResetReason::DeepSleep, || format!("reset {reason:?} instead of a wake from deep sleep"))?;
            must(note == EXPECT_TIMER_WAKE, || "woke from deep sleep, but a check failed before it".into())?;
            // A press or the charger may come first. The remote slept all the same.
            let by = if causes & wakeup::TIMER != 0 { "the timer" } else { "a pin" };
            Ok(format!("woke from deep sleep with {by}"))
        }
        Ok(NvsValue::U8(EXPECT_WATCHDOG)) => {
            must(reason == ResetReason::TaskWdt, || format!("reset {reason:?} instead of the task watchdog"))?;
            Ok("the task watchdog restarted the remote".into())
        }
        Ok(NvsValue::U8(EXPECT_CRASH)) => {
            must(reason == ResetReason::Panic, || format!("reset {reason:?} instead of a crash"))?;
            on_worker(coredump::image_check).await.map_err(failed("the core dump is not valid"))?;
            let summary = on_worker(coredump::get_summary).await.map_err(failed("cannot read the core dump"))?;
            must(!summary.backtrace.is_empty(), || "the core dump has no backtrace".into())?;
            Ok(format!("core dump of {} with {} addresses", summary.exc_task, summary.backtrace.len()))
        }
        _ => Ok(format!("reset {reason:?}")),
    }
}
/// Turns the remote off, with a note for the next start.
async fn fall_asleep(note: u8) -> Verdict {
    expect(note).await?;
    enter_sleep();
    delay_ticks(25_000).await;
    let _ = on_worker(|| nvs::erase_key(NAMESPACE, EXPECTED)).await;
    Err("still awake after 25 s".into())
}
async fn wake() -> Verdict {
    // The fourth word of a result.
    let failed = RESULTS.lock().iter().any(|result| result.split(' ').nth(3) == Some("FAIL"));
    info!("sleeping for 3 s. If the screen stays dark for longer than ten seconds, hold the button for a second");
    sleep::wake_after(3000);
    let still_awake = fall_asleep(if failed { EXPECT_TIMER_WAKE_FAILED } else { EXPECT_TIMER_WAKE }).await;
    sleep::wake_after(0);
    still_awake
}
async fn sleep() -> Verdict {
    if settings_get_pins().btn1_gpio <= INPUT_PIN_DISABLED {
        return Err(Stop::Skip("no button, so nothing could wake it"));
    }
    info!("sleeping now. Wait until the screen is dark, then hold the button for a second");
    fall_asleep(EXPECT_WAKE).await
}
async fn watchdog() -> Verdict {
    expect(EXPECT_WATCHDOG).await?;
    info!("the remote restarts in about 5 s");
    let _never_fed = task::Wdt::new(c"selftest");
    delay_ticks(20_000).await;
    let _ = on_worker(|| nvs::erase_key(NAMESPACE, EXPECTED)).await;
    Err("no restart within 20 s".into())
}
async fn crash() -> Verdict {
    expect(EXPECT_CRASH).await?;
    info!("crashing now");
    panic!("asked for by the self-test");
}

// ─── Chip ────────────────────────────────────────────────────────────────────

/// The upper address bits count too, so that a mirrored block does not pass.
fn pattern(at: usize, seed: u8) -> u8 {
    (at ^ at >> 8 ^ at >> 16) as u8 ^ seed
}
fn fill(block: &mut [u8], seed: u8) {
    block.iter_mut().enumerate().for_each(|(at, byte)| *byte = pattern(at, seed));
}
fn is_filled(block: &[u8], seed: u8) -> bool {
    block.iter().enumerate().all(|(at, byte)| *byte == pattern(at, seed))
}
fn try_memory(pool: Pool, bytes: usize) -> Result<i64, &'static str> {
    let mut block = heap::Buffer::new(bytes, pool).ok_or("not enough memory")?;
    let start = time::now_us();
    for seed in [0, 0x5A] {
        fill(&mut block, seed);
        if !is_filled(&block, seed) {
            return Err("read back other bytes than written");
        }
    }
    Ok(time::now_us() - start)
}
async fn memory() -> Verdict {
    for (name, pool) in [("internal", Pool::Internal), ("PSRAM", Pool::Psram)] {
        let (free, largest, minimum) = (heap::free_size(pool), heap::largest_block(pool), heap::minimum_free(pool));
        info!("{name}: {free} free, largest block {largest}, least free {minimum}");
        must(free > 0, || format!("no free {name} memory"))?;
    }
    for (name, pool, bytes) in [("DMA", Pool::InternalDma, 4096), ("PSRAM", Pool::Psram, 256 * 1024)] {
        let us = on_worker(move || try_memory(pool, bytes)).await.map_err(|e| format!("{name}: {e}"))?;
        info!("{name}: {bytes} bytes written and read twice in {us} us");
    }
    let small = heap::small_blocks_in_psram();
    info!("atomics in PSRAM work: {:?}, small blocks of core 0 in PSRAM: {small}", heap::psram_atomics_work());
    must(small == 0, || format!("{small} small blocks are in PSRAM, where locks do not work"))?;
    Ok("memory works".into())
}
/// Every stack keeps this much. Interrupts use the stack of the running thread, and not all of them came yet.
const STACK_RESERVE: u32 = 1024;
/// Runs last, so that the drivers and the radio have run before.
async fn stacks() -> Verdict {
    let all = on_worker(task::stack_use).await;
    let mut full = Vec::new();
    for stack in &all {
        let name = stack.name.to_str().unwrap_or("");
        info!("stack of {name}: {} bytes, {} never used", stack.size, stack.unused);
        if stack.unused < STACK_RESERVE {
            full.push(name);
        }
    }
    must(full.is_empty(), || format!("less than {STACK_RESERVE} bytes left: {}", full.join(", ")))?;
    Ok(format!("{} stacks have room", all.len()))
}
/// The code segment of the running app: its address, and its place in the partition.
struct CodeSegment {
    address: u32,
    at: u32,
    len: u32,
}
fn code_segment(app: &flash::Partition) -> EspResult<Option<CodeSegment>> {
    /// The part of the address space where code from flash appears.
    const CODE: core::ops::Range<u32> = 0x4200_0000..0x4400_0000;
    let mut header = [0; 24];
    app.read(0, &mut header)?;
    let mut at = header.len() as u32;
    for _ in 0..header[1] {
        let mut segment = [0; 8];
        app.read(at, &mut segment)?;
        at += segment.len() as u32;
        let [address, len] = [0, 4].map(|n| u32::from_le_bytes([0, 1, 2, 3].map(|i| segment[n + i])));
        if CODE.contains(&address) {
            return Ok(Some(CodeSegment { address, at, len }));
        }
        at = at.saturating_add(len);
    }
    Ok(None)
}
/// Compares the code that the processor sees with the image in flash. Returns the number of bytes.
async fn compare_code() -> Result<usize, Stop> {
    const PAGE: usize = 0x1_0000;
    const PART: usize = 16 * 1024;
    let app = on_worker(flash::running_partition).await.ok_or("no partition contains the running app")?;
    let segment = on_worker(move || code_segment(&app)).await.map_err(failed("cannot read the running app"))?;
    let segment = segment.ok_or("the running app has no code segment")?;
    // The first page starts with the header of the segment, which is not code.
    let code = system::program_code();
    let skip = (segment.address as usize).wrapping_sub(code.as_ptr() as usize) % PAGE;
    let code = code.get(skip..).unwrap_or_default();
    let code = &code[..code.len().min(segment.len as usize)];
    must(!code.is_empty() && code.len() + 16 > segment.len as usize, || {
        format!("{} bytes of code in memory, {} in flash", code.len(), segment.len)
    })?;
    for (n, part) in code.chunks(PART).enumerate() {
        let at = n * PART;
        let wrong = on_worker(move || {
            let mut stored = vec![0; part.len()];
            app.read(segment.at + at as u32, &mut stored)?;
            Ok::<_, EspErr>(part.iter().zip(&stored).position(|(now, stored)| now != stored))
        });
        if let Some(wrong) = wrong.await.map_err(failed("cannot read the running app"))? {
            return Err(
                format!("the code at {:#x} differs from the flash", segment.address as usize + at + wrong).into()
            );
        }
    }
    Ok(code.len())
}
async fn psram() -> Verdict {
    match heap::psram_tuning() {
        Some(tuning) => info!("octal, {tuning}"),
        None => info!("quad, needs no tuning"),
    }
    // All are filled before the first is read, so each is another part of PSRAM. The rest stays free for the
    // running firmware, which uses PSRAM at the same time.
    const BLOCK: usize = 256 * 1024;
    const LEAVE: usize = 1024 * 1024;
    let (mut blocks, start) = (Vec::new(), time::now_ms());
    while blocks.len() < 32
        && heap::largest_block(Pool::Psram) >= BLOCK
        && heap::free_size(Pool::Psram) >= BLOCK + LEAVE
    {
        let seed = blocks.len() as u8;
        let block = on_worker(move || {
            let mut block = heap::Buffer::new(BLOCK, Pool::Psram)?;
            fill(&mut block, seed);
            Some(block)
        });
        blocks.push(block.await.ok_or("not enough memory")?);
    }
    let kilobytes = blocks.len() * BLOCK / 1024;
    for (seed, block) in blocks.into_iter().enumerate() {
        let good = on_worker(move || is_filled(&block, seed as u8)).await;
        must(good, || format!("block {seed} reads back other bytes than written"))?;
    }
    info!("{kilobytes} KB written and read in {} ms", time::now_ms() - start);
    must(kilobytes > 0, || "no free block of 256 KB".into())?;
    let start = time::now_ms();
    let code = compare_code().await?;
    let place = if system::code_in_psram() { "PSRAM" } else { "flash" };
    let expected = board::CODE_IN_PSRAM == system::code_in_psram();
    must(expected, || format!("the code runs from {place}, see the log of the start"))?;
    if let Some(tuning) = heap::psram_tuning() {
        must(tuning.tuned && tuning.setting.is_some(), || format!("works only with a fallback: {tuning}"))?;
    }
    Ok(format!("{} KB of code in {place} are right, checked in {} ms", code / 1024, time::now_ms() - start))
}
async fn clock() -> Verdict {
    let start = time::now_us();
    delay_ticks(200).await;
    let pause = time::now_us() - start;
    let start = time::now_us();
    on_worker(|| ()).await;
    let job = time::now_us() - start;
    info!("a pause of 200 ms took {pause} us, a job on Worker {job} us");
    for (task, us) in poll_time::longest() {
        info!("longest poll of {task}: {us} us");
    }
    must((199_000..230_000).contains(&pause), || format!("a pause of 200 ms took {pause} us"))?;
    Ok(format!("pause {pause} us, job {job} us"))
}
async fn partitions() -> Verdict {
    let table = on_worker(flash::partitions).await.map_err(failed("cannot read the partition table"))?;
    info!("flash: {} KB", flash::size() / 1024);
    for p in &table {
        info!(
            "{:<10} type {} subtype {:#04x} at {:#08x}, {} KB",
            p.label(),
            p.kind,
            p.subtype,
            p.address,
            p.size / 1024
        );
    }
    let end = table.iter().map(|p| p.address + p.size).max().unwrap_or(0);
    must(end <= flash::size(), || format!("the table ends at {end:#x}, behind the flash"))?;
    let (running, next, update) =
        on_worker(|| (flash::running_partition(), flash::boot_partition(), flash::next_update_partition())).await;
    let running = running.ok_or("no partition contains the running app")?;
    let next = next.ok_or("no app to start")?;
    let update = update.as_ref().map_or("nowhere", |p| p.label());
    let mut first = [0; 1];
    let first = on_worker(move || running.read(0, &mut first).map(|()| first[0])).await;
    must(first == Ok(0xE9), || format!("the running partition does not start with an app: {first:?}"))?;
    Ok(format!("runs {}, next start {}, next update into {update}", running.label(), next.label()))
}
async fn storage() -> Verdict {
    /// Removes what it wrote, also after an error. Only the empty namespace stays, as `nvs` cannot remove one.
    fn round_trip() -> Result<(), String> {
        let blob: Vec<u8> = (0..300u16).map(|n| n as u8 ^ 0xA5).collect();
        let values = [
            ("number", NvsValue::U32(0x1234_5678)),
            ("signed", NvsValue::I8(-5)),
            ("text", NvsValue::Str("Grüße".into())),
            ("blob", NvsValue::Blob(blob)),
            ("number", NvsValue::U32(42)), // Replaces the first.
        ];
        let result = values.iter().try_for_each(|(key, value)| {
            nvs::set(NAMESPACE, key, value).map_err(|e| format!("cannot write {key}: {e}"))?;
            match nvs::get(NAMESPACE, key) {
                Ok(read) if read == *value => Ok(()),
                Ok(read) => Err(format!("{key} came back as {read:?}")),
                Err(e) => Err(format!("cannot read {key}: {e}")),
            }
        });
        for key in ["number", "signed", "text", "blob"] {
            let _ = nvs::erase_key(NAMESPACE, key);
            if result.is_ok() && nvs::get(NAMESPACE, key) != Err(EspErr::NVS_NOT_FOUND) {
                return Err(format!("{key} is still there after its removal"));
            }
        }
        result
    }
    on_worker(round_trip).await?;
    Ok("numbers, text and a blob of 300 bytes".into())
}
async fn files() -> Verdict {
    fn read(path: &str) -> fs::FsResult<usize> {
        let mut file = fs::File::open(path, fs::OpenMode::Read)?;
        let mut block = vec![0; 4096];
        let mut total = 0;
        loop {
            match file.read(&mut block)? {
                0 => return Ok(total),
                bytes => total += bytes,
            }
        }
    }
    on_worker(fs::mount).await.map_err(failed("cannot mount littlefs"))?;
    let (size, used) = on_worker(fs::info).await.map_err(|e| format!("no information: {e:?}"))?;
    info!("littlefs: {} KB, {} KB used", size / 1024, used / 1024);
    let (mut count, mut bytes, start) = (0, 0, time::now_us());
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        let path = if folder.is_empty() { "/".into() } else { folder.clone() };
        let entries =
            on_worker(move || fs::read_dir(&path)).await.map_err(|e| format!("cannot list {folder}/: {e:?}"))?;
        for entry in entries {
            let path = format!("{folder}/{}", entry.name);
            if entry.is_dir {
                folders.push(path);
                continue;
            }
            let file = path.clone();
            let read = on_worker(move || read(&file)).await.map_err(|e| format!("cannot read {path}: {e:?}"))?;
            must(read == entry.size as usize, || format!("{path} has {read} bytes instead of {}", entry.size))?;
            (count, bytes) = (count + 1, bytes + read);
        }
    }
    Ok(format!("{count} files, {bytes} bytes in {} ms", (time::now_us() - start) / 1000))
}
async fn sampler() -> Verdict {
    let pins = settings_get_pins();
    if pins.btn1_gpio <= INPUT_PIN_DISABLED {
        return Err(Stop::Skip("no button"));
    }
    let (pin, level) = (pins.btn1_gpio, pins.btn1_active_level);
    // Only loaded here. It starts when the button wakes the chip, see the check `sleep`.
    let loaded = wake_button_sampler_prepare(pin as i32, level as i32);
    let program = wake_button_program(pin as u32, level as u32);
    let wrong = program.iter().enumerate().position(|(word, code)| ulp::read(word) != *code);
    ulp::disarm();
    loaded.map_err(failed("cannot load the program"))?;
    must(wrong.is_none(), || format!("word {wrong:?} of the program is wrong"))?;
    Ok(format!("{} words for GPIO {pin}", program.len()))
}

// ─── Screen and inputs ───────────────────────────────────────────────────────

async fn display() -> Verdict {
    const FRAMES: i64 = 5;
    let mut sum = [0; 4];
    for _ in 0..FRAMES {
        let frame = measure_full_frame().await.ok_or("the screen did not repaint within 1 s")?;
        let times = [frame.total_us, frame.prepare_us, frame.stats.render_us, frame.stats.wait_us];
        sum.iter_mut().zip(times).for_each(|(sum, time)| *sum += time);
        delay_ticks(50).await;
    }
    let [total, prepare, render, wait] = sum.map(|sum| sum / FRAMES);
    info!("{} x {} pixels, {} frames since the start", board::HOR_RES, board::VER_RES, display_get_frame_count());
    Ok(format!("full frame {total} us: scene {prepare}, draw {render}, wait for the panel {wait}"))
}
async fn touch() -> Verdict {
    if !board::TOUCH_ENABLED {
        return Err(Stop::Skip("no touch controller"));
    }
    display_test_open();
    info!("the screen changes its colour every 5 s. Touch it within 15 s, with several fingers if you like");
    let mut last = None;
    let end = time::now_ms() + 15_000;
    let mut leave = end;
    while time::now_ms() < leave {
        delay_ticks(100).await;
        let text = display_test_touches().await;
        if text.is_some() && text != last {
            if last.is_none() {
                leave = end.min(time::now_ms() + 5000); // A moment to try more.
            }
            info!("touched at {}", text.as_deref().unwrap_or("").replace('\n', ", "));
            last = text;
        }
    }
    display_test_close();
    last.map(|_| "the controller reports touches".into())
        .ok_or("nobody touched the screen, or it does not react".into())
}
async fn stick() -> Verdict {
    let pins = settings_get_pins();
    let c = settings_get_calibration();
    if pins.js_x_gpio <= INPUT_PIN_DISABLED && pins.js_y_gpio <= INPUT_PIN_DISABLED {
        return Err(Stop::Skip("no stick"));
    }
    info!("calibration X {}..{}..{}, Y {}..{}..{}", c.x_min, c.x_center, c.x_max, c.y_min, c.y_center, c.y_max);
    info!("deadband {}, expo {}, invert X {}, invert Y {}", c.deadband, c.expo, c.invert_x, c.invert_y);
    info!("move the stick in all directions for 5 s");
    let axes = [("X", pins.js_x_gpio), ("Y", pins.js_y_gpio)];
    let mut ranges = [(u16::MAX, 0); 2];
    for round in 0..250 {
        let raw = joystick_data();
        for ((low, high), value) in ranges.iter_mut().zip([raw.x, raw.y]) {
            (*low, *high) = ((*low).min(value), (*high).max(value));
        }
        if round % 25 == 0 {
            let result = remote_data();
            let mv = |gpio: i8, raw: u16| {
                let (unit, _) = adc::channel_of(gpio as i32)?;
                adc::raw_to_mv(unit, raw as i32).ok()
            };
            info!(
                "raw {:4} {:4}, mV {:?} {:?}, result {:+.3} {:+.3}, button {}",
                raw.x,
                raw.y,
                mv(pins.js_x_gpio, raw.x),
                mv(pins.js_y_gpio, raw.y),
                result.js_x,
                result.js_y,
                result.bt_c
            );
        }
        delay_ticks(20).await;
    }
    let mut text = String::new();
    for ((name, gpio), (low, high)) in axes.into_iter().zip(ranges) {
        if gpio > INPUT_PIN_DISABLED {
            // An open or shorted input stays at one end.
            must(high > 50 && low < 4045, || format!("{name} on GPIO {gpio} stays at {low}..{high}"))?;
            text += &format!("{name} {low}..{high} ");
        }
    }
    Ok(text)
}
async fn button() -> Verdict {
    let pins = settings_get_pins();
    if pins.btn1_gpio <= INPUT_PIN_DISABLED {
        return Err(Stop::Skip("no button"));
    }
    let primary = (pins.btn1_gpio as i32, pins.btn1_active_level != 0);
    let ms = press("the button", primary, "A long press turns the remote off").await?;
    let mut text = format!("pressed for {ms} ms");
    for extra in board::EXTRA_BUTTONS.into_iter().flatten() {
        let ms = press(extra.name, (extra.pin, extra.active_level != 0), "It does its usual job too").await?;
        text += &format!(", {} for {ms} ms", extra.name);
    }
    Ok(text)
}
/// Waits for a short press. Returns its length.
async fn press(name: &str, (pin, active_level): (i32, bool), note: &str) -> Result<i64, Stop> {
    let pressed = || gpio::level(pin) == active_level;
    let wait_for = async |state: bool, ms: i64| {
        let end = time::now_ms() + ms;
        while pressed() != state && time::now_ms() < end {
            delay_ticks(5).await;
        }
        pressed() == state
    };
    must(wait_for(false, 1000).await, || format!("{name} is pressed before the check"))?;
    info!("press {name} shortly, within 10 s. {note}");
    must(wait_for(true, 10_000).await, || format!("nobody pressed {name}, or it does not react"))?;
    let start = time::now_ms();
    let released = wait_for(false, 5000).await;
    let ms = time::now_ms() - start;
    must(released, || format!("{name} does not end its press"))?;
    Ok(ms)
}

// ─── Sensors and signals ─────────────────────────────────────────────────────

async fn imu() -> Verdict {
    if !board::IMU_ENABLED {
        return Err(Stop::Skip("no motion sensor"));
    }
    must(imu_driver_is_initialized(), || "the sensor did not start".into())?;
    const READS: usize = 20;
    let (mut sum, mut turn, mut valid) = ([0.0; 3], [0.0; 3], 0);
    for _ in 0..READS {
        let data = imu_driver_get_raw_data().await;
        if data.accel_valid {
            valid += 1;
            for (sum, value) in sum.iter_mut().zip([data.accel_x, data.accel_y, data.accel_z]) {
                *sum += value;
            }
            for (sum, value) in turn.iter_mut().zip([data.gyro_x, data.gyro_y, data.gyro_z]) {
                *sum += value;
            }
        }
        delay_ticks(20).await;
    }
    must(valid == READS, || format!("only {valid} of {READS} readings worked"))?;
    let [x, y, z] = sum.map(|sum| sum / READS as f32);
    let [gx, gy, gz] = turn.map(|sum| sum / READS as f32);
    info!("acceleration {x:+.3} {y:+.3} {z:+.3} g, turn rate {gx:+.2} {gy:+.2} {gz:+.2}, axes of the chip");
    let total = libm::sqrtf(x * x + y * y + z * z);
    must((0.85..1.15).contains(&total), || format!("{total:.3} g instead of 1 g. Was it moving?"))?;
    Ok(format!("{total:.3} g"))
}
/// Whether the registers have the limits that `drivers/src/sy6970.rs` sets. Too much current or voltage
/// damages the battery.
fn charger_is_safe(registers: &[i16]) -> Result<(), String> {
    let allowed: [(usize, i16, i16, &str); 5] = [
        (0x00, 0xBF, 0x1C, "input current is not 1500 mA"),
        (0x03, 0x30, 0x10, "charging is off, or the 5 V output is on"),
        (0x04, 0x7F, 0x10, "charge current is not 1024 mA"),
        (0x05, 0xFF, 0x10, "termination current is not 64 mA"),
        (0x06, 0xFD, 0x60, "charge voltage is not 4224 mV"),
    ];
    for (at, mask, value, text) in allowed {
        let read = registers.get(at).copied().unwrap_or(-1);
        if read < 0 || read & mask != value {
            return Err(format!("register {at:#04x} is {read:#04x}, {text}"));
        }
    }
    Ok(())
}
async fn charger() -> Verdict {
    if charge_driver_get_diagnostics().is_some() {
        // The power task reads them within a second after the first request. Until then there is no or an old copy.
        let asked = time::now_ms();
        let fresh = |d: &ChargeDiagnostics| d.sample_ms as i64 >= asked;
        let mut d = ChargeDiagnostics::EMPTY;
        for _ in 0..50 {
            delay_ticks(100).await;
            d = charge_driver_get_diagnostics().unwrap_or(d);
            if fresh(&d) {
                break;
            }
        }
        must(fresh(&d), || "the charger registers were not read".into())?;
        info!("{}: fault {:#x}, sampled {} ms after the start", d.chip, d.fault_current, d.sample_ms);
        let registers: String = d.registers.iter().map(|value| format!(" {value:02x}")).collect();
        info!("registers from 0x00:{registers}");
        charger_is_safe(&d.registers).map_err(|text| format!("STOP, disconnect USB: {text}"))?;
    }
    // From the power task, which reads the charger every second.
    let stats = stats_snapshot();
    let (mv, powered) = (stats.remote_battery_voltage, power_management_is_power_connected());
    info!("battery {mv} mV, {} %, USB power {powered}", stats.remote_battery_percentage);
    // Without a charger chip, a divider measures the battery. On the avaspark it shows about 4650 mV with USB.
    let highest = if charge_driver_get_diagnostics().is_some() { 4500 } else { 4900 };
    must((2800..=highest).contains(&mv), || format!("battery voltage {mv} mV"))?;
    Ok(format!("battery {mv} mV"))
}
async fn haptic() -> Verdict {
    if !board::HAPTIC_ENABLED {
        return Err(Stop::Skip("no vibration motor"));
    }
    const DRV2605: u8 = 0x5A;
    let mut status = [0];
    i2c_read(DRV2605, 0, &mut status, 500).await.map_err(failed("the driver chip does not answer"))?;
    haptic_alert(HapticFeedbackPattern::Alert750ms); // Also with the setting off
    delay_ticks(1000).await;
    haptic_stop_vibration();
    // Bits 7 to 5 are the chip: 3 is the DRV2605, 7 the DRV2605L.
    must(matches!(status[0] >> 5, 3 | 7), || format!("another chip answers, status {:#04x}", status[0]))?;
    Ok(format!("status {:#04x}. Did it vibrate?", status[0]))
}
async fn buzzer() -> Verdict {
    if !board::BUZZER_ENABLED {
        return Err(Stop::Skip("no buzzer"));
    }
    for hz in [1000, 2000] {
        buzzer_set_tone(hz, 300);
        delay_ticks(500).await;
    }
    Ok("two tones played. Did you hear them?".into())
}
async fn led() -> Verdict {
    if !board::LED_ENABLED {
        return Err(Stop::Skip("no LED"));
    }
    if settings_get_device().led_mode == LedMode::Off {
        return Err(Stop::Skip("the LED is off in the settings"));
    }
    for color in [0xFF0000, 0x00FF00, 0x0000FF] {
        led_set_alert(color);
        delay_ticks(700).await;
    }
    led_clear_alert();
    Ok("red, green and blue shown. Did you see them?".into())
}

// ─── Radio ───────────────────────────────────────────────────────────────────

static PACKETS: AtomicU32 = AtomicU32::new(0);
static BEST_RSSI: AtomicI32 = AtomicI32::new(i32::MIN);
/// Counts what the radio hears. The addresses are not shown: they belong to other people too.
fn heard(rssi: i32) {
    PACKETS.fetch_add(1, SeqCst);
    BEST_RSSI.fetch_max(rssi, SeqCst);
}
fn heard_text() -> String {
    match PACKETS.load(SeqCst) {
        0 => "nothing heard".into(),
        count => format!("{count} heard, strongest {} dBm", BEST_RSSI.load(SeqCst)),
    }
}
/// A check that ran out of time leaves the radio on.
async fn release_radio() -> Result<(), Stop> {
    let failed = || failed("cannot stop the radio of an earlier check");
    wifi_uninit().await.map_err(failed())?;
    Ok(comms::comms_deinit().await.map_err(failed())?)
}
/// Cuts the free internal memory into pieces of at most 8 KB, as pages and changes of the radio do with time. It
/// stays so until the blocks are dropped. About four fifths of the memory stay free.
fn split_memory() -> Vec<heap::Buffer> {
    const PIECE: usize = 1536;
    const LARGEST: usize = 8 * 1024;
    /// More than the internal memory holds. On the host the free size never changes, so only this ends the loops.
    const MOST: usize = 64;
    let block = |bytes| heap::Buffer::new(bytes, Pool::Internal);
    let mut blocks = Vec::new();
    for _ in 0..MOST {
        // Other tasks need some memory meanwhile.
        if heap::free_size(Pool::Internal) <= LARGEST {
            break;
        }
        blocks.extend(block(PIECE));
    }
    // Every fifth block stays as a wall between the others.
    blocks.sort_unstable_by_key(|block| block.as_ptr());
    let mut n = 0;
    blocks.retain(|_| {
        n += 1;
        n % 5 == 0
    });
    for _ in 0..MOST {
        let largest = heap::largest_block(Pool::Internal);
        if largest <= LARGEST {
            break;
        }
        blocks.extend(block(largest - LARGEST));
    }
    blocks
}
/// Starts a transport, runs `listen` and stops it again, also when `listen` fails.
async fn with_radio(kind: CommsType, listen: impl Future<Output = Result<(), Stop>>) -> Result<(), Stop> {
    PACKETS.store(0, SeqCst);
    BEST_RSSI.store(i32::MIN, SeqCst);
    release_radio().await?;
    let before = comms::comms_get_active_type();
    comms::comms_select_driver(kind).await.map_err(failed("cannot select"))?;
    // As at boot, with memory in one piece. Then again as after Wi-Fi was used.
    comms::comms_init().await.map_err(failed("cannot start the first time"))?;
    comms::comms_deinit().await.map_err(failed("cannot stop the first time"))?;
    let _blocks = split_memory();
    let (free, start) = (heap::free_size(Pool::Internal), time::now_ms());
    info!("{free} bytes of internal memory are free, largest block {}", heap::largest_block(Pool::Internal));
    comms::comms_init().await.map_err(failed("cannot start"))?;
    info!("started in {} ms, takes {} bytes of internal memory", time::now_ms() - start, {
        free.saturating_sub(heap::free_size(Pool::Internal))
    });
    let result = listen.await;
    let stopped: EspResult = comms::comms_deinit().await;
    let selected = comms::comms_select_driver(before).await;
    result?;
    stopped.map_err(failed("cannot stop"))?;
    Ok(selected.map_err(failed("cannot select the transport from before"))?)
}
async fn espnow() -> Verdict {
    let _ = comms::comms_register_recv_cb(Some(|_, _, _, rssi| heard(rssi)));
    let listen = async {
        for channel in 1..=14 {
            comms::comms_set_channel(channel).map_err(|e| format!("cannot select channel {channel}: {e}"))?;
            let before = PACKETS.load(SeqCst);
            delay_ticks(500).await;
            let packets = PACKETS.load(SeqCst) - before;
            if packets > 0 {
                info!("channel {channel}: {packets} packets");
            }
        }
        Ok(())
    };
    let result = with_radio(CommsType::Espnow, listen).await;
    let _ = comms::comms_register_recv_cb(None);
    result?;
    Ok(format!("14 channels, {}. Nothing was sent", heard_text()))
}
async fn ble() -> Verdict {
    let _ = comms::comms_register_discovery_cb(Some(|_, _, rssi| heard(rssi)));
    let listen = async {
        delay_ticks(8000).await;
        must(comms::comms_is_initialized(), || "Bluetooth stopped by itself".into())
    };
    let result = with_radio(CommsType::Ble, listen).await;
    let _ = comms::comms_register_discovery_cb(None);
    result?;
    Ok(format!("boards: {}", heard_text()))
}
async fn wifi() -> Verdict {
    release_radio().await?;
    let (free, start) = (heap::free_size(Pool::Internal), time::now_ms());
    wifi_init().await.map_err(failed("cannot start"))?;
    let used = free.saturating_sub(heap::free_size(Pool::Internal));
    info!("started in {} ms, takes {used} bytes of internal memory", time::now_ms() - start);
    let start = time::now_ms();
    let networks = wifi_scan_networks().await;
    let ms = time::now_ms() - start;
    let stopped = wifi_uninit().await;
    let networks = networks.map_err(failed("the scan failed"))?;
    stopped.map_err(failed("cannot stop"))?;
    // The names are not shown: they belong to other people too.
    let strongest = networks.iter().map(|network| network.rssi).max().ok_or("no network found")?;
    Ok(format!("{} networks in {ms} ms, strongest {strongest} dBm", networks.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_registers_of_the_driver_are_safe() {
        let good = [0x5C, 0, 0, 0x1A, 0x90, 0x10, 0x62];
        assert_eq!(charger_is_safe(&good), Ok(()));
        for (at, wrong) in [(0, 0x3F), (3, 0x0A), (3, 0x3A), (4, 0x20), (5, 0x13), (6, 0x82), (4, -1), (6, -1)] {
            let mut registers = good;
            registers[at] = wrong;
            assert!(charger_is_safe(&registers).is_err(), "{at} {wrong:#x}");
        }
        assert!(charger_is_safe(&[]).is_err());
    }
}
