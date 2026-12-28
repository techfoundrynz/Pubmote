//! Compares every byte, pin change, delay and log line of the panel and touch drivers with what the
//! C++ firmware does. `tests/tools/display/panel_golden.py` records that for all boards.
use pm_app::display::{
    panel::{self, PANEL, PanelConfig, PanelKind, TOUCH, TouchConfig},
    touch::TouchKind,
};
use pm_hal::{
    fake,
    gpio::Op as Pin,
    lcd::{self, Chunk, Op},
    lcd_types::{Bus, Wires},
    timer::Timer,
};
use std::sync::{Arc, Mutex};

const GOLDEN: &str = include_str!("../../../tests/golden/panel.txt");
const CST816S: [&[u8]; 4] = [&[0, 0, 0, 0, 0], &[1, 0x80, 100, 0x01, 23], &[3, 0x0F, 1, 0xF2, 2], &[0, 0, 0, 0, 0]];
const FT5X06: [&[u8]; 6] = [
    &[0],
    &[1, 0x81, 0x05, 0x12, 0x34],
    &[2, 0x00, 10, 0x00, 20, 0, 0, 0x81, 30, 0x11, 40, 0, 0],
    &[5, 0, 1, 0, 2, 0, 0, 0, 3, 0, 4, 0, 0, 0, 5, 0, 6, 0, 0, 0, 7, 0, 8, 0, 0, 0xFF, 9, 0xFF, 10, 0, 0],
    &[6, 1, 1, 1, 1],
    &[0],
];
const CST9217: [&[u8]; 5] = [
    &[0x06, 0x12, 0x34, 0x56, 0, 1, 0xAB],
    &[0x06, 1, 2, 3, 0, 1, 0],
    &[0x00, 1, 2, 3, 0, 1, 0xAB],
    &[0x06, 9, 8, 7, 0, 0x82, 0xAB],
    &[0x06, 9, 8, 7, 0, 0x80, 0xAB],
];

