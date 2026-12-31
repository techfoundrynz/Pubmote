//! The self-test of the hardware, here on the fakes: what it reports, that it always ends, and that it never sends
//! a packet or touches the user's settings.
#[path = "../../control/tests/ble_sim/mod.rs"]
mod ble_sim;

use ble_sim::sim;
use pm_app::selftest::{selftest_command, selftest_task};
use pm_hal::{
    ApRecord, CoredumpSummary, EspErr, ResetReason, StationEvent,
    fake::{self, console, espnow, exec, gpio, nvs, sleep, system, wifi_core, wifi_sta},
    flash,
    time::{delay_ticks, now_ms},
    wakeup,
};
use pm_screens::{display::event_loop::fake::Ui, ui::screen_status::is_splash_screen_active};
use pm_services::settings_console::CHECKS;
use pm_settings::{
    records::settings_init,
    state::{settings_get_pins, settings_snapshot, settings_state_init},
};
use pm_ui::Screen;
use std::panic::{AssertUnwindSafe, catch_unwind};

const AUTOMATIC: [&str; 21] = [
    "boot",
    "memory",
    "psram",
    "clock",
    "partitions",
    "storage",
    "files",
    "display",
    "touch",
    "stick",
    "button",
    "imu",
    "charger",
    "haptic",
    "buzzer",
    "led",
    "sampler",
    "espnow",
    "ble",
    "wifi",
    "stacks",
];
/// The board in range.
const BOARD: [u8; 6] = ble_sim::BOARD;

/// The remote after its start: a board in range, and the drivers of the radio wait.
fn start() -> pm_hal::fake::Guard {
    let guard = fake::start();
    settings_init(&CHECKS);
    ble_sim::attach();
    pm_net::wifi::reset();
    exec::spawn(pm_net::wifi::wifi_task());
    exec::spawn(pm_net::wifi::net_driver_task());
    exec::spawn(pm_net::wifi::net_task());
    guard
}
/// Access points for the Wi-Fi scan, which takes 2 s.
fn networks(found: &'static [(&str, i8)]) {
    let record = |&(name, rssi): &(&str, i8)| {
        let mut ssid = [0; 33];
        ssid[..name.len()].copy_from_slice(name.as_bytes());
        ApRecord { ssid, rssi, open: false }
    };
    wifi_sta::with(|s| s.records = found.iter().map(record).collect());
    exec::spawn(async {
        loop {
            delay_ticks(10).await;
            if wifi_sta::with(|s| s.calls.last() == Some(&wifi_sta::Call::ScanStart)) {
                delay_ticks(2000).await;
                wifi_sta::emit(StationEvent::ScanDone);
                delay_ticks(100).await;
            }
        }
    });
}
/// The board sends its name again and again.
fn advertise() {
    exec::spawn(async {
        loop {
            delay_ticks(100).await;
            if sim().count(ble_sim::SCAN_ENABLE) > 0 {
                let name = b"\x0c\x09VESC Expres";
                ble_sim::advertise(&BOARD, 0, 0, -50, name);
            }
        }
    });
}
/// Runs `selftest <names>` and returns its exit code and output.
fn selftest(names: &[&str]) -> (i32, String) {
    let argv: Vec<&str> = ["selftest"].iter().chain(names).copied().collect();
    let code = exec::block_on((selftest_command().func)(&argv));
    (code, String::from_utf8(console::take_output()).unwrap())
}
/// The word and the text of a result line, such as `PASS` and `1.000 g`.
fn result<'a>(output: &'a str, name: &str) -> (&'a str, &'a str) {
    let mut found = output.lines().filter_map(|line| {
        let mut words = line.strip_prefix("selftest ")?.splitn(6, ' ');
        let (_number, check, word) = (words.next()?, words.next()?, words.next()?);
        (check == name && word != "START").then(|| (word, words.nth(2).unwrap_or("")))
    });
    let result = found.next().unwrap_or_else(|| panic!("no result of {name} in {output}"));
    assert_eq!(found.next(), None);
    result
}
/// Runs a check that restarts the remote.
fn restart(name: &str) {
    assert!(catch_unwind(AssertUnwindSafe(|| selftest(&[name]))).is_err());
    exec::reset();
    console::take_output();
}

