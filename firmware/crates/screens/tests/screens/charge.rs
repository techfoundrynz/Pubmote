//! The Charge screen: what it shows of the charger, and the way out. When it opens and goes dark is in
//! `crates/core/tests/charge_screen_state_test.rs`.
use super::support::*;
use pm_control::stats::stats_publish_power;
use pm_core::telemetry_types::RemoteChargeState;
use pm_hal::{exec::block_on, fake, task::Wdt};
use pm_services::{charge::charge_driver::RemotePowerState, powermanagement};
use pm_ui::Screen;

/// Tells the power functions that a cable is there.
pub fn plug_in() {
    let mut deps = powermanagement::fake::real_deps();
    deps.get_power_state = || {
        Box::pin(async {
            RemotePowerState {
                voltage: 4000,
                charge_state: RemoteChargeState::Charging,
                current: 480,
                is_powered: true,
                is_fault: false,
            }
        })
    };
    deps.buzzer_set_tone = |_, _| {};
    deps.charge_time_sample = |_| {};
    powermanagement::fake::reset(deps);
    block_on(powermanagement::fake::check_pmu_should_wake(14, false, &Wdt::new(c"test")));
}

#[test]
fn battery_label_and_current_follow_the_charger() {
    let _g = fake::start();
    let app = App::new();
    plug_in();
    app.open(Screen::Charge);
    let state = app.state();
    for (charge, current, label, text) in [
        (RemoteChargeState::Charging, 480, "Charging", "480 mA"),
        (RemoteChargeState::Charging, 0, "Charging", ""), // The charger does not say.
        (RemoteChargeState::Charging, 480, "Charging", "480 mA"),
        (RemoteChargeState::NotCharging, 480, "Power connected", ""),
        (RemoteChargeState::Done, 480, "Charged", ""),
        (RemoteChargeState::SlowWarm, 480, "Charging slowly", "480 mA"),
        (RemoteChargeState::NoBattery, 480, "Battery not detected", ""),
        (RemoteChargeState::PausedWarm, 480, "Charging paused", ""),
    ] {
        stats_publish_power(4000, 73, charge, current);
        state.invoke_charge_poll();
        let shown = (state.get_charge_percent(), state.get_charge_label(), state.get_charge_current());
        assert_eq!(shown, (73, label.into(), text.into()));
    }
    assert_eq!(state.get_charge_time_estimate(), "Remote is warm");
    // The first tap closes the page, because the display is on.
    state.invoke_charge_tapped();
    app.assert_screen(Screen::Stats);
}
