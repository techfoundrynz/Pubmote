//! SY6970 charger. The register sequences are those of XPowersLib 0.3.1 and
//! `charge_driver_sy6970.cpp`; `tests/pmu_trace_test.rs` compares them.
use super::charge_driver::{ChargeDiagnostics, RemotePowerState};
use super::registers::Registers;
use crate::modules::telemetry_types::RemoteChargeState;
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use pm_board as board;
use pm_hal::sync::{Critical, Mutex};
use pm_hal::{EspErr, EspResult};

const TAG: &core::ffi::CStr = c"PUBREMOTE-CHARGE_DRIVER_SY6970";

const REGISTERS: Registers = Registers(0x6A);
const REG_INPUT_LIMIT: u8 = 0x00;
const REG_ADC: u8 = 0x02;
const REG_CONTROL: u8 = 0x03;
const REG_CHARGE_CURRENT: u8 = 0x04;
const REG_PRECHARGE: u8 = 0x05;
const REG_CHARGE_VOLTAGE: u8 = 0x06;
const REG_WATCHDOG: u8 = 0x07;
const REG_IR_COMPENSATION: u8 = 0x08;
const REG_BATFET: u8 = 0x09;
const REG_STATUS: u8 = 0x0B;
const REG_FAULT: u8 = 0x0C;
const REG_BATTERY_VOLTAGE: u8 = 0x0E;
const REG_ADC_CURRENT: u8 = 0x12;
const REG_LIMITS: u8 = 0x13;
const REG_CHIP: u8 = 0x14;
/// PG_STAT in REG0B.
const POWER_GOOD: i32 = 0x04;

/// The board settings of the driver.
#[derive(Clone, Copy, Debug)]
pub struct Sy6970Config {
    pub dpdm_detect: bool,
    pub ir_comp_mohm: u8,
    pub ir_comp_clamp_mv: u8,
}
/// Boards that leave the charger's DP/DM pins unconnected must not detect:
/// detection can only guess there, and its result replaces the input limit.
/// IR compensation raises the voltage at the BAT pin above the charge target.
/// Only safe when the resistance between that pin and the cell is known.
const BOARD_CONFIG: Sy6970Config = Sy6970Config {
    dpdm_detect: board::SY6970_DPDM_DETECT != 0,
    ir_comp_mohm: board::SY6970_IR_COMP_MOHM as u8,
    ir_comp_clamp_mv: board::SY6970_IR_COMP_CLAMP_MV as u8,
};

#[derive(Clone, Copy)]
struct Faults {
    latched: i16,
    current: i16,
    sample_ms: u32,
    last: i16,
    last_ms: u32,
}
/// What the last poll saw. Power task only.
#[derive(Clone, Copy)]
struct Previous {
    power_status: i32,
    latched: i32,
    current: i32,
}
const NO_FAULTS: Faults = Faults { latched: -1, current: -1, sample_ms: 0, last: 0, last_ms: 0 };
const NO_DIAGNOSTICS: ChargeDiagnostics = ChargeDiagnostics {
    chip: "SY6970",
    registers: [-1; 0x15],
    fault_latched: -1,
    fault_current: -1,
    fault_sample_ms: 0,
    sample_ms: 0,
    last_fault: 0,
    last_fault_ms: 0,
};
const NO_PREVIOUS: Previous = Previous { power_status: -1, latched: 0, current: 0 };

static FAULTS: Critical<Faults> = Critical::new(NO_FAULTS);
static PREVIOUS: Critical<Previous> = Critical::new(NO_PREVIOUS);
static DIAGNOSTICS: Mutex<ChargeDiagnostics> = Mutex::new(NO_DIAGNOSTICS);
static DIAGNOSTICS_REQUESTED: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u32 {
    (pm_hal::time::now_us() / 1000) as u32
}

