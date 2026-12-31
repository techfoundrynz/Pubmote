//! From the voltage at the stick to the bytes on the air: the real input tasks, router and transmitter together.
use pm_control::{
    comms::{self, *},
    connection::{self, *},
    input_router::*,
    receiver,
    remoteinputs::{self, *},
    stats::{self, stats_publish_board, stats_set_vehicle_type},
    transmitter::{self, *},
};
use pm_core::{protocol::command::REM_SET_INPUT_STATE, telemetry_types::BoardTelemetry};
use pm_hal::{
    EspErr,
    fake::{self, adc, espnow, exec::run_for_ms, gpio},
    time::{delay_ticks, now_ms},
};
use pm_settings::{state::*, types::*};

const BOARD: Mac = [1, 2, 3, 4, 5, 6];
const SECRET: u32 = 0x8123_4567;
const X: i32 = 3;
const Y: i32 = 4;
const BUTTON: i32 = 16;
const MIDDLE: i32 = 2000;
/// One sample every 10 ms and one frame every 20 ms.
const LATEST_MS: i64 = 30;

/// What `ui` does on a real remote.
async fn navigation() {
    loop {
        let input = remote_data();
        input_router_poll_stick(input.js_x, input.js_y);
        delay_ticks(30).await;
    }
}
/// A connected board that knows our version, and the ride page.
fn ride() -> pm_hal::fake::Guard {
    let guard = fake::start();
    comms::fake::reset();
    connection::fake::reset();
    receiver::fake::reset();
    transmitter::fake::reset();
    remoteinputs::fake::reset();
    stats::reset();
    input_router_restore_defaults();
    let mut settings = SettingsSnapshot::ZERO;
    settings.pins =
        InputPinSettings { js_x_gpio: X as i8, js_y_gpio: Y as i8, btn1_gpio: BUTTON as i8, btn1_active_level: 0 };
    let (min, center, max) = (100, MIDDLE as u16, 3900);
    settings.calibration = CalibrationSettings {
        x_min: min,
        x_center: center,
        x_max: max,
        y_min: min,
        y_center: center,
        y_max: max,
        deadband: 100,
        expo: 1.0,
        ..settings.calibration
    };
    settings.pairing.remote_addr = BOARD;
    settings.pairing.secret_code = SECRET;
    settings.pairing.default_index = -1;
    settings_state_init(&settings);
    settings_set_pocket_mode(PocketMode::Disabled);
    stick(MIDDLE, MIDDLE);
    gpio::drive(BUTTON, true);

    fake::exec::spawn(thumbstick_task(|| ()));
    fake::exec::spawn(buttons_task(ButtonHooks {
        activity: || (),
        vibrate: |_| (),
        activate: || (),
        activate_edge: |_| (),
    }));
    fake::exec::spawn(navigation());
    fake::exec::spawn(transmitter_task());
    thumbstick_init();
    buttons_init();
    fake::exec::block_on(comms_init()).unwrap();
    comms_connect_peer(&BOARD, 6).unwrap();
    transmitter_start().unwrap();
    connection_update_state(ConnectionState::Connected);
    stats_set_vehicle_type(1);
    input_router_claim_board_forwarding();
    run_for_ms(600); // without telemetry every pass sends from now on
    guard
}
fn stick(x: i32, y: i32) {
    adc::set(X, x);
    adc::set(Y, y);
}
type Input = (f32, f32, bool, bool);
/// The control frames since `from`: when, up/down, left/right, the button and the horn.
fn frames(from: i64) -> Vec<(i64, Input)> {
    let float = |data: &[u8]| f32::from_le_bytes(data.try_into().unwrap());
    espnow::with(|s| {
        s.events
            .iter()
            .filter(|(at, _)| *at > from)
            .filter_map(|(at, event)| {
                let espnow::Event::Send { to, data, .. } = event else { return None };
                assert_eq!((*to, data[0]), (BOARD, 169));
                if data[1] != REM_SET_INPUT_STATE {
                    return None; // the version
                }
                assert_eq!((data.len(), &data[2..6]), (18, &SECRET.to_le_bytes()[..]));
                assert_eq!(data[16], 0);
                Some((*at, (float(&data[6..10]), float(&data[10..14]), data[14] != 0, data[15] != 0)))
            })
            .collect()
    })
}
/// The next frames all carry `input`, from the first one at most 30 ms after now.
#[track_caller]
fn assert_board_gets(input: Input) {
    let from = now_ms();
    run_for_ms(300);
    let new = frames(from);
    let first = new.iter().position(|f| f.1 == input).unwrap_or_else(|| panic!("{input:?} is not in {new:?}"));
    assert!(new[first].0 - from <= LATEST_MS, "after {} ms", new[first].0 - from);
    assert!(new[first..].iter().all(|f| f.1 == input), "{new:?}");
    assert!(new.windows(2).all(|f| f[1].0 - f[0].0 == 20), "{new:?}");
}
const NEUTRAL: Input = (0.0, 0.0, false, false);

#[test]
fn the_board_gets_the_stick_and_the_button() {
    let _g = ride();
    assert_board_gets(NEUTRAL);
    stick(MIDDLE, 3900);
    assert_board_gets((1.0, 0.0, false, false));
    stick(MIDDLE, 3000);
    assert_board_gets((0.5, 0.0, false, false));
    stick(100, 0);
    assert_board_gets((-1.0, -1.0, false, false));
    gpio::drive(BUTTON, false);
    run_for_ms(20); // debounced
    assert_board_gets((-1.0, -1.0, true, false));
    gpio::drive(BUTTON, true);
    run_for_ms(20);
    assert_board_gets((-1.0, -1.0, false, false));
    stick(MIDDLE + 99, MIDDLE - 99);
    assert_board_gets(NEUTRAL);
}

