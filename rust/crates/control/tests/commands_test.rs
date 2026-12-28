//! Telemetry of the board, from the packet to the published values. Ports `tests/commands_test.c`.
use pm_control::{
    commands::process_board_data,
    connection::{self, ConnectionState, connection_update_state},
    events::{ControlEvents, control_set_listener},
    stats::{self, *},
};
use pm_core::telemetry_types::{BoardState, RemoteChargeState, SwitchState};
use pm_hal::fake;
use pm_settings::state::{SettingsSnapshot, settings_state_init};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

const NOW: i64 = 1_234_567_890_123;
static SLEEP_RESETS: AtomicU32 = AtomicU32::new(0);
static NOTIFICATIONS: AtomicU32 = AtomicU32::new(0);
fn calls() -> (u32, u32) {
    (SLEEP_RESETS.load(SeqCst), NOTIFICATIONS.load(SeqCst))
}

fn board_packet() -> [u8; 33] {
    let mut packet = [0; 33];
    packet[..4].copy_from_slice(&0x8123_4567u32.to_be_bytes());
    packet[9] = BoardState::Running as u8;
    packet[10] = SwitchState::Both as u8;
    packet[11..13].copy_from_slice(&640i16.to_be_bytes()); // 64.0 V
    packet[15..17].copy_from_slice(&(-100i16).to_be_bytes()); // -10.0 m/s
    packet[19] = 75; // 25% duty
    packet[20] = 60; // phase utilization
    packet[21] = -30i8 as u8; // regen
    packet[22..26].copy_from_slice(&1234.5f32.to_le_bytes());
    packet[26] = 70;
    packet[27] = 80;
    packet[32] = 160;
    packet
}

#[test]
fn board_telemetry() {
    let _g = fake::start();
    connection::fake::reset();
    stats::reset();
    control_set_listener(ControlEvents {
        activity: || _ = SLEEP_RESETS.fetch_add(1, SeqCst),
        pairing: |_| (),
        inputs_changed: || (),
    });
    fake::time::set_us(NOW as u64 * 1000);
    let mut initial = SettingsSnapshot::ZERO;
    initial.pairing.default_index = -1;
    initial.pairing.secret_code = 0x8123_4567;
    settings_state_init(&initial);
    connection_update_state(ConnectionState::Connected);
    stats_reset(VehicleType::Eskate as u8);
    stats_publish_power(4200, 99, RemoteChargeState::Done, 123);
    stats_set_signal_strength(-60);
    assert!(stats_register_update_cb(|| _ = NOTIFICATIONS.fetch_add(1, SeqCst)));

    let mut packet = board_packet();
    assert!(process_board_data(&packet));
    let value = stats_snapshot();
    assert_eq!(value.last_updated, NOW);
    assert!((value.speed - 36.0).abs() < 0.001);
    assert_eq!((value.battery_voltage, value.battery_percentage, value.duty_cycle), (64.0, 80, 25));
    assert_eq!((value.phase_utilization, value.battery_utilization), (60, -30));
    assert_eq!(stats_utilization(&value), 60);
    assert_eq!((value.controller_temp, value.motor_temp, value.trip_distance), (35.0, 40.0, 1234.5));
    assert_eq!((value.state, value.switch_state), (BoardState::Running as i32, SwitchState::Both as i32));
    assert_eq!((value.vehicle_type, value.remote_battery_voltage), (VehicleType::Eskate as u8, 4200));
    assert_eq!((value.charge_current, value.signal_strength), (123, -60));
    assert_eq!(calls(), (1, 1));

    packet[0] ^= 1;
    assert!(!process_board_data(&packet), "wrong code");
    assert!(!process_board_data(&packet[..32]), "too short");
    assert!(!process_board_data(&[]));
    packet[0] ^= 1;
    connection::fake::reset(); // DISCONNECTED, without the reset of the values that comes with it
    assert!(!process_board_data(&packet));
    assert_eq!(stats_snapshot(), value);
    assert_eq!(calls(), (1, 1));
}

#[test]
fn utilization_is_the_highest_magnitude() {
    let _g = fake::start();
    stats::reset();
    let of = |duty_cycle, phase_utilization, battery_utilization| {
        stats_utilization(&RemoteStats { duty_cycle, phase_utilization, battery_utilization, ..stats_snapshot() })
    };
    assert_eq!(of(40, -55, 20), 55); // braking counts too
    assert_eq!(of(40, -55, 70), 70);
    assert_eq!(of(90, -50, 0), 90);
    assert_eq!(of(0, i8::MIN, 0), 100);
}
