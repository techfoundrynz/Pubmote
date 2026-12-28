//! Compares the charger drivers with the C++ drivers and XPowersLib, transfer by
//! transfer: register, value, timeout, log line and result. The golden files
//! come from `tests/tools/pmu_golden.cpp`, which makes the same random steps.
use pm_app::{
    charge::{axp2101::*, charge_driver::*, sy6970::*},
    remote::i2c::init_i2c,
};
use pm_hal::{
    Code, EspErr,
    fake::{self, exec},
};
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
        // The generator has no lines of the bus driver for failed transfers.
        for line in lines[self.log_lines..].iter().filter(|l| !l.contains("PUBREMOTE-I2C")) {
            let (level, rest) = line.split_once(" (").unwrap();
            let (_, rest) = rest.split_once(") ").unwrap();
            write!(self.trace, "{level} {rest}").unwrap();
        }
        self.log_lines = lines.len();
        self.trace += text;
        self.trace.push('\n');
    }
    fn transfer(&mut self, address: u8, write: &[u8], read: &mut [u8]) -> pm_hal::EspResult {
        let fail = self.fail_one_in != 0 && self.below(self.fail_one_in) == 0;
        let timeout = fake::i2c::timeout_ms();
        match (write, read) {
            ([register], [value]) => {
                if fail {
                    self.line(&format!("r {address:02X} {register:02X} {timeout} fail"));
                    return Err(EspErr::FAIL);
                }
                *value = self.registers[*register as usize];
                self.line(&format!("r {address:02X} {register:02X} {timeout} {value:02X}"));
            }
            ([register, value], []) => {
                let end = if fail { " fail" } else { "" };
                self.line(&format!("w {address:02X} {register:02X} {timeout} {value:02X}{end}"));
                if fail {
                    return Err(EspErr::FAIL);
                }
                self.registers[*register as usize] = *value;
            }
            _ => panic!("not a single register access"),
        }
        Ok(())
    }
}
fn chip() -> std::sync::MutexGuard<'static, Chip> {
    CHIP.lock().unwrap_or_else(|e| e.into_inner())
}
fn result(text: String) {
    chip().line(&format!("= {text}"));
}

fn power_state(s: RemotePowerState) {
    result(format!(
        "{} {} {} {} {}",
        s.voltage, s.charge_state as i32, s.current, s.is_powered as i32, s.is_fault as i32
    ));
}

fn run(golden: &str, sy6970: Option<Sy6970Config>) {
    let _g = fake::start();
    fake_reboot();
    init_i2c();
    let log_lines = fake::log::lines().len();
    *chip() = Chip { random: 0, registers: [0; 256], fail_one_in: 0, trace: String::new(), log_lines };
    let address = if sy6970.is_some() { 0x6A } else { 0x34 };
    fake::i2c::attach(address, Box::new(move |write, read| chip().transfer(address, write, read)));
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
        let init = if let Some(config) = sy6970 {
            let connected = exec::block_on(sy6970_probe_wake_power());
            result(format!("{} {}", connected.is_some() as i32, connected.unwrap_or(false) as i32));
            exec::block_on(sy6970_charge_driver_init_with(config))
        } else {
            exec::block_on(axp2101_charge_driver_init())
        };
        result(init.code().to_string());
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
                power_state(exec::block_on(axp2101_get_power_state()));
                continue;
            }
            power_state(exec::block_on(sy6970_get_power_state()));
            if poll == 1 || poll == 4 {
                let d = sy6970_get_diagnostics();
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
            exec::block_on(sy6970_disable_watchdog());
            exec::block_on(sy6970_enable_watchdog());
            result(exec::block_on(sy6970_enter_protection_mode()).code().to_string());
            chip().registers[0x0B] &= !0x04;
            result(exec::block_on(sy6970_enter_protection_mode()).code().to_string());
            exec::block_on(sy6970_charge_driver_deinit());
        } else {
            exec::block_on(axp2101_disable_watchdog());
            exec::block_on(axp2101_enable_watchdog());
            exec::block_on(axp2101_charge_driver_deinit());
        }
        // Flush the last log lines without an entry of our own.
        let mut c = chip();
        c.line("");
        c.trace.pop();
    }
    let ours = chip().trace.clone();
    let golden = golden.replace('\r', "");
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
