//! What the SY6970 driver does and reports. The real driver runs on a fake chip.
mod common;
use common::Fake;
use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, Operation};
use pm_core::telemetry_types::RemoteChargeState::*;
use pm_drivers::{ChargerError, sy6970::*};
use pm_hal::fake::{self, exec};
use std::sync::Mutex;

struct Chip {
    /// `None`: the transfer fails.
    registers: [Option<u8>; 0x15],
    /// REG0C reports latched faults first, and then the current ones.
    faults: [Option<u8>; 2],
    fault_reads: usize,
    failed_write: Option<u8>,
    writes: usize,
    /// Source detection when the input limit was written.
    detecting_at_limit: Option<bool>,
    reads: Vec<u8>,
}
static CHIP: Mutex<Chip> = Mutex::new(Chip {
    registers: [Some(0); 0x15],
    faults: [Some(0); 2],
    fault_reads: 0,
    failed_write: None,
    writes: 0,
    detecting_at_limit: None,
    reads: Vec::new(),
});
fn chip<R>(f: impl FnOnce(&mut Chip) -> R) -> R {
    f(&mut CHIP.lock().unwrap_or_else(|e| e.into_inner()))
}
fn transfer(_: u8, write: &[u8], read: &mut [u8]) -> Option<()> {
    chip(|c| {
        let register = write[0];
        if let [value] = read {
            c.reads.push(register);
            *value = if register == 0x0C {
                c.fault_reads += 1;
                c.faults[(c.fault_reads - 1) % 2]?
            } else {
                c.registers[register as usize]?
            };
            return Some(());
        }
        c.writes += 1;
        if c.failed_write == Some(register) {
            return None;
        }
        if register == 0 {
            c.detecting_at_limit = c.registers[2].map(|v| v & 1 != 0);
        }
        c.registers[register as usize] = Some(write[1]);
        Some(())
    })
}
const DEFAULT: Sy6970Config = Sy6970Config { dpdm_detect: true, ir_comp_mohm: 80, ir_comp_clamp_mv: 128 };
type Transfer = fn(u8, &[u8], &mut [u8]) -> Option<()>;
/// A chip whose registers are all 0, and its driver.
fn boot(config: Sy6970Config) -> Sy6970<Fake<Transfer>> {
    chip(|c| {
        c.registers = [Some(0); 0x15];
        (c.faults, c.fault_reads, c.failed_write) = ([Some(0); 2], 0, None);
        (c.writes, c.detecting_at_limit) = (0, None);
        c.reads.clear();
    });
    Sy6970::new(Fake(transfer), config)
}

/// The part of the test about requests from the UI is in the app's
/// `charger_init_test.rs`.
#[test]
fn driver_faults_and_snapshot() {
    let _g = fake::start();
    let mut charger = boot(DEFAULT);
    fake::time::set_us(123_000);
    chip(|c| {
        (c.registers[8], c.registers[0x0B]) = (None, Some(4));
        c.faults = [Some(16), Some(0)];
    });
    let state = exec::block_on(charger.power_state());
    assert!(state.is_powered && state.is_fault);
    let diagnostics = exec::block_on(charger.diagnostics());
    assert_eq!((diagnostics.sample_ms, diagnostics.fault_latched, diagnostics.fault_current), (123, 16, 0));
    assert_eq!((diagnostics.last_fault, diagnostics.last_fault_ms), (16, 123));
    assert_eq!((diagnostics.registers[12], diagnostics.registers[8]), (0, -1));
    assert_eq!(chip(|c| c.fault_reads), 2); // The snapshot does not read REG0C again.

    chip(|c| c.faults = [Some(0); 2]);
    assert!(!exec::block_on(charger.power_state()).is_fault);
    let diagnostics = exec::block_on(charger.diagnostics());
    assert_eq!((diagnostics.fault_current, diagnostics.last_fault), (0, 16));

    chip(|c| c.faults = [None; 2]);
    exec::block_on(charger.power_state());
    let diagnostics = exec::block_on(charger.diagnostics());
    assert_eq!((diagnostics.fault_latched, diagnostics.fault_current), (-1, -1));
    assert_eq!((diagnostics.registers[12], diagnostics.last_fault), (-1, 16));
    assert_eq!(chip(|c| c.fault_reads), 6);
}

#[test]
fn charge_current_ignores_failed_reads() {
    let _g = fake::start();
    let mut charger = boot(DEFAULT);
    let mut current = |register| {
        // Good power and fast charge.
        chip(|c| (c.registers[0x0B], c.registers[0x12]) = (Some(0x14), register));
        exec::block_on(charger.power_state()).current
    };
    assert_eq!(current(Some(0x80 | 20)), 1000); // Bit 7 is not part of the reading.
    assert_eq!(current(None), 0);
}

