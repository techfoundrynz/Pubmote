//! Compares the charger drivers with a recording, transfer by transfer: register, value, log line and result. The
//! golden files were recorded from the C++ firmware 0.12.1 with XPowersLib, with the same random steps.
//! Those of the SY6970 were recorded again from this driver, because it now also handles a warm battery.
mod common;
use common::Fake;
use pm_core::battery::RemotePowerState;
use pm_drivers::{ChargerError, axp2101::Axp2101, sy6970::*};
use pm_hal::fake::{self, exec};
use std::fmt::Write;
use std::sync::Mutex;

struct Chip {
    random: u32,
    registers: [u8; 256],
    fail_one_in: u32,
    trace: String,
    log_lines: usize,
}
static CHIP: Mutex<Chip> =
    Mutex::new(Chip { random: 0, registers: [0; 256], fail_one_in: 0, trace: String::new(), log_lines: 0 });

impl Chip {
    fn below(&mut self, n: u32) -> u32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        self.random % n
    }
    fn byte(&mut self) -> u8 {
        self.below(256) as u8
    }
    /// Adds the log lines since the last entry, without their time.
    fn line(&mut self, text: &str) {
        let lines = fake::log::lines();
        for line in &lines[self.log_lines..] {
            let (level, rest) = line.split_once(" (").unwrap();
            let (_, rest) = rest.split_once(") ").unwrap();
            // The recording has the old name.
            write!(self.trace, "{level} {}", rest.replace("PUBMOTE", "PUBREMOTE")).unwrap();
        }
        self.log_lines = lines.len();
        self.trace += text;
        self.trace.push('\n');
    }
    fn transfer(&mut self, address: u8, write: &[u8], read: &mut [u8]) -> Option<()> {
        let fail = self.fail_one_in != 0 && self.below(self.fail_one_in) == 0;
        match (write, read) {
            ([register], [value]) => {
                if fail {
                    self.line(&format!("r {address:02X} {register:02X} fail"));
                    return None;
                }
                *value = self.registers[*register as usize];
                self.line(&format!("r {address:02X} {register:02X} {value:02X}"));
            }
            ([register, value], []) => {
                let end = if fail { " fail" } else { "" };
                self.line(&format!("w {address:02X} {register:02X} {value:02X}{end}"));
                if fail {
                    return None;
                }
                self.registers[*register as usize] = *value;
            }
            _ => panic!("not a single register access"),
        }
        Some(())
    }
}
fn chip() -> std::sync::MutexGuard<'static, Chip> {
    CHIP.lock().unwrap_or_else(|e| e.into_inner())
}
fn result(text: String) {
    chip().line(&format!("= {text}"));
}

fn transfer(address: u8, write: &[u8], read: &mut [u8]) -> Option<()> {
    chip().transfer(address, write, read)
}
/// The numbers of the errors in the recording.
fn code(result: Result<(), ChargerError>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(ChargerError::NoAnswer) => pm_hal::EspErr::FAIL.0,
        Err(ChargerError::UsbConnected) => pm_hal::EspErr::INVALID_STATE.0,
    }
}
fn power_state(s: RemotePowerState) {
    result(format!(
        "{} {} {} {} {}",
        s.voltage, s.charge_state as i32, s.current, s.is_powered as i32, s.is_fault as i32
    ));
}

