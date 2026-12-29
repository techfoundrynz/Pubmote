//! ESP-IDF's curve-fitting calibration for the ESP32-S3 at 12 dB, as plain arithmetic.
use crate::AdcUnit;

/// Millivolts at the reference point of the factory calibration.
const REFERENCE_MV: u64 = 850;
/// Factor, divisor and sign of each power of the voltage in the error polynomial.
type Term = (u64, u64, i32);
const ADC1: [Term; 5] = [
    (644_403_418_269_478, 1_000_000_000_000_000, -1),
    (644_334_888_647_536, 10_000_000_000_000_000, -1),
    (1_297_891_447_611, 10_000_000_000_000_000, 1),
    (70_769_718, 1_000_000_000_000_000, -1),
    (13_515, 1_000_000_000_000_000, 1),
];
const ADC2: [Term; 5] = [
    (12_247_719_764_336_924, 10_000_000_000_000_000, 1),
    (755_717_904_943_462, 10_000_000_000_000_000, -1),
    (1_478_791_187_119, 10_000_000_000_000_000, 1),
    (79_672_528, 1_000_000_000_000_000, -1),
    (15_038, 1_000_000_000_000_000, 1),
];

/// Millivolts from a raw reading. `reference` is the raw value at 850 mV from the eFuse.
pub fn raw_to_mv(unit: AdcUnit, reference: u32, raw: i32) -> i32 {
    let slope = (65536 * REFERENCE_MV / reference.max(1) as u64) as u32;
    let linear = (raw as u64).wrapping_mul(slope as u64) / 65536;
    if linear == 0 {
        return 0;
    }
    let mut power = 1u64;
    let mut error = 0i32;
    for (factor, divisor, sign) in if unit == AdcUnit::One { ADC1 } else { ADC2 } {
        // Each term is rounded down on its own, as in ESP-IDF.
        error += (power.wrapping_mul(factor) / divisor) as i32 * sign;
        power = power.wrapping_mul(linear);
    }
    linear as i32 - error
}
