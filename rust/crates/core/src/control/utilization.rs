//! Alerts when duty cycle or current get close to their limits (vehicle_state.c).
c_enum! { pub enum UtilizationStatus { None = 0, Caution = 1, Warning = 2, Critical = 3, } }

pub fn get_utilization_status(utilization: u8) -> UtilizationStatus {
    match utilization {
        90.. => UtilizationStatus::Critical,
        80.. => UtilizationStatus::Warning,
        70.. => UtilizationStatus::Caution,
        _ => UtilizationStatus::None,
    }
}
/// `0xRRGGBB`.
pub fn get_utilization_color(status: UtilizationStatus) -> u32 {
    match status {
        UtilizationStatus::Caution => 0xFFD000,
        UtilizationStatus::Warning => 0xFF5000,
        UtilizationStatus::Critical => 0xFF0000,
        UtilizationStatus::None => 0,
    }
}

/// What a change of the status causes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reaction {
    /// The colour of `now`. Haptic and sound only if the status got worse.
    Alert {
        now: UtilizationStatus,
        worse: bool,
    },
    Clear,
}
pub fn react(last: UtilizationStatus, now: UtilizationStatus) -> Option<Reaction> {
    match now {
        _ if now == last => None,
        UtilizationStatus::None => Some(Reaction::Clear),
        _ => Some(Reaction::Alert { now, worse: now > last }),
    }
}
