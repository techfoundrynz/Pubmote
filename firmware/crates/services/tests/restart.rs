//! No restart may lose a pairing that was just saved: `save_pairing_data` only queues the write.
use pm_control::boards::save_pairing_data;
use pm_hal::{EspErr, exec::block_on, fake, time::now_ms};
use pm_services::{restart::restart_remote, settings_console::CHECKS};
use pm_settings::{records::settings_init, store::nvs_read_int};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Returns when the remote restarted.
fn restart() {
    assert!(catch_unwind(AssertUnwindSafe(|| block_on(restart_remote()))).is_err());
    assert_eq!(fake::system::restarts(), 1);
}

#[test]
fn saves_the_pairing_first() {
    let _g = fake::start();
    settings_init(&CHECKS);
    save_pairing_data();
    assert_eq!(nvs_read_int("paired_count"), Err(EspErr::NVS_NOT_FOUND));
    restart();
    assert_eq!(nvs_read_int("paired_count"), Ok(0));
    assert!(!fake::log::lines().iter().any(|line| line.contains("PUBREMOTE-RESTART")));
}

/// With the real clock and no `Worker`, the write never starts.
#[test]
fn restarts_when_the_save_hangs() {
    let _g = fake::start();
    settings_init(&CHECKS);
    save_pairing_data();
    fake::time::use_real_clock();
    restart();
    assert!((2000..10_000).contains(&now_ms()), "{} ms", now_ms());
    assert_eq!(nvs_read_int("paired_count"), Err(EspErr::NVS_NOT_FOUND));
    assert!(fake::log::lines().iter().any(|line| line.contains("not saved after 2 s")));
}
