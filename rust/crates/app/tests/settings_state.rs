//! Port of tests/state_test.cpp and of the settings use in tests/pairing_test.c.
use pm_app::modules::{settings_state::*, settings_types::*, stats::*, telemetry_types::*};
use std::sync::atomic::{AtomicU32, Ordering};

fn initial() -> SettingsSnapshot {
    let mut initial = SettingsSnapshot::ZERO;
    initial.pairing.default_index = -1;
    initial
}

static NOTIFICATIONS: AtomicU32 = AtomicU32::new(0);
fn observer() {
    NOTIFICATIONS.fetch_add(1, Ordering::SeqCst);
    // Reentrant reads, writes and removal must not deadlock notification dispatch.
    stats_set_signal_strength(stats_snapshot().signal_strength + 1);
    stats_unregister_update_cb(observer);
}

#[test]
fn notifications_and_reset() {
    let _g = pm_hal::fake::start();
    stats_publish_power(4100, 90, RemoteChargeState::Charging, 200);
    stats_set_vehicle_type(VehicleType::Eskate as u8);
    let packet = BoardTelemetry { speed: 12.0, state: BoardState::Running as i32, ..Default::default() };
    stats_publish_board(&packet, 42);
    let value = stats_snapshot();
    assert_eq!((value.remote_battery_voltage, value.charge_current), (4100, 200));
    assert_eq!((value.vehicle_type, value.last_updated), (VehicleType::Eskate as u8, 42));
    // Registering no callback, as the C test tries, cannot be written in Rust.
    assert!(stats_register_update_cb(observer) && stats_register_update_cb(observer));
    stats_update();
    stats_update();
    assert_eq!(NOTIFICATIONS.load(Ordering::SeqCst), 1);
    stats_reset(VehicleType::Onewheel as u8);
    let value = stats_snapshot();
    assert_eq!((value.last_updated, value.speed, value.signal_strength), (0, 0.0, -255));
    assert_eq!((value.remote_battery_voltage, value.remote_battery_percentage), (4100, 90));
    assert_eq!((value.charge_state, value.charge_current), (RemoteChargeState::Unknown, 0));
    assert_eq!(value.vehicle_type, VehicleType::Onewheel as u8);
}

#[test]
fn settings_and_pairing() {
    let _g = pm_hal::fake::start();
    let mut start = initial();
    start.device.theme_color = 0x123456;
    settings_state_init(&start);
    let mut patch = SettingsSnapshot::ZERO.device;
    patch.bl_level = 123;
    patch.screen_rotation = ScreenRotation::R90;
    assert!(settings_update_device(&patch, SETTINGS_DEVICE_BL_LEVEL | SETTINGS_DEVICE_SCREEN_ROTATION));
    assert_eq!(settings_get_device().theme_color, 0x123456);
    assert_eq!(settings_get_device().screen_rotation, ScreenRotation::R90);
    // An out-of-range rotation cannot be written down in Rust, so it is rejected when a number is converted.
    assert_eq!(ScreenRotation::from_raw(ScreenRotation::COUNT as i32), None);
    patch.bl_level = 10;
    assert!(!settings_update_device(&patch, SETTINGS_DEVICE_BL_LEVEL | 1 << 13));
    assert_eq!(settings_get_device().bl_level, 123);
    assert!(!settings_update_device(&patch, 1 << 31));

    let imu = ImuCalibrationSettings { accel_x_offset: f32::NAN, ..Default::default() };
    assert!(!settings_set_imu(&imu));
    assert_eq!(settings_get_imu().accel_x_offset, 0.0);

    let (first, second) = ([1, 2, 3, 4, 5, 6], [2, 3, 4, 5, 6, 7]);
    settings_set_peer(&first, 7);
    settings_set_pairing_secret(1234);
    settings_remember_active_peer();
    assert_eq!(settings_get_pairing().device_count, 1);
    assert!(settings_set_saved_vehicle(&first, 1));
    settings_set_peer(&second, 0x81);
    settings_set_pairing_secret(5678);
    settings_remember_active_peer();
    assert!(settings_select_device(0));
    let peer = settings_get_pairing();
    assert!(peer.channel == 7 && peer.secret_code == 1234 && peer.devices[0].vehicle_type == 1);
    assert!(settings_set_saved_secret(4321));
    assert_eq!(settings_get_pairing().devices[0].secret_code, 4321);
    assert!(settings_remove_device(0));
    let peer = settings_get_pairing();
    assert!(peer.device_count == 1 && peer.default_index == 0 && peer.secret_code == 5678 && peer.channel == 0x81);
    assert!(settings_remove_device(0));
    let peer = settings_get_pairing();
    assert!(peer.default_index == -1 && peer.secret_code == u32::MAX && peer.remote_addr[0] == 0xff);
    assert!(!settings_select_device(0) && !settings_remove_device(0));
}

