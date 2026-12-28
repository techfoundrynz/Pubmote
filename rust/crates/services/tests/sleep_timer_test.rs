//! Port of `tests/sleep_timer_test.c`.
use pm_hal::fake::{self, exec};
use pm_services::sleep_timer::{fake as timer, reset_sleep_timer, sleep_timer_init, sleep_timer_task};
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
    exec::spawn(sleep_timer_task());
    exec::run_until_idle();
    set_minutes(2);
    exec::run_for_ms(119_999);
    assert_eq!(SHUTDOWNS.load(SeqCst), 1);
    exec::run_for_ms(600_000);
    assert_eq!(SHUTDOWNS.load(SeqCst), 2);
    // Input moves the deadline back, and a shorter setting applies at once.
    set_minutes(10);
    exec::run_for_ms(300_000);
    reset_sleep_timer();
    exec::run_for_ms(599_999);
    assert_eq!(SHUTDOWNS.load(SeqCst), 2);
    set_minutes(1);
    exec::run_for_ms(59_999);
    assert_eq!(SHUTDOWNS.load(SeqCst), 2);
    exec::run_for_ms(1);
    assert_eq!(SHUTDOWNS.load(SeqCst), 3);
    // Off and on again, while the task still waits for the old deadline.
    set_minutes(2);
    exec::run_for_ms(1_000);
    set_minutes(0);
    set_minutes(1);
    exec::run_for_ms(60_000);
    assert_eq!(SHUTDOWNS.load(SeqCst), 4);
    // Off just before the deadline, before `reset_sleep_timer` runs. The task must not find the old deadline again
    // and again.
    set_minutes(1);
    timer::AUTO_OFF_MS.set(Some(0));
    exec::run_for_ms(120_000);
    assert_eq!(SHUTDOWNS.load(SeqCst), 4);
    assert!(!timer::is_active());
}
