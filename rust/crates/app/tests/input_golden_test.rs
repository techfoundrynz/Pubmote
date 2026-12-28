//! Drives the stick task, the button task and the input router with the random input of
//! `tests/tools/input/inputs.c`, and compares every event, its time and the values with the C firmware.
#[path = "../../core/tests/common/mod.rs"]
mod common;
use common::{Fnv, Lcg, bits_of, golden};
use pm_app::{
    modules::{
        settings_state::{settings_get_pins, settings_publish_input, settings_set_pocket_mode},
        settings_types::{CalibrationSettings, InputPinSettings, PocketMode},
    },
    remote::{input_router::*, remoteinputs::*},
};
use pm_hal::{EspErr, Pull, fake, log, time};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};

/// Compares the first lines with the golden file, and keeps a hash of everything.
struct Recorder {
    expected: Vec<String>,
    lines: usize,
    hash: Fnv,
}
static RECORDER: Mutex<Option<Recorder>> = Mutex::new(None);
fn hash(value: u32) {
    RECORDER.lock().unwrap().as_mut().unwrap().hash.add(value);
}
fn event(what: impl std::fmt::Display) {
    let line = format!("{} {what}", time::now_ms());
    let mut recorder = RECORDER.lock().unwrap();
    let r = recorder.as_mut().unwrap();
    if let Some(expected) = r.expected.get(r.lines) {
        assert_eq!(&line, expected, "line {}", r.lines);
    }
    r.hash.add_line(&line);
    r.lines += 1;
}
fn log_line(line: &[u8]) {
    let line = str::from_utf8(line).unwrap().trim_end();
    event(format_args!("{} {}", &line[..1], line.split_once(": ").unwrap().1));
}
fn section(golden: &str, name: &str, run: impl FnOnce()) {
    let from = golden.find(&format!("begin {name}\n")).unwrap();
    let mut lines = golden[from..].lines().skip(1);
    let end = format!("end {name} ");
    let mut result = "";
    let expected: Vec<_> = lines
        .by_ref()
        .take_while(|l| {
            result = l.strip_prefix(&end).unwrap_or("");
            result.is_empty()
        })
        .map(String::from)
        .collect();
    assert!(expected.len() >= 100);
    *RECORDER.lock().unwrap() = Some(Recorder { expected, lines: 0, hash: Fnv::default() });
    fake::time::set_us(0);
    SEED.store(1, SeqCst);
    run();
    let r = RECORDER.lock().unwrap().take().unwrap();
    assert_eq!(format!("{} {:016x}", r.lines, r.hash.0), result, "{name}");
}

static SEED: AtomicU32 = AtomicU32::new(1);
fn random() -> u32 {
    let mut lcg = Lcg(SEED.load(SeqCst));
    let value = lcg.next();
    SEED.store(lcg.0, SeqCst);
    value
}

// Actions 0 to 5 as handlers. Some change the bindings, as the screens do.
fn handler<const N: i32>() {
    event(format_args!("action {N}"));
    if random() % 7 == 0 {
        claim(N as u32);
    }
}
const HANDLERS: [fn(); 6] = [handler::<0>, handler::<1>, handler::<2>, handler::<3>, handler::<4>, handler::<5>];
fn action(n: u32) -> InputAction {
    InputAction::from_raw(n as i32).unwrap()
}
fn random_repeat() -> InputRepeat {
    let v = random();
    if v % 3 != 0 {
        InputRepeat { delay_ms: (v % 5 * 60) as u16, interval_ms: ((v >> 8) % 5 * 45) as u16 }
    } else {
        INPUT_ONCE
    }
}
fn claim(n: u32) {
    let repeat = random_repeat();
    let cb = (random() % 4 != 0).then_some(HANDLERS[n as usize]);
    input_router_claim(action(n), cb, repeat);
}
fn change_router(k: u32) {
    let arg = random();
    match k % 5 {
        0 => input_router_restore_defaults(),
        1 => input_router_claim_board_forwarding(),
        2 => {
            let repeat = random_repeat();
            let cb = (arg & 64 != 0).then_some(HANDLERS[(arg % 6) as usize]);
            input_router_set_default(action(arg % 6), cb, repeat);
        }
        _ => claim(arg % 6),
    }
}

fn router() {
    let (mut x, mut y) = (0.0, 0.0);
    // Mostly small steps, sometimes the exact middle.
    let position = |v: u32| ((v >> 8) % 201) as i32 as f32 - 100.0;
    for _ in 0..100_000 {
        fake::time::advance_us(1000 + (random() % 30000) as u64);
        let k = random();
        if k % 40 == 0 {
            change_router(k >> 8);
        }
        settings_set_pocket_mode(if (k >> 20) % 8 == 0 { PocketMode::Enabled } else { PocketMode::Disabled });
        let v = random();
        if v % 29 == 0 {
            x = 0.0;
        } else if v % 31 == 0 {
            x = position(v) / 100.0;
        }
        if v % 23 == 0 {
            y = 0.0;
        } else if v % 37 == 0 {
            y = position(v) / 100.0;
        }
        input_router_poll_stick(x, y);
        hash(input_router_forwards_to_board() as u32);
    }
}