/// Neither a connection nor a write, seen from the Bluetooth controller.
fn no_board_was_contacted() {
    /// LE Create Connection, and its extended form.
    const CONNECT: [u16; 2] = [ble_sim::CONNECT, 0x2043];
    let sim = sim();
    assert!(CONNECT.iter().all(|command| sim.count(*command) == 0) && sim.att.is_empty() && sim.writes.is_empty());
}

/// Most of the hardware is missing here. Every check must still end in time and leave the rest alone.
#[test]
fn every_check_ends_and_nothing_is_sent() {
    let _g = start();
    networks(&[("home", -50)]);
    advertise();
    let before = (nvs::dump(), settings_snapshot().pins);
    let (code, output) = selftest(&[]);
    assert_eq!(code, 1);
    for name in AUTOMATIC {
        let (word, text) = result(&output, name);
        assert!(matches!(word, "PASS" | "FAIL" | "SKIP") && !text.contains("no result within"), "{name} {word} {text}");
    }
    for name in ["wake", "sleep", "watchdog", "crash"] {
        assert!(!output.contains(&format!(" {name} START")), "{name} restarts the remote");
    }
    assert!(output.lines().last().unwrap().starts_with(&format!("selftest DONE {} checks, ", AUTOMATIC.len())));
    for name in ["boot", "memory", "clock", "storage", "sampler", "espnow", "ble", "wifi"] {
        assert_eq!(result(&output, name).0, "PASS", "{output}");
    }
    assert_eq!(result(&output, "display"), ("FAIL", "the screen did not repaint within 1 s"));
    assert!(now_ms() < 120_000);

    assert!(espnow::with(|s| s.sent.is_empty() && s.peers.is_empty() && !s.ready));
    no_board_was_contacted();
    assert!(!fake::ble_port::state().open);
    assert!(sim().count(ble_sim::SCAN_ENABLE) > 0);
    let joined = |call: &wifi_sta::Call| matches!(call, wifi_sta::Call::SetConfig(..) | wifi_sta::Call::Connect);
    assert!(wifi_sta::with(|s| !s.calls.iter().any(joined)) && !wifi_core::with(|s| s.init));
    assert_eq!((nvs::dump(), settings_snapshot().pins), before);
    assert!(sleep::ops().is_empty() && system::restarts() == 0);

    // The last results stay readable, for example when the console was closed.
    let (_, results) = selftest(&["results"]);
    assert_eq!(results.lines().count(), AUTOMATIC.len());
}

#[test]
fn single_checks_and_wrong_names() {
    let _g = start();
    let (code, output) = selftest(&["clock"]);
    assert_eq!((code, result(&output, "clock").0), (0, "PASS"));
    assert!(output.ends_with("selftest DONE 1 checks, 0 failed\n"));
    let (code, output) = selftest(&["clock", "warp"]);
    assert!(code == 1 && output.contains("no check named warp") && result(&output, "clock").0 == "PASS");
    let (code, output) = selftest(&["list"]);
    assert_eq!((code, output.lines().count()), (0, AUTOMATIC.len() + 4));
}

#[test]
fn storage_reports_a_failed_write() {
    let _g = start();
    nvs::fail_key(Some("blob"), false);
    let before = nvs::dump();
    let (code, output) = selftest(&["storage"]);
    assert_eq!((code, result(&output, "storage")), (1, ("FAIL", "cannot write blob: ESP_FAIL")));
    assert_eq!(nvs::dump(), before);
}

/// The heap of the host never shrinks, so the check ends at its own limit of 32 blocks.
#[test]
fn psram_compares_the_code_with_the_flash() {
    /// Code at the start of a page. It stays for good, as on the device.
    fn code(broken_at: Option<usize>) -> &'static mut [u8] {
        let room = vec![0; 100_000 + 0x1_0000].leak();
        let start = room.as_ptr().align_offset(0x1_0000);
        let code = &mut room[start..][..100_000];
        code.iter_mut().enumerate().for_each(|(at, byte)| *byte = (at * 7 + at / 256) as u8);
        if let Some(at) = broken_at {
            code[at] ^= 1;
        }
        code
    }
    let _g = start();
    // An image with a data segment of 40 bytes and one with code.
    let good: &[u8] = code(None);
    let app = flash::running_partition().unwrap();
    let mut image = vec![0xE9, 2];
    image.resize(24, 0);
    let mut segment = |address: u32, data: &[u8]| {
        image.extend([address, data.len() as u32].iter().flat_map(|word| word.to_le_bytes()));
        image.extend(data);
    };
    segment(0x3C00_0020, &[1; 40]);
    segment(0x420F_0020, &good[0x20..]);
    fake::flash::load(app.address, &image);

    // Nothing is known about the code.
    assert_eq!(result(&selftest(&["psram"]).1, "psram").0, "FAIL");
    system::set_program_code(good, pm_board::CODE_IN_PSRAM);
    let (_, output) = selftest(&["psram"]);
    assert_eq!(result(&output, "psram").0, "PASS", "{output}");
    assert!(output.contains("  8192 KB written and read") && output.contains(" 97 KB of code in "), "{output}");

    system::set_program_code(code(Some(70_000)), pm_board::CODE_IN_PSRAM);
    let expected = format!("the code at {:#x} differs from the flash", 0x420F_0000 + 70_000);
    assert_eq!(result(&selftest(&["psram"]).1, "psram"), ("FAIL", expected.as_str()));

    system::set_program_code(good, !pm_board::CODE_IN_PSRAM);
    let (_, output) = selftest(&["psram"]);
    let (word, text) = result(&output, "psram");
    assert!(word == "FAIL" && text.starts_with("the code runs from"), "{output}");
}

