use pm_hal::psram_timing::{PsramTuning, SETTINGS};

/// The golden file is what ESP-IDF's own code gives, see `firmware/tests/tools/psram_timing_golden.c`.
#[test]
fn chooses_as_esp_idf() {
    let mut golden = include_str!("../../../tests/golden/base/psram_timing.txt").lines();
    let settings = SETTINGS.map(|s| format!("{},{},{}", s.din_mode, s.din_num, s.extra_dummy)).join(" ");
    assert_eq!(settings, golden.next().unwrap());
    let mut results = golden.flat_map(str::split_whitespace);
    for good in 0..1u16 << SETTINGS.len() {
        let t = PsramTuning::choose(good);
        // ESP-IDF calls the end of no row 0.
        let end = (t.first + t.length).saturating_sub(1);
        let ours = format!("{:x}{end:x}{:x}", t.length, t.setting.unwrap());
        assert_eq!(Some(&*ours), results.next(), "{good:#x}");
        assert_eq!((t.good, t.mhz, t.tuned), (good, 80, (3..=5).contains(&t.length)));
    }
    assert_eq!(results.next(), None);
}
#[test]
fn text() {
    let tuning = PsramTuning::choose(0b0111_1001);
    assert_eq!(tuning.to_string(), "80 MHz, tuned setting 5, 3 to 6 work (0x0079)");
    assert_eq!(PsramTuning::choose(0).to_string(), "80 MHz, default setting 5, none works (0x0000)");
    let slow = PsramTuning { setting: None, mhz: 40, ..tuning };
    assert_eq!(slow.to_string(), "40 MHz, 3 to 6 work (0x0079)");
}
