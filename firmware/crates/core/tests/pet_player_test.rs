//! What the installed pet does.
use Animation::*;
use pm_core::{control::connection::ConnectionState::*, pet_player::*, telemetry_types::RemoteChargeState};

const RIDE: PetScene = PetScene { link: Connected, charge: RemoteChargeState::NotCharging, ..PetScene::START };

#[test]
fn habits() {
    let link = |link| PetScene { link, ..RIDE };
    let speed = |speed| PetScene { speed, ..RIDE };
    let charge = |charge| PetScene { link: Disconnected, charge, ..RIDE };
    for (now, expected) in [
        (link(Disconnected), Some((Idle, CALM))),
        (link(Connecting), Some((Waiting, CALM))),
        (link(Reconnecting), Some((Waiting, CALM))),
        (speed(0.0), Some((Idle, CALM))),
        (speed(0.9), Some((Idle, CALM))),
        (speed(5.0), Some((RunRight, CALM))),
        (speed(15.0), Some((RunRight, LIVELY))),
        (speed(35.0), Some((RunRight, FAST))),
        (speed(-0.9), Some((Idle, CALM))),
        (speed(-5.0), Some((RunLeft, CALM))),
        (speed(-15.0), Some((RunLeft, LIVELY))),
        // The last speed before the link was lost says nothing.
        (PetScene { link: Reconnecting, ..speed(35.0) }, Some((Waiting, CALM))),
        (charge(RemoteChargeState::Charging), Some((Working, CALM))),
        (charge(RemoteChargeState::Done), Some((Review, CALM))),
        // A ride with a power bank.
        (PetScene { charge: RemoteChargeState::Charging, ..speed(5.0) }, Some((RunRight, CALM))),
        (PetScene { warning: true, ..speed(35.0) }, None),
        // Menu focus reacts to Shutdown.
        (PetScene { screen: PetScreen::Menu, menu_shutdown_focused: false, ..RIDE }, Some((Idle, CALM))),
        (PetScene { screen: PetScreen::Menu, menu_shutdown_focused: true, ..RIDE }, Some((Failed, CALM))),
    ] {
        assert_eq!(habit(&now), expected, "{now:?}");
    }
}

#[test]
fn reactions() {
    let link = |link| PetScene { link, ..RIDE };
    for (before, now, expected) in [
        (link(Disconnected), link(Connecting), None),
        (link(Connecting), RIDE, Some(Wave)),
        (link(Reconnecting), RIDE, Some(Wave)),
        (RIDE, link(Reconnecting), Some(Failed)),
        (link(Reconnecting), link(Disconnected), Some(Failed)),
        (link(Connecting), link(Disconnected), Some(Failed)),
        // The user ended the link.
        (RIDE, link(Disconnected), None),
        (RIDE, PetScene { warning: true, ..RIDE }, Some(Failed)),
        (PetScene { warning: true, ..RIDE }, RIDE, None),
        (RIDE, PetScene { board_low: true, ..RIDE }, Some(Failed)),
        (RIDE, PetScene { remote_low: true, ..RIDE }, Some(Failed)),
        // More important than the greeting.
        (link(Connecting), PetScene { board_low: true, ..RIDE }, Some(Failed)),
        (
            PetScene { charge: RemoteChargeState::Charging, ..PetScene::START },
            PetScene { charge: RemoteChargeState::Done, ..PetScene::START },
            Some(Jump),
        ),
        (RIDE, RIDE, None),
    ] {
        assert_eq!(reaction(&before, &now), expected, "{before:?} {now:?}");
    }
}

/// The columns of the next frames, which all have this animation.
fn play(player: &mut PetPlayer, now: PetScene, animation: Animation, count: usize) -> Vec<usize> {
    let frames = (0..count).map(|_| player.next(now).expect("hidden"));
    frames.inspect(|frame| assert_eq!(frame.animation, animation)).map(|frame| frame.column).collect()
}