struct Board<'a> {
    name: &'a str,
    lines: Vec<&'a str>,
    panel: PanelConfig,
    touch: Option<TouchConfig>,
}
/// Reads the configuration back from the recorded lines, so that one build can check all boards.
fn boards() -> Vec<Board<'static>> {
    let parse = |board: &'static str| {
        let mut lines = board.lines();
        let name = lines.next().unwrap();
        let lines: Vec<&str> = lines.collect();
        let numbers = |prefix: &str| -> Vec<i32> {
            let line = lines.iter().find(|l| l.starts_with(prefix)).unwrap_or_else(|| panic!("{name}: no {prefix}"));
            line.split_whitespace().filter_map(|w| w.parse().ok()).collect()
        };
        let has = |text: &str| lines.iter().any(|l| l.contains(text));
        let b = numbers("bus ");
        let (clk, cs, dc, data, hz) = (b[0], b[1], b[2], [b[3], b[4], b[5], b[6]], b[7] as u32);
        let kind = match (has("Install GC9A01"), has("write 02005800")) {
            (true, _) => PanelKind::Gc9a01,
            (_, true) => PanelKind::Sh8601,
            _ => PanelKind::Co5300,
        };
        let gc9a01 = kind == PanelKind::Gc9a01;
        let wires = if gc9a01 { Wires::Spi { mosi: data[0], dc } } else { Wires::Quad { data } };
        // Pin lines are "<ms> pin <n> <what>".
        let pins = |what: &str| -> Vec<i32> {
            let pin = |l: &&str| l.contains(" pin ") && l.ends_with(what);
            lines.iter().filter(|l| pin(l)).map(|l| l.split(' ').nth(2).unwrap().parse().unwrap()).collect()
        };
        let outputs: Vec<i32> = pins(" output").into_iter().filter(|p| !pins("direction output").contains(p)).collect();
        let gap = numbers("gap ");
        let touch = if has("CST816S") {
            TouchKind::Cst816s
        } else if has("FT3168") {
            TouchKind::Ft5x06
        } else {
            TouchKind::Cst9217
        };
        Board {
            name,
            panel: PanelConfig {
                kind,
                bus: Bus { clk, cs, wires, hz },
                reset: Some(outputs[0]),
                backlight: Some(if gc9a01 { numbers("pwm channel")[2] } else { pins("direction output")[0] }),
                gap: (gap[0] as usize, gap[1] as usize),
            },
            touch: Some(TouchConfig {
                kind: touch,
                reset: outputs.get(1).copied(),
                interrupt: pins("input falling").first().copied(),
            }),
            lines,
        }
    };
    GOLDEN.split("board ").skip(1).map(parse).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!(" {b:02x}")).collect()
}
fn address(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
/// What the Rust drivers did, as lines of the golden file.
#[derive(Default)]
struct Trace {
    /// Transactions on both buses. Shared with the fake touch controller.
    bus: Arc<Mutex<Vec<String>>>,
    touch_step: Arc<Mutex<usize>>,
}
impl Trace {
    fn attach_touch(&self, kind: TouchKind) {
        let (bus, step) = (self.bus.clone(), self.touch_step.clone());
        let addr = match kind {
            TouchKind::Cst816s => 0x15,
            TouchKind::Ft5x06 => 0x38,
            TouchKind::Cst9217 => 0x5A,
        };
        let device = move |write: &[u8], read: &mut [u8]| {
            let now = pm_hal::time::now_ms();
            Self::panel_ops(&bus);
            let mut bus = bus.lock().unwrap();
            let step = *step.lock().unwrap();
            if read.is_empty() {
                bus.push(format!("{now} i2c-write {addr:02x}:{:02x}{}", write[0], hex(&write[1..])));
                return Ok(());
            }
            let register = write.first().copied();
            bus.push(match register {
                Some(r) => format!("{now} i2c-read {addr:02x}:{r:02x} {}", read.len()),
                None => format!("{now} i2c-read {addr:02x}:ff(no register) {}", read.len()),
            });
            let answer: Vec<u8> = match (kind, register, read.len()) {
                (TouchKind::Cst816s, Some(0xA7), _) => vec![0xB5],
                (TouchKind::Cst816s, ..) => CST816S[step].to_vec(),
                (TouchKind::Ft5x06, r, _) => FT5X06[step][r.unwrap() as usize - 2..].to_vec(),
                (TouchKind::Cst9217, _, 4) => (1..=4).map(|i| 0x10 * i + 5).collect(),
                (TouchKind::Cst9217, ..) => CST9217[step].to_vec(),
            };
            read.fill(0);
            for (to, from) in read.iter_mut().zip(answer) {
                *to = from;
            }
            Ok(())
        };
        fake::i2c::attach(addr, Box::new(device));
    }
    /// Moves the recorded panel transactions into the common list, before the next I2C one.
    fn panel_ops(bus: &Mutex<Vec<String>>) {
        let mut bus = bus.lock().unwrap();
        for (now, op) in fake::lcd::take_ops() {
            bus.push(match op {
                Op::Write(header, params) => format!("{now} write {}{}", address(&header), hex(&params)),
                Op::Read(header, len) => format!("{now} read {} {len}", address(&header)),
                Op::Color(header, data) => format!("{now} color {} {}", address(&header), data.len()),
            });
        }
    }
    fn take_bus(&self) -> Vec<String> {
        Self::panel_ops(&self.bus);
        std::mem::take(&mut self.bus.lock().unwrap())
    }
}
fn pin_lines() -> Vec<String> {
    let ops = fake::gpio::ops().into_iter().map(|(pin, op)| {
        let what = match op {
            Pin::Reset => "reset",
            Pin::Config(pm_hal::Mode::Output, ..) => "output",
            Pin::Config(pm_hal::Mode::Input, _, pm_hal::Edge::Falling) => "input falling",
            Pin::Mode(pm_hal::Mode::Output) => "direction output",
            Pin::Level(true) => "high",
            Pin::Level(false) => "low",
            other => panic!("unexpected {other:?}"),
        };
        format!("pin {pin} {what}")
    });
    ops.collect()
}
/// Lines of the golden file that start with `prefix`, up to one step.
fn select<'a>(lines: &[&'a str], keep: impl Fn(&str) -> bool) -> Vec<&'a str> {
    lines.iter().copied().filter(|l| keep(l)).collect()
}
fn is_bus(line: &str) -> bool {
    ["write", "read", "color", "i2c-write", "i2c-read"].contains(&line.split(' ').nth(1).unwrap_or(""))
}