pub async fn sy6970_probe_wake_power() -> Option<bool> {
    // PG_STAT is valid with the ADC off. Two REG0C reads acknowledge the latched
    // and current IRQ without restarting DPDM, charging, ADC or watchdog timers.
    let read = async |register| Some(REGISTERS.read_within(register, 20).await).filter(|v| *v >= 0);
    let status = read(REG_STATUS).await?;
    read(REG_FAULT).await?;
    read(REG_FAULT).await?;
    Some(status & POWER_GOOD != 0)
}

/// `begin` and `init` of XPowersLib do the same: check the chip, watchdog off.
async fn check_chip() -> bool {
    if REGISTERS.read(REG_CHIP).await & 0x03 != 0 {
        return false;
    }
    set_watchdog(0).await;
    true
}
/// The two watchdog bits of REG07: 0 is off, 1 is 40 seconds.
async fn set_watchdog(timer: i32) {
    REGISTERS.update_unchecked(REG_WATCHDOG, |v| v & 0xCF | timer << 4).await;
}

async fn set_ir_compensation(resistance_mohm: u8, clamp_mv: u8) -> EspResult {
    if resistance_mohm > 140 {
        pm_hal::loge!(TAG, "Error: Resistance too high, max 140mΩ");
        return Err(EspErr::FAIL);
    }
    if clamp_mv > 224 {
        pm_hal::loge!(TAG, "Error: Clamp too high, max 224mV");
        return Err(EspErr::FAIL);
    }
    let bat_comp = (resistance_mohm / 20) as i32;
    let vclamp = (clamp_mv / 32) as i32;
    // Update only the IR compensation bits.
    if !REGISTERS.update(REG_IR_COMPENSATION, |v| v & 0x03 | bat_comp << 5 | vclamp << 2).await {
        return Err(EspErr::FAIL);
    }
    pm_hal::logi!(TAG, "IR Compensation set: {}mΩ, Clamp: {}mV\n", bat_comp * 20, vclamp * 32);
    Ok(())
}

/// Turns the battery switch off (BATFET). Refused while USB power is present.
pub async fn sy6970_enter_protection_mode() -> EspResult {
    let power = REGISTERS.read(REG_STATUS).await;
    let config = REGISTERS.read(REG_BATFET).await;
    if power < 0 || config < 0 {
        return Err(EspErr::FAIL);
    }
    if power & POWER_GOOD != 0 {
        return Err(EspErr::INVALID_STATE);
    }
    pm_hal::logi!(TAG, "Entering shipping mode (power down)");
    // Immediate BATFET cutoff, preserving unrelated timer/reset configuration.
    if REGISTERS.write(REG_BATFET, config & !0x08 | 0x20).await { Ok(()) } else { Err(EspErr::FAIL) }
}

async fn set_advanced_charging_config() {
    // Bits 3:0 are the termination current limit. 0000 = 64mA (squeeze maximum charge).
    let reg05 = REGISTERS.read(REG_PRECHARGE).await;
    if reg05 != -1 {
        REGISTERS.write(REG_PRECHARGE, reg05 & 0xF0).await;
        pm_hal::logi!(TAG, "Termination current set to 64mA");
    }
    // Bit 0 is the battery recharge threshold. 0 = 100mV.
    let reg06 = REGISTERS.read(REG_CHARGE_VOLTAGE).await;
    if reg06 != -1 {
        REGISTERS.write(REG_CHARGE_VOLTAGE, reg06 & !0x01).await;
        pm_hal::logi!(TAG, "Recharge threshold set to VREG-100mV");
    }
}