/// Shipping must refuse USB, failed reads, and failed writes, while retaining
/// unrelated REG09 configuration and selecting immediate battery cutoff.
#[test]
fn shipping_mode_refusals_and_register() {
    let _g = fake::start();
    let mut charger = boot(DEFAULT);
    let mut enter = || exec::block_on(charger.enter_protection_mode());
    chip(|c| c.registers[0x0B] = Some(4));
    assert_eq!((enter(), chip(|c| c.writes)), (Err(ChargerError::UsbConnected), 0));
    chip(|c| c.registers[0x0B] = None);
    assert_eq!((enter(), chip(|c| c.writes)), (Err(ChargerError::NoAnswer), 0));
    chip(|c| (c.registers[0x0B], c.registers[9]) = (Some(0), None));
    assert_eq!((enter(), chip(|c| c.writes)), (Err(ChargerError::NoAnswer), 0));
    chip(|c| (c.registers[9], c.failed_write) = (Some(0xDF), Some(9)));
    assert_eq!((enter(), chip(|c| c.registers[9])), (Err(ChargerError::NoAnswer), Some(0xDF)));
    chip(|c| c.failed_write = None);
    assert_eq!((enter(), chip(|c| c.registers[9])), (Ok(()), Some(0xDF & !8 | 32)));
}

const DEFAULT_COMPENSATION: u8 = 3 | 4 << 5 | 4 << 2;
fn init(dpdm_detect: bool, compensation: (u8, u8), reg02: Option<u8>, reg08: Option<u8>) {
    let config = Sy6970Config { dpdm_detect, ir_comp_mohm: compensation.0, ir_comp_clamp_mv: compensation.1 };
    let mut charger = boot(config);
    chip(|c| (c.registers[2], c.registers[3], c.registers[8]) = (reg02, Some(0x1A), reg08));
    assert_eq!(exec::block_on(charger.init()), Ok(()));
    // Boost off, charging on, and the 3.5V system minimum intact
    assert_eq!(chip(|c| c.registers[3]), Some(0x1A));
    // Detection must already be in its final state when the input limit is set
    assert_eq!(chip(|c| c.detecting_at_limit), Some(dpdm_detect));
}
/// The ADC and HVDCP bits of REG02.
const ADC_ON: u8 = 0xC0;
#[test]
fn source_detection_and_ir_compensation_options() {
    let _g = fake::start();
    // Boards without the options keep detection and 80 mOhm / 128 mV
    init(true, (80, 128), Some(0x30), Some(3));
    assert_eq!(chip(|c| (c.registers[2], c.registers[8])), (Some(0x31 | ADC_ON), Some(DEFAULT_COMPENSATION)));
    // Boards with DP/DM unconnected: both are cleared, including values the
    // charger kept from earlier firmware, and neighbouring bits survive
    init(false, (0, 0), Some(0x31), Some(DEFAULT_COMPENSATION));
    assert_eq!(chip(|c| (c.registers[2], c.registers[8])), (Some(0x30 | ADC_ON), Some(3)));
    // Nothing is written after a failed read.
    init(true, (80, 128), Some(0x30), None);
    assert_eq!(chip(|c| c.registers[8]), None);
}

#[test]
fn wake_probe_only_reads_the_status_and_fault_registers() {
    let _g = fake::start();
    let mut charger = boot(DEFAULT);
    chip(|c| c.registers[0x0B] = Some(4));
    assert_eq!(exec::block_on(charger.probe_wake_power()), Some(true));
    assert_eq!(chip(|c| (c.reads.clone(), c.writes)), (vec![0x0B, 0x0C, 0x0C], 0));
    chip(|c| c.registers[0x0B] = Some(0));
    assert_eq!(exec::block_on(charger.probe_wake_power()), Some(false));
    chip(|c| c.registers[0x0B] = None);
    assert_eq!(exec::block_on(charger.probe_wake_power()), None);
    assert_eq!(chip(|c| c.writes), 0);
}

