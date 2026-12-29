//! The stick curve against vectors that the C code made on the firmware's compiler and C library.
mod common;
use common::*;
use pm_core::stick::{AxisCalibration, convert_adc_to_axis, powf};

/// The C code, line by line. It can divide by zero or by a negative number.
fn c_convert_adc_to_axis(adc: i32, cal: &AxisCalibration) -> f32 {
    let mid_lower = cal.mid - cal.deadband;
    let mid_upper = cal.mid + cal.deadband;
    if adc > mid_lower && adc < mid_upper {
        return 0.0;
    }
    let mut axis = if adc > cal.mid {
        (adc - mid_upper) as f32 / (cal.max - mid_upper) as f32
    } else {
        (adc - mid_lower) as f32 / (mid_lower - cal.min) as f32
    };
    if cal.expo > 1.0 {
        axis = powf(axis.abs(), cal.expo).copysign(axis);
    }
    #[allow(clippy::manual_clamp, reason = "as in C, where a NaN stays")]
    if axis > 1.0 {
        axis = 1.0;
    } else if axis < -1.0 {
        axis = -1.0;
    }
    axis = (axis * 100.0).round() / 100.0;
    if cal.invert { -axis } else { axis }
}
/// Whether the stick has a way from the deadband to its end on the side of this reading.
fn has_range(adc: i32, cal: &AxisCalibration) -> bool {
    let end_of_deadband = if adc > cal.mid { cal.mid + cal.deadband } else { cal.mid - cal.deadband };
    if adc > cal.mid { cal.max > end_of_deadband } else { end_of_deadband > cal.min }
}
/// The same bits as in C where the calibration is of use, and neutral elsewhere.
#[track_caller]
fn assert_value(adc: i32, cal: &AxisCalibration, axis: f32, c_axis: f32) {
    let expected = if has_range(adc, cal) { c_axis } else { 0.0 };
    assert_eq!(axis.to_bits(), expected.to_bits(), "adc {adc}, {cal:?}: {axis} instead of {expected}");
    assert!((-1.0..=1.0).contains(&axis), "adc {adc}, {cal:?}: {axis}");
}

