//! The stick curve against vectors that the C code made on the firmware's compiler and C library.
mod common;
use common::*;
use pm_core::stick::{AxisCalibration, convert_adc_to_axis, powf};

#[test]
fn every_reading_gives_the_same_bits_for_all_calibrations() {
    let text = golden("axis.txt");
    let mut count = 0;
    for r in records(&text, "sweep") {
        let [min, mid, max, deadband] = [0, 1, 2, 3].map(|i| r[i].parse().unwrap());
        let mut cal = AxisCalibration { min, mid, max, deadband, expo: f32::from_bits(hex32(r[4])), invert: false };
        let mut hash = Fnv::default();
        for adc in 0..4096 {
            for invert in [false, true] {
                cal.invert = invert;
                hash.add_f32(convert_adc_to_axis(adc, &cal));
            }
        }
        assert_eq!(hash.0, hex64(r[5]), "{cal:?}");
        count += 1;
    }
    assert_eq!(count, 12 * 7 * 15);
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