#[test]
fn drivers_do_the_same_as_the_cpp_firmware_on_every_board() {
    let boards = boards();
    assert_eq!(boards.len(), 6);
    for board in &boards {
        let _g = fake::start();
        panel::fake::reset();
        let trace = Trace::default();
        let kind = board.touch.unwrap().kind;
        trace.attach_touch(kind);
        fake::lcd::on_read(|_, out| out.iter_mut().enumerate().for_each(|(i, b)| *b = 0x33 + i as u8 * 0x11));
        // Samples the reset pins each millisecond, because the recorded pin changes have no time.
        let resets: Vec<i32> = [board.panel.reset, board.touch.unwrap().reset].into_iter().flatten().collect();
        let levels: Arc<Mutex<Vec<(i64, i32, bool)>>> = Arc::default();
        let timer = Timer::new(c"sample", {
            let (levels, resets) = (levels.clone(), resets.clone());
            move || {
                let mut levels = levels.lock().unwrap();
                for &pin in &resets {
                    let level = pm_hal::gpio::level(pin);
                    let last = levels.iter().rev().find(|l| l.1 == pin).is_some_and(|l| l.2);
                    if level != last {
                        // The change came with the end of the delay before this sample.
                        levels.push((pm_hal::time::now_ms() - 1, pin, level));
                    }
                }
            }
        })
        .unwrap();
        timer.start_periodic(1000).unwrap();

        // The golden file is one list; steps separate its parts.
        let mut steps = board.lines.split(|l| l.starts_with("step ")).map(|s| s.to_vec());
        let mut check = |what: &str| {
            let golden = steps.next().unwrap();
            assert_eq!(trace.take_bus(), select(&golden, is_bus), "{}: {what}", board.name);
        };
        panel::panel_init_with(&board.panel, board.touch).unwrap();
        check("init");
        assert_eq!(fake::lcd::bus(), Some(board.panel.bus));

        let bus_line = board.lines.iter().find(|l| l.starts_with("bus ")).unwrap();
        let (width, height) = {
            // The last window covers the last two rows of the panel.
            let sizes: Vec<usize> = select(&board.lines, |l| l.contains(" color "))
                .iter()
                .map(|l| l.rsplit(' ').next().unwrap().parse().unwrap())
                .collect();
            let row = select(&board.lines, |l| l.contains(" write 02002b00 ") || l.contains(" write 2b "));
            let last: Vec<&str> = row.last().unwrap().split(' ').collect();
            let end = usize::from_str_radix(&last[last.len() - 2..].concat(), 16).unwrap() + 1;
            (sizes[4] / 4, end - board.panel.gap.1)
        };
        assert!(width >= 240 && height >= 240, "{bus_line}");
        let (w, h) = (width, height);
        let windows =
            [(0, 0, w, 14), (0, 14, w, 28), (2, 14, 4, 28), (2, 28, 4, 30), (0, h - 2, w, h), (0, h - 2, w, h)];
        for (x0, y0, x1, y1) in windows {
            let chunk = Chunk::new((x1 - x0) * (y1 - y0) * 2).unwrap();
            let mut guard = panel::panel_io_lock().unwrap();
            assert!(guard.as_mut().unwrap().draw_bitmap(x0, y0, x1, y1, chunk).is_ok());
            assert!(lcd::take_done(250).unwrap().1);
        }
        check("draw");
        panel::display_set_bl_level(0);
        check("brightness 0");
        panel::display_set_bl_level(200);
        check("brightness 200");
        // The build's own panel decides about HBM.
        let hbm = panel::display_supports_hbm() == (board.panel.kind != PanelKind::Gc9a01);
        if hbm {
            panel::display_set_hbm(true);
            check("HBM on");
        } else {
            check("HBM on, left out");
        }
        panel::display_set_bl_level(100);
        check("brightness 100");
        if hbm {
            panel::display_set_hbm(false);
        }
        if hbm {
            check("HBM off");
        } else {
            trace.take_bus();
            check("HBM off, left out");
        }

        let reads = match kind {
            TouchKind::Cst816s => CST816S.len(),
            TouchKind::Ft5x06 => FT5X06.len(),
            TouchKind::Cst9217 => CST9217.len(),
        };
        let mut contacts = Vec::new();
        for step in 0..reads {
            *trace.touch_step.lock().unwrap() = step;
            let mut touch = panel::touch_lock();
            let touch = touch.as_mut().unwrap();
            let _ = touch.read_data();
            let points = touch.take_contacts();
            contacts.push(points.as_slice().iter().fold("contacts".to_string(), |s, (x, y)| s + &format!(" {x},{y}")));
        }
        check("touch");
        assert_eq!(contacts, select(&board.lines, |l| l.starts_with("contacts")), "{}", board.name);
        panel::display_off();
        check("off");
        panel::panel_deinit();
        check("deinit");
        timer.stop();

        let without_time = |l: &&str| l.split_once(' ').unwrap().1.to_string();
        let pins: Vec<String> =
            select(&board.lines, |l| l.contains(" pin ") && !l.starts_with("pwm")).iter().map(without_time).collect();
        assert_eq!(sorted_deinit(pin_lines()), sorted_deinit(pins), "{}: pins", board.name);
        let golden_levels: Vec<(i64, i32, bool)> = select(&board.lines, |l| l.contains(" pin "))
            .iter()
            .filter_map(|l| {
                let words: Vec<&str> = l.split(' ').collect();
                let level = words[3] == "high";
                let pin = words[2].parse().ok()?;
                (level && resets.contains(&pin)).then(|| (words[0].parse().unwrap(), pin, true))
            })
            .collect();
        let rising: Vec<_> = levels.lock().unwrap().iter().copied().filter(|l| l.2).collect();
        assert_eq!(rising, golden_levels, "{}: end of the reset pulses", board.name);

        if hbm {
            let logs: Vec<String> = fake::log::lines()
                .iter()
                .map(|l| {
                    let (level, rest) = l.trim_end().split_once(' ').unwrap();
                    format!("log {level} {}", rest.split_once(") ").unwrap().1)
                })
                .collect();
            assert_eq!(logs, select(&board.lines, |l| l.starts_with("log ")), "{}: log", board.name);
            let pwm: Vec<String> = fake::pwm::ops()
                .into_iter()
                .map(|op| match op {
                    fake::pwm::Op::Timer { timer, freq_hz, bits } => {
                        format!("pwm timer {timer} {freq_hz} Hz {bits} bit")
                    }
                    fake::pwm::Op::Channel { channel, timer, pin, duty, .. } => {
                        format!("pwm channel {channel} timer {timer} pin {pin} duty {duty}")
                    }
                    fake::pwm::Op::Duty { channel, duty } => format!("pwm duty {channel} {duty}"),
                })
                .collect();
            assert_eq!(pwm, select(&board.lines, |l| l.starts_with("pwm ")), "{}: backlight", board.name);
        }
    }
}
/// The order in which the pins are released at the end does not matter.
fn sorted_deinit(mut pins: Vec<String>) -> Vec<String> {
    let first = pins.iter().rposition(|l| !l.ends_with(" reset")).unwrap() + 1;
    pins[first..].sort();
    pins
}

