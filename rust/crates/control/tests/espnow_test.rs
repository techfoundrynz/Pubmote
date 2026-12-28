//! Start, stop and hand-over of ESP-NOW with failing steps. Ports `tests/radio/espnow_test.c`.
use pm_control::comms::{self, *};
use pm_hal::{
    EspErr, EspResult,
    fake::{self, espnow, exec::block_on, wifi_core},
};
use std::sync::{
    MutexGuard,
    atomic::{AtomicU8, Ordering::SeqCst},
};
use wifi_core::Call;

static SAVED: AtomicU8 = AtomicU8::new(0);

/// ESP-NOW is stopped, with a saved channel.
fn stopped(channel: u8) -> MutexGuard<'static, ()> {
    let guard = fake::start();
    comms::fake::reset();
    SAVED.store(channel, SeqCst);
    comms_bind_channel_config(Some(|| SAVED.load(SeqCst)), Some(|channel| SAVED.store(channel, SeqCst)));
    guard
}
fn running() -> MutexGuard<'static, ()> {
    let guard = stopped(6);
    init().unwrap();
    wifi_core::with(|s| s.calls.clear());
    guard
}
fn init() -> EspResult {
    block_on(comms_init())
}
fn deinit() -> EspResult {
    block_on(comms_deinit())
}
fn starts() -> usize {
    wifi_core::with(|s| s.calls.iter().filter(|c| **c == Call::Start).count())
}
fn now_ready() -> bool {
    espnow::with(|s| s.ready)
}
fn wifi_ready() -> bool {
    wifi_core::with(|s| s.init)
}
/// The selected and the saved channel.
fn channels() -> (u8, u8) {
    (wifi_core::with(|s| s.channel), SAVED.load(SeqCst))
}

#[test]
fn a_failed_stop_refuses_a_start_until_a_retry_works() {
    for step in 0..3 {
        let _g = running();
        match step {
            0 => espnow::with(|s| s.fail.push(("deinit", EspErr::FAIL))),
            1 => wifi_core::with(|s| s.fail.push((Call::Stop, EspErr::FAIL))),
            _ => wifi_core::with(|s| s.fail.push((Call::Deinit, EspErr::FAIL))),
        }
        assert_eq!(deinit(), Err(EspErr::FAIL));
        assert!(comms_is_initialized());
        assert_eq!((init(), starts()), (Err(EspErr::INVALID_STATE), 0));
        assert_eq!(now_ready(), step == 0);
        espnow::with(|s| s.fail.clear());
        wifi_core::with(|s| s.fail.clear());
        assert_eq!(deinit(), Ok(()));
        assert!(!comms_is_initialized());
        assert_eq!((init(), starts()), (Ok(()), 1));
        assert!(now_ready());
    }
}
#[test]
fn hands_the_wifi_driver_over() {
    let _g = running();
    // After a failed stop, everything goes.
    wifi_core::with(|s| s.fail.push((Call::Stop, EspErr::FAIL)));
    assert_eq!(deinit(), Err(EspErr::FAIL));
    wifi_core::with(|s| s.fail.clear());
    assert_eq!(block_on(comms_prepare_wifi()), Ok(()));
    assert!(!comms_is_initialized() && !wifi_ready());
    assert_eq!(init(), Ok(()));
    // Otherwise the driver and its buffers stay.
    assert_eq!(block_on(comms_prepare_wifi()), Ok(()));
    assert!(!comms_is_initialized() && !now_ready() && wifi_ready());
    assert_eq!(init(), Ok(()));
}
#[test]
fn starts_on_the_saved_channel_or_1() {
    for channel in 0..=15 {
        let _g = stopped(channel);
        assert_eq!(init(), Ok(()));
        let expected = if (1..=14).contains(&channel) { channel } else { 1 };
        assert_eq!(channels(), (expected, expected));
    }
    let _g = stopped(6);
    wifi_core::with(|s| s.fail.push((Call::SetChannel(6), EspErr::FAIL)));
    assert_eq!(init(), Ok(()));
    assert_eq!(channels(), (1, 1));
}
#[test]
fn starts_on_channel_1_without_a_saved_one() {
    let _g = stopped(6);
    comms_bind_channel_config(None, None);
    assert_eq!(init(), Ok(()));
    assert_eq!(channels(), (1, 6));
}
/// The settings that the C code makes, in its order.
#[test]
fn configures_the_radio_as_before() {
    let _g = stopped(6);
    assert_eq!(init(), Ok(()));
    let country = pm_hal::WifiCountry { code: *b"JP", first_channel: 1, channels: 14, manual: true };
    assert_eq!(
        wifi_core::with(|s| s.calls.clone()),
        [
            Call::Init,
            Call::SetModeSta,
            Call::Start,
            Call::SetPsNone,
            Call::SetMaxTxPower(52),
            Call::SetCountry(country),
            Call::SetChannel(6)
        ]
    );
    assert_eq!(espnow::with(|s| s.calls.clone()), ["init", "register_recv_cb", "register_send_cb"]);
}
