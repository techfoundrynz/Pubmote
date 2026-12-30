mod common;
use common::*;
use pm_core::input_pins::*;

/// For every board, also one without recorded data.
#[test]
fn a_board_starts_with_pins_that_its_user_may_choose() {
    let board = Pins {
        x: pm_board::JOYSTICK_X.map_or(DISABLED, |pin| pin as i8),
        y: pm_board::JOYSTICK_Y.map_or(DISABLED, |pin| pin as i8),
        button: pm_board::PRIMARY_BUTTON.map_or(DISABLED, |pin| pin as i8),
        button_level: pm_board::JOYSTICK_BUTTON_LEVEL as u8,
    };
    assert_eq!(validate(&board).map_err(|e| e.to_string()), Ok(()));
    for pin in [pm_board::I2C_SDA, pm_board::I2C_SCL, pm_board::DISP_CLK.unwrap(), pm_board::DISP_CS.unwrap()] {
        assert!(validate(&Pins { button: pin as i8, ..board }).is_err(), "GPIO {pin} belongs to the board");
    }
    if let Some(te) = pm_board::DISP_TE {
        assert_ne!(reserved_mask() & 1 << te, 0, "GPIO {te} belongs to the display");
    }
}

#[test]
fn masks_errors_and_warnings_match_the_recording() {
    let name = format!("pins_{}.txt", pm_board::BOARD);
    if !path(&name).exists() {
        return println!("Skipped: {} is newer than the recorded data", pm_board::BOARD);
    }
    let text = golden(&name);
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