/// A bus on which some registers never finish a read.
struct Stuck(&'static [u8]);
impl ErrorType for Stuck {
    type Error = ErrorKind;
}
impl I2c for Stuck {
    async fn transaction(&mut self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        if let [Operation::Write([register, ..]), Operation::Read(_)] = operations
            && self.0.contains(register)
        {
            core::future::pending::<()>().await;
        }
        Fake(transfer).transaction(address, operations).await
    }
}
/// The time limits: 20 ms for the probe and the snapshot,
/// 100 ms for the log line of a refused charge, else 500 ms.
#[test]
fn time_limits() {
    let _g = fake::start();
    let mut last = 0;
    let mut elapsed = || {
        let now = pm_hal::time::now_ms();
        now - core::mem::replace(&mut last, now)
    };
    boot(DEFAULT);
    let mut charger = Sy6970::new(Stuck(&[0x0B]), DEFAULT);
    assert_eq!(exec::block_on(charger.probe_wake_power()), None);
    assert_eq!(elapsed(), 20);
    // REG0B is read twice.
    exec::block_on(charger.power_state());
    assert_eq!(elapsed(), 1000);
    exec::block_on(charger.diagnostics());
    assert_eq!(elapsed(), 20);
    chip(|c| c.registers[0x0B] = Some(4));
    let mut charger = Sy6970::new(Stuck(&[0x00, 0x13]), DEFAULT);
    exec::block_on(charger.power_state());
    assert_eq!(elapsed(), 200);
}

/// The charger must not lower its limit when warm: it would take a full battery for overvoltage and cut it off.
#[test]
fn the_temperature_follows_the_curve_of_the_sensor() {
    let at = |ntc| {
        let mut diagnostics = ChargeDiagnostics::EMPTY;
        diagnostics.registers[0x10] = ntc;
        diagnostics.temperature()
    };
    assert_eq!([-1, 0, 0x80].map(at), [None; 3]);
    assert_eq!([0x80 | 43, 43, 48, 51, 29, 102].map(at), [50, 50, 46, 45, 60, 10].map(Some));
    assert_eq!([1, 127].map(at), [80, 0].map(Some));
}

#[test]
fn a_missing_battery_is_noticed_while_charging() {
    let _g = fake::start();
    let mut charger = boot(DEFAULT);
    assert_eq!(exec::block_on(charger.init()), Ok(()));
    // Seconds, voltage and current of the chip; whether it charges afterwards, and what the driver says.
    let mut at = |seconds: u64, millivolts: u16, current: u8, status: u8| {
        fake::time::set_us(seconds * 1_000_000);
        chip(|c| {
            c.registers[0x0E] = Some((millivolts.max(2304) - 2304).div_ceil(20) as u8);
            (c.registers[0x0B], c.registers[0x12]) = (Some(status << 3 | 4), Some(current));
        });
        let state = exec::block_on(charger.power_state());
        (chip(|c| c.registers[3].unwrap() & 0x10 != 0), state.charge_state, state.voltage)
    };
    assert_eq!(at(1, 4224, 10, 2), (true, Charging, 4224));
    assert_eq!(at(5, 4224, 0, 2), (true, Charging, 4224));
    assert_eq!(at(6, 4224, 0, 2), (false, Charging, 4224)); // 5 s without a current: the test begins.
    assert_eq!(at(7, 0, 0, 0), (false, NotCharging, 0));
    assert_eq!(at(8, 0, 0, 0), (false, NoBattery, 0));
    assert_eq!(at(35, 0, 0, 0), (false, NoBattery, 0));
    assert_eq!(at(36, 0, 0, 0), (true, NoBattery, 0)); // Another try, which changes nothing.
    assert_eq!(at(37, 4224, 0, 2), (true, NoBattery, 0));
    assert_eq!(at(41, 4224, 0, 2), (false, NoBattery, 0));
    assert_eq!(at(42, 0, 0, 0), (false, NoBattery, 0));
    assert_eq!(at(43, 3704, 0, 0), (true, NotCharging, 3704)); // The battery is back.
    assert_eq!(at(44, 3704, 10, 2), (true, Charging, 3704));
    // A full battery is never tested, and one that takes no current only once a minute.
    assert_eq!(at(200, 4204, 0, 3), (true, Done, 4204));
    assert_eq!(at(201, 4204, 0, 2), (false, Charging, 4204));
    assert_eq!(at(203, 4184, 0, 0), (true, NotCharging, 4184));
    assert_eq!(at(262, 4184, 0, 2), (true, Charging, 4184));
    assert_eq!(at(263, 4184, 0, 2), (false, Charging, 4184));
}

#[test]
fn a_warm_battery_charges_slowly_and_gets_full() {
    let _g = fake::start();
    let mut charger = boot(DEFAULT);
    assert_eq!(exec::block_on(charger.init()), Ok(()));
    assert_eq!(chip(|c| c.registers[9].unwrap() & 0x10), 0x10);
    let mut limits = |ntc, fault, millivolts: u16, charging| {
        chip(|c| {
            (c.faults, c.registers[0x0E]) = ([Some(fault); 2], Some(((millivolts - 2304) / 20) as u8));
            (c.registers[0x0B], c.registers[0x10]) = (Some(if charging { 0x14 } else { 0x04 }), ntc);
        });
        let state = exec::block_on(charger.power_state()).charge_state;
        chip(|c| (c.registers[3].unwrap() & 0x10 != 0, c.registers[4].unwrap() as i32 * 64, state))
    };
    assert_eq!(limits(Some(44), 2, 4224, true), (true, 1024, Charging));
    assert_eq!(limits(Some(43), 2, 4224, true), (true, 512, SlowWarm));
    assert_eq!(limits(Some(47), 2, 4224, true), (true, 512, SlowWarm));
    assert_eq!(limits(None, 2, 4224, true), (true, 512, SlowWarm));
    assert_eq!(limits(Some(48), 2, 4224, true), (true, 1024, Charging));
    assert_eq!(limits(Some(0), 0, 4224, true), (true, 1024, Charging));
    assert_eq!(limits(Some(25), 6, 3900, false), (true, 512, PausedWarm));
    assert_eq!(limits(Some(100), 5, 3900, false), (true, 1024, PausedCold));
    assert_eq!(limits(Some(80), 0, 3900, false), (true, 1024, NotCharging));
}
