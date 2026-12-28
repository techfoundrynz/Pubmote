//! New: the C++ firmware has these decisions inside its power task code.
use pm_core::wake::*;

const BUTTON: i32 = 2;
const PMU: i32 = 14;

fn cause(ext0: bool, ext1_pins: Option<u64>, button: Option<i32>, pmu_int: Option<i32>) -> WakeCause {
    let sources = WakeSources { ext0, ext1: ext1_pins.is_some(), ext1_pins: ext1_pins.unwrap_or(0) };
    wake_cause(sources, button, pmu_int)
}

#[test]
fn the_button_comes_before_the_charger() {
    let (button, pmu) = (Some(BUTTON), Some(PMU));
    let both = 1 << BUTTON | 1 << PMU;
    assert_eq!(cause(false, None, button, pmu), WakeCause::None);
    assert_eq!(cause(false, Some(1 << BUTTON), button, pmu), WakeCause::Button);
    assert_eq!(cause(false, Some(1 << PMU), button, pmu), WakeCause::Charger);
    assert_eq!(cause(false, Some(both), button, pmu), WakeCause::Button);
    // Active-high buttons: the charger uses EXT0.
    assert_eq!(cause(true, None, button, pmu), WakeCause::Charger);
    assert_eq!(cause(true, Some(1 << BUTTON), button, pmu), WakeCause::Button);
}
#[test]
fn unused_pins_do_not_count() {
    let both = Some(1 << BUTTON | 1 << PMU);
    assert_eq!(cause(false, both, None, Some(PMU)), WakeCause::Charger);
    assert_eq!(cause(false, both, None, None), WakeCause::OtherPad);
    assert_eq!(cause(false, both, Some(-1), None), WakeCause::OtherPad);
    assert_eq!(cause(true, None, Some(BUTTON), None), WakeCause::None);
    assert_eq!(cause(false, Some(0), Some(BUTTON), Some(PMU)), WakeCause::OtherPad);
}
#[test]
fn power_changes() {
    assert_eq!(power_change(false, true), PowerChange::Connected);
    assert_eq!(power_change(true, true), PowerChange::StillConnected);
    assert_eq!(power_change(true, false), PowerChange::Disconnected);
    assert_eq!(power_change(false, false), PowerChange::StillDisconnected);
}