#[test]
fn constants_of_this_build_match_its_board() {
    let boards = boards();
    let Some(board) = boards.iter().find(|b| b.name == pm_board::BOARD) else {
        panic!("{} is not in the golden file", pm_board::BOARD);
    };
    assert_eq!(format!("{PANEL:?}"), format!("{:?}", board.panel));
    assert_eq!(TOUCH, board.touch);
}

#[test]
fn touch_errors_are_reported_and_keep_the_last_contact() {
    let _g = fake::start();
    use pm_app::display::touch::Touch;
    // Nobody answers: the driver gives up and releases its pins.
    assert!(Touch::new(TouchKind::Ft5x06, Some(3), Some(4)).is_err());
    assert!(fake::log::lines().iter().any(|l| l.contains("Touch controller FT5x06 initialization failed!")));
    assert_eq!(&pin_lines()[4..], ["pin 4 reset", "pin 3 reset"]);

    // The CST9217 tries five times, then resets the controller twice: once per layer of the driver.
    let answers = Arc::new(Mutex::new(true));
    fake::i2c::attach(0x5A, {
        let answers = answers.clone();
        Box::new(move |_, read| {
            for (to, from) in read.iter_mut().zip([0x06, 1, 2, 3, 0, 1, 0xAB]) {
                *to = from;
            }
            if *answers.lock().unwrap() { Ok(()) } else { Err(pm_hal::EspErr::INVALID_STATE) }
        })
    });
    let mut touch = Touch::new(TouchKind::Cst9217, Some(3), None).unwrap();
    touch.read_data().unwrap();
    *answers.lock().unwrap() = false;
    let start = pm_hal::time::now_ms();
    assert!(touch.read_data().is_err());
    assert_eq!(pm_hal::time::now_ms() - start, 5 * 3 + 10 + 100 + 10 + 50);
    assert_eq!(touch.take_contacts().as_slice(), [(16, 32 + 3)]);
}