async fn sy6970_init(config: Sy6970Config) -> EspResult {
    if !check_chip().await {
        pm_hal::loge!(TAG, "Failed to initialize SY6970");
        return Err(EspErr::FAIL);
    }
    check_chip().await;
    set_watchdog(1).await;
    // System power-down voltage 3500 mV, the default. XPowersLib shifts the whole
    // register by one bit here, which turns the 5V boost on (bit 5) ...
    REGISTERS.update(REG_CONTROL, |v| (v & 0xF1 | (3500 - 3000) / 100) << 1).await;
    // ... so turn it off again, then charging on: OTG had disabled it.
    REGISTERS.clear_bit(REG_CONTROL, 5).await;
    REGISTERS.set_bit(REG_CONTROL, 4).await;
    // Before the input limit: a detection that starts in between would replace it.
    // On by default in the charger, so it has to be turned off explicitly.
    if config.dpdm_detect {
        REGISTERS.set_bit(REG_ADC, 0).await;
    } else {
        REGISTERS.clear_bit(REG_ADC, 0).await;
    }
    REGISTERS.update(REG_INPUT_LIMIT, |v| v & 0xC0 | (1500 - 100) / 50).await;
    // Increased from 4208 to push resting voltage closer to 4.20V
    REGISTERS.update_unchecked(REG_CHARGE_VOLTAGE, |v| v & 0x03 | ((4224 - 3840) / 16) << 2).await;
    REGISTERS.update_unchecked(REG_PRECHARGE, |v| v & 0x0F | ((128 - 64) / 64) << 4).await;
    REGISTERS.update_unchecked(REG_CHARGE_CURRENT, |v| v & 0x80 | 1024 / 64).await;
    REGISTERS.clear_bit(REG_ADC, 3).await; // No high-voltage adapter request (HVDCP).
    REGISTERS.update_unchecked(REG_ADC, |v| v | 1 << 6 | 1 << 7).await; // Continuous ADC, needed to read voltages.
    REGISTERS.set_bit(REG_CONTROL, 4).await;

    // Safe IR compensation to NOT trip hardware BATOVP (4.37V limit). Written
    // even when zero, to clear a value left by earlier firmware.
    let _ = set_ir_compensation(config.ir_comp_mohm, config.ir_comp_clamp_mv).await;
    set_advanced_charging_config().await;
    pm_hal::logi!(TAG, "SY6970 initialized successfully");
    Ok(())
}

pub async fn sy6970_charge_driver_init() -> EspResult {
    sy6970_charge_driver_init_with(BOARD_CONFIG).await
}
/// Public for the tests, which check the settings of all boards.
pub async fn sy6970_charge_driver_init_with(config: Sy6970Config) -> EspResult {
    pm_hal::logi!(TAG, "Initializing SY6970 charge driver");
    sy6970_init(config).await?;
    pm_hal::logi!(TAG, "SY6970 charge driver initialized successfully");
    Ok(())
}

pub async fn sy6970_get_power_state() -> RemotePowerState {
    REGISTERS.set_bit(REG_CONTROL, 6).await; // Feed the watchdog.
    let mut state = RemotePowerState::EMPTY;
    // A failed read gives 4844 mV: XPowersLib masks the -1.
    let battery = REGISTERS.read(REG_BATTERY_VOLTAGE).await & 0x7F;
    state.voltage = if battery == 0 { 0 } else { (battery * 20 + 2304) as u16 };

    const NO_CHARGE: i32 = 0;
    let status = match REGISTERS.read(REG_STATUS).await {
        -1 => -1,
        value => value >> 3 & 0x03,
    };
    // The register keeps its last value when charging stops.
    let charge_current = if status == NO_CHARGE { 0 } else { REGISTERS.read(REG_ADC_CURRENT).await };
    state.current = if charge_current > 0 { ((charge_current & 0x7F) * 50) as u16 } else { 0 };
    state.charge_state = match status {
        NO_CHARGE => RemoteChargeState::NotCharging,
        1 | 2 => RemoteChargeState::Charging, // Pre-charge, fast charge
        3 => RemoteChargeState::Done,
        _ => RemoteChargeState::Unknown,
    };

    // PG_STAT is the live input-power status, independent of ADC conversions
    // and DPDM source classification. An OTG output is not a charger input.
    let power_status = REGISTERS.read(REG_STATUS).await;
    state.is_powered = power_status >= 0 && power_status & POWER_GOOD != 0;
    let previous = PREVIOUS.get();
    // Record entry into powered-but-not-charging without requiring a console
    // request or reboot. Do not restart charging or bypass a protection fault.
    if power_status != previous.power_status
        && state.is_powered
        && !matches!(state.charge_state, RemoteChargeState::Charging | RemoteChargeState::Done)
    {
        let reg00 = REGISTERS.read_within(REG_INPUT_LIMIT, 100).await;
        let reg03 = REGISTERS.read_within(REG_CONTROL, 100).await;
        let reg13 = REGISTERS.read_within(REG_LIMITS, 100).await;
        pm_hal::logw!(
            TAG,
            "USB powered but not charging: REG00={reg00} REG03={reg03} REG0B={power_status} REG13={reg13} (-1=read failed)"
        );
    }
    // The first read reports latched faults; the second reports current faults.
    // Preserve both: a transient fault may have cleared by the second read.
    let latched = REGISTERS.read(REG_FAULT).await;
    let current = REGISTERS.read(REG_FAULT).await;
    let sampled_at = now_ms();
    FAULTS.with(|f| {
        f.latched = latched as i16;
        f.current = current as i16;
        f.sample_ms = sampled_at;
        if latched > 0 || current > 0 {
            f.last = if latched > 0 { latched } else { current } as i16;
            f.last_ms = sampled_at;
        }
    });
    state.is_fault = latched > 0 || current > 0;
    if latched != previous.latched || current != previous.current {
        pm_hal::logw!(
            TAG,
            "Charger fault registers: latched={latched} current={current} (-1=read failed), charge={}",
            state.charge_state as i32
        );
    }
    PREVIOUS.set(Previous { power_status, latched, current });
    // C has a debug log line here with six more register reads. It is not in the
    // firmware: the highest compiled log level is "info".

    if DIAGNOSTICS_REQUESTED.swap(false, SeqCst) {
        refresh_diagnostics().await;
    }
    state
}