#[test]
fn calibration_and_imu_limits() {
    let _g = pm_hal::fake::start();
    settings_state_init(&initial());
    let mut c = settings_get_calibration();
    for (expo, valid) in [(0.0, true), (100.0, true), (-0.1, false), (100.1, false), (f32::NAN, false)] {
        c.expo = expo;
        assert_eq!(settings_set_calibration(&c), valid, "expo {expo}");
    }
    assert_eq!(settings_get_calibration().expo, 100.0);
    for (offset, valid) in [(1000.0, true), (-1000.0, true), (1000.1, false), (f32::INFINITY, false)] {
        let imu = ImuCalibrationSettings { accel_z_offset: offset, ..Default::default() };
        assert_eq!(settings_set_imu(&imu), valid, "offset {offset}");
    }
}

#[test]
fn a_full_list_replaces_its_first_device() {
    let _g = pm_hal::fake::start();
    settings_state_init(&initial());
    for i in 1..=6 {
        settings_set_peer(&[i; 6], i);
        settings_set_pairing_secret(i as u32);
        settings_remember_active_peer();
    }
    let p = settings_get_pairing();
    assert_eq!((p.device_count, p.default_index), (5, 0));
    assert_eq!(p.devices.map(|d| d.mac[0]), [6, 2, 3, 4, 5]);
    // Removing a device before the selected one keeps the selection.
    assert!(settings_select_device(3) && settings_remove_device(1));
    let p = settings_get_pairing();
    assert_eq!((p.device_count, p.default_index, p.remote_addr), (4, 2, [4; 6]));
    assert!(!settings_publish_pairing(&PairingSettings { default_index: 4, ..p }));
    assert!(!settings_publish_pairing(&PairingSettings { default_index: -2, ..p }));
    assert!(!settings_publish_pairing(&PairingSettings { device_count: 6, ..p }));
    assert!(settings_publish_pairing(&PairingSettings { default_index: -1, ..p }));
}

#[test]
fn concurrent_snapshots() {
    let _g = pm_hal::fake::start();
    const ITERATIONS: u32 = 30000;
    settings_state_init(&initial());
    stats_reset(0);
    stats_publish_power(0, 0, RemoteChargeState::Unknown, 0);
    let running = AtomicU32::new(3);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for i in 1..=ITERATIONS {
                let v = i as f32;
                let packet = BoardTelemetry { speed: v, battery_voltage: v, trip_distance: v, ..Default::default() };
                stats_publish_board(&packet, i as i64);
                assert!(settings_set_theme_color(i));
            }
            running.fetch_sub(1, Ordering::SeqCst);
        });
        scope.spawn(|| {
            for i in 1..=ITERATIONS {
                stats_publish_power(i as u16, (i % 101) as u8, RemoteChargeState::Charging, i as u16);
                assert!(settings_set_bl_level(i as u8));
            }
            running.fetch_sub(1, Ordering::SeqCst);
        });
        scope.spawn(|| {
            for i in 1..=ITERATIONS {
                let mut s = SettingsSnapshot::ZERO;
                s.pins.js_x_gpio = (i % 40) as i8;
                s.calibration.x_center = (i % 40) as u16;
                settings_publish_input(&s.pins, &s.calibration);
            }
            running.fetch_sub(1, Ordering::SeqCst);
        });
        loop {
            let t = stats_snapshot();
            assert_eq!(t.speed, t.last_updated as f32);
            assert!(t.speed == t.battery_voltage && t.speed == t.trip_distance);
            assert_eq!(t.remote_battery_voltage, t.charge_current);
            assert_eq!(t.remote_battery_percentage as u16, t.remote_battery_voltage % 101);
            let s = settings_snapshot();
            assert_eq!(s.pins.js_x_gpio as u16, s.calibration.x_center);
            if running.load(Ordering::SeqCst) == 0 {
                break;
            }
        }
    });
    let device = settings_get_device();
    assert!(device.theme_color == ITERATIONS && device.bl_level == (ITERATIONS % 256) as u8);
}
