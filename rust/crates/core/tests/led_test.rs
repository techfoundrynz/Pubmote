mod common;
use common::*;
use pm_core::led::*;

fn hex(c: Rgb) -> u32 {
    (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32
}
/// A solid colour without the transition at its start.
fn solid(color: u32, brightness: u8) -> Rgb {
    let mut led = Led::new();
    led.set_brightness(brightness, -1_000_000);
    led.set_solid(color, -1_000_000);
    led.frame(0, false)
}
#[test]
fn gamma_table_matches() {
    let mut count = 0;
    for r in records(&golden("led.txt"), "gamma") {
        let mut hash = Fnv::default();
        (0..256).for_each(|c| hash.add(solid(c << 16, r[0].parse().unwrap()).r as u32));
        assert_eq!(hash.0, hex64(r[1]), "brightness {}", r[0]);
        count += 1;
    }
    assert_eq!(count, 256);
}
#[test]
fn breathing_matches_over_the_whole_period() {
    let mut count = 0;
    for r in records(&golden("led.txt"), "breath") {
        let mut led = Led::new();
        led.set_charging(LedChargingState::Active, 0);
        led.set_brightness(r[0].parse().unwrap(), 0);
        let mut hash = Fnv::default();
        (0..2_000_000).step_by(7).for_each(|us| hash.add(hex(led.frame(us, false))));
        assert_eq!(hash.0, hex64(r[1]), "brightness {}", r[0]);
        count += 1;
    }
    assert_eq!(count, 3);
}
#[test]
fn frames_match_under_random_commands() {
    let text = golden("led.txt");
    let (mut single, mut hashes) = (records(&text, "frame"), records(&text, "frames"));
    let mut random = Lcg(1);
    let mut led = Led::new();
    let mut hash = Fnv::default();
    let (mut now, mut dark) = (0, false);
    for frame in 0..100_000 {
        let shown = hex(led.frame(now, dark));
        hash.add(shown);
        if frame % 997 == 0 {
            assert_eq!(single.next().unwrap(), [frame.to_string(), format!("{shown:06x}")]);
        }
        if (frame + 1) % 5000 == 0 {
            assert_eq!(hashes.next().unwrap(), [(frame + 1).to_string(), format!("{:016x}", hash.0)]);
        }
        now += 10_000 + (random.next() % 300) as i64;
        let k = random.next();
        if k % 23 != 0 {
            continue;
        }
        let arg = random.next();
        match (k >> 8) % 8 {
            0 => led.set_solid(arg & 0xffffff, now),
            1 => led.set_pulse(arg & 0xffffff, now),
            2 => led.set_rainbow(now),
            3 => led.set_none(now),
            4 | 5 => led.set_charging(LedChargingState::from_raw((arg % 4) as i32 - 1).unwrap(), now),
            6 => led.set_brightness(arg as u8, now),
            _ => dark = arg % 4 == 0,
        }
    }
    assert!(single.next().is_none() && hashes.next().is_none());
}
/// `tests/test_charge_led.py`.
#[test]
fn charging_override_and_restoration() {
    const THEME: Option<u32> = Some(0x0000FF);
    let mut led = Led::new();
    led.set_solid(0x0000FF, 1_500_000);
    led.set_charging(LedChargingState::Active, 1_500_000);
    let peak = led.frame(1_000_000, false);
    assert!(peak.r > peak.g && peak.g > 0 && peak.b == 0);
    let low = led.frame(2_000_000, false);
    assert!(low.r < peak.r && low.r > 0);

    let now = 2_000_000;
    led.set_charging(LedChargingState::Complete, now);
    let full = led.frame(now, false);
    assert!(full.g > full.r && full.g > full.b);
    // A late startup callback or alert updates the underlying effect only.
    led.apply_mode(THEME, now);
    led.set_alert(0xFF0000, now);
    let full = led.frame(now, false);
    assert!(full.g > full.r);
    led.set_charging(LedChargingState::None, now);
    let now = now + 300_000;
    assert_eq!(led.frame(now, false), Rgb::new(255, 0, 0));

    led.set_charging(LedChargingState::Powered, now);
    let powered = led.frame(now, false);
    assert!(powered.r > powered.g && powered.g > 0 && powered.b == 0);
    for state in [LedChargingState::Active, LedChargingState::Complete, LedChargingState::Powered] {
        led.set_charging(state, now);
        assert_eq!(led.frame(now, true), Rgb::new(0, 0, 0));
    }
}
#[test]
fn an_alert_covers_the_mode_until_it_is_cleared() {
    let mut led = Led::new();
    led.clear_alert(Some(0xFFFFFF), 0); // nothing to clear
    assert_eq!(led.frame(1_000_000, false), Rgb::new(0, 0, 0));
    led.set_alert(0xFF0000, 1_000_000);
    led.apply_mode(Some(0x00FF00), 1_000_000);
    assert_eq!(led.frame(2_000_000, false), Rgb::new(255, 0, 0));
    led.clear_alert(Some(0x00FF00), 2_000_000);
    assert_eq!(led.frame(3_000_000, false), Rgb::new(0, 255, 0));
}
