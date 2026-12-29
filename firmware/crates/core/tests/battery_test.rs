//! When an empty battery turns the remote off.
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
#[test]
fn an_empty_battery_stays_empty_until_a_good_reading() {
    let mut battery = EmptyBattery::default();
    let mut read = |second: i64, mv, powered| battery.update(second * 1000, mv, MIN, powered);
    assert!((0..5).all(|s| !read(s, 2900, false)));
    assert!(read(5, 2900, false) && read(60, 2900, false));
    assert!(!read(61, 3000, false) && !read(62, 2999, false) && !read(66, 2999, false));
    assert!(!read(68, 2999, true));
    assert!((70..75).all(|s| !read(s, 2999, false)));
    assert!(read(75, 2999, false));
}
#[test]
fn failed_readings_do_not_hide_an_empty_battery() {
    let mut battery = EmptyBattery::default();
    let mut read = |second: i64, mv| battery.update(second * 1000, mv, MIN, false);
    assert!((0..60).all(|s| !read(s, 0)));
    assert!((60..65).all(|s| !read(s, 2900) && !read(s, 0)));
    assert!(read(65, 2900));
}