/// Each frame carries the position of the moment it goes out, also when the 10 ms samples fall between the frames.
/// The horn while the second press is held, and only if it is the chosen action.
#[test]
fn a_held_double_press_sounds_the_horn() {
    let _g = ride();
    for action in [DoublePressAction::Horn, DoublePressAction::OpenMenu] {
        settings_set_double_press_action(action);
        for (down, horn) in [(true, false), (false, false), (true, action == DoublePressAction::Horn), (false, false)] {
            gpio::drive(BUTTON, !down);
            run_for_ms(if horn { 1500 } else { 100 });
            assert_eq!(frames(0).last().unwrap().1, (0.0, 0.0, down, horn));
        }
        run_for_ms(500);
    }
}

#[test]
fn a_frame_carries_the_newest_position() {
    let _g = ride();
    fake::exec::block_on(remoteinputs::fake::thumbstick_stop());
    run_for_ms(5);
    // 0.01 more in each millisecond
    adc::read_with(Box::new(|pin| Ok(if pin == Y { 2100 + 18 * (now_ms() % 100) as i32 } else { MIDDLE })));
    thumbstick_init();
    let from = now_ms();
    run_for_ms(300);
    let sent = frames(from);
    assert!(sent.len() >= 14, "{sent:?}");
    for (at, input) in sent {
        assert_eq!((input.0 * 100.0).round() as i64, at % 100, "at {at}");
    }
}

/// The board counts the remote as lost after 1 s without a packet, so several in a row may get lost.
#[test]
fn a_held_stick_is_sent_every_100_ms_and_a_change_at_once() {
    let _g = ride();
    let telemetry_ends = now_ms() + 2000;
    fake::exec::spawn(async move {
        while now_ms() < telemetry_ends {
            stats_publish_board(&BoardTelemetry::default(), now_ms());
            delay_ticks(50).await;
        }
    });
    stick(MIDDLE, 3000);
    run_for_ms(100);
    let from = now_ms();
    run_for_ms(1000);
    let held = frames(from);
    assert_eq!(held.len(), 10);
    assert!(held.iter().all(|f| f.1 == (0.5, 0.0, false, false)), "{held:?}");
    assert!(held.windows(2).all(|f| f[1].0 - f[0].0 == 100), "{held:?}");

    let from = now_ms();
    stick(MIDDLE, 3900);
    run_for_ms(50);
    assert!(frames(from).iter().any(|f| f.0 - from <= LATEST_MS && f.1 == (1.0, 0.0, false, false)));

    // Without telemetry for 500 ms, every pass sends.
    run_for_ms((telemetry_ends - now_ms()) as u64 + 600);
    assert_board_gets((1.0, 0.0, false, false));
}

/// On every other page the stick moves the menu.
#[test]
fn another_page_sends_neutral_until_the_stick_was_released_on_the_ride_page() {
    let _g = ride();
    stick(MIDDLE, 3900);
    assert_board_gets((1.0, 0.0, false, false));
    input_router_restore_defaults();
    assert_board_gets(NEUTRAL);
    input_router_claim_board_forwarding();
    assert_board_gets(NEUTRAL);
    stick(MIDDLE, MIDDLE);
    run_for_ms(100);
    stick(MIDDLE, 3900);
    assert_board_gets((1.0, 0.0, false, false));
    settings_set_pocket_mode(PocketMode::Enabled);
    assert_board_gets(NEUTRAL);
}

/// A short failure repeats the last position. After 200 ms the board gets neutral, until a read succeeds.
#[test]
fn an_adc_that_fails_goes_neutral_after_200_ms() {
    let _g = ride();
    stick(MIDDLE, 3000);
    assert_board_gets((0.5, 0.0, false, false));
    let from = now_ms();
    adc::read_with(Box::new(|_| Err(EspErr::TIMEOUT)));
    run_for_ms(600);
    let sent = frames(from);
    let neutral = sent.iter().position(|f| f.1 == NEUTRAL).unwrap();
    assert!(sent[..neutral].iter().all(|f| f.1 == (0.5, 0.0, false, false)), "{sent:?}");
    assert!(sent[neutral..].iter().all(|f| f.1 == NEUTRAL), "{sent:?}");
    assert!((200..=200 + LATEST_MS).contains(&(sent[neutral].0 - from)), "after {} ms", sent[neutral].0 - from);

    adc::read_with(Box::new(|pin| Ok(if pin == Y { 3000 } else { MIDDLE })));
    assert_board_gets((0.5, 0.0, false, false));
}
/// The other axis goes on. Failures with a good read in between never add up.
#[test]
fn each_axis_has_its_own_time() {
    let _g = ride();
    stick(3900, 3000);
    assert_board_gets((0.5, 1.0, false, false));
    adc::read_with(Box::new(|pin| if pin == Y { Err(EspErr::TIMEOUT) } else { Ok(3900) }));
    run_for_ms(250);
    assert_board_gets((0.0, 1.0, false, false));

    adc::read_with(Box::new(|pin| match pin {
        Y if now_ms() % 200 >= 20 => Err(EspErr::TIMEOUT),
        Y => Ok(3000),
        _ => Ok(3900),
    }));
    run_for_ms(250);
    assert_board_gets((0.5, 1.0, false, false));
}

#[test]
fn nothing_is_sent_when_the_link_is_off() {
    let _g = ride();
    stick(MIDDLE, 3900);
    assert_board_gets((1.0, 0.0, false, false));
    connection_update_state(ConnectionState::Disconnected);
    let from = now_ms();
    run_for_ms(3000);
    assert_eq!(frames(from), []);
}