#[test]
fn the_radio_checks_report_what_they_hear() {
    let _g = start();
    exec::spawn(async {
        loop {
            delay_ticks(100).await;
            espnow::receive(&[1; 6], b"x", 3, -60);
        }
    });
    let (code, output) = selftest(&["espnow"]);
    let (word, text) = result(&output, "espnow");
    assert!(code == 0 && word == "PASS" && text.ends_with("heard, strongest -60 dBm. Nothing was sent"), "{output}");
    assert!(output.contains("  channel 1: "));
}

#[test]
fn the_button_and_the_stick() {
    let _g = start();
    let mut snapshot = settings_snapshot();
    snapshot.pins.btn1_gpio = 3;
    snapshot.pins.js_x_gpio = 1;
    snapshot.pins.js_y_gpio = -1;
    settings_state_init(&snapshot);
    let active = settings_get_pins().btn1_active_level != 0;
    gpio::drive(3, !active);
    let extra = || pm_board::EXTRA_BUTTONS.into_iter().flatten().map(|b| (b.pin, b.active_level != 0));
    extra().for_each(|(pin, active)| gpio::drive(pin, !active));
    exec::spawn(async move {
        delay_ticks(2000).await;
        gpio::drive(3, active);
        delay_ticks(120).await;
        gpio::drive(3, !active);
        for (pin, active) in extra() {
            delay_ticks(500).await;
            gpio::drive(pin, active);
            delay_ticks(80).await;
            gpio::drive(pin, !active);
        }
    });
    let (_, output) = selftest(&["button"]);
    let names = pm_board::EXTRA_BUTTONS.into_iter().flatten().map(|button| format!(", {} for 80 ms", button.name));
    let expected = String::from("pressed for 120 ms") + &names.collect::<String>();
    assert_eq!(result(&output, "button"), ("PASS", expected.as_str()));
    let (_, output) = selftest(&["stick"]);
    // The task of the stick does not run, so the value stays 0, as with an open input.
    assert_eq!(result(&output, "stick"), ("FAIL", "X on GPIO 1 stays at 0..0"));
    let (_, output) = selftest(&["button"]);
    assert_eq!(result(&output, "button").0, "FAIL");
}

#[test]
fn touch_uses_the_display_test_and_returns() {
    let _g = start();
    let ui = Ui::new();
    ui.state().set_screen(Screen::Menu);
    let done = std::rc::Rc::new(std::cell::Cell::new(false));
    let end = done.clone();
    exec::spawn(async move {
        (selftest_command().func)(&["selftest", "touch"]).await;
        end.set(true);
    });
    ui.advance_ms(1000);
    assert_eq!(ui.state().get_screen(), Screen::DisplayTest);
    ui.state().set_display_test_hardware_input(true);
    ui.state().set_display_test_coordinates("X 10 Y 20\nX 30 Y 40".into());
    ui.advance_ms(6000);
    assert!(done.get());
    assert_eq!(ui.state().get_screen(), Screen::Menu);
    let output = String::from_utf8(console::take_output()).unwrap();
    assert!(output.contains("  touched at X 10 Y 20, X 30 Y 40\n") && result(&output, "touch").0 == "PASS", "{output}");
}

