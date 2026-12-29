//! When an empty battery turns the remote off. Only in the Rust version.
use pm_core::battery::EmptyBattery;

const MIN: u16 = 3000;
/// Feeds one reading per second and returns the number of the one that turns the remote off.
fn off_after(readings: &[(u16, bool)]) -> Option<usize> {
    let mut battery = EmptyBattery::default();
    readings.iter().enumerate().position(|(i, &(mv, powered))| battery.update(i as i64 * 1000, mv, MIN, powered))
}
#[test]
fn only_a_lasting_low_voltage_counts() {
    let low = [(2999, false); 20];
    assert_eq!(off_after(&low), Some(5)); // 5 s after the first one
    assert_eq!(off_after(&[(3000, false); 20]), None);
    assert_eq!(off_after(&[(2999, true); 20]), None);
    assert_eq!(off_after(&[(0, false); 20]), None);
    // A good reading or a cable starts the time again.
    for reset in [(3000, false), (2999, true)] {
        let mut readings = low;
        readings[4] = reset;
        assert_eq!(off_after(&readings), Some(10));
    }
    // A failed reading does not count.
    let mut readings = low;
    (readings[2], readings[3]) = ((0, false), (0, false));
    assert_eq!(off_after(&readings), Some(6));
}
#[test]
fn many_quick_readings_are_not_enough() {
    let mut battery = EmptyBattery::default();
    // The interrupt of a charger can cause several readings within a second.
    assert!((0..50).all(|i| !battery.update(i * 100, 2900, MIN, false)));
    assert!(battery.update(5000, 2900, MIN, false));
    // And a long pause between two readings is not enough either.
    let mut battery = EmptyBattery::default();
    assert!(!battery.update(0, 2900, MIN, false) && !battery.update(60_000, 2900, MIN, false));
}
