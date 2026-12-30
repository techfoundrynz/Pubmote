//! Compares the bus traffic, its timing, the results and the log with a recording, also with failed transfers at
//! every place. The golden files were recorded from the C++ firmware 0.12.1 with SensorLib.
use pm_core::haptic::HapticFeedbackPattern;
use pm_drivers::{drv2605::Drv2605, qmi8658::Qmi8658};
use pm_hal::{EspErr, EspResult, bus::I2cBus, fake, log, time};
use std::{convert::Infallible, fmt::Write, sync::Mutex};

const DRV_ADDR: u8 = 0x5A;
const QMI_ADDR: u8 = 0x6B;
const FNV_START: u64 = 0xcbf29ce484222325;

/// What happened, as the text of the golden file or as its hash.
struct Trace {
    hashing: bool,
    text: String,
    hash: u64,
    lines: usize,
}
static TRACE: Mutex<Trace> = Mutex::new(Trace { hashing: false, text: String::new(), hash: 0, lines: 0 });
fn emit(line: &str) {
    let mut t = TRACE.lock().unwrap();
    t.lines += 1;
    if t.hashing {
        t.hash =
            line.bytes().chain(std::iter::once(b'\n')).fold(t.hash, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    } else {
        t.text += line;
        t.text.push('\n');
    }
}
fn trace(what: impl std::fmt::Display) {
    emit(&format!("{} {what}", time::now_ms()));
}
fn log_line(line: &[u8]) {
    // The recording has the old name.
    emit(&format!("log {}", str::from_utf8(line).unwrap().trim_end().replace("PUBMOTE", "PUBREMOTE")));
}

/// The simulated chips.
struct Sim {
    regs: [u8; 256],
    transfers: usize,
    /// These transfers are not acknowledged.
    fail: std::ops::Range<usize>,
    /// The only address that answers.
    address: u8,
    /// How long commands and the reset of the QMI8658 take. Negative: for ever.
    command_ms: i64,
    reset_ms: i64,
    done_at: i64,
    done: bool,
    sample: i16,
}
impl Sim {
    fn write(&mut self, reg: u8, value: u8) {
        self.regs[reg as usize] = value;
        if self.address == DRV_ADDR {
            return;
        }
        if reg == 0x0A {
            // CTRL9: 0 acknowledges a command
            self.done = value != 0;
            self.done_at = if self.command_ms < 0 { i64::MAX } else { time::now_us() + self.command_ms * 1000 };
        }
        if reg == 0x60 {
            self.regs = [0; 256];
            self.regs[0x00] = 0x05;
            self.regs[0x02] = 0x20;
            (self.done_at, self.done, self.sample) = (0, false, 0);
            self.regs[0x60] = (self.reset_ms >= 0) as u8;
            self.regs[0x61] = self.reset_ms as u8;
        }
    }
    fn read(&mut self, reg: u8, out: &mut [u8]) {
        let regs = &mut self.regs;
        if self.address != DRV_ADDR {
            if reg == 0x2D && time::now_us() >= self.done_at {
                regs[0x2D] = if self.done { 0x80 } else { 0 };
            }
            if reg == 0x4D && regs[0x60] != 0 {
                let left = regs[0x61];
                regs[0x61] = left.wrapping_sub(1);
                if left <= 1 {
                    (regs[0x4D], regs[0x61]) = (0x80, 1);
                }
            }
            if reg == 0x35 || reg == 0x3B {
                for i in 0..3 {
                    self.sample = self.sample.wrapping_mul(31421).wrapping_add(6927);
                    let at = reg as usize + 2 * i;
                    regs[at..at + 2].copy_from_slice(&self.sample.to_le_bytes());
                }
            }
        }
        out.copy_from_slice(&regs[reg as usize..][..out.len()]);
    }
    fn transfer(&mut self, addr: u8, write: &[u8], read: &mut [u8]) -> EspResult {
        fake::time::set_us(time::now_us() as u64 + 1000);
        let ok = addr == self.address && !self.fail.contains(&self.transfers);
        self.transfers += 1;
        let timeout = fake::i2c::timeout_ms();
        if let [reg, value] = *write {
            assert!(read.is_empty());
            trace(format_args!("w {addr:02x} {reg:02x} {value:02x} {timeout} {}", if ok { "ok" } else { "nack" }));
            if ok {
                self.write(reg, value);
            }
        } else {
            let [reg] = *write else { panic!("{write:x?}") };
            let mut result = "nack".to_string();
            if ok {
                self.read(reg, read);
                result = format!("{:02x}", read[0]);
            }
            trace(format_args!("r {addr:02x} {reg:02x} {} {timeout} {result}", read.len()));
        }
        if ok { Ok(()) } else { Err(EspErr::FAIL) }
    }
}
static SIM: Mutex<Option<Sim>> = Mutex::new(None);
fn with_sim<R>(f: impl FnOnce(&mut Sim) -> R) -> R {
    f(SIM.lock().unwrap().as_mut().unwrap())
}

#[derive(Clone, Copy)]
struct Timing {
    command_ms: i64,
    reset_ms: i64,
}
const NORMAL: Timing = Timing { command_ms: 3, reset_ms: 2 };

fn begin(address: u8, Timing { command_ms, reset_ms }: Timing, fail: std::ops::Range<usize>) {
    fake::reset();
    log::set_output(log_line);
    *SIM.lock().unwrap() = Some(Sim {
        regs: [0; 256],
        transfers: 0,
        fail,
        address,
        command_ms,
        reset_ms,
        done_at: 0,
        done: false,
        sample: 0,
    });
    for addr in [DRV_ADDR, 0x6A, 0x6B] {
        fake::i2c::attach(addr, Box::new(move |write, read| with_sim(|s| s.transfer(addr, write, read))));
    }
}

/// Records the levels of the enable pin.
struct EnablePin;
static ENABLE_LEVELS: Mutex<Vec<bool>> = Mutex::new(Vec::new());
impl embedded_hal::digital::ErrorType for EnablePin {
    type Error = Infallible;
}
impl embedded_hal::digital::OutputPin for EnablePin {
    fn set_low(&mut self) -> Result<(), Infallible> {
        ENABLE_LEVELS.lock().unwrap().push(false);
        Ok(())
    }
    fn set_high(&mut self) -> Result<(), Infallible> {
        ENABLE_LEVELS.lock().unwrap().push(true);
        Ok(())
    }
}
fn result<E>(result: Result<(), E>) {
    trace(format_args!("result {}", if result.is_ok() { 0 } else { -1 }));
}
async fn drv(status: u8) {
    let mut chip = Drv2605::new(I2cBus { timeout_ms: 500 }, Some(EnablePin));
    with_sim(|s| (s.regs[0x00], s.regs[0x1A], s.regs[0x1D]) = (status, 0xB6, 0x80));
    result(chip.init().await);
    trace(format_args!("active {}", chip.is_active() as i32));
    for pattern in 0..=8 {
        chip.play_vibration(HapticFeedbackPattern::from_raw(pattern).unwrap()).await;
    }
    chip.stop().await;
    chip.deinit().await;
    chip.play_vibration(HapticFeedbackPattern::SingleClick).await;
    chip.stop().await;
    result(chip.init().await);
    trace(format_args!("active {}", chip.is_active() as i32));
}
/// One bit pattern for every NaN, as in the recording.
fn bits(f: f32) -> u32 {
    if f.is_nan() { 0x7fc00000 } else { f.to_bits() }
}
async fn data(chip: &mut Qmi8658<I2cBus>, status: u8, tap: u8) {
    with_sim(|s| (s.regs[0x2F], s.regs[0x59]) = (status, tap));
    let d = chip.get_data().await;
    let mut line = String::from("data");
    for v in [d.accel_x, d.accel_y, d.accel_z, d.gyro_x, d.gyro_y, d.gyro_z] {
        write!(line, " {:08x}", bits(v)).unwrap();
    }
    trace(format_args!("{line} {} {} {}", d.event as i32, d.accel_valid as i32, d.gyro_valid as i32));
}
async fn qmi() {
    let mut chip = Qmi8658::new(I2cBus { timeout_ms: 500 }, QMI_ADDR);
    data(&mut chip, 0, 0).await; // not initialized yet
    fake::time::set_us(time::now_us() as u64 + 6_000_000);
    data(&mut chip, 0, 0).await;
    data(&mut chip, 0, 0).await;
    result(chip.init().await);
    for (status, tap) in [(0, 0), (2, 1), (2, 2), (2, 3), (4, 2), (6, 0x82)] {
        data(&mut chip, status, tap).await;
    }
    chip.deinit().await;
    data(&mut chip, 0, 0).await;
    result(chip.init().await); // as after a deep sleep, with the old driver state
    trace(format_args!("active {}", chip.is_active() as i32));
    data(&mut chip, 2, 2).await;
    chip.deinit().await;
    chip.deinit().await;
}

/// The text of one case of the golden file.
fn golden() -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/input/sensors.txt");
    std::fs::read_to_string(path).unwrap().replace('\r', "")
}
fn compare_text(golden: &str, name: &str) {
    let start = format!("case {name}\n");
    let from = golden.find(&start).unwrap_or_else(|| panic!("no case {name}")) + start.len();
    let expected = golden[from..].lines().take_while(|l| !l.starts_with("case ") && !l.starts_with("fault "));
    let text = std::mem::take(&mut TRACE.lock().unwrap().text);
    let mut actual = text.lines();
    let mut count = 0;
    for line in expected {
        assert_eq!(actual.next(), Some(line), "case {name}, line {count}");
        count += 1;
    }
    assert_eq!(actual.next(), None, "case {name}, line {count}");
    assert!(count > 10);
}
fn faults(golden: &str, name: &str, run: impl Fn(std::ops::Range<usize>)) {
    TRACE.lock().unwrap().hashing = true;
    let mut cases = 0;
    let prefix = format!("fault {name} ");
    for line in golden.lines().filter_map(|l| l.strip_prefix(&prefix)) {
        let [from, count, lines, hash] = line.split(' ').collect::<Vec<_>>()[..] else { panic!("{line}") };
        {
            let mut t = TRACE.lock().unwrap();
            (t.hash, t.lines) = (FNV_START, 0);
        }
        let from: usize = from.parse().unwrap();
        run(from..from + count.parse::<usize>().unwrap());
        let t = TRACE.lock().unwrap();
        assert_eq!(
            (t.lines.to_string().as_str(), format!("{:016x}", t.hash).as_str()),
            (lines, hash),
            "{prefix}{line}"
        );
        cases += 1;
    }
    TRACE.lock().unwrap().hashing = false;
    assert!(cases > 100, "{cases}");
}

