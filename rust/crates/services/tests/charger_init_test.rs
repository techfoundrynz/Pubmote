//! Port of `tests/charger_init_test.cpp`: charger start-up when I2C transfers
//! fail. Dispatcher and chip drivers are the real code, only the bus is a fake.
use pm_hal::{
    EspErr, EspResult,
    fake::{self, exec},
};
use pm_services::{charge::charge_driver::*, i2c::init_i2c};
use std::sync::Mutex;

#[derive(Default)]
struct Bus {
    failures_left: u32,
    transfers: u32,
    chip_id: u8,
    /// Every register write, in order.
    setup: Vec<(u8, u8)>,
}
static BUS: Mutex<Bus> = Mutex::new(Bus { failures_left: 0, transfers: 0, chip_id: 0, setup: Vec::new() });

/// Starts the charger on a fresh bus. The result, and the time it took in ms.
fn start(charger: Charger, failures: u32, chip_id: u8) -> (EspResult, u64) {
    fake::reset();
    *BUS.lock().unwrap() = Bus { failures_left: failures, chip_id, ..Bus::default() };
    let address = if charger == Charger::Sy6970 { 0x6A } else { 0x34 };
    fake::i2c::attach(
        address,
        Box::new(|write, read| {
            let mut bus = BUS.lock().unwrap();
            if read.is_empty() {
                bus.setup.push((write[0], write[1]));
                return Ok(());
            }
            bus.transfers += 1;
            if bus.failures_left > 0 {
                bus.failures_left -= 1;
                // A failed attempt must not leave the charger half configured.
                assert!(bus.setup.is_empty());
                return Err(EspErr::INVALID_RESPONSE);
            }
            read[0] = bus.chip_id;
            Ok(())
        }),
    );
    init_i2c();
    let result = exec::block_on(charge_driver_init_for(charger));
    (result, pm_hal::time::now_ms() as u64)
}
fn transfers() -> u32 {
    BUS.lock().unwrap().transfers
}
fn setup() -> Vec<(u8, u8)> {
    BUS.lock().unwrap().setup.clone()
}
fn retries_logged() -> usize {
    fake::log::lines().iter().filter(|l| l.starts_with('W') && l.contains("of 3 failed, retrying")).count()
}

/// Call it under the lock of `fake::start`.
fn retries(charger: Charger, good_id: u8, bad_id: u8) {
    // A healthy charger starts at once, with no added delay.
    assert_eq!(start(charger, 0, good_id), (Ok(()), 0));
    let clean_setup = setup();
    let clean_transfers = transfers();
    assert!(!clean_setup.is_empty());

    // Failures followed by success configure the charger exactly once.
    for failures in 1..=2 {
        assert_eq!(start(charger, failures, good_id), (Ok(()), 10 * failures as u64));
        assert_eq!(setup(), clean_setup);
        assert_eq!(transfers(), clean_transfers + failures);
        assert_eq!(retries_logged(), failures as usize);
    }

    // A dead bus or a wrong chip ID gives up after three attempts, still
    // reporting an error so that power_management_init restarts the remote.
    assert_eq!(start(charger, 1000, good_id), (Err(EspErr::FAIL), 20));
    assert!(transfers() == 3 && setup().is_empty());
    assert_eq!(start(charger, 0, bad_id), (Err(EspErr::FAIL), 20));
    assert!(transfers() == 3 && setup().is_empty());
}
#[test]
fn sy6970() {
    let _g = fake::start();
    retries(Charger::Sy6970, 0x00, 0x03);
    // Source detection as in platformio.ini: the first write of REG02 sets bit 0.
    assert_eq!(start(Charger::Sy6970, 0, 0x00), (Ok(()), 0));
    let detection = setup().iter().find(|(register, _)| *register == 2).map_or(0, |w| w.1 & 1);
    assert_eq!(detection as i32, pm_board::SY6970_DPDM_DETECT);
}
#[test]
fn axp2101() {
    let _g = fake::start();
    retries(Charger::Axp2101, 0x4A, 0x00);
}
/// Boards that measure the battery with the ADC have no bus to retry.
#[test]
fn adc() {
    let _g = fake::start();
    // The test board has no battery pin, so this setup fails.
    if pm_board::BAT_ADC.is_none() {
        assert!(exec::block_on(charge_driver_init_for(Charger::Adc)).is_err());
    } else {
        assert_eq!(exec::block_on(charge_driver_init_for(Charger::Adc)), Ok(()));
    }
    assert!(pm_hal::time::now_ms() == 0 && retries_logged() == 0);
}

/// From `test_charge_diagnostics.py`: UI reads only request/coalesce work; they
/// do not touch hardware.
#[test]
fn the_ui_gets_a_snapshot_without_waiting() {
    let _g = fake::start();
    if !pm_board::PMU_SY6970 {
        assert!(charge_driver_get_diagnostics().is_none());
        return;
    }
    assert_eq!(start(Charger::Sy6970, 0, 0), (Ok(()), 0));
    fake::time::set_us(123_000);
    let diagnostics = charge_driver_get_diagnostics().unwrap();
    assert_eq!((diagnostics.sample_ms, diagnostics.registers), (0, [-1; 0x15]));
    let before = transfers();
    for _ in 0..10 {
        charge_driver_get_diagnostics();
    }
    assert_eq!(transfers(), before);
    // The power task takes one sample for all requests: 20 more reads.
    exec::block_on(get_power_state());
    let with_sample = transfers() - before;
    exec::block_on(get_power_state());
    assert_eq!(transfers() - before - with_sample, with_sample - 20);
    assert_eq!(charge_driver_get_diagnostics().unwrap().sample_ms, 123);
}
