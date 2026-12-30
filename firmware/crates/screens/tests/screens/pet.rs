//! The installed pet on the pages that show it. Which animation it plays is in `crates/core/tests/pet_player_test.rs`.
use super::support::*;
use pm_control::{
    connection::{ConnectionState::*, connection_update_state},
    stats::*,
};
use pm_core::{pet_player::Animation::*, pet_player::*, pets::*, telemetry_types::*};
use pm_hal::fake;
use pm_screens::ui::pet::pet_set_installed;
use pm_settings::{state::settings_set_pocket_mode, types::PocketMode};
use pm_ui::Screen;

/// The red of each pixel says which animation and column it is from.
fn install() {
    let colors = (0..=255).flat_map(|number| [number, 0, 0, 255]);
    let pixels = (0..9 * PET_FRAME.1 * 8 * PET_FRAME.0)
        .map(|i| (i / (PET_FRAME.1 * 8 * PET_FRAME.0) * 8 + i / PET_FRAME.0 % 8) as u8);
    pet_set_installed(PetPicture::new(PET_HEADER.into_iter().chain(colors).chain(pixels).collect()));
}
fn shown(app: &App) -> Option<(Animation, u8)> {
    let red = app.state().get_pet_image().to_rgba8()?.as_bytes()[0];
    Some((Animation::ALL[usize::from(red / 8)], red % 8))
}
/// Lets time pass without drawing, which is slow here.
fn wait(app: &App, ms: u64) {
    for _ in 0..ms / 50 {
        fake::time::advance_ms(50);
        app.state().invoke_charge_poll();
        app.ui.run_pending();
    }
}
/// The animations of the next seconds, once the frame before is over. `None` is a hidden pet.
fn play(app: &App, seconds: usize) -> Vec<Option<Animation>> {
    let mut seen = Vec::new();
    wait(app, 300);
    for _ in 0..seconds * 20 {
        wait(app, 50);
        seen.push(shown(app).map(|(animation, _)| animation));
    }
    seen.dedup();
    seen
}
fn telemetry(speed: f32, backwards: bool, state: BoardState) {
    let reading =
        BoardTelemetry { speed, backwards, state: state as i32, battery_percentage: 77, ..Default::default() };
    stats_publish_board(&reading, 1);
    stats_update();
}

#[test]
fn the_main_screen_shows_what_happens() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    assert_eq!(play(&app, 1), [None], "nothing is installed");
    install();
    assert_eq!(play(&app, 3), [Some(Idle)]);
    connection_update_state(Connecting);
    assert_eq!(play(&app, 2), [Some(Waiting)]);
    telemetry(0.0, false, BoardState::Running);
    connection_update_state(Connected);
    assert_eq!(play(&app, 4), [Some(Wave), Some(Idle)]);
    telemetry(12.0, false, BoardState::Running);
    assert_eq!(play(&app, 2), [Some(RunRight)]);
    telemetry(12.0, true, BoardState::Running);
    assert_eq!(play(&app, 2), [Some(RunLeft)]);
    assert_eq!(app.state().get_speed(), "12", "the number has no sign");
    app.state().invoke_pet_tapped();
    assert_eq!(play(&app, 3), [Some(Jump), Some(RunLeft)]);
    connection_update_state(Reconnecting);
    assert_eq!(play(&app, 4), [Some(Failed), Some(Waiting)]);
    connection_update_state(Disconnected);
    assert_eq!(play(&app, 4), [Some(Failed), Some(Idle)]);
}
#[test]
fn a_warning_wins() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    install();
    telemetry(12.0, false, BoardState::Running);
    connection_update_state(Connected);
    play(&app, 4);
    telemetry(12.0, false, BoardState::RunningTiltback);
    app.ui.run_pending();
    assert_eq!(app.state().get_board_state_message(), "TILTBACK", "the pet delays nothing");
    assert_eq!(play(&app, 4), [Some(Failed), None]);
    app.state().invoke_pet_tapped();
    assert_eq!(play(&app, 2), [None]);
    telemetry(12.0, false, BoardState::Running);
    assert_eq!(play(&app, 2), [Some(RunRight)]);
}
#[test]
fn it_stands_still_in_pocket_mode_and_below_a_dialog() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    install();
    telemetry(12.0, false, BoardState::Running);
    connection_update_state(Connected);
    play(&app, 4);
    settings_set_pocket_mode(PocketMode::Enabled);
    wait(&app, 500);
    for _ in 0..20 {
        assert_eq!(shown(&app), Some((Idle, 0)));
        app.state().invoke_pet_tapped();
        wait(&app, 100);
    }
    settings_set_pocket_mode(PocketMode::Disabled);
    assert_eq!(play(&app, 2), [Some(RunRight)]);
    app.state().set_show_confirm_dialog(true);
    wait(&app, 200);
    let before = shown(&app);
    for _ in 0..20 {
        wait(&app, 100);
        assert_eq!(shown(&app), before);
    }
}
#[test]
fn the_charge_screen_shows_the_charger() {
    let _g = fake::start();
    let app = App::new();
    install();
    stats_publish_power(4000, 73, RemoteChargeState::Charging, 480);
    app.open(Screen::Charge);
    assert_eq!(play(&app, 2).last(), Some(&Some(Working)));
    stats_publish_power(4200, 100, RemoteChargeState::Done, 0);
    assert_eq!(play(&app, 2).last(), Some(&Some(Review)));
}
