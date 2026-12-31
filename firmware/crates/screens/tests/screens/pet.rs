//! The installed pet on the pages that show it. Which animation it plays is in `crates/core/tests/pet_player_test.rs`.
use super::support::*;
use pm_control::{
    connection::{ConnectionState::*, connection_update_state},
    stats::*,
};
use pm_core::{pet_player::Animation::*, pet_player::*, pets::*, telemetry_types::*};
use pm_hal::fake;
use pm_screens::{screens::stats_screen::handle_imu_gesture, ui::pet::pet_set_installed};
use pm_services::imu::ImuGesture;
use pm_settings::{state::settings_set_pocket_mode, types::PocketMode};
use pm_ui::Screen;

/// The red of each pixel says which animation and column it is from.
fn install() {
    let mut decoder = PetDecoder::new().unwrap();
    decoder.read(&test_file(|animation, column| (animation * 8 + column) as u8)).unwrap();
    pet_set_installed(decoder.finish());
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
    assert_eq!(play(&app, 3).last(), Some(&Some(Review)));
}
#[test]
fn stage_mode_and_ui_awareness() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    install();
    wait(&app, 400);
    assert!(app.state().get_pet_stage(), "disconnected shows pet on center stage");
    // Tapping right of the pet makes it walk right.
    app.state().invoke_pet_stage_tapped(100);
    wait(&app, 700);
    assert!(app.state().get_pet_offset_x() > 0.5, "pet walked right toward tap");
    // Riding snaps off stage and re-centers immediately.
    telemetry(15.0, false, BoardState::Running);
    connection_update_state(Connected);
    wait(&app, 400);
    assert!(!app.state().get_pet_stage());
    assert_eq!(app.state().get_pet_offset_x(), 0.0);
    // Stopping yields stage back after settle delay.
    telemetry(0.0, false, BoardState::Running);
    wait(&app, 3_000);
    assert!(app.state().get_pet_stage());
    // Focusing Shutdown in the Menu triggers the worried reaction.
    app.open(Screen::Menu);
    app.state().set_menu_focus_index(11);
    wait(&app, 500);
    assert_eq!(shown(&app).map(|(a, _)| a), Some(Failed));
    assert_eq!(app.state().get_pet_cue().as_str(), "Bye?");
    // The same pace during a ride, where it says nothing.
    telemetry(15.0, false, BoardState::Running);
    wait(&app, 1_000);
    let (mut last, mut frames) = (shown(&app), 0);
    for _ in 0..60 {
        wait(&app, 50);
        let now = shown(&app);
        frames += usize::from(now != last);
        last = now;
    }
    assert!((8..=11).contains(&frames), "{frames} in 3 s");
    assert!(!app.state().get_pet_stage());
}
#[test]
fn a_raised_remote_does_not_hurry_the_pet() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    install();
    wait(&app, 2_000);
    // The sensor tells the pose with every sample.
    let (mut last, mut frames) = (shown(&app), 0);
    for _ in 0..60 {
        handle_imu_gesture(ImuGesture::Raised);
        wait(&app, 50);
        let now = shown(&app);
        frames += usize::from(now != last);
        last = now;
    }
    assert!((8..=11).contains(&frames), "{frames} in 3 s");
}