#[test]
fn a_reaction_plays_to_its_end() {
    let player = &mut PetPlayer::new();
    assert_eq!(play(player, RIDE, Wave, 8), [0, 1, 2, 3, 0, 1, 2, 3]);
    assert_eq!(play(player, RIDE, Idle, 7), [0, 1, 2, 3, 4, 5, 0]);
    // Another speed goes on with the next step.
    let speed = |speed| PetScene { speed, ..RIDE };
    assert_eq!(play(player, speed(5.0), RunRight, 3), [0, 1, 2]);
    assert_eq!(play(player, speed(35.0), RunRight, 2), [3, 4]);
    player.tap();
    assert_eq!(play(player, speed(35.0), Jump, 5), [0, 1, 2, 3, 4]);
    assert_eq!(play(player, speed(35.0), RunRight, 1), [0]);
    // A new reaction ends the old one.
    player.tap();
    assert_eq!(play(player, RIDE, Jump, 2), [0, 1]);
    let lost = PetScene { link: Reconnecting, ..RIDE };
    assert_eq!(play(player, lost, Failed, 8), [0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(play(player, lost, Waiting, 1), [0]);
}

#[test]
fn a_warning_shows_it_for_a_moment_and_wins() {
    let player = &mut PetPlayer::new();
    play(player, RIDE, Wave, 8);
    let warning = PetScene { warning: true, speed: 30.0, ..RIDE };
    let f = player.next_at(warning, 1000).unwrap();
    assert_eq!(f.animation, Failed);
    assert!(!f.stage, "warning snaps immediately to riding HUD");
    assert_eq!(f.cue, PetCue::None);
    play(player, warning, Failed, 7);
    for _ in 0..20 {
        assert_eq!(player.next_at(warning, 2000), None);
        player.tap();
    }
    play(player, RIDE, Idle, 3);
}

#[test]
fn a_low_battery_is_told_once() {
    let player = &mut PetPlayer::new();
    play(player, RIDE, Wave, 8);
    let low = PetScene { board_low: true, ..RIDE };
    play(player, low, Failed, 8);
    // It has more percent while the board stands.
    for now in [low, RIDE, low, RIDE] {
        play(player, now, Idle, 5);
    }
    // Told again after the next connect.
    play(player, PetScene { link: Disconnected, ..RIDE }, Idle, 1);
    play(player, low, Failed, 8);
    play(player, PetScene { remote_low: true, ..low }, Failed, 8);
    play(player, low, Idle, 1);
}

#[test]
fn nothing_moves_in_pocket_mode() {
    let player = &mut PetPlayer::new();
    let pocket = PetScene { pocket_mode: true, speed: 5.0, ..RIDE };
    for _ in 0..5 {
        let f = player.next_at(pocket, 1000).unwrap();
        assert_eq!((f.animation, f.column, f.stage, f.offset_x), (Idle, 0, false, 0));
        player.tap();
    }
    assert_eq!(player.next_at(PetScene { warning: true, ..pocket }, 1100), None);
    play(player, PetScene { pocket_mode: false, ..pocket }, RunRight, 3);
}

#[test]
fn stage_yields_after_settle_and_snaps_back_on_takeoff() {
    let player = &mut PetPlayer::new();
    // Starts disconnected on stage.
    let f = player.next_at(PetScene::START, 0).unwrap();
    assert!(f.stage);
    // Connects while parked: stays on stage and waves with "Hi!".
    let f = player.next_at(RIDE, 1000).unwrap();
    assert!(f.stage);
    assert_eq!(f.animation, Wave);
    assert_eq!(f.cue, PetCue::Hi);
    // Takeoff snaps immediately off stage, centered, no cue.
    let moving = PetScene { speed: 12.0, ..RIDE };
    let f = player.next_at(moving, 1200).unwrap();
    assert!(!f.stage);
    assert_eq!(f.offset_x, 0);
    assert_eq!(f.cue, PetCue::None);
    // Slowing to 0 holds riding HUD during settle window (no red-light flicker).
    let f = player.next_at(RIDE, 2000).unwrap();
    assert!(!f.stage);
    let f = player.next_at(RIDE, 2000 + STAGE_SETTLE_MS - 100).unwrap();
    assert!(!f.stage);
    // After settle delay, yields smoothly back to center stage.
    let f = player.next_at(RIDE, 2000 + STAGE_SETTLE_MS).unwrap();
    assert!(f.stage);
}

#[test]
fn stage_tap_walks_step_by_step_and_waves() {
    let player = &mut PetPlayer::new();
    let idle = PetScene::START;
    player.next_at(idle, 0);
    // Tap far right on stage.
    player.event(PetEvent::TapStage(100), 1000);
    let mut xs = Vec::new();
    let mut t = 1000;
    for _ in 0..4 {
        let f = player.next_at(idle, t).unwrap();
        assert_eq!(f.animation, RunRight);
        assert_eq!(f.ms, STEP_MS);
        xs.push(f.offset_x);
        t += f.ms;
    }
    assert_eq!(xs, [25, 50, 75, 100]);
    // Waves once on arrival.
    for _ in 0..Wave.frames() {
        let f = player.next_at(idle, t).unwrap();
        assert_eq!(f.animation, Wave);
        t += f.ms;
    }
    assert_eq!(player.next_at(idle, t).unwrap().animation, Idle);
}

#[test]
fn stat_tap_steps_toward_stat_and_reviews() {
    let player = &mut PetPlayer::new();
    // Connect and finish wave.
    let mut t = 0;
    for _ in 0..8 {
        player.next_at(RIDE, t);
        t += LIVELY;
    }
    player.event(PetEvent::StatTapped(1), t);
    let f1 = player.next_at(RIDE, t).unwrap();
    assert_eq!((f1.animation, f1.offset_x), (RunRight, 25));
    t += f1.ms;
    let f2 = player.next_at(RIDE, t).unwrap();
    assert_eq!((f2.animation, f2.offset_x), (RunRight, 50));
    t += f2.ms;
    for _ in 0..3 {
        let f = player.next_at(RIDE, t).unwrap();
        assert_eq!(f.animation, Review);
        t += f.ms;
    }
    assert_eq!(player.next_at(RIDE, t).unwrap().animation, Idle);
}

#[test]
fn long_idle_centers_and_dozes_until_picked_up() {
    let player = &mut PetPlayer::new();
    let idle = PetScene::START;
    player.next_at(idle, 0);
    // Walk right first.
    player.event(PetEvent::TapStage(50), 100);
    player.next_at(idle, 100);
    player.next_at(idle, 260);
    // Finish arrival wave.
    let mut t = 500;
    for _ in 0..4 {
        player.next_at(idle, t);
        t += LIVELY;
    }
    // After LONG_IDLE_MS, walks back to 0 then dozes.
    let t_idle = 100 + LONG_IDLE_MS;
    let f1 = player.next_at(idle, t_idle).unwrap();
    assert_eq!((f1.animation, f1.offset_x), (RunLeft, 25));
    let f2 = player.next_at(idle, t_idle + 160).unwrap();
    assert_eq!((f2.animation, f2.offset_x), (RunLeft, 0));
    let doze = player.next_at(idle, t_idle + 320).unwrap();
    assert_eq!((doze.animation, doze.ms, doze.brightness, doze.cue), (Idle, DOZE_MS, 80, PetCue::Sleep));
    // Picking up the remote wakes the pet with a Wave and "!".
    player.event(PetEvent::PickedUp, t_idle + 1000);
    let wake = player.next_at(idle, t_idle + 1000).unwrap();
    assert_eq!((wake.animation, wake.brightness, wake.cue), (Wave, 100, PetCue::Alert));
}

#[test]
fn disconnected_stick_walks_and_jumps() {
    let player = &mut PetPlayer::new();
    let base = PetScene::START;
    player.next_at(base, 0);
    let f = player.next_at(PetScene { stick_x: -0.8, ..base }, 200).unwrap();
    assert_eq!((f.animation, f.offset_x), (RunLeft, -25));
    let f = player.next_at(PetScene { stick_y: 0.9, ..base }, 400).unwrap();
    assert_eq!(f.animation, Jump);
}

#[test]
fn menu_shutdown_focus_triggers_bye_cue() {
    let player = &mut PetPlayer::new();
    let menu = PetScene { screen: PetScreen::Menu, menu_shutdown_focused: true, ..RIDE };
    // Clear initial connect wave.
    let mut t = 0;
    for _ in 0..8 {
        player.next_at(menu, t);
        t += LIVELY;
    }
    let f = player.next_at(menu, t).unwrap();
    assert_eq!((f.animation, f.cue), (Failed, PetCue::Bye));
    // Moving focus away relaxes immediately.
    let f2 = player.next_at(PetScene { menu_shutdown_focused: false, ..menu }, t + 300).unwrap();
    assert_eq!((f2.animation, f2.cue), (Idle, PetCue::None));
    // During a ride the main screen comes back with the speed.
    assert!(!player.next_at(PetScene { speed: 12.0, ..menu }, t + 600).unwrap().stage);
}

#[test]
fn a_link_that_is_lost_during_a_ride_keeps_the_speed() {
    let player = &mut PetPlayer::new();
    let ride = PetScene { speed: 25.0, ..RIDE };
    let lost = PetScene { link: Reconnecting, ..ride };
    assert!(!player.next_at(ride, 0).unwrap().stage);
    for now in (1_000..30_000).step_by(300) {
        let frame = player.next_at(lost, now).unwrap();
        assert!(!frame.stage && frame.cue == PetCue::None, "{now}");
    }
    assert!(!player.next_at(ride, 30_000).unwrap().stage);
    // Nobody answers any more.
    assert!(player.next_at(PetScene { link: Disconnected, ..lost }, 31_000).unwrap().stage);
}
