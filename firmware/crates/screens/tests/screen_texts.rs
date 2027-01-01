//! The texts of the Stats and About screens, compared with a recording from the C++ firmware 0.12.1, and other
//! texts of the screens.
use pm_control::stats::RemoteStats;
use pm_core::cformat::{Value, printf};
use pm_core::telemetry_types::RemoteChargeState;
use pm_screens::screens::{about_screen::format_charger_rows, game_screen::game_score_key, stats_screen::stats_format};
use pm_services::charge::charge_driver::ChargeDiagnostics;
use pm_settings::types::*;

fn golden(kind: &str) -> impl Iterator<Item = Vec<&'static str>> {
    include_str!("../../../tests/golden/screens.txt")
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(move |line| line[0] == kind)
        .map(|line| line[1..].to_vec())
}
fn telemetry() -> RemoteStats {
    RemoteStats {
        last_updated: 0,
        speed: 0.0,
        max_speed: 0.0,
        duty_cycle: 0,
        phase_utilization: 0,
        battery_utilization: 0,
        battery_voltage: 0.0,
        battery_percentage: 0,
        remote_battery_voltage: 0,
        remote_battery_percentage: 0,
        charge_state: RemoteChargeState::NotCharging,
        charge_current: 0,
        trip_distance: 0.0,
        motor_temp: 0.0,
        controller_temp: 0.0,
        signal_strength: 0,
        state: 0,
        switch_state: 0,
        vehicle_type: 0,
    }
}
fn preferences() -> DeviceSettings {
    DeviceSettings {
        bl_level: 200,
        screen_rotation: ScreenRotation::R0,
        button_roles: [[ButtonRole::None; 4]; 2],
        auto_off_time: AutoOff::from_raw(0).unwrap(),
        temp_units: TempUnits::Celsius,
        distance_units: DistanceUnits::Metric,
        startup_sound: StartupSound::Beep,
        haptics: Haptics::On,
        connection_alerts: ConnectionAlerts::Off,
        theme_color: 0,
        battery_display: BatteryDisplay::Percent,
        secondary_stat_display: SecondaryStat::Duty,
        pocket_mode: PocketMode::Disabled,
        double_press_action: DoublePressAction::None,
        double_hold_action: ButtonRole::None,
        dimming_mode: DimmingMode::Off,
        hbm_mode: HbmMode::Off,
        led_mode: LedMode::Off,
    }
}

#[test]
fn stats_texts_match_the_recording() {
    let _g = pm_hal::fake::start();
    let mut count = 0;
    for line in golden("S") {
        let modes: Vec<i32> = line[0].bytes().map(|b| i32::from(b - b'0')).collect();
        let preferences = DeviceSettings {
            distance_units: DistanceUnits::from_raw(modes[0]).unwrap(),
            temp_units: TempUnits::from_raw(modes[1]).unwrap(),
            battery_display: BatteryDisplay::from_raw(modes[2]).unwrap(),
            secondary_stat_display: SecondaryStat::from_raw(modes[3]).unwrap(),
            ..preferences()
        };
        let float = |i: usize| f32::from_bits(u32::from_str_radix(line[i], 16).unwrap());
        let telemetry = RemoteStats {
            speed: float(1),
            battery_voltage: float(2),
            motor_temp: float(3),
            controller_temp: float(4),
            trip_distance: float(5),
            battery_percentage: line[6].parse().unwrap(),
            duty_cycle: line[7].parse().unwrap(),
            ..telemetry()
        };
        let text = stats_format(&telemetry, &preferences);
        let got = [&*text.speed, &*text.board_battery, &*text.secondary_value, text.secondary_label];
        assert_eq!(got, line[8..12], "{telemetry:?} {modes:?}");
        assert_eq!(text.speed_unit, ["KPH", "MPH"][modes[0] as usize]);
        // "-0.0" is never shown, but the voltage may be "-0.0V".
        let zero = |t: &str| t.starts_with("-0") && !t.contains(|c: char| ('1'..='9').contains(&c));
        assert!(!zero(&text.speed) && !zero(&text.secondary_value));
        count += 1;
    }
    assert_eq!(count, 1600);
}

/// The steps between two texts. The random values above rarely hit them.
#[test]
fn speed_is_rounded_and_shown_in_miles() {
    let _g = pm_hal::fake::start();
    let metric = DistanceUnits::Metric;
    for (speed, units, text) in [
        (0.0, metric, "0.0"),
        (-0.01, metric, "0.0"),
        (8.8, metric, "8.8"),
        (9.94, metric, "9.9"),
        (9.95, metric, "10"),
        (28.0, metric, "28"),
        (28.8, metric, "29"),
        (40.0, DistanceUnits::Imperial, "25"),
    ] {
        let shown = stats_format(
            &RemoteStats { speed, ..telemetry() },
            &DeviceSettings { distance_units: units, ..preferences() },
        );
        assert_eq!(&*shown.speed, text, "{speed}");
    }
}

#[test]
fn charger_rows_match_the_recording() {
    let _g = pm_hal::fake::start();
    let mut count = 0;
    for line in golden("C") {
        let number = |i: usize| line[i].parse::<i64>().unwrap();
        let mut registers = [-1; 0x15];
        for (register, column) in [(0x00, 2), (0x03, 3), (0x0B, 4), (0x13, 5)] {
            registers[register] = number(column) as i16;
        }
        let status = ChargeDiagnostics {
            chip: "SY6970",
            registers,
            fault_latched: 0,
            fault_current: number(6) as i16,
            fault_sample_ms: 0,
            sample_ms: number(1) as u32,
            last_fault: number(7) as i16,
            last_fault_ms: 0,
        };
        assert_eq!(format_charger_rows(&status, number(0) as u32)[..9], line[8..17], "{line:?}");
        count += 1;
    }
    assert_eq!(count, 600);
}

#[test]
fn remote_voltage_matches_the_recording() {
    let _g = pm_hal::fake::start();
    for line in golden("V") {
        let volts = f32::from(line[0].parse::<u16>().unwrap()) / 1000.0;
        assert_eq!(&*printf::<16>("%.2f V", Value::Float(volts.into())), line[1]);
    }
}

#[test]
fn score_keys_fit_into_nvs_and_do_not_collide() {
    let _g = pm_hal::fake::start();
    assert_eq!(game_score_key("tetris"), "tetris_hi");
    assert_eq!(game_score_key("elevenchars"), "elevenchars_hi");
    // sha256("twelve_chars") and sha256("twelve_charts"), from Python's hashlib.
    assert_eq!(game_score_key("twelve_chars"), "g7ce60d550b20e1");
    assert_eq!(game_score_key("twelve_charts"), "g597756bf739f91");
}
