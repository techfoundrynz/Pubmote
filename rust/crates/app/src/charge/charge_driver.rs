use crate::modules::telemetry_types::RemoteChargeState;
use pm_hal::EspResult;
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
/// -1 means a register could not be read.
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
pub fn charge_state_to_string(_state: RemoteChargeState) -> &'static str { todo!() }
pub fn charge_driver_init() -> EspResult { todo!() }
/// Wake-only status read. `None`: unsupported or failed; use normal setup then.
pub fn charge_driver_probe_wake_power() -> Option<bool> { todo!() }
pub fn get_power_state() -> RemotePowerState { todo!() }
/// The latest cached sample; also asks the power task for a new one.
/// `None` when the board does not support it.
pub fn charge_driver_get_diagnostics() -> Option<ChargeDiagnostics> { todo!() }
pub fn battery_mv_to_percent(_voltage_mv: u16) -> u8 { todo!() }
pub fn disable_watchdog() { todo!() }
pub fn enable_watchdog() { todo!() }
pub fn enter_protection_mode() { todo!() }
pub fn charge_driver_supports_shipping_mode() -> bool { todo!() }
pub fn charge_driver_enter_shipping_mode() -> EspResult { todo!() }
pub fn charge_driver_deinit() { todo!() }