fn callback(name: &str) -> bool {
    let handled = random() % 4 == 0;
    event(format_args!("{name} cb {}", handled as i32));
    handled
}
const CALLBACKS: [(ButtonEvent, ButtonCallback); 3] = [
    (ButtonEvent::Down, || callback("down")),
    (ButtonEvent::Up, || callback("up")),
    (ButtonEvent::LongPressHold, || callback("hold")),
];
static PRESSED: AtomicBool = AtomicBool::new(false);
fn button() {
    let mut next = 50;
    let mut bounces = 0;
    let pins = settings_get_pins();
    let pin = pins.btn1_gpio as i32;
    let set_pin = || fake::gpio::drive(pin, PRESSED.load(SeqCst) == (pins.btn1_active_level == 1));
    let pull = if pins.btn1_active_level == 0 { Pull::Up } else { Pull::Down };
    event(format_args!("config {:x} up {}", 1u64 << pin, (pull == Pull::Up) as i32));
    buttons_init();
    assert!(fake::gpio::pin(pin).pull == pull);
    set_pin();
    for i in 0..6 {
        input_router_set_default(action(i), Some(HANDLERS[i as usize]), INPUT_ONCE);
        input_router_claim(action(i), Some(HANDLERS[i as usize]), INPUT_ONCE);
    }
    for ms in 0..2_000_000 {
        if ms == next {
            PRESSED.fetch_xor(true, SeqCst);
            set_pin();
            let k = random();
            let v = k >> 8;
            if bounces == 0 && k % 3 == 0 {
                bounces = 2 + v % 3 * 2;
            }
            next += if bounces > 0 {
                bounces -= 1;
                1 + v % 12
            } else if k % 8 == 1 {
                900 + v % 900
            } else if k % 8 < 4 {
                350 + v % 100
            } else {
                20 + v % 230
            };
            match k % 50 {
                7 => change_router(v),
                8 => register_primary_button_cb(CALLBACKS[(v % 3) as usize].0, CALLBACKS[(v % 3) as usize].1),
                9 => unregister_primary_button_cb(CALLBACKS[(v % 3) as usize].0),
                _ => {}
            }
            event(format_args!("level {}", PRESSED.load(SeqCst) as i32));
        }
        fake::exec::run_for_ms(1);
        hash(remote_data().bt_c as u32);
    }
    fake::exec::block_on(buttons_deinit());
    assert_eq!(fake::gpio::ops().last(), Some(&(pin, fake::gpio::Op::Reset)));
    event(format_args!("reset pin {pin}"));
}