#[test]
fn bluetooth_finds_boards_and_connects_to_none() {
    let _g = start();
    advertise();
    let (code, output) = selftest(&["ble"]);
    let (word, text) = result(&output, "ble");
    assert!(
        code == 0 && word == "PASS" && text.ends_with("strongest -50 dBm") && !text.contains("nothing"),
        "{output}"
    );
    no_board_was_contacted();
}

#[test]
fn wifi_counts_networks_and_frees_the_radio() {
    let _g = start();
    // Nobody answers, as when the driver hangs.
    let (_, output) = selftest(&["wifi"]);
    assert_eq!(result(&output, "wifi").0, "FAIL", "{output}");

    networks(&[("home", -70), ("home", -61), ("neighbour", -80)]);
    let (code, output) = selftest(&["wifi"]);
    let (word, text) = result(&output, "wifi");
    assert!(code == 0 && word == "PASS" && text.starts_with("2 networks in 20"), "{output}");
    assert!(text.ends_with("ms, strongest -61 dBm") && !output.contains("home"), "{output}");
    assert!(!wifi_core::with(|s| s.init));

    // The transports of the board can start again.
    assert_eq!(selftest(&["espnow", "ble"]).0, 0);
    wifi_core::with(|s| s.fail.push((wifi_core::Call::Init, EspErr::NO_MEM)));
    assert_eq!(result(&selftest(&["wifi"]).1, "wifi"), ("FAIL", "cannot start: ESP_ERR_NO_MEM"));
}

/// The next start reports whether the remote came back for the right reason.
#[test]
fn restarts_are_checked_after_the_next_start() {
    let _g = start();
    let empty = nvs::dump();
    let mut snapshot = settings_snapshot();
    snapshot.pins.btn1_gpio = 3;
    settings_state_init(&snapshot);

    // Nothing puts the remote to sleep: the note goes away again.
    let (_, output) = selftest(&["sleep"]);
    assert_eq!(result(&output, "sleep"), ("FAIL", "still awake after 25 s"));
    assert_eq!(nvs::dump(), empty);

    restart("crash");
    system::set_reset_reason(ResetReason::Panic);
    let summary = CoredumpSummary { exc_task: "system".into(), backtrace: vec![1, 2] };
    fake::coredump::set_image(Ok(summary));
    let (_, output) = selftest(&["boot"]);
    assert_eq!(result(&output, "boot"), ("PASS", "core dump of system with 2 addresses"));
    assert_eq!(nvs::dump(), empty);
    // The note counts once.
    let (_, output) = selftest(&["boot"]);
    assert_eq!(result(&output, "boot"), ("PASS", "reset Panic"));

    restart("crash");
    system::set_reset_reason(ResetReason::PowerOn);
    let (_, output) = selftest(&["boot"]);
    assert_eq!(result(&output, "boot"), ("FAIL", "reset PowerOn instead of a crash"));

    // A wake counts only with a confirmed press.
    pm_hal::nvs::set("selftest", "expected", &pm_hal::NvsValue::U8(1)).unwrap();
    system::set_reset_reason(ResetReason::DeepSleep);
    sleep::set_wakeup(wakeup::EXT1, 1 << 3);
    let (_, output) = selftest(&["boot"]);
    assert_eq!(result(&output, "boot"), ("FAIL", "woke, but the button sampler says Unavailable"));
    pm_hal::nvs::set("selftest", "expected", &pm_hal::NvsValue::U8(1)).unwrap();
    fake::ulp::start(&[(126, 2), (127, 50)]);
    let (_, output) = selftest(&["boot"]);
    assert_eq!(result(&output, "boot"), ("PASS", "woke from deep sleep with the button"));
}

/// The remote on the menu, with a computer. The first run waits for both.
fn start_on_menu() -> pm_hal::fake::Guard {
    let guard = start();
    let ui = Ui::new();
    ui.start_navigation();
    ui.state().set_screen(Screen::Menu);
    ui.advance_ms(1000);
    assert!(!is_splash_screen_active());
    console::set_connected(true);
    console::take_output();
    guard
}
/// One start of the self-test image, until its task ends or the remote restarts. Returns whether it restarted, and
/// the output.
fn first_run() -> (bool, String) {
    let restarted = catch_unwind(AssertUnwindSafe(|| exec::block_on(selftest_task()))).is_err();
    exec::reset();
    (restarted, String::from_utf8(console::take_output()).unwrap())
}
fn note() -> Option<pm_hal::NvsValue> {
    pm_hal::nvs::get("selftest", "expected").ok()
}

