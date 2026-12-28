//! One interface for the three battery and charger variants of the boards.
use super::{adc, axp2101, sy6970};
use crate::modules::telemetry_types::RemoteChargeState;
use pm_board as board;
use pm_hal::{EspErr, EspResult};

const TAG: &core::ffi::CStr = c"PUBREMOTE-CHARGE-DRIVER";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RemotePowerState {
    /// Battery voltage in mV.
    pub voltage: u16,
    pub charge_state: RemoteChargeState,
    /// Charge current in mA.
    pub current: u16,
    /// True if powered by VBUS.
    pub is_powered: bool,
    pub is_fault: bool,
}
impl RemotePowerState {
    pub(super) const EMPTY: Self = RemotePowerState {
        voltage: 0,
        charge_state: RemoteChargeState::Unknown,
        current: 0,
        is_powered: false,
        is_fault: false,
    };
}
/// `registers`: -1 means a register could not be read. REG0C is sampled by the
/// power task only, because reading it acknowledges latched charger faults.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ChargeDiagnostics {
    pub chip: &'static str,
    pub registers: [i16; 0x15],
    pub fault_latched: i16,
    pub fault_current: i16,
    pub fault_sample_ms: u32,
    pub sample_ms: u32,
    pub last_fault: i16,
    pub last_fault_ms: u32,
}

pub fn charge_driver_init() -> EspResult {
    pm_hal::logi!(TAG, "Init charge driver");
    if board::PMU_SY6970 {
        sy6970::sy6970_charge_driver_init()
    } else if board::PMU_AXP2101 {
        axp2101::axp2101_charge_driver_init()
    } else {
        adc::adc_charge_driver_init()
    }
}
/// Wake-only status read and IRQ acknowledgement, without configuring the
/// charger. `None`: unsupported or failed; use the normal setup then.
pub fn charge_driver_probe_wake_power() -> Option<bool> {
    if board::PMU_SY6970 { sy6970::sy6970_probe_wake_power() } else { None }
}
pub fn get_power_state() -> RemotePowerState {
    if board::PMU_SY6970 {
        sy6970::sy6970_get_power_state()
    } else if board::PMU_AXP2101 {
        axp2101::axp2101_get_power_state()
    } else {
        adc::adc_get_power_state()
    }
}
/// The latest cached sample; also asks the power task for a new one.
/// `sample_ms` is 0 while the first read is pending. `None` when the board does
/// not support it.
pub fn charge_driver_get_diagnostics() -> Option<ChargeDiagnostics> {
    board::PMU_SY6970.then(sy6970::sy6970_get_diagnostics)
}
pub fn charge_state_to_string(state: RemoteChargeState) -> &'static str {
    match state {
        RemoteChargeState::NotCharging => "Discharging",
        RemoteChargeState::Charging => "Charging",
        RemoteChargeState::Done => "Complete",
        RemoteChargeState::Unknown => "Unknown",
    }
}

/// Battery voltage in mV and its charge in percent.
const DISCHARGE_CURVE: [(u16, u8); 14] = [
    (4150, 100), // Fully charged (accounting for load drop)
    (4100, 90),  // Very high
    (4000, 78),  // High
    (3900, 66),  // Good
    (3800, 55),  // Above nominal
    (3750, 48),  // Near nominal
    (3700, 42),  // Nominal voltage point
    (3650, 36),  // Below nominal
    (3600, 30),  // Getting low
    (3500, 24),  // Low - still significant capacity remaining
    (3400, 15),  // Very low
    (3300, 8),   // Critical
    (3200, 3),   // Almost empty
    (3000, 0),   // Empty/cutoff (3.0V)
];

pub fn battery_mv_to_percent(voltage_mv: u16) -> u8 {
    let (full, empty) = (DISCHARGE_CURVE[0], DISCHARGE_CURVE[DISCHARGE_CURVE.len() - 1]);
    if voltage_mv >= full.0 {
        return full.1;
    }
    if voltage_mv <= empty.0 {
        return empty.1;
    }
    for pair in DISCHARGE_CURVE.windows(2) {
        let ((v1, p1), (v2, p2)) = (pair[0], pair[1]);
        if voltage_mv <= v1 && voltage_mv >= v2 {
            // Linear interpolation between two points. Truncated, as in C.
            let position = (voltage_mv as i32 - v1 as i32) as f32 / (v2 as i32 - v1 as i32) as f32;
            return (p1 as f32 + position * (p2 as i32 - p1 as i32) as f32) as u8;
        }
    }
    0
}

pub fn disable_watchdog() {
    if board::PMU_SY6970 {
        sy6970::sy6970_disable_watchdog();
    } else if board::PMU_AXP2101 {
        axp2101::axp2101_disable_watchdog();
    } else {
        pm_hal::logw!(TAG, "Watchdog not supported by ADC driver");
    }
}
pub fn enable_watchdog() {
    if board::PMU_SY6970 {
        sy6970::sy6970_enable_watchdog();
    } else if board::PMU_AXP2101 {
        axp2101::axp2101_enable_watchdog();
    } else {
        pm_hal::logw!(TAG, "Watchdog not supported by ADC driver");
    }
}
/// Cuts the battery off when it is empty. Only the SY6970 can do that.
pub fn enter_protection_mode() {
    if board::PMU_SY6970 {
        let _ = sy6970::sy6970_enter_protection_mode();
    }
}
/// Puts the PMU into its lowest-power state ahead of deep sleep.
pub fn charge_driver_deinit() {
    if board::PMU_SY6970 {
        sy6970::sy6970_charge_driver_deinit();
    } else if board::PMU_AXP2101 {
        axp2101::axp2101_charge_driver_deinit();
    }
}
pub const fn charge_driver_supports_shipping_mode() -> bool {
    board::PMU_SY6970
}
pub fn charge_driver_enter_shipping_mode() -> EspResult {
    if board::PMU_SY6970 { sy6970::sy6970_enter_protection_mode() } else { Err(EspErr::NOT_SUPPORTED) }
}