#[test]
fn every_reading_gives_the_same_bits_for_all_calibrations() {
    let text = golden("axis.txt");
    let (mut count, mut useless) = (0, 0);
    for r in records(&text, "sweep") {
        let [min, mid, max, deadband] = [0, 1, 2, 3].map(|i| r[i].parse().unwrap());
        let mut cal = AxisCalibration { min, mid, max, deadband, expo: f32::from_bits(hex32(r[4])), invert: false };
        let mut hash = Fnv::default();
        for adc in 0..4096 {
            for invert in [false, true] {
                cal.invert = invert;
                let c_axis = c_convert_adc_to_axis(adc, &cal);
                hash.add_f32(c_axis); // Proves that the copy above is the C code.
                assert_value(adc, &cal, convert_adc_to_axis(adc, &cal), c_axis);
            }
        }
        assert_eq!(hash.0, hex64(r[5]), "{cal:?}");
        count += 1;
        useless += !(has_range(mid, &cal) && has_range(mid + 1, &cal)) as u32;
    }
    assert_eq!(count, 12 * 7 * 15);
    assert!(useless > 100, "{useless}");
}
/// The old C code gave NaN, full speed or the wrong direction for some of these.
#[test]
fn a_calibration_without_a_range_gives_neutral() {
    // The deadband ends exactly at the end of the stick.
    let cal = AxisCalibration { min: 1000, mid: 2000, max: 3000, deadband: 1000, expo: 1.0, invert: false };
    assert!(c_convert_adc_to_axis(3000, &cal).is_nan() && c_convert_adc_to_axis(1000, &cal).is_nan());
    assert_eq!((c_convert_adc_to_axis(3001, &cal), c_convert_adc_to_axis(999, &cal)), (1.0, -1.0));
    assert!((0..4096).all(|adc| convert_adc_to_axis(adc, &cal).to_bits() == 0));
    // One side only: the other one still works.
    let cal = AxisCalibration { max: 4095, ..cal };
    assert_eq!([0, 1000, 2000, 3000].map(|adc| convert_adc_to_axis(adc, &cal)), [0.0; 4]);
    assert_eq!((convert_adc_to_axis(3548, &cal), convert_adc_to_axis(4095, &cal)), (0.5, 1.0));

    // All extremes of the stored values: 16 bits without a sign, and a deadband that is read with one.
    let mut random = Lcg(1);
    let ends = [0, 1, 2, 9, 10, 11, 511, 2045, 2046, 2047, 4085, 4094, 4095, 4096, 32767, 65535];
    let expos = [0.0, 1.0, 1.05, 3.0, 10.0, f32::INFINITY, f32::NAN, -1.0];
    let (mut neutral, mut c_not_finite) = (0, 0);
    for round in 0..300_000 {
        let mut any = |limit: u32| match random.next() >> 28 {
            0..=11 => ends[(random.next() >> 28) as usize],
            _ => (random.next() >> 8) as i32 % limit as i32,
        };
        let (min, mid, max, deadband) = (any(4096), any(4096), any(4096), any(4096) as i16 as i32);
        let expo = expos[round % expos.len()];
        let cal = AxisCalibration { min, mid, max, deadband, expo, invert: round / 8 % 2 == 1 };
        for adc in [0, 1, min - 1, min, min + 1, mid, mid + 1, max - 1, max, max + 1, 4094, 4095, any(4096)] {
            let c_axis = c_convert_adc_to_axis(adc, &cal);
            assert_value(adc, &cal, convert_adc_to_axis(adc, &cal), c_axis);
            neutral += !has_range(adc, &cal) as u32;
            c_not_finite += !c_axis.is_finite() as u32;
        }
    }
    assert!(neutral > 100_000 && c_not_finite > 1000, "{neutral} {c_not_finite}");
}
#[test]
fn single_values_match() {
    let cal = AxisCalibration { min: 300, mid: 2000, max: 3800, deadband: 37, expo: 1.7, invert: false };
    for r in records(&golden("axis.txt"), "value") {
        assert_eq!(bits_of(convert_adc_to_axis(r[0].parse().unwrap(), &cal)), hex32(r[1]), "adc {}", r[0]);
    }
}
#[test]
fn powf_is_that_of_picolibc() {
    let mut random = Lcg(1);
    let mut blocks = 0;
    for r in records(&golden("axis.txt"), "powf") {
        let stick_range = r[0].parse::<u32>().unwrap() & 1 == 1;
        let mut hash = Fnv::default();
        for _ in 0..65536 {
            let (mut x, mut y) = (random.next(), random.next());
            if stick_range {
                x = 0x3f800000 - (x & 0x07ffffff);
                y = 0x3f800000 + (y & 0x01ffffff);
            }
            hash.add_f32(powf(f32::from_bits(x), f32::from_bits(y)));
        }
        assert_eq!(hash.0, hex64(r[1]), "block {}", r[0]);
        blocks += 1;
    }
    assert_eq!(blocks, 32);
}
#[test]
fn the_deadband_gives_a_positive_zero_also_when_inverted() {
    let cal = AxisCalibration { min: 0, mid: 2046, max: 4095, deadband: 10, expo: 1.0, invert: true };
    assert_eq!(convert_adc_to_axis(2046, &cal).to_bits(), 0);
    assert_eq!(convert_adc_to_axis(0, &cal), 1.0);
    assert_eq!(convert_adc_to_axis(4095, &cal), -1.0);
}
#[test]
fn a_calibration_that_a_person_can_check() {
    let full = |adc, expo, invert| {
        convert_adc_to_axis(adc, &AxisCalibration { min: 100, mid: 2000, max: 4000, deadband: 50, expo, invert })
    };
    assert_eq!([full(100, 1.0, false), full(4000, 1.0, false), full(4000, 1.0, true)], [-1.0, 1.0, -1.0]);
    assert_eq!([full(2049, 1.0, false), full(3025, 1.0, false), full(3025, 2.0, false)], [0.0, 0.5, 0.25]);
    // A side without travel past the deadband stays neutral. The other side still works.
    for adc in 0..4096 {
        for expo in [1.0, 2.0] {
            let at = |min, mid, max, deadband| {
                convert_adc_to_axis(adc, &AxisCalibration { min, mid, max, deadband, expo, invert: false })
            };
            for max in [2050, 2010] {
                let axis = at(100, 2000, max, 50);
                assert!(if adc > 2000 { axis == 0.0 } else { (-1.0..=0.0).contains(&axis) }, "{adc}: {axis}");
            }
            let axis = at(1950, 2000, 4000, 50);
            assert!(if adc <= 2000 { axis == 0.0 } else { (0.0..=1.0).contains(&axis) }, "{adc}: {axis}");
            assert_eq!(at(0, 0, 0, 0), 0.0);
        }
    }
}
