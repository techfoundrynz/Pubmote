//! Battery and charger readings, and the charge in percent.
use crate::telemetry_types::RemoteChargeState;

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
    pub const EMPTY: Self = RemotePowerState {
        voltage: 0,
        charge_state: RemoteChargeState::Unknown,
        current: 0,
        is_powered: false,
        is_fault: false,
    };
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