/// Values that other firmware left in the RTC domain must not decide a result.
#[test]
fn the_first_run_clears_the_rtc_domain_once() {
    let _g = start_on_menu();
    let empty = nvs::dump();
    for reason in [ResetReason::Usb, ResetReason::Software, ResetReason::DeepSleep] {
        system::set_reset_reason(reason);
        system::set_rtc_domain_is_fresh(false);
        let before = system::restarts();
        let (restarted, output) = first_run();
        assert!(restarted && system::restarts() == before + 1 && !output.contains("START"), "{output}");
        assert_eq!(pm_hal::system::reset_reason(), ResetReason::Wdt);

        // The next start goes on with the checks that need nobody, and then sleeps.
        let (restarted, output) = first_run();
        assert_eq!(result(&output, "boot"), ("PASS", "the RTC domain is as after a power-on"));
        assert!(output.contains(" wifi START") && !output.contains(" button START"), "{output}");
        // Nothing turns the remote off here.
        assert_eq!(result(&output, "wake"), ("FAIL", "still awake after 25 s"));
        assert!(!restarted && system::restarts() == before + 1);
        assert_eq!(sleep::ops(), [sleep::Op::WakeAfter(3000), sleep::Op::WakeAfter(0)]);
        assert_eq!(nvs::dump(), empty);
        sleep::reset();
    }
}

#[test]
fn a_reset_that_leaves_the_rtc_domain_is_reported_and_not_repeated() {
    let _g = start_on_menu();
    pm_hal::nvs::set("selftest", "expected", &pm_hal::NvsValue::U8(4)).unwrap();
    system::set_reset_reason(ResetReason::Wdt);
    system::set_rtc_domain_is_fresh(false);
    let (restarted, output) = first_run();
    assert!(!restarted && system::restarts() == 0);
    assert_eq!(result(&output, "boot"), ("FAIL", "reset Wdt did not clear the RTC domain"));
}

/// A crash keeps its reason, and a remote that cannot store the note does not restart for ever.
#[test]
fn without_a_cleared_rtc_domain_the_results_do_not_count() {
    let _g = start_on_menu();
    system::set_rtc_domain_is_fresh(false);
    let stale = |output: &str| {
        assert!(output.contains("selftest DONE 21 checks, "), "{output}");
        assert!(output.lines().last().unwrap().contains("these results do not count"), "{output}");
    };
    for reason in [ResetReason::Panic, ResetReason::TaskWdt, ResetReason::Wdt, ResetReason::Brownout] {
        system::set_reset_reason(reason);
        let (restarted, output) = first_run();
        assert!(!restarted);
        assert_eq!(result(&output, "boot"), ("PASS", format!("reset {reason:?}").as_str()));
        stale(&output);
    }
    system::set_reset_reason(ResetReason::Usb);
    nvs::fail_key(Some("expected"), false);
    let (restarted, output) = first_run();
    assert!(!restarted);
    stale(&output);
    assert_eq!(system::restarts(), 0);
}

#[test]
fn after_the_timer_wake_all_checks_run() {
    let _g = start_on_menu();
    // After a power-on, no reset is needed.
    let (restarted, output) = first_run();
    assert!(!restarted && output.contains(" wake START") && note().is_none(), "{output}");
    system::set_rtc_domain_is_fresh(false);
    for (note, reason, causes, expected) in [
        (5, ResetReason::DeepSleep, wakeup::TIMER, ("PASS", "woke from deep sleep with the timer")),
        (5, ResetReason::DeepSleep, wakeup::EXT1, ("PASS", "woke from deep sleep with a pin")),
        (6, ResetReason::DeepSleep, wakeup::TIMER, ("FAIL", "woke from deep sleep, but a check failed before it")),
        (5, ResetReason::Wdt, wakeup::UNDEFINED, ("FAIL", "reset Wdt instead of a wake from deep sleep")),
    ] {
        pm_hal::nvs::set("selftest", "expected", &pm_hal::NvsValue::U8(note)).unwrap();
        system::set_reset_reason(reason);
        sleep::set_wakeup(causes, 0);
        let (restarted, output) = first_run();
        assert!(!restarted);
        assert_eq!(result(&output, "boot"), expected);
        assert!(output.lines().last().unwrap().starts_with("selftest DONE 21 checks, "), "{output}");
    }
    assert_eq!(system::restarts(), 0);
}
