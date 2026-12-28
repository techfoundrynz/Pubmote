mod common;
use common::*;
use pm_core::input_pins::*;

#[test]
fn masks_errors_and_warnings_match_the_c_code() {
    let text = golden(&format!("pins_{}.txt", pm_board::BOARD));
    let masks = [adc_capable_mask(), reserved_mask(), assignable_mask(), button_capable_mask()];
    let expected: Vec<u64> = records(&text, "masks").next().unwrap().into_iter().map(hex64).collect();
    assert_eq!(masks.to_vec(), expected);

    let (mut checks, mut warnings) = (records(&text, "check"), records(&text, "warn"));
    let mut random = Lcg(1);
    let mut blocks = 0;
    for r in records(&text, "hash") {
        let span = if r[0].parse::<u32>().unwrap() & 1 == 1 { 54 } else { 24 };
        let mut hash = Fnv::default();
        for i in 0..1000 {
            let (a, b) = (random.next(), random.next());
            let pin = |v: u32| (v % span) as i8 - 2;
            let button_level = if b % 16 != 0 { b as u8 & 1 } else { 2 };
            let pins = Pins { x: pin(a), y: pin(a >> 8), button: pin(a >> 16), button_level };
            let error = validate(&pins).err().map(|e| e.to_string()).unwrap_or_default();
            let warning = Warnings(&pins).to_string();
            if i < 5 {
                let line = format!("{} {} {} {} {error}", pins.x, pins.y, pins.button, pins.button_level);
                assert_eq!(line, checks.next().unwrap().join(" "));
                assert_eq!(warning, warnings.next().unwrap().join(" "));
            }
            hash.add_line(&error);
            hash.add_line(&warning);
        }
        assert_eq!(hash.0, hex64(r[1]), "block {}", r[0]);
        blocks += 1;
    }
    assert_eq!(blocks, 40);
}
