//! Port of `tests/test_charge_diagnostics.py`, except its About screen test. The
//! real driver runs on a fake SY6970.
use pm_app::{charge::sy6970::*, remote::i2c::init_i2c};
use pm_hal::{
    EspErr,
    fake::{self, exec},
};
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
}
static CHIP: Mutex<Chip> = Mutex::new(Chip {
    registers: [Some(0); 0x15],
    faults: [Some(0); 2],
    fault_reads: 0,
    failed_write: None,
    writes: 0,
    detecting_at_limit: None,
});
fn chip<R>(f: impl FnOnce(&mut Chip) -> R) -> R {
    f(&mut CHIP.lock().unwrap_or_else(|e| e.into_inner()))
}
/// A chip whose registers are all 0.
fn boot() {
    fake::reset();
    fake_reboot();
    init_i2c();
    chip(|c| {
        c.registers = [Some(0); 0x15];
        (c.faults, c.fault_reads, c.failed_write) = ([Some(0); 2], 0, None);
        (c.writes, c.detecting_at_limit) = (0, None);
    });
    fake::i2c::attach(
        0x6A,
        Box::new(|write, read| {
            chip(|c| {
                let register = write[0];
                if let [value] = read {
                    let answer = if register == 0x0C {
                        c.fault_reads += 1;
                        c.faults[(c.fault_reads - 1) % 2]
                    } else {
                        c.registers[register as usize]
                    };
                    *value = answer.ok_or(EspErr::INVALID_RESPONSE)?;
                    return Ok(());
                }
                c.writes += 1;
                if c.failed_write == Some(register) {
                    return Err(EspErr::INVALID_RESPONSE);
                }
                if register == 0 {
                    c.detecting_at_limit = c.registers[2].map(|v| v & 1 != 0);
                }
                c.registers[register as usize] = Some(write[1]);
                Ok(())
            })
        }),
    );
}

#[test]
fn driver_faults_and_nonblocking_snapshot() {
    let _g = fake::start();
    boot();
    fake::time::set_us(123_000);
    chip(|c| c.registers[8] = None);

    let diagnostics = sy6970_get_diagnostics();
    assert_eq!(diagnostics.sample_ms, 0);
    assert_eq!(chip(|c| c.fault_reads), 0);
    chip(|c| {
        c.registers[0x0B] = Some(4);
        c.faults = [Some(16), Some(0)];
    });
    let state = exec::block_on(sy6970_get_power_state());
    assert!(state.is_powered && state.is_fault);
    let diagnostics = sy6970_get_diagnostics();
    assert_eq!((diagnostics.sample_ms, diagnostics.fault_latched, diagnostics.fault_current), (123, 16, 0));
    assert_eq!((diagnostics.last_fault, diagnostics.last_fault_ms), (16, 123));
    assert_eq!((diagnostics.registers[12], diagnostics.registers[8]), (0, -1));
    assert_eq!(chip(|c| c.fault_reads), 2); // The snapshot does not read REG0C again.

    // UI reads only request/coalesce work; they do not touch hardware.
    for _ in 0..10 {
        sy6970_get_diagnostics();
    }
    assert_eq!(chip(|c| c.fault_reads), 2);
    chip(|c| c.faults = [Some(0); 2]);
    assert!(!exec::block_on(sy6970_get_power_state()).is_fault);
    let diagnostics = sy6970_get_diagnostics();
    assert_eq!((diagnostics.fault_current, diagnostics.last_fault), (0, 16));

    chip(|c| c.faults = [None; 2]);
    exec::block_on(sy6970_get_power_state());
    let diagnostics = sy6970_get_diagnostics();
    assert_eq!((diagnostics.fault_latched, diagnostics.fault_current), (-1, -1));
    assert_eq!((diagnostics.registers[12], diagnostics.last_fault), (-1, 16));
    assert_eq!(chip(|c| c.fault_reads), 6);
}

/// Shipping must refuse USB, failed reads, and failed writes, while retaining
/// unrelated REG09 configuration and selecting immediate battery cutoff.
#[test]
fn shipping_mode_refusals_and_register() {
    let _g = fake::start();
    boot();
    let enter = || exec::block_on(sy6970_enter_protection_mode());
    chip(|c| c.registers[0x0B] = Some(4));
    assert_eq!((enter(), chip(|c| c.writes)), (Err(EspErr::INVALID_STATE), 0));
    chip(|c| c.registers[0x0B] = None);
    assert_eq!((enter(), chip(|c| c.writes)), (Err(EspErr::FAIL), 0));
    chip(|c| (c.registers[0x0B], c.registers[9]) = (Some(0), None));
    assert_eq!((enter(), chip(|c| c.writes)), (Err(EspErr::FAIL), 0));
    chip(|c| (c.registers[9], c.failed_write) = (Some(0xDF), Some(9)));
    assert_eq!((enter(), chip(|c| c.registers[9])), (Err(EspErr::FAIL), Some(0xDF)));
    chip(|c| c.failed_write = None);
    assert_eq!((enter(), chip(|c| c.registers[9])), (Ok(()), Some(0xDF & !8 | 32)));
}

const DEFAULT_COMPENSATION: u8 = 3 | 4 << 5 | 4 << 2;
fn init(dpdm_detect: bool, compensation: (u8, u8), reg02: Option<u8>, reg08: Option<u8>) {
    boot();
    chip(|c| (c.registers[2], c.registers[3], c.registers[8]) = (reg02, Some(0x1A), reg08));
    let config = Sy6970Config { dpdm_detect, ir_comp_mohm: compensation.0, ir_comp_clamp_mv: compensation.1 };
    assert_eq!(exec::block_on(sy6970_charge_driver_init_with(config)), Ok(()));
    // Boost off, charging on, and the 3.5V system minimum intact
    assert_eq!(chip(|c| c.registers[3]), Some(0x1A));
    // Detection must already be in its final state when the input limit is set
    assert_eq!(chip(|c| c.detecting_at_limit), Some(dpdm_detect));
}
/// The C mock leaves the ADC and HVDCP bits of REG02 alone; here they are real.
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
/// The board settings are those of platformio.ini.
#[test]
fn board_options() {
    if !pm_board::PMU_SY6970 {
        return;
    }
    let _g = fake::start();
    boot();
    chip(|c| (c.registers[2], c.registers[3], c.registers[8]) = (Some(0x30), Some(0x1A), Some(DEFAULT_COMPENSATION)));
    assert_eq!(exec::block_on(sy6970_charge_driver_init()), Ok(()));
    let detect = (pm_board::SY6970_DPDM_DETECT != 0) as u8;
    assert_eq!(chip(|c| c.registers[2]), Some(0x30 | detect | ADC_ON));
}
