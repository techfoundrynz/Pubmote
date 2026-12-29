//! What woke the remote from deep sleep.

/// The wake sources of the chip, as they are after a wake.
#[derive(Clone, Copy, Debug, Default)]
pub struct WakeSources {
    /// The single-pad source. Only the charger interrupt uses it.
    pub ext0: bool,
    /// The source for several pads, and those that fired.
    pub ext1: bool,
    pub ext1_pins: u64,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WakeCause {
    /// Also with a charger interrupt at the same time: a deliberate press comes first.
    Button,
    /// The interrupt pin of the charger: a cable, but also a fault or the end of charging.
    Charger,
    /// A pad that is neither of them.
    OtherPad,
    /// A normal start.
    None,
}
/// `button` and `pmu_int` are `None` when they are not in use.
pub fn wake_cause(sources: WakeSources, button: Option<i32>, pmu_int: Option<i32>) -> WakeCause {
    let fired = |pin: i32| sources.ext1 && (0..64).contains(&pin) && sources.ext1_pins >> pin & 1 != 0;
    if button.is_some_and(fired) {
        WakeCause::Button
    } else if pmu_int.is_some_and(|pin| sources.ext0 || fired(pin)) {
        WakeCause::Charger
    } else if sources.ext1 {
        WakeCause::OtherPad
    } else {
        WakeCause::None
    }
}

/// USB power before the sleep and now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PowerChange {
    /// The only one that wakes the remote. Status and fault interrupts must not undo a power-off.
    Connected,
    StillConnected,
    Disconnected,
    StillDisconnected,
}
pub const fn power_change(before: bool, now: bool) -> PowerChange {
    match (before, now) {
        (false, true) => PowerChange::Connected,
        (true, true) => PowerChange::StillConnected,
        (true, false) => PowerChange::Disconnected,
        (false, false) => PowerChange::StillDisconnected,
    }
}