#[test]
fn drv2605_matches_sensorlib() {
    let _g = fake::start();
    let golden = golden();
    let run = |status, fail| {
        begin(DRV_ADDR, NORMAL, fail);
        ENABLE_LEVELS.lock().unwrap().clear();
        fake::exec::block_on(drv(status));
    };
    run(0xE0, 0..0);
    compare_text(&golden, "drv");
    assert_eq!(*ENABLE_LEVELS.lock().unwrap(), [true, false, true]);
    for (name, status) in [("drv wrong id", 0x20), ("drv id 2604", 0x80), ("drv calibration failed", 0xE8)] {
        run(status, 0..0);
        compare_text(&golden, name);
    }
    run(0x20, 0..0);
    // Off after a failed start, and off once more at the end.
    assert_eq!(*ENABLE_LEVELS.lock().unwrap(), [true, false, false, true, false]);
    TRACE.lock().unwrap().text.clear();
    faults(&golden, "drv", |fail| run(0xE0, fail));
}
#[test]
fn qmi8658_matches_sensorlib() {
    let _g = fake::start();
    let golden = golden();
    let run = |address, command_ms, reset_ms, fail| {
        begin(address, Timing { command_ms, reset_ms }, fail);
        fake::exec::block_on(qmi());
    };
    for (name, address, command_ms, reset_ms) in [
        ("qmi", QMI_ADDR, 3, 2),
        ("qmi fallback address", QMI_ADDR ^ 1, 3, 2),
        ("qmi instant", QMI_ADDR, 0, 0),
        ("qmi no command done", QMI_ADDR, -1, 2),
        ("qmi no reset", QMI_ADDR, 3, -1),
    ] {
        run(address, command_ms, reset_ms, 0..0);
        compare_text(&golden, name);
    }
    faults(&golden, "qmi", |fail| run(QMI_ADDR, 3, 2, fail));
}
