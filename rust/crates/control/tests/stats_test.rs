//! The published telemetry. Ports the stats parts of `tests/state_test.cpp`.
use pm_control::stats::{self, *};
use pm_core::telemetry_types::{BoardState, BoardTelemetry, RemoteChargeState};
use pm_hal::fake;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

static NOTIFICATIONS: AtomicU32 = AtomicU32::new(0);
/// Reads, writes and unregisters itself, which must not deadlock.
fn observer() {
    NOTIFICATIONS.fetch_add(1, SeqCst);
    stats_set_signal_strength(stats_snapshot().signal_strength + 1);
    stats_unregister_update_cb(observer);
}

#[test]
fn notifications_and_reset() {
    let _g = fake::start();
    stats::reset();
    stats_publish_power(4100, 90, RemoteChargeState::Charging, 200);
    stats_set_vehicle_type(VehicleType::Eskate as u8);
    let reading = BoardTelemetry { speed: 12.0, state: BoardState::Running as i32, ..Default::default() };
    stats_publish_board(&reading, 42);
    let value = stats_snapshot();
    assert_eq!((value.remote_battery_voltage, value.charge_current), (4100, 200));
    assert_eq!((value.vehicle_type, value.last_updated), (VehicleType::Eskate as u8, 42));
    assert!(stats_register_update_cb(observer));
    assert!(stats_register_update_cb(observer));
    stats_update();
    stats_update();
    assert_eq!(NOTIFICATIONS.load(SeqCst), 1);
    stats_reset(VehicleType::Onewheel as u8);
    let value = stats_snapshot();
    assert_eq!((value.last_updated, value.speed, value.signal_strength), (0, 0.0, -255));
    assert_eq!((value.remote_battery_voltage, value.remote_battery_percentage), (4100, 90));
    assert_eq!((value.charge_state, value.charge_current), (RemoteChargeState::Unknown, 0));
    assert_eq!(value.vehicle_type, VehicleType::Onewheel as u8);
}

/// The board and the battery publish while others read: nobody sees half of a change.
#[test]
fn concurrent_snapshots() {
    let _g = fake::start();
    stats::reset();
    const ITERATIONS: u16 = 30000;
    let running = AtomicU32::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for i in 1..=ITERATIONS {
                let value = i as f32;
                let reading =
                    BoardTelemetry { speed: value, battery_voltage: value, trip_distance: value, ..Default::default() };
                stats_publish_board(&reading, i as i64);
            }
            running.fetch_sub(1, SeqCst);
        });
        scope.spawn(|| {
            (1..=ITERATIONS).for_each(|i| stats_publish_power(i, (i % 101) as u8, RemoteChargeState::Charging, i));
            running.fetch_sub(1, SeqCst);
        });
        loop {
            let last = running.load(SeqCst) == 0;
            let s = stats_snapshot();
            assert_eq!(s.speed, s.last_updated as f32);
            assert_eq!((s.battery_voltage, s.trip_distance), (s.speed, s.speed));
            assert_eq!(s.remote_battery_voltage, s.charge_current);
            assert_eq!(s.remote_battery_percentage as u16, s.remote_battery_voltage % 101);
            if last {
                assert_eq!((s.last_updated, s.charge_current), (ITERATIONS as i64, ITERATIONS));
                break;
            }
        }
    });
}
