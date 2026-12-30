use core::ptr::fn_addr_eq;
use pm_core::telemetry_types::*;
use pm_hal::sync::Critical;
pm_core::c_enum! { pub enum VehicleType { Unspecified = 0, Onewheel = 1, Eskate = 2, Scooter = 3, Euc = 4, } }
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RemoteStats {
    pub last_updated: i64,
    /// Board readings. Speed is km/h, and never negative.
    pub speed: f32,
    pub backwards: bool,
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

const INITIAL: RemoteStats = RemoteStats {
    last_updated: 0,
    speed: 0.0,
    backwards: false,
    max_speed: 0.0,
    duty_cycle: 0,
    phase_utilization: 0,
    battery_utilization: 0,
    battery_voltage: 0.0,
    battery_percentage: 0,
    remote_battery_voltage: 0,
    remote_battery_percentage: 0,
    charge_state: RemoteChargeState::NotCharging,
    charge_current: 0,
    trip_distance: 0.0,
    motor_temp: 0.0,
    controller_temp: 0.0,
    signal_strength: -255,
    state: BoardState::Boot as i32,
    switch_state: 0,
    vehicle_type: 0,
};
/// Called after every change, on the task that changed something.
pub type Callback = fn();
const MAX_STATS_CALLBACKS: usize = 16;

static STATE: Critical<RemoteStats> = Critical::new(INITIAL);
static CALLBACKS: Critical<[Option<Callback>; MAX_STATS_CALLBACKS]> = Critical::new([None; MAX_STATS_CALLBACKS]);

/// Each read is a coherent copy. Publishers change only their own fields.
pub fn stats_snapshot() -> RemoteStats {
    STATE.get()
}
pub fn stats_publish_board(reading: &BoardTelemetry, timestamp: i64) {
    STATE.with(|state| {
        state.last_updated = timestamp;
        state.speed = reading.speed;
        state.backwards = reading.backwards;
        state.duty_cycle = reading.duty_cycle;
        state.phase_utilization = reading.phase_utilization;
        state.battery_utilization = reading.battery_utilization;
        state.battery_voltage = reading.battery_voltage;
        state.battery_percentage = reading.battery_percentage;
        state.trip_distance = reading.trip_distance;
        state.motor_temp = reading.motor_temp;
        state.controller_temp = reading.controller_temp;
        state.state = reading.state;
        state.switch_state = reading.switch_state;
    });
}
pub fn stats_publish_power(voltage: u16, percentage: u8, charge_state: RemoteChargeState, current: u16) {
    STATE.with(|state| {
        state.remote_battery_voltage = voltage;
        state.remote_battery_percentage = percentage;
        state.charge_state = charge_state;
        state.charge_current = current;
    });
}
pub fn stats_set_signal_strength(rssi: i32) {
    STATE.with(|state| state.signal_strength = rssi);
}
pub fn stats_set_vehicle_type(vehicle_type: u8) {
    STATE.with(|state| state.vehicle_type = vehicle_type);
}
pub fn stats_set_duty_cycle(duty_cycle: u8) {
    STATE.with(|state| state.duty_cycle = duty_cycle);
}
/// Highest of duty, |phase| and |battery| utilization, 0 to 100.
pub fn stats_utilization(stats: &RemoteStats) -> u8 {
    let phase = stats.phase_utilization.unsigned_abs();
    let battery = stats.battery_utilization.unsigned_abs();
    stats.duty_cycle.max(phase).max(battery).min(100)
}
/// Keeps the maximum speed and the battery of the remote.
pub fn stats_reset(vehicle_type: u8) {
    STATE.with(|state| {
        *state = RemoteStats {
            max_speed: state.max_speed,
            remote_battery_voltage: state.remote_battery_voltage,
            remote_battery_percentage: state.remote_battery_percentage,
            state: BoardState::Startup as i32,
            charge_state: RemoteChargeState::Unknown,
            vehicle_type,
            ..INITIAL
        };
    });
}
pub fn stats_update() {
    // Callbacks can read, publish and register again, so never call them under
    // the lock.
    for callback in CALLBACKS.get().into_iter().flatten() {
        callback();
    }
}
fn is(slot: &Option<Callback>, callback: Callback) -> bool {
    slot.is_some_and(|c| fn_addr_eq(c, callback))
}
/// Unique registrations; false when the 16 slots are full.
pub fn stats_register_update_cb(callback: Callback) -> bool {
    CALLBACKS.with(|slots| {
        if slots.iter().any(|slot| is(slot, callback)) {
            return true;
        }
        let free = slots.iter_mut().find(|slot| slot.is_none());
        free.map(|slot| *slot = Some(callback)).is_some()
    })
}
pub fn stats_unregister_update_cb(callback: Callback) {
    CALLBACKS.with(|slots| {
        for slot in slots.iter_mut().filter(|slot| is(slot, callback)) {
            *slot = None;
        }
    });
}
/// For tests: the state after a restart, without callbacks.
#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub fn reset() {
    STATE.set(INITIAL);
    CALLBACKS.set([None; MAX_STATS_CALLBACKS]);
}
