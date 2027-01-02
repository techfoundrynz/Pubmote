//! The About screen: version, battery, memory and charger rows.
use super::support::*;
use pm_control::{
    connection::*,
    receiver::receiver_start,
    stats::{stats_publish_power, stats_set_signal_strength},
    transmitter::transmitter_start,
};
use pm_core::telemetry_types::RemoteChargeState;
use pm_hal::{EspErr, exec::block_on, fake};
use pm_services::{charge::charge_driver::get_power_state, i2c::init_i2c};
use pm_ui::{
    Screen,
    slint::{Model, ModelRc},
};
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

fn shown(app: &App) -> Vec<(String, String, bool)> {
    let entries = rows(app.state().get_about_stats());
    entries.into_iter().map(|e| (e.label.into(), e.value.into(), e.is_header)).collect()
}
fn row(label: &str, value: &str) -> (String, String, bool) {
    (label.into(), value.into(), false)
}

#[test]
fn rows_change_in_place_and_the_current_comes_and_goes() {
    let _g = fake::start();
    let app = App::new();
    stats_publish_power(3987, 81, RemoteChargeState::NotCharging, 0);
    app.open(Screen::About);
    let version = app.state().get_version_info();
    let lines: Vec<&str> = version.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("Version: ") && lines[1].starts_with("HW: ") && lines[2].starts_with("Hash: "));

    let first = shown(&app);
    assert_eq!(first[0], ("BATTERY".into(), "".into(), true));
    assert_eq!(first[1..3], [row("Voltage", "3.99 V"), row("Level", "81%")]);
    assert_eq!(first[3].0, "State");
    assert_eq!(first[4], ("ESP32-S3".into(), "".into(), true));
    let labels: Vec<_> = first[5..11].iter().map(|r| r.0.as_str()).collect();
    assert_eq!(labels, ["Internal free", "Min ever", "Largest block", "PSRAM free", "Temperature", "PSRAM speed"]);
    assert_eq!(first[9].1, "-"); // No radio is on.
    assert_eq!(first[11], ("BOARD LINK".into(), "".into(), true));
    assert_eq!(first[12..15], [row("Signal", "-"), row("Lost packets", "-"), row("Send time", "-")]);
    assert_eq!(first.len(), if pm_board::PMU_SY6970 { 26 } else { 15 }); // Charger rows only with this chip.

    let model = app.state().get_about_stats();
    stats_publish_power(4100, 90, RemoteChargeState::Charging, 512);
    fake::system::set_temperature(Some(56));
    app.state().invoke_about_refresh();
    let charging = shown(&app);
    assert_eq!(charging[1..3], [row("Voltage", "4.10 V"), row("Level", "90%")]);
    assert_eq!(charging[4], row("Current", "512 mA"));
    assert_eq!(charging[10], row("Temperature", "56 C"));
    assert_eq!(charging.len(), first.len() + 1);
    stats_publish_power(4100, 90, RemoteChargeState::Charging, 0); // No current, no row.
    app.state().invoke_about_refresh();
    assert_eq!(shown(&app).len(), first.len());
    // The rows keep their identity, so the list does not jump.
    assert!(model == app.state().get_about_stats());
    assert_eq!(model.row_count(), first.len());
}

#[test]
fn the_link_shows_its_signal_and_losses() {
    let _g = fake::start();
    let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
    receiver_start().unwrap();
    transmitter_start().unwrap();
    connection_update_state(ConnectionState::Connected);
    stats_set_signal_strength(-52);
    app.open(Screen::About);
    app.ui.advance_ms(300);
    app.state().invoke_about_refresh();
    assert_eq!(shown(&app)[12..14], [row("Signal", "-52 dBm"), row("Lost packets", "0 (0.0%)")]);
    assert!(shown(&app)[14].1.ends_with(" ms"));
}

#[test]
fn the_old_list_stays_through_the_exit_animation() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::About);
    let old: ModelRc<_> = app.state().get_about_stats();
    app.state().invoke_about_back();
    app.assert_screen(Screen::Menu);
    assert!(app.state().get_about_stats() == old && old.row_count() > 0);
    stats_publish_power(4100, 90, RemoteChargeState::Charging, 512);
    app.state().invoke_about_refresh(); // A last tick of the timer does nothing.
    assert!(app.state().get_about_stats() == old);
    assert_ne!(shown(&app)[1], row("Voltage", "4.10 V"));
    app.open(Screen::About);
    assert!(app.state().get_about_stats() != old);
}

/// With the real driver on a fake SY6970.
#[test]
fn charger_rows_survive_a_change_of_the_current_row() {
    if !pm_board::PMU_SY6970 {
        return;
    }
    static REGISTERS: Mutex<[Option<u8>; 0x15]> = Mutex::new([Some(0); 0x15]);
    static FAULT_READS: AtomicUsize = AtomicUsize::new(0);
    let _g = fake::start();
    let app = App::new();
    init_i2c();
    let set = |changes: &[(usize, Option<u8>)]| {
        for (register, value) in changes {
            REGISTERS.lock().unwrap()[*register] = *value;
        }
        block_on(get_power_state());
        app.state().invoke_about_refresh();
    };
    let answer = |write: &[u8], read: &mut [u8]| {
        if let [value] = read {
            // The fault register gives the latched faults first, and then those of now.
            let current = write[0] == 0x0C && FAULT_READS.fetch_add(1, SeqCst) % 2 == 1;
            let stored = REGISTERS.lock().unwrap()[usize::from(write[0])];
            *value = if current { 0 } else { stored.ok_or(EspErr::INVALID_RESPONSE)? };
        }
        Ok(())
    };
    fake::i2c::attach(0x6A, Box::new(answer));

    stats_publish_power(3800, 55, RemoteChargeState::NotCharging, 0);
    app.open(Screen::About);
    let model = app.state().get_about_stats();
    assert_eq!(model.row_count(), 26);
    assert_eq!(shown(&app)[15], ("SY6970".into(), "".into(), true));
    assert_eq!(shown(&app)[16].1, "Reading...");
    fake::time::advance_ms(1000);
    stats_publish_power(3800, 55, RemoteChargeState::Charging, 250);
    set(&[(0x0B, Some(0x64)), (0x03, Some(0x10)), (0x00, Some(18)), (0x0C, Some(16)), (0x10, Some(0x80 | 43))]);
    assert!(model == app.state().get_about_stats());
    let rows = shown(&app);
    assert_eq!(rows.len(), 27);
    assert_eq!((rows[4].0.as_str(), rows[16].0.as_str()), ("Current", "SY6970"));
    let values = [17, 18, 21, 24, 26].map(|i| rows[i].1.as_str());
    assert_eq!(values, ["Good", "USB DCP", "1000 mA", "Input (0x10)", "50 C"]);
    stats_publish_power(3800, 55, RemoteChargeState::NotCharging, 0);
    set(&[(0x03, None)]);
    assert!(model == app.state().get_about_stats());
    let rows = shown(&app);
    assert_eq!((rows.len(), rows[15].0.as_str(), rows[18].1.as_str()), (26, "SY6970", "Read error"));
}
