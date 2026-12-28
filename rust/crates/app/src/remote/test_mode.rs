//! Fake telemetry for UI work without a board. Used when `pm_board::TEST_MODE` is on.
use super::{
    connection::{ConnectionState, connection_update_state},
    time::get_current_time_ms,
};
use crate::modules::{
    stats::{stats_publish_board, stats_publish_power, stats_set_signal_strength, stats_snapshot, stats_update},
    telemetry_types::{BoardTelemetry, RemoteChargeState, SwitchState},
};
use core::ffi::CStr;
use pm_hal::{
    Code, loge, logi,
    task::{self, TaskConfig},
};

const TAG: &CStr = c"TEST_MODE";

/// One 15 ms step of the simulated ride.
pub fn test_mode_step(speed: &mut f32, ticks: &mut u32) {
    *speed += 0.2;
    if *speed > 40.0 {
        *speed = 0.0;
    }
    let speed = *speed;
    let last = stats_snapshot();
    let board = BoardTelemetry {
        speed,
        duty_cycle: (speed * 2.0) as u8,
        phase_utilization: (speed * 2.5) as i8,
        // Swing into regen for the second half of the sweep.
        battery_utilization: if speed < 20.0 { speed * 1.5 } else { -(speed * 2.4) } as i8,
        battery_percentage: 80,
        battery_voltage: 74.0,
        switch_state: SwitchState::Both as i32,
        motor_temp: 40.0,
        controller_temp: 35.0,
        trip_distance: last.trip_distance + 10.0,
        state: last.state,
    };
    // The battery starts and stops charging every 200 steps.
    *ticks += 1;
    let charge =
        if (*ticks / 200).is_multiple_of(2) { RemoteChargeState::Charging } else { RemoteChargeState::NotCharging };
    stats_publish_board(&board, get_current_time_ms());
    stats_publish_power(last.remote_battery_voltage, 95, charge, last.charge_current);
    // RSSI_GOOD is -75, so this shows 3 bars.
    stats_set_signal_strength(-55);
    stats_update();
}

pub fn test_mode_init() {
    logi!(TAG, "Initializing test mode...");
    let config = TaskConfig { name: c"test_mode_task", stack: 4096, priority: 5, core: None };
    let result = task::spawn(config, || {
        task::delay_ms(5000);
        connection_update_state(ConnectionState::Connected);
        let (mut speed, mut ticks) = (0.0, 0);
        loop {
            test_mode_step(&mut speed, &mut ticks);
            task::delay_ms(15);
        }
    });
    match result {
        Ok(_) => logi!(TAG, "test_mode_task created successfully"),
        Err(_) => loge!(TAG, "Failed to create test_mode_task! error: {}", result.code()),
    }
}
