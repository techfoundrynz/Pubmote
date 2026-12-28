//! Port of `tests/charge_screen_state_test.cpp`.
use pm_app::screens::charge_screen_state::*;

#[test]
fn charge_screen_state() {
    let _g = pm_hal::fake::start();

    let mut idle = ChargeScreenIdleState::new();
    assert!(!idle.update(30000)); // No timeout off the charge page.
    idle.enter(1000);
    assert!(!idle.is_blanked());
    assert!(!idle.wake(2000)); // A visible tap can still dismiss the page.
    assert!(!idle.update(30999));
    assert!(idle.update(31000));
    assert!(idle.is_blanked());
    assert!(!idle.wake_for_event(31050, 30999)); // Movement queued before blanking is stale.
    assert!(!idle.update(32000)); // Blank once, not on every poll.
    assert!(idle.wake_for_event(40000, 39950)); // Fresh movement wakes without dismissing.
    assert!(!idle.is_blanked());
    assert!(!idle.update(69999));
    assert!(idle.update(70000)); // Waking starts a fresh 30-second window.
    assert!(!idle.wake_for_event(70050, 39950)); // An old queued movement cannot wake again.
    idle.exit();
    assert!(!idle.is_blanked() && !idle.wake(71000));
    assert!(!idle.update(100000));
    idle.enter(110000);
    assert!(!idle.update(139999)); // Re-entry has a fresh timeout.
    assert!(idle.update(140000));
    let mut screen = ChargeScreenState::new(false);
    screen.update(false);
    assert!(!screen.should_show(false, true));
    screen.update(true); // Plug in after boot.
    assert!(screen.should_show(false, true));
    screen.update(true); // Busy UI can defer presentation without losing the edge.
    assert!(screen.should_show(false, true));
    screen.dismiss();
    for _ in 0..100 {
        screen.update(true);
        assert!(!screen.should_show(false, true));
    }
    screen.update(false);
    assert!(!screen.should_show(false, true));
    screen.update(true);
    assert!(screen.should_show(false, true));
    screen.update(false); // An unplug cancels a deferred presentation.
    assert!(!screen.should_show(false, true));
    screen.update(true);
    assert!(screen.should_show(false, true));
    let mut boot = ChargeScreenState::new(false);
    boot.update(true);
    assert!(!boot.should_show(false, true)); // USB used for flashing is already connected.
    for _ in 0..100 {
        boot.update(true);
        assert!(!boot.should_show(false, true));
    }
    boot.update(false);
    assert!(!boot.should_power_off());
    boot.update(true);
    assert!(boot.should_show(false, true)); // A later plug-in still opens the screen.

    let mut controlling = ChargeScreenState::new(false);
    controlling.update(false);
    controlling.update(true);
    for _ in 0..100 {
        controlling.update(true);
        assert!(!controlling.should_show(true, true)); // Never interrupt active board control.
    }
    assert!(controlling.should_show(false, true)); // Presentation stays pending until control ends.
    controlling.dismiss();
    assert!(!controlling.should_show(false, true));
    assert!(!controlling.should_show(true, true));
    controlling.update(false);
    controlling.update(true);
    assert!(!controlling.should_show(true, true));
    controlling.update(false); // Unplug cancels a request deferred during riding.
    assert!(!controlling.should_show(false, true));

    let mut charger_wake = ChargeScreenState::new(true);
    charger_wake.update(true);
    for _ in 0..10 {
        charger_wake.update(true);
        assert!(!charger_wake.should_show(false, false)); // Keep the boot splash visible.
    }
    assert!(charger_wake.should_show(false, true));
    assert!(!charger_wake.should_power_off());
    charger_wake.presented(); // Showing the screen is not a user dismissal.
    assert!(!charger_wake.should_show(false, true));
    charger_wake.update(false);
    assert!(charger_wake.should_power_off());

    let mut taken_over = ChargeScreenState::new(true);
    taken_over.update(true);
    taken_over.presented();
    taken_over.dismiss(); // A tap converts a charger wake into normal operation.
    taken_over.update(false);
    assert!(!taken_over.should_power_off());
    taken_over.update(true);
    taken_over.presented();
    taken_over.update(false); // Later charging sessions must not restore auto-off.
    assert!(!taken_over.should_power_off());

    let mut button_wake = ChargeScreenState::new(false);
    button_wake.update(true);
    assert!(!button_wake.should_show(false, true));
    button_wake.update(false);
    assert!(!button_wake.should_power_off());
    button_wake.update(true);
    assert!(button_wake.should_show(false, true));

    let mut charger_removed_before_poll = ChargeScreenState::new(true);
    charger_removed_before_poll.update(false);
    assert!(!charger_removed_before_poll.should_show(false, true));
    assert!(charger_removed_before_poll.should_power_off());
}
