c_enum! {
    pub enum BoardState {
        Boot = 0, Running = 1, RunningTiltback = 2, RunningWheelslip = 3, RunningUpsidedown = 4, RunningFlywheel = 5,
        StopAnglePitch = 6, StopAngleRoll = 7, StopSwitchHalf = 8, StopSwitchFull = 9, Startup = 11, StopReverse = 12,
        StopQuickstop = 13, Charging = 14, Disabled = 15,
    }
}
c_enum! {
    pub enum RemoteChargeState {
        NotCharging = 0, Charging = 1, Done = 2, Unknown = 3, SlowWarm = 4, PausedWarm = 5, PausedCold = 6,
        NoBattery = 7,
    }
}
c_enum! { pub enum SwitchState { Off = 0, Left = 1, Right = 2, Both = 3, } }

/// `state` and `switch_state` keep the raw wire value, also one that this firmware does not know.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct BoardTelemetry {
    /// Always km/h.
    pub speed: f32,
    pub duty_cycle: u8,
    /// Motor current as % of the ESC limit; negative is braking.
    pub phase_utilization: i8,
    /// Battery current as % of the ESC limit; negative is regen.
    pub battery_utilization: i8,
    pub battery_voltage: f32,
    pub battery_percentage: u8,
    pub trip_distance: f32,
    pub motor_temp: f32,
    pub controller_temp: f32,
    pub state: i32,
    pub switch_state: i32,
}