async fn refresh_diagnostics() {
    let sample_ms = now_ms();
    let faults = FAULTS.get();
    let mut sample = ChargeDiagnostics {
        chip: "SY6970",
        registers: [0; 0x15],
        fault_latched: faults.latched,
        fault_current: faults.current,
        fault_sample_ms: faults.sample_ms,
        sample_ms,
        last_fault: faults.last,
        last_fault_ms: faults.last_ms,
    };
    // Read configuration/status without writes or consuming fault latches.
    // This runs on the power task. Bound diagnostic timeouts so a missing
    // device cannot add seconds of delay to routine power management.
    for (register, value) in sample.registers.iter_mut().enumerate() {
        *value = if register == REG_FAULT as usize {
            faults.current
        } else {
            REGISTERS.read_within(register as u8, 20).await as i16
        };
    }
    *DIAGNOSTICS.lock() = sample;
}

pub fn sy6970_get_diagnostics() -> ChargeDiagnostics {
    // Until the first sample this is `NO_DIAGNOSTICS`: everything -1, sample_ms 0.
    let diagnostics = *DIAGNOSTICS.lock();
    DIAGNOSTICS_REQUESTED.store(true, SeqCst);
    diagnostics
}

pub async fn sy6970_disable_watchdog() {
    set_watchdog(0).await;
    pm_hal::logi!(TAG, "SY6970 watchdog disabled");
}
pub async fn sy6970_enable_watchdog() {
    set_watchdog(1).await;
    pm_hal::logi!(TAG, "SY6970 watchdog enabled");
}
pub async fn sy6970_charge_driver_deinit() {
    // Continuous ADC conversion (enabled in init) keeps converting off the
    // battery through deep sleep, costing tens to hundreds of uA. It gets
    // re-enabled by charge_driver_init on the next boot.
    REGISTERS.update(REG_ADC, |v| v & !(1 << 7) & !(1 << 6)).await;
    set_watchdog(0).await;
    pm_hal::logi!(TAG, "SY6970 deinitialized (ADC + watchdog disabled)");
}

/// Forgets everything, as after a reboot.
#[cfg(not(target_os = "none"))]
pub fn fake_reboot() {
    FAULTS.set(NO_FAULTS);
    PREVIOUS.set(NO_PREVIOUS);
    *DIAGNOSTICS.lock() = NO_DIAGNOSTICS;
    DIAGNOSTICS_REQUESTED.store(false, SeqCst);
}
