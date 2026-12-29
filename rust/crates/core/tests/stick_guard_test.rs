//! Ports `tests/stick_guard_test.c`.
use pm_core::stick_guard::StickGuard;

#[test]
fn a_short_failure_holds_the_value_and_a_longer_one_goes_neutral() {
    let mut guard = StickGuard::default();
    assert!(guard.read_failed(1000));
    assert!(guard.read_failed(1199));
    assert!(!guard.read_failed(1200));
    assert!(!guard.read_failed(60_000));

    // Any good read starts the time again
    guard.read_ok();
    assert!(guard.read_failed(60_010));
    guard.read_ok();
    assert!(guard.read_failed(60_300));
    assert!(!guard.read_failed(60_500));

    // Each axis has its own time
    let mut other = StickGuard::default();
    assert!(other.read_failed(60_500));
}