static READS: AtomicU32 = AtomicU32::new(0);
fn read_adc(pin: i32) -> Result<i32, EspErr> {
    static RAW: Mutex<[u32; 2]> = Mutex::new([0; 2]);
    READS.fetch_add(1, SeqCst);
    let k = random();
    let duration = if k % 97 == 0 { k >> 8 & 0x3fff } else { 30 + (k >> 8) % 40 };
    fake::time::set_us(time::now_us() as u64 + duration as u64);
    let raw = &mut RAW.lock().unwrap()[(pin > 10) as usize];
    if k % 11 == 0 {
        *raw = (k >> 12) % 4096;
    } else if k % 5 == 0 {
        *raw = (*raw + (k >> 12) % 9) % 4096;
    }
    if k % 61 == 0 { Err(EspErr::TIMEOUT) } else { Ok(*raw as i32) }
}
const FIRST_CALIBRATION: CalibrationSettings = CalibrationSettings {
    x_min: 0,
    x_max: 4095,
    y_min: 0,
    y_max: 4095,
    x_center: 2046,
    y_center: 2046,
    deadband: 10,
    invert_x: false,
    invert_y: false,
    expo: 1.0,
};
/// Sometimes another calibration, as from the calibration page.
fn change_calibration(k: u32) -> CalibrationSettings {
    let (a, b) = (random(), random());
    CalibrationSettings {
        x_min: (a % 600) as u16,
        x_max: (3500 + a % 596) as u16,
        y_min: (b % 500) as u16,
        y_max: (3400 + b % 696) as u16,
        x_center: (1800 + (a >> 16) % 500) as u16,
        y_center: (1800 + (b >> 16) % 500) as u16,
        deadband: (k >> 8 & 127) as u16,
        invert_x: a >> 30 & 1 != 0,
        invert_y: b >> 30 & 1 != 0,
        expo: 1.0 + ((k >> 16) % 20) as f32 * 0.1,
    }
}
fn stick() {
    let mut calibration = FIRST_CALIBRATION;
    let mut loops = 0;
    for run in 0..8 {
        let x = match run {
            1 | 5 => -1,
            6 => 40,
            _ => 3,
        };
        let y = if run % 4 == 2 { -1 } else { 12 };
        let pins = InputPinSettings { js_x_gpio: x, js_y_gpio: y, ..settings_get_pins() };
        settings_publish_input(&pins, &calibration);
        // Things that this test sees too late to record them in order. They are checked below.
        event("create thumbstick_task 3072 20 0");
        if x == 40 {
            event("E GPIO 40 is not an ADC input");
        }
        let configured: Vec<i32> = [x, y].iter().filter(|p| (1..=20).contains(*p)).map(|p| *p as i32).collect();
        for pin in &configured {
            event(format_args!("adc config {}", (pin - 1) % 10));
        }
        event("wdt add");
        fake::adc::take_configured();
        SKIP_PIN_ERROR.store(x == 40, SeqCst);

        thumbstick_init();
        let mut start = time::now_us();
        fake::exec::run_until_idle();
        assert_eq!(fake::adc::take_configured(), configured);
        assert!(!SKIP_PIN_ERROR.load(SeqCst));
        loop {
            // The task waits now, after `elapsed` ms.
            assert!(fake::task::watchdogs().iter().any(|w| w.0 == c"thumbstick_task" && w.1 >= start / 1000));
            let (remote, joystick) = (remote_data(), joystick_data());
            for value in [bits_of(remote.js_x), bits_of(remote.js_y), joystick.x as u32, joystick.y as u32] {
                hash(value);
            }
            let elapsed = time::now_ms() - start / 1000;
            let ticks = if elapsed < 10 { 10 - elapsed } else { 1 };
            event(format_args!("delay {ticks}"));

            // It must not run again before the end of that time, but then at once.
            let reads = READS.load(SeqCst);
            let end = (time::now_ms() + ticks) * 1000;
            fake::exec::run_for_us((end - 1 - time::now_us()) as u64);
            assert_eq!(READS.load(SeqCst), reads);
            let k = random();
            if k % 200 == 0 {
                calibration = change_calibration(k);
                settings_publish_input(&settings_get_pins(), &calibration);
            }
            loops += 1;
            start = end;
            if loops % 5000 == 0 {
                break;
            }
            fake::exec::run_for_us(1);
            assert!(READS.load(SeqCst) > reads || configured.is_empty());
        }
        let reads = READS.load(SeqCst);
        fake::exec::spawn(fake_stop());
        fake::exec::run_for_us(1);
        assert_eq!(READS.load(SeqCst), reads);
        assert!(STOPPED.swap(false, SeqCst), "the stop took longer than one period");
        assert!(fake::task::watchdogs().iter().all(|w| w.0 != c"thumbstick_task"));
        event("wdt delete");
        event(format_args!("stopped {:08x} {:08x}", bits_of(remote_data().js_x), bits_of(remote_data().js_y)));
    }
    let pins = InputPinSettings { js_x_gpio: -1, js_y_gpio: -1, ..settings_get_pins() };
    settings_publish_input(&pins, &calibration);
    thumbstick_init();
    fake::exec::run_for_ms(20);
}
static STOPPED: AtomicBool = AtomicBool::new(false);
async fn fake_stop() {
    pm_app::remote::remoteinputs::fake::thumbstick_stop().await;
    STOPPED.store(true, SeqCst);
}
/// The error about the X pin was already recorded in its place.
static SKIP_PIN_ERROR: AtomicBool = AtomicBool::new(false);
fn stick_log_line(line: &[u8]) {
    if line.ends_with(b"GPIO 40 is not an ADC input\n") && SKIP_PIN_ERROR.swap(false, SeqCst) {
        return;
    }
    log_line(line);
}

/// One test, because the C program ran all parts one after the other and kept its state.
#[test]
fn same_events_as_in_c() {
    let _g = fake::start();
    let golden = golden("inputs.txt").replace('\r', "");
    log::set_output(log_line);
    section(&golden, "router", router);

    let mut pins = InputPinSettings { js_x_gpio: 3, js_y_gpio: 12, btn1_gpio: 16, btn1_active_level: 0 };
    settings_publish_input(&pins, &FIRST_CALIBRATION);
    settings_set_pocket_mode(PocketMode::Disabled);
    fake::exec::spawn(buttons_task(ButtonHooks {
        activity: || event("activity"),
        vibrate: |pattern| event(format_args!("vibrate {}", pattern as i32)),
        activate: || event("activate"),
        activate_edge: |down| event(format_args!("activate edge {}", down as i32)),
    }));
    section(&golden, "button", button);
    pins.btn1_active_level = 1;
    settings_publish_input(&pins, &FIRST_CALIBRATION);
    section(&golden, "button_high", button);

    log::set_output(stick_log_line);
    fake::adc::read_with(Box::new(read_adc));
    fake::exec::spawn(thumbstick_task(|| event("activity")));
    section(&golden, "stick", stick);
}
