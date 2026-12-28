//! The About screen: version, battery, memory and charger rows.
use super::support::*;
use pm_control::stats::stats_publish_power;
use pm_core::telemetry_types::RemoteChargeState;
use pm_hal::fake;
use pm_ui::{
    Screen,
    slint::{Model, ModelRc},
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
    assert_eq!(first[4], ("MEMORY".into(), "".into(), true));
    let labels: Vec<_> = first[5..9].iter().map(|r| r.0.as_str()).collect();
    assert_eq!(labels, ["Internal free", "Min ever", "Largest block", "PSRAM free"]);

    let model = app.state().get_about_stats();
    stats_publish_power(4100, 90, RemoteChargeState::Charging, 512);
    app.state().invoke_about_refresh();
    let charging = shown(&app);
    assert_eq!(charging[1..3], [row("Voltage", "4.10 V"), row("Level", "90%")]);
    assert_eq!(charging[4], row("Current", "512 mA"));
    assert_eq!(charging.len(), first.len() + 1);
    stats_publish_power(4100, 90, RemoteChargeState::Charging, 0); // No current, no row.
    app.state().invoke_about_refresh();
    assert_eq!(shown(&app).len(), first.len());
    // The rows keep their identity, so the list does not jump.
    assert!(model == app.state().get_about_stats());
    assert_eq!(model.row_count(), first.len());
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
