use pm_core::stick::{AxisCalibration, STICK_DEADBAND, STICK_DEADBAND_MAX, calibration::*, convert_adc_to_axis};

const OLD: AxisCalibration = AxisCalibration { min: 0, mid: 2046, max: 4095, deadband: 200, expo: 1.8, invert: false };

fn feed(c: &mut StickCalibration, readings: &[u16]) {
    readings.iter().for_each(|y| c.sample([9, *y]));
}
fn hold(c: &mut StickCalibration, y: u16) {
    feed(c, &[y; STEADY_SAMPLES]);
}
/// At `step`, with an axis that rests at 2000 and goes from 300 to 3900.
fn at(step: Step, old: AxisCalibration) -> StickCalibration {
    let mut c = StickCalibration::new([None, Some(old)]);
    hold(&mut c, 2000);
    while c.step() != step {
        c.next();
        if c.step() == Step::Range {
            feed(&mut c, &[2000, 300, 3900]);
        }
    }
    c
}

#[test]
fn all_steps() {
    let mut c = StickCalibration::new([None, Some(OLD)]);
    assert!(!c.is_ready());
    for y in [1990, 2010, 1990, 2010, 1990, 2010, 1990] {
        c.sample([9, y]);
        assert!(!c.is_ready(), "too few readings");
    }
    c.sample([9, 2010]);
    assert!(c.is_ready());
    c.next();
    assert_eq!(c.step(), Step::Range);
    feed(&mut c, &[2000, 300, 3900, 2000]);
    c.next();
    assert_eq!((c.step(), c.result()[1].unwrap().deadband), (Step::Deadzone, STICK_DEADBAND));
    hold(&mut c, 2090);
    c.next();
    assert_eq!(c.step(), Step::Test);
    let expected = AxisCalibration { min: 300, mid: 2000, max: 3900, deadband: 90, expo: 1.8, invert: false };
    assert_eq!(c.result(), [None, Some(expected)]);
    c.sample([9, 3000]);
    assert_eq!(c.view()[1].position, convert_adc_to_axis(3000, &expected));
    assert_eq!(c.view()[0], AxisView::default());
}

#[test]
fn a_moving_stick_has_no_center() {
    let mut c = StickCalibration::new([Some(OLD), Some(OLD)]);
    for i in 0..40 {
        c.sample([2000, 1800 + i * 30]);
        c.next();
        assert_eq!(c.step(), Step::Center);
    }
    for _ in 0..STEADY_SAMPLES {
        c.sample([2000, 2050]);
    }
    c.next();
    assert_eq!(c.step(), Step::Range);
}

#[test]
fn each_side_needs_enough_way() {
    let mut c = StickCalibration::new([Some(OLD), Some(OLD)]);
    for _ in 0..STEADY_SAMPLES {
        c.sample([2000, 2000]);
    }
    c.next();
    let end = MIN_TRAVEL as u16;
    let steps = [[2000, 4000], [2000, 100], [2000 + end, 2000], [2001 - end, 2000]];
    for readings in steps {
        c.sample(readings);
        c.next();
        assert_eq!(c.step(), Step::Range, "{readings:?}");
    }
    let [x, y] = c.view();
    assert_eq!([x.low_found, x.high_found, y.low_found, y.high_found], [false, true, true, true]);
    c.sample([2000 - end, 2000]);
    assert!(c.view()[0].low_found);
    c.next();
    assert_eq!(c.step(), Step::Deadzone);
}

#[test]
fn the_deadzone_is_where_the_stick_comes_to_rest() {
    let mut c = at(Step::Deadzone, OLD);
    // On its way, and held by a finger
    feed(&mut c, &[2100, 2300, 2500, 3900, 2600, 2200]);
    hold(&mut c, 3000);
    assert_eq!(c.result()[1].unwrap().deadband, STICK_DEADBAND);
    for (rest, deadband) in [(1970, 30), (2050, 50), (2010, 50)] {
        hold(&mut c, rest);
        assert_eq!(c.result()[1].unwrap().deadband, deadband);
    }
    assert!((c.deadzone() - 50.0 / 1700.0).abs() < 1e-6);
    // Never more than a quarter of the way
    hold(&mut c, 2000 + 1700 * 3 / 10 - 1);
    assert_eq!(c.result()[1].unwrap().deadband, 1700 / 4);
    const { assert!(1700 / 4 < STICK_DEADBAND_MAX) };
}

/// A stick that is pushed up is also a little to the side.
#[test]
fn a_held_stick_widens_the_deadzone_of_no_axis() {
    let mut c = StickCalibration::new([Some(OLD), Some(OLD)]);
    for _ in 0..STEADY_SAMPLES {
        c.sample([2000, 2000]);
    }
    c.next();
    for readings in [[300, 300], [3900, 3900]] {
        c.sample(readings);
    }
    c.next();
    for (readings, deadband) in [([2300, 3900], STICK_DEADBAND), ([2060, 2020], 60)] {
        for _ in 0..STEADY_SAMPLES {
            c.sample(readings);
        }
        assert_eq!(c.result().map(|axis| axis.unwrap().deadband), [deadband; 2]);
    }
}

#[test]
fn back_keeps_what_was_measured() {
    let mut c = at(Step::Deadzone, OLD);
    hold(&mut c, 2100);
    c.next();
    assert!(c.back());
    assert_eq!((c.step(), c.result()[1].unwrap().deadband), (Step::Deadzone, 100));
    assert!(c.back());
    assert!(c.is_ready());
    assert_eq!(c.step(), Step::Range);
    // The way forward measures again.
    c.next();
    assert_eq!((c.step(), c.result()[1].unwrap().deadband), (Step::Deadzone, STICK_DEADBAND));
    assert!(c.back() && c.back());
    assert!(!c.is_ready());
    assert!(!c.back());
    hold(&mut c, 2000);
    c.next();
    assert!(!c.is_ready());
}

#[test]
fn an_inverted_axis_is_drawn_as_the_user_moves_it() {
    let old = AxisCalibration { invert: true, ..OLD };
    let mut c = StickCalibration::new([None, Some(old)]);
    hold(&mut c, 2000);
    c.next();
    feed(&mut c, &[3900, 2000 - 100]);
    let view = c.view()[1];
    assert!(view.position > 0.0 && view.low < -0.9 && view.high < 0.1);
    assert_eq!((view.low_found, view.high_found), (true, false));
    let mut c = at(Step::Test, old);
    c.sample([9, 3900]);
    assert_eq!(c.view()[1].position, -1.0);
}
