use pm_hal::{AdcUnit, adc_curve::raw_to_mv};
use std::fmt::Write;

/// The golden file is what ESP-IDF's own code gives, see `firmware/tests/tools/adc_curve_golden.c`.
#[test]
fn millivolts_as_in_esp_idf() {
    let golden = include_str!("../../../tests/golden/base/adc_curve.txt");
    for line in golden.lines() {
        let mut words = line.split(' ').map(|word| word.parse::<u32>());
        let (unit, reference) = (words.next().unwrap().unwrap(), words.next().unwrap().unwrap());
        let adc = if unit == 1 { AdcUnit::One } else { AdcUnit::Two };
        let mv: Vec<i32> = (0..4096).map(|raw| raw_to_mv(adc, reference, raw)).collect();
        let hash = mv
            .iter()
            .flat_map(|mv| mv.to_le_bytes())
            .fold(0x811c_9dc5u32, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193));
        let mut ours = format!("{unit} {reference} {hash:08x}");
        for mv in mv.iter().skip(511).step_by(512) {
            write!(ours, " {mv}").unwrap();
        }
        assert_eq!(ours, line);
    }
    assert_eq!(golden.lines().count(), 18);
}
