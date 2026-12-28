//! Port of `tests/sleep_timer_test.c`.
use pm_app::remote::sleep_timer::{fake as timer, reset_sleep_timer, sleep_timer_init};
use pm_hal::fake;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

static SHUTDOWNS: AtomicU32 = AtomicU32::new(0);
fn shutdown() {
    SHUTDOWNS.fetch_add(1, SeqCst);
}
fn set_minutes(minutes: u64) {
    timer::AUTO_OFF_MS.set(Some(minutes * 60_000));
    reset_sleep_timer();
}

#[test]
fn a_cancelled_or_rearmed_timer_never_shuts_down() {
    let _g = fake::start();
    sleep_timer_init(shutdown);
    set_minutes(5);
    assert!(timer::is_active());
    assert_eq!(timer::deadline_us(), 300_000_000);
    set_minutes(0);
    assert!(!timer::is_active());
    fake::time::set_us(300_000_000);
    timer::queued_callback();
    assert_eq!(SHUTDOWNS.load(SeqCst), 0); // Already queued expiry cannot shut down a disabled timer.
    set_minutes(2);
    assert!(timer::is_active());
    assert_eq!(timer::deadline_us(), 300_000_000 + 120_000_000);
    fake::time::set_us(360_000_000);
    set_minutes(10);
    fake::time::set_us(420_000_000);
    timer::queued_callback(); // Old two-minute deadline.
    assert_eq!(SHUTDOWNS.load(SeqCst), 0);
    fake::time::set_us(960_000_000);
    timer::queued_callback();
    assert_eq!(SHUTDOWNS.load(SeqCst), 1);
    timer::queued_callback();
    assert_eq!(SHUTDOWNS.load(SeqCst), 1);

    // Not in the C test: the armed timer itself fires at the deadline, once.
    set_minutes(2);
    fake::time::advance_ms(119_999);
    assert_eq!(SHUTDOWNS.load(SeqCst), 1);
    fake::time::advance_ms(600_000);
    assert_eq!(SHUTDOWNS.load(SeqCst), 2);
}
