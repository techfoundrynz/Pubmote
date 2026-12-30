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
    play(player, warning, Failed, 8);
    for _ in 0..20 {
        assert_eq!(player.next(warning), None);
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
        assert_eq!(play(player, pocket, Idle, 1), [0]);
        player.tap();
    }
    assert_eq!(player.next(PetScene { warning: true, ..pocket }), None);
    play(player, PetScene { pocket_mode: false, ..pocket }, RunRight, 3);
}
