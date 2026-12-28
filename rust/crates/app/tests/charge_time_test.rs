//! Port of tests/test_charge_estimator.py (the estimator itself is tested in pm-core), with
//! the real radio session queue, console and NVS.
use pm_app::{
    charge::{
        adc::adc_get_power_state,
        charge_driver::RemotePowerState,
        charge_time::{fake as model, *},
    },
    modules::{
        settings_store::{nvs_read_blob, nvs_write_blob, reset_all_settings},
        telemetry_types::RemoteChargeState,
    },
    remote::{
        connection::connection_task,
        console::{ConsoleHooks, console_task},
        radio_session::{radio_session_run, radio_session_task},
        receiver::receiver_task,
        transmitter::transmitter_task,
    },
};
use pm_core::charge_estimator::ChargeEstimateModel;
use pm_hal::{EspErr, exec, fake};

const KEY: &str = "charge_profile";

/// The generation of the stored model. Each successful save has another one.
fn stored() -> Option<u32> {
    let blob = nvs_read_blob(KEY, ChargeEstimateModel::BYTES).ok()?;
    let mut saved = Box::new(ChargeEstimateModel::zeroed());
    assert!(saved.load_bytes(&blob));
    Some(saved.generation)
}
fn at(seconds: u32) {
    fake::time::set_us(seconds as u64 * 1_000_000);
}
/// Lets the radio session and `Worker` run. Until then a save only waits in the queue.
fn drain() {
    fake::exec::run_until_idle();
}
fn missing_current(start: u32) {
    for t in 0..=90 {
        at(start + t);
        let mut power = exec::block_on(adc_get_power_state());
        assert_eq!((power.current, power.charge_state), (0, RemoteChargeState::Unknown));
        charge_time_sample(&power);
        assert_eq!(charge_time_remaining_seconds(), 0);
        // A PMU with charging flags but no current measurement is also unsupported.
        power.voltage = 4200;
        power.is_powered = true;
        power.charge_state = RemoteChargeState::Charging;
        charge_time_sample(&power);
        assert_eq!(charge_time_remaining_seconds(), 0);
    }
    let charge_state = RemoteChargeState::Done;
    charge_time_sample(&RemotePowerState {
        voltage: 4200,
        current: 0,
        charge_state,
        is_powered: true,
        is_fault: false,
    });
}
fn sample(seconds: u32, done: bool) {
    at(seconds);
    charge_time_sample(&RemotePowerState {
        voltage: 4200,
        current: if done { 0 } else { 100 },
        charge_state: if done { RemoteChargeState::Done } else { RemoteChargeState::Charging },
        is_powered: true,
        is_fault: false,
    });
}
fn cycle(start: u32) {
    for t in 0..=90 {
        sample(start + t, false);
    }
    sample(start + 91, true);
    assert_eq!(charge_time_remaining_seconds(), 0);
}

/// Requests that keep the queue full until the radio session runs.
fn fill_queue() {
    while radio_session_run(Box::pin(async { Ok(()) }), Box::new(|_| ())).is_ok() {}
}

#[test]
fn persistence_and_factory_reset() {
    let _g = fake::start();
    pm_hal::nvs::init().unwrap();
    charge_time_init();
    missing_current(0);
    fake::exec::spawn(radio_session_task());
    drain();
    assert_eq!((model::generation(), stored()), (0, None));
    for t in 0..=90 {
        sample(t, false);
        drain();
        assert_eq!((stored(), charge_time_remaining_seconds()), (None, 0));
    }
    sample(91, true);
    sample(92, true);
    assert_eq!(stored(), None); // Completion queues one stable copy; repeated Done does not write.
    charge_time_init(); // Change live model before the queued copy is saved.
    assert_eq!(model::generation(), 0);
    drain();
    assert_eq!(stored(), Some(1));
    charge_time_init(); // A restart reloads history.
    assert_eq!(model::generation(), 1);

    let before = fake::nvs::image();
    missing_current(100);
    drain();
    assert_eq!(model::generation(), 1); // Even loaded history must stay hidden.
    for t in 0..=20 {
        sample(200 + t, false);
    }
    assert!(charge_time_remaining_seconds() > 0);
    drain();
    assert!(fake::nvs::image() == before); // No write at all.

    model::reset_session();
    cycle(300);
    assert_eq!(stored(), Some(1));
    charge_time_set_persistence_enabled(false); // Factory reset precedes a pending save.
    reset_all_settings().unwrap();
    pm_hal::nvs::init().unwrap();
    drain();
    assert_eq!(stored(), None);
    charge_time_init();
    assert_eq!((model::generation(), charge_time_remaining_seconds()), (0, 0));

    charge_time_set_persistence_enabled(true); // A failed factory reset allows later saves.
    cycle(500);
    drain();
    assert_eq!(stored(), Some(1));

    // Queue failure frees the copy and preserves the in-memory update.
    fill_queue();
    cycle(700);
    drain();
    assert_eq!((stored(), model::generation()), (Some(1), 2));
    assert!(fake::log::lines().iter().any(|l| l.contains("Could not save charging profile")));
    cycle(900);
    drain();
    assert_eq!(stored(), Some(3));

    // Incompatible stored version is ignored.
    nvs_write_blob(KEY, &[0; ChargeEstimateModel::BYTES]).unwrap();
    charge_time_init();
    assert_eq!((model::generation(), charge_time_remaining_seconds()), (0, 0));
}

#[test]
fn console_reset_uses_the_guarded_worker() {
    let _g = fake::start();
    pm_hal::nvs::init().unwrap();
    nvs_write_blob(KEY, &[1]).unwrap();
    let kept = || nvs_read_blob(KEY, 1).is_ok();
    let erase = || {
        fake::log::reset();
        fake::console::send("erase\n");
        fake::exec::run_for_ms(100); // The recovery waits 20 ms.
        fake::log::lines().concat()
    };
    fake::console::set_connected(true);
    fake::exec::spawn(console_task(ConsoleHooks { splash_visible: || false, frame_count: || 0, commands: vec![] }));
    // A failed reset starts them again.
    fake::exec::spawn(connection_task());
    fake::exec::spawn(receiver_task());
    fake::exec::spawn(transmitter_task());
    fake::exec::run_for_ms(1000);

    fill_queue();
    assert!(erase().contains("Failed to queue flash erase"));
    assert!(kept() && fake::system::restarts() == 0);
    fake::exec::spawn(radio_session_task());
    drain();
    assert!(kept() && fake::system::restarts() == 0); // The rejected request does not run later.

    fake::nvs::fail_writes(Some(EspErr::FAIL));
    assert!(erase().contains("Failed to erase flash"));
    assert!(kept() && fake::system::restarts() == 0); // Failed erase never reboots.
    fake::nvs::fail_writes(None);

    fake::console::send("erase\n");
    let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake::exec::run_for_ms(100)));
    assert!(end.unwrap_err().is::<pm_hal::system::Restarted>());
    pm_hal::nvs::init().unwrap();
    assert!(!kept() && fake::system::restarts() == 1);
    charge_time_set_persistence_enabled(true); // As after a real restart, for the other test.
}