const NO_OPTIONS: Sy6970Config = Sy6970Config { dpdm_detect: false, ir_comp_mohm: 0, ir_comp_clamp_mv: 0 };
fn run(golden: &str, sy6970: Option<Sy6970Config>) {
    let _g = fake::start();
    *chip() = Chip { random: 0, registers: [0; 256], fail_one_in: 0, trace: String::new(), log_lines: 0 };
    let bus = || Fake(transfer as fn(u8, &[u8], &mut [u8]) -> Option<()>);
    // Both exist, and the run uses one of them.
    let mut sy = Sy6970::new(bus(), sy6970.unwrap_or(NO_OPTIONS));
    let mut axp = Axp2101::new(bus(), 3000);
    let (mut diagnostics, mut requested) = (ChargeDiagnostics::EMPTY, false);
    let mut clock_us = 0i64;
    for seed in 1..=24u32 {
        clock_us += 1000000;
        fake::time::set_us(clock_us as u64);
        let failures = if seed % 3 != 0 { 0 } else { 12 };
        {
            let mut c = chip();
            writeln!(c.trace, "# {seed}").unwrap();
            c.random = seed.wrapping_mul(2654435761);
            c.fail_one_in = 0;
            for i in 0..256 {
                c.registers[i] = c.byte();
            }
            if seed % 6 != 5 {
                c.registers[0x14] &= 0xFC;
                c.registers[0x03] = if sy6970.is_some() { 0x1A } else { 0x4A };
            }
            c.fail_one_in = failures;
        }
        let init = if sy6970.is_some() {
            let connected = exec::block_on(sy.probe_wake_power());
            result(format!("{} {}", connected.is_some() as i32, connected.unwrap_or(false) as i32));
            exec::block_on(sy.init())
        } else {
            exec::block_on(axp.init())
        };
        result(code(init).to_string());
        for poll in 0..6 {
            {
                let mut c = chip();
                clock_us += 1000000 + c.below(5000) as i64;
                fake::time::set_us(clock_us as u64);
                c.fail_one_in = 0;
                if sy6970.is_some() {
                    c.registers[0x0B] = c.byte();
                    c.registers[0x0C] = if c.below(3) != 0 { 0 } else { c.byte() };
                    c.registers[0x0E] = if c.below(8) != 0 { c.byte() } else { 0 };
                    c.registers[0x12] = c.byte();
                } else {
                    for register in [0x00, 0x01, 0x34, 0x35] {
                        c.registers[register] = c.byte();
                    }
                }
                c.fail_one_in = failures;
            }
            if sy6970.is_none() {
                power_state(exec::block_on(axp.power_state()));
                continue;
            }
            // As `get_power_state` does it: a snapshot after a request, then the
            // state returns. The golden run requests one at polls 1 and 4, and
            // prints the last one then.
            let state = exec::block_on(sy.power_state());
            if requested {
                diagnostics = exec::block_on(sy.diagnostics());
                requested = false;
            }
            power_state(state);
            if poll == 1 || poll == 4 {
                let d = diagnostics;
                requested = true;
                let registers: String = d.registers.iter().map(|r| format!(" {r}")).collect();
                result(format!(
                    "1 {}{registers} | {} {} {} {} {} {}",
                    d.chip,
                    d.fault_latched,
                    d.fault_current,
                    d.fault_sample_ms,
                    d.sample_ms,
                    d.last_fault,
                    d.last_fault_ms
                ));
            }
        }
        if sy6970.is_some() {
            exec::block_on(sy.set_watchdog(false));
            exec::block_on(sy.set_watchdog(true));
            result(code(exec::block_on(sy.enter_protection_mode())).to_string());
            chip().registers[0x0B] &= !0x04;
            result(code(exec::block_on(sy.enter_protection_mode())).to_string());
            exec::block_on(sy.deinit());
        } else {
            exec::block_on(axp.set_watchdog(false));
            exec::block_on(axp.set_watchdog(true));
            exec::block_on(axp.deinit());
        }
        // Flush the last log lines without an entry of our own.
        let mut c = chip();
        c.line("");
        c.trace.pop();
    }
    let ours = chip().trace.clone();
    // Without the time limit in the fourth column, which the I2C trait does not
    // have: `sy6970_test.rs` checks the limits.
    let transfer = |line: &str| line.starts_with("r ") || line.starts_with("w ");
    let columns =
        |line: &str| line.split(' ').enumerate().filter(|c| c.0 != 3).map(|c| c.1).collect::<Vec<_>>().join(" ");
    let golden = golden.replace('\r', "");
    let golden: String = golden.lines().map(|l| if transfer(l) { columns(l) } else { l.into() } + "\n").collect();
    for (n, (ours, c)) in ours.lines().zip(golden.lines()).enumerate() {
        assert_eq!(ours, c, "line {}", n + 1);
    }
    assert_eq!(ours, golden);
}

#[test]
fn sy6970_with_default_board_options() {
    let config = Sy6970Config { dpdm_detect: true, ir_comp_mohm: 80, ir_comp_clamp_mv: 128 };
    run(include_str!("../../../tests/golden/pmu_sy6970.txt"), Some(config));
}
#[test]
fn sy6970_with_pingumote_options() {
    let config = Sy6970Config { dpdm_detect: false, ir_comp_mohm: 0, ir_comp_clamp_mv: 0 };
    run(include_str!("../../../tests/golden/pmu_sy6970_no_dpdm.txt"), Some(config));
}
#[test]
fn axp2101() {
    run(include_str!("../../../tests/golden/pmu_axp2101.txt"), None);
}
