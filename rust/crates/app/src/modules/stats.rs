use super::{callback_registry::Callback, telemetry_types::*};
c_enum! { pub enum VehicleType { Unspecified = 0, Onewheel = 1, Eskate = 2, Scooter = 3, Euc = 4, } }
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RemoteStats {
    pub last_updated: i64,
    /// Board readings. Speed is km/h.
    pub speed: f32,
    pub max_speed: f32,
    pub duty_cycle: u8,
    pub phase_utilization: i8,
    pub battery_utilization: i8,
    pub battery_voltage: f32,
    pub battery_percentage: u8,
    pub remote_battery_voltage: u16,
    pub remote_battery_percentage: u8,
    pub charge_state: RemoteChargeState,
    /// mA.
    pub charge_current: u16,
    pub trip_distance: f32,
    pub motor_temp: f32,
    pub controller_temp: f32,
    /// RSSI.
    pub signal_strength: i32,
    /// Raw `BoardState`.
    pub state: i32,
    /// Raw `SwitchState`.
    pub switch_state: i32,
    pub vehicle_type: u8,
}
/// Each read is a coherent copy. Publishers change only their own fields.
pub fn stats_snapshot() -> RemoteStats { todo!() }
pub fn stats_publish_board(_reading: &BoardTelemetry, _timestamp: i64) { todo!() }
pub fn stats_publish_power(_voltage: u16, _percentage: u8, _state: RemoteChargeState, _current: u16) { todo!() }
pub fn stats_set_signal_strength(_rssi: i32) { todo!() }
pub fn stats_set_vehicle_type(_vehicle_type: u8) { todo!() }
pub fn stats_set_duty_cycle(_duty_cycle: u8) { todo!() }
/// Highest of duty, |phase| and |battery| utilization, 0 to 100.
pub fn stats_utilization(_stats: &RemoteStats) -> u8 { todo!() }
pub fn stats_reset(_vehicle_type: u8) { todo!() }
pub fn stats_update() { todo!() }
/// Unique registrations; false when the 16 slots are full.
pub fn stats_register_update_cb(_callback: Callback) -> bool { todo!() }
pub fn stats_unregister_update_cb(_callback: Callback) { todo!() }
