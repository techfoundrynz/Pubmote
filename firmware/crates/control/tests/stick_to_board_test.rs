//! From the voltage at the stick to the bytes on the air: the real input tasks, router and transmitter together.
use pm_control::{
    bms::*,
    comms::{self, *},
    connection::{self, *},
    input_router::*,
    lights::*,
    link::*,
    receiver,
    remoteinputs::{self, *},
    stats::{self, stats_publish_board, stats_set_vehicle_type},
    transmitter::{self, *},
};
use pm_core::{
    haptic::HapticFeedbackPattern,
    protocol::{LightsChange, command::*, lights::RIDING},
    telemetry_types::BoardTelemetry,
};
use pm_hal::{
    EspErr,
    fake::{self, adc, espnow, exec::run_for_ms, gpio},
    sync::Critical,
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
        vibrate: |pattern| call(if pattern == HapticFeedbackPattern::SoftBuzz { "buzz" } else { "vibrate" }),
        activate: || call("click"),
        activate_edge: |down| call(if down { "press" } else { "release" }),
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
type Input = (f32, f32, bool);
/// The control frames since `from`: when, up/down, left/right and the button.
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
                Some((*at, (float(&data[6..10]), float(&data[10..14]), data[14] != 0)))
            })
            .collect()
    })
}
/// Buttons C and Z in the newest control frame.
fn buttons() -> [u8; 2] {
    espnow::with(|s| {
        let newest = s.events.iter().rev().find_map(|(_, event)| match event {
            espnow::Event::Send { data, .. } if data[1] == REM_SET_INPUT_STATE => Some([data[14], data[15]]),
            _ => None,
        });
        newest.unwrap()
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
const NEUTRAL: Input = (0.0, 0.0, false);

#[test]
fn the_board_gets_the_stick_and_the_button() {
    let _g = ride();
    assert_board_gets(NEUTRAL);
    stick(MIDDLE, 3900);
    assert_board_gets((1.0, 0.0, false));
    stick(MIDDLE, 3000);
    assert_board_gets((0.5, 0.0, false));
    stick(100, 0);
    assert_board_gets((-1.0, -1.0, false));
    gpio::drive(BUTTON, false);
    run_for_ms(20); // debounced
    assert_board_gets((-1.0, -1.0, true));
    gpio::drive(BUTTON, true);
    run_for_ms(20);
    assert_board_gets((-1.0, -1.0, false));
    stick(MIDDLE + 99, MIDDLE - 99);
    assert_board_gets(NEUTRAL);
}

/// The driver tries for 30 ms to send a frame that the board does not answer.
#[test]
fn a_weak_link_does_not_delay_the_stick() {
    let _g = ride();
    espnow::with(|s| s.weak_link = true);
    run_for_ms(20);
    for (y, expected) in [(3900, 1.0), (3000, 0.5), (MIDDLE, 0.0), (3900, 1.0)] {
        let sent = now_ms();
        stick(MIDDLE, y);
        run_for_ms(30);
        assert_eq!(frames(sent), [], "no frame waits behind another");
        espnow::send_done(&BOARD, false);
        run_for_ms(5);
        let next = frames(sent);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].1, (expected, 0.0, false));
    }
    let link = link_stats();
    assert_eq!(link.lost, 4);
    // An average: the packets before took no time.
    assert!((5_000..30_000).contains(&link.send_us), "{link:?}");
    connection_update_state(ConnectionState::Reconnecting);
    espnow::send_done(&BOARD, true);
    run_for_ms(25);
    espnow::send_done(&BOARD, false);
    assert_eq!(link_stats().lost, 4, "nobody is there");
    connection_update_state(ConnectionState::Connecting);
    run_for_ms(25);
    assert_eq!(link_stats(), LinkStats { delivered: 0, lost: 0, send_us: 0 });
    connection_update_state(ConnectionState::Connected);
    espnow::send_done(&BOARD, true);
    run_for_ms(5);
    // The driver never reports the last frame.
    let sent = now_ms();
    run_for_ms(150);
    assert_eq!(frames(sent).len(), 1);
}

/// Or the board would keep the old position until the next repetition.
#[test]
fn a_lost_position_is_sent_again_at_once() {
    let _g = ride();
    stats_publish_board(&BoardTelemetry::default(), now_ms());
    stick(MIDDLE, 3900);
    run_for_ms(150);
    stats_publish_board(&BoardTelemetry::default(), now_ms());
    run_for_ms(100);
    espnow::with(|s| s.weak_link = true);
    let released = now_ms();
    stick(MIDDLE, MIDDLE);
    run_for_ms(30);
    assert_eq!(frames(released).len(), 1);
    espnow::send_done(&BOARD, false);
    run_for_ms(5);
    let sent = frames(released);
    assert_eq!(sent.iter().map(|f| f.1).collect::<Vec<_>>(), [NEUTRAL; 2]);
    espnow::send_done(&BOARD, true);
    run_for_ms(60);
    assert_eq!(frames(released).len(), 2, "the board has it");
}

/// What the hooks and the router got from the buttons.
static CALLS: std::sync::Mutex<Vec<&str>> = std::sync::Mutex::new(Vec::new());
fn call(name: &'static str) {
    CALLS.lock().unwrap().push(name);
}
fn calls() -> Vec<&'static str> {
    std::mem::take(&mut CALLS.lock().unwrap())
}
#[test]
fn the_other_buttons_do_what_the_user_chose() {
    use ButtonRole::*;
    let _g = ride();
    input_router_claim(InputAction::Menu, Some(|| call("menu")), INPUT_ONCE);
    input_router_claim(InputAction::NextStat, Some(|| call("next stat")), INPUT_ONCE);
    calls(); // Those of other tests.
    for (index, button) in pm_board::EXTRA_BUTTONS.iter().enumerate() {
        let Some(button) = button else { continue };
        let hold = |down: bool, ms| {
            gpio::drive(button.pin, down == (button.active_level != 0));
            run_for_ms(ms);
        };
        let restart = || {
            fake::exec::block_on(buttons_deinit());
            buttons_init();
        };
        let set = |button_roles: ButtonRoles| {
            calls();
            let mut roles = [[None; 4]; 2];
            roles[index] = button_roles;
            settings_set_button_roles(roles);
            // Held since the start, as after a start with the BOOT button: counts only after a release.
            hold(true, 0);
            restart();
            run_for_ms(1500);
            hold(false, 500);
            assert_eq!(calls(), [""; 0], "{button_roles:?}");
        };
        let from = now_ms();
        // Without a double or long press there is nothing to wait for.
        for (role, down, up) in [
            (None, &[][..], &[][..]),
            (Menu, &["vibrate", "menu"], &[]),
            (Select, &["vibrate", "press"], &["release"]),
            (NextStat, &["vibrate", "next stat"], &[]),
        ] {
            set([role, None, None, None]);
            for ms in [50, 50, 2000] {
                hold(true, ms);
                assert_eq!(calls(), down, "{role:?}");
                hold(false, 50);
                assert_eq!(calls(), up, "{role:?}");
            }
        }
        // The UI gets the release even if the buttons stop before it.
        set([Select, None, None, None]);
        hold(true, 50);
        restart();
        assert_eq!(calls(), ["vibrate", "press", "release"]);

        set([Menu, None, None, Select]);
        hold(true, 900);
        assert_eq!(calls(), ["vibrate"]);
        hold(false, 50);
        assert_eq!(calls(), ["menu"]);
        hold(true, 1100);
        assert_eq!(calls(), ["vibrate", "buzz", "click"]);
        hold(true, 2000);
        hold(false, 500);
        assert_eq!(calls(), [""; 0]);

        set([Menu, NextStat, None, None]);
        hold(true, 1500); // There is no long press, so this is a press.
        hold(false, 150);
        assert_eq!(calls(), ["vibrate"]);
        run_for_ms(100);
        assert_eq!(calls(), ["menu"]);
        hold(true, 50);
        hold(false, 100);
        hold(true, 50);
        assert_eq!(calls(), ["vibrate", "vibrate", "next stat"]);
        hold(true, 1500);
        hold(false, 500);
        assert_eq!(calls(), [""; 0]);

        // A second press that is held is no double press.
        set([Menu, NextStat, Select, None]);
        for (ms, expected) in [(100, &["next stat"][..]), (250, &["buzz", "click"])] {
            hold(true, 50);
            hold(false, 100);
            hold(true, ms);
            hold(false, 500);
            assert_eq!(calls(), [&["vibrate", "vibrate"], expected].concat(), "{ms}");
        }

        set([None, NextStat, None, Menu]);
        hold(true, 50);
        hold(false, 500);
        assert_eq!(calls(), ["vibrate"]);
        assert!(frames(from).iter().all(|frame| frame.1 == NEUTRAL));
        // The board gets C and Z until the release, and a press at once.
        set([ButtonC, None, None, None]);
        hold(true, 1500);
        assert_eq!(buttons(), [1, 0]);
        hold(false, 50);
        assert_eq!(buttons(), [0, 0]);
        set([ButtonC, None, None, ButtonZ]);
        hold(true, 900);
        assert_eq!(buttons(), [1, 0]);
        hold(true, 1000);
        assert_eq!(buttons(), [0, 1]);
        hold(false, 50);
        assert_eq!(buttons(), [0, 0]);
        set([Menu, ButtonZ, None, None]);
        hold(true, 50);
        hold(false, 100);
        assert_eq!(buttons(), [0, 0]);
        hold(true, 1500);
        assert_eq!(buttons(), [0, 1]);
        restart();
        run_for_ms(50);
        assert_eq!(buttons(), [0, 0]);
        set([None, ButtonC, ButtonZ, None]);
        hold(true, 50);
        hold(false, 100);
        hold(true, 100);
        assert_eq!(buttons(), [1, 0]);
        hold(true, 150);
        assert_eq!(buttons(), [0, 1]);
        // The release of one button leaves what another one sends.
        gpio::drive(BUTTON, false);
        run_for_ms(100);
        assert_eq!(buttons(), [1, 1]);
        gpio::drive(BUTTON, true);
        run_for_ms(100);
        assert_eq!(buttons(), [0, 1]);
        hold(false, 500);
        assert_eq!(buttons(), [0, 0]);
        calls();
    }
}

/// Button Z while the second press of the primary button is held, if the user chose it.
#[test]
fn a_held_double_press_is_button_z() {
    let _g = ride();
    for action in [DoublePressAction::ButtonZ, DoublePressAction::OpenMenu] {
        settings_set_double_press_action(action);
        let z = (action == DoublePressAction::ButtonZ) as u8;
        for (down, ms, expected) in
            [(true, 100, [1, 0]), (false, 100, [0, 0]), (true, 1500, [1, z]), (false, 600, [0, 0])]
        {
            gpio::drive(BUTTON, !down);
            run_for_ms(ms);
            assert_eq!(buttons(), expected, "{action:?}");
        }
    }
}

/// A double press and one that is held have separate actions.
#[test]
fn a_held_double_press_has_its_own_action() {
    let _g = ride();
    input_router_claim(InputAction::DoublePress, Some(|| call("double")), INPUT_ONCE);
    settings_set_double_press_action(DoublePressAction::OpenMenu);
    let press_twice = |ms| {
        for (down, ms) in [(true, 100), (false, 100), (true, ms)] {
            gpio::drive(BUTTON, !down);
            run_for_ms(ms);
        }
        let sent = buttons();
        gpio::drive(BUTTON, true);
        run_for_ms(600);
        assert_eq!(buttons(), [0, 0]);
        (sent, calls().into_iter().filter(|call| *call != "vibrate").collect::<Vec<_>>())
    };
    calls();
    for (role, held) in [(ButtonRole::None, ([1, 0], vec![])), (ButtonRole::ButtonZ, ([1, 1], vec!["buzz"]))] {
        settings_set_double_hold_action(role);
        assert_eq!(press_twice(100), ([1, 0], vec!["double"]), "{role:?}");
        assert_eq!(press_twice(300), held, "{role:?}");
    }
    // A page that uses it, as a game does, comes first.
    input_router_claim(InputAction::DoubleHold, Some(|| call("page")), INPUT_ONCE);
    assert_eq!(press_twice(600), ([1, 0], vec!["page", "buzz"]));
}

/// Each frame carries the position of the moment it goes out, also when the 10 ms samples fall between the frames.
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
    assert!(held.iter().all(|f| f.1 == (0.5, 0.0, false)), "{held:?}");
    assert!(held.windows(2).all(|f| f[1].0 - f[0].0 == 100), "{held:?}");

    let from = now_ms();
    stick(MIDDLE, 3900);
    run_for_ms(50);
    assert!(frames(from).iter().any(|f| f.0 - from <= LATEST_MS && f.1 == (1.0, 0.0, false)));

    // Without telemetry for 500 ms, every pass sends.
    run_for_ms((telemetry_ends - now_ms()) as u64 + 600);
    assert_board_gets((1.0, 0.0, false));
}

/// On every other page the stick moves the menu.
#[test]
fn another_page_sends_neutral_until_the_stick_was_released_on_the_ride_page() {
    let _g = ride();
    stick(MIDDLE, 3900);
    assert_board_gets((1.0, 0.0, false));
    input_router_restore_defaults();
    assert_board_gets(NEUTRAL);
    input_router_claim_board_forwarding();
    assert_board_gets(NEUTRAL);
    stick(MIDDLE, MIDDLE);
    run_for_ms(100);
    stick(MIDDLE, 3900);
    assert_board_gets((1.0, 0.0, false));
    settings_set_pocket_mode(PocketMode::Enabled);
    assert_board_gets(NEUTRAL);
}

/// A short failure repeats the last position. After 200 ms the board gets neutral, until a read succeeds.
#[test]
fn an_adc_that_fails_goes_neutral_after_200_ms() {
    let _g = ride();
    stick(MIDDLE, 3000);
    assert_board_gets((0.5, 0.0, false));
    let from = now_ms();
    adc::read_with(Box::new(|_| Err(EspErr::TIMEOUT)));
    run_for_ms(600);
    let sent = frames(from);
    let neutral = sent.iter().position(|f| f.1 == NEUTRAL).unwrap();
    assert!(sent[..neutral].iter().all(|f| f.1 == (0.5, 0.0, false)), "{sent:?}");
    assert!(sent[neutral..].iter().all(|f| f.1 == NEUTRAL), "{sent:?}");
    assert!((200..=200 + LATEST_MS).contains(&(sent[neutral].0 - from)), "after {} ms", sent[neutral].0 - from);

    adc::read_with(Box::new(|pin| Ok(if pin == Y { 3000 } else { MIDDLE })));
    assert_board_gets((0.5, 0.0, false));
}
/// The other axis goes on. Failures with a good read in between never add up.
#[test]
fn each_axis_has_its_own_time() {
    let _g = ride();
    stick(3900, 3000);
    assert_board_gets((0.5, 1.0, false));
    adc::read_with(Box::new(|pin| if pin == Y { Err(EspErr::TIMEOUT) } else { Ok(3900) }));
    run_for_ms(250);
    assert_board_gets((0.0, 1.0, false));

    adc::read_with(Box::new(|pin| match pin {
        Y if now_ms() % 200 >= 20 => Err(EspErr::TIMEOUT),
        Y => Ok(3000),
        _ => Ok(3900),
    }));
    run_for_ms(250);
    assert_board_gets((0.5, 1.0, false));
}

#[test]
fn nothing_is_sent_when_the_link_is_off() {
    let _g = ride();
    stick(MIDDLE, 3900);
    assert_board_gets((1.0, 0.0, false));
    connection_update_state(ConnectionState::Disconnected);
    let from = now_ms();
    run_for_ms(3000);
    assert_eq!(frames(from), []);
}

/// The time and the bytes after the code of all requests with this command.
fn requests(command: u8, from: i64) -> Vec<(i64, Vec<u8>)> {
    let request = |(at, event): &(i64, espnow::Event)| match event {
        espnow::Event::Send { data, .. } if *at > from && data[1] == command => Some((*at, data[6..].to_vec())),
        _ => None,
    };
    espnow::with(|s| s.events.iter().filter_map(request).collect())
}
fn light_requests(from: i64) -> Vec<(i64, Vec<u8>)> {
    requests(REM_SET_LIGHTS, from)
}
/// A ride with a board that sends its telemetry.
fn ride_with_telemetry() -> fake::Guard {
    let guard = ride();
    fake::exec::spawn(receiver::receiver_task());
    receiver::receiver_start().unwrap();
    fake::exec::spawn(async {
        loop {
            stats_publish_board(&BoardTelemetry::default(), now_ms());
            delay_ticks(50).await;
        }
    });
    run_for_ms(200);
    guard
}
#[test]
fn requests_about_the_lights_never_delay_the_stick() {
    let _g = ride_with_telemetry();
    let from = now_ms();
    lights_set_read_interval(1000);
    run_for_ms(60);
    let (_, request) = light_requests(from)[0].clone();
    assert_eq!(request[1..], [0; 5]);
    let answer = [&[169, REM_LIGHTS], &SECRET.to_be_bytes()[..], &[request[0], 4, 80, 30, 20, 100]].concat();
    espnow::receive(&BOARD, &answer, 6, -50);
    run_for_ms(20);
    assert!(lights_view().is_some_and(|lights| lights.riding == 80));

    // The packets of a stick at rest keep their rhythm, and at most ten changes a second fit between them.
    fake::exec::spawn(async {
        for riding in (0..100).cycle() {
            lights_change(&LightsChange { mask: RIDING, riding, ..Default::default() });
            delay_ticks(10).await;
        }
    });
    let from = now_ms();
    run_for_ms(1000);
    let at_rest = frames(from);
    assert_eq!(at_rest.len(), 10);
    assert!(at_rest.windows(2).all(|f| f[1].0 - f[0].0 == 100), "{at_rest:?}");
    let requests = light_requests(from);
    assert!((8..=10).contains(&requests.len()), "{requests:?}");
    assert!(requests.windows(2).all(|r| r[1].0 - r[0].0 >= 100), "{requests:?}");

    // A moving stick has every pass for itself.
    adc::read_with(Box::new(|pin| Ok(if pin == Y { 2100 + 18 * (now_ms() % 100) as i32 } else { MIDDLE })));
    run_for_ms(40);
    let from = now_ms();
    run_for_ms(400);
    let moving = frames(from);
    assert!(moving.len() >= 19 && moving.windows(2).all(|f| f[1].0 - f[0].0 == 20), "{moving:?}");
    assert_eq!(light_requests(from), []);
}

/// Answers like a board with a BMS of 50 cells: 4.000 V, and the cell number in mV on top.
async fn bms_with_50_cells(answered: &'static Critical<i64>) {
    loop {
        let now = now_ms();
        for (_, request) in requests(REM_GET_BMS, answered.get()).into_iter().filter(|r| r.0 < now) {
            let secret = SECRET.to_be_bytes();
            let answer = if request[0] == 255 {
                let summary = [50, 1, 80, 0x4E, 0x20, 0, 0, 0x0F, 0xA0, 0x0F, 0xD1, 30, 30];
                [&[169, REM_BMS_SUMMARY], &secret[..], &summary].concat()
            } else {
                let cells = (request[0]..50.min(request[0] + 24)).flat_map(|i| (4000 + u16::from(i)).to_be_bytes());
                [&[169, REM_BMS_CELLS], &secret[..], &[request[0]]].concat().into_iter().chain(cells).collect()
            };
            espnow::receive(&BOARD, &answer, 6, -50);
        }
        answered.set(now - 1);
        delay_ticks(5).await;
    }
}
#[test]
fn requests_about_the_bms_never_delay_the_stick() {
    let _g = ride_with_telemetry();
    static ANSWERED: Critical<i64> = Critical::new(0);
    ANSWERED.set(now_ms());
    fake::exec::spawn(bms_with_50_cells(&ANSWERED));
    let from = now_ms();
    // More than any page asks for: both at once.
    lights_set_read_interval(1000);
    bms_set_reads(1000, true);
    run_for_ms(3000);
    let view = bms_view().unwrap();
    assert!((0..50).all(|i| view.cells[i] == 4000 + i as u16) && !view.old, "{view:?}");

    // At rest the stick keeps its rhythm, and there is one packet at a time.
    let at_rest = frames(from);
    assert!(at_rest.windows(2).all(|f| f[1].0 - f[0].0 == 100), "{at_rest:?}");
    let bms = requests(REM_GET_BMS, from);
    assert!(bms.iter().map(|r| r.1[0]).take(8).eq([255, 0, 24, 48, 255, 0, 24, 48]), "{bms:?}");
    let mut times: Vec<_> = at_rest.iter().map(|f| f.0).collect();
    times.extend(bms.iter().chain(&light_requests(from)).map(|r| r.0));
    let count = times.len();
    times.sort();
    times.dedup();
    assert_eq!(times.len(), count, "two packets in one pass");

    // Each step of the stick goes out at once, also if a request is due in the same pass.
    for step in 0..150 {
        let (y, wanted) = if step % 2 == 0 { (3900, 1.0) } else { (100, -1.0) };
        let from = now_ms();
        stick(MIDDLE, y);
        run_for_ms(37 + step % 60);
        let first = frames(from).into_iter().find(|f| f.1.0 == wanted).unwrap_or_else(|| panic!("step {step}"));
        assert!(first.0 - from <= LATEST_MS, "step {step}: {} ms", first.0 - from);
    }
    assert!(requests(REM_GET_BMS, from).len() > bms.len() + 20, "nothing was asked meanwhile");

    // A moving stick has every pass for itself.
    adc::read_with(Box::new(|pin| Ok(if pin == Y { 2100 + 18 * (now_ms() % 100) as i32 } else { MIDDLE })));
    run_for_ms(40);
    let from = now_ms();
    run_for_ms(1500);
    let moving = frames(from);
    assert!(moving.windows(2).all(|f| f[1].0 - f[0].0 == 20), "{moving:?}");
    assert_eq!(requests(REM_GET_BMS, from), []);
}
#[test]
fn the_longest_packet_of_the_bms_fits_into_the_queue() {
    for kind in [CommsType::Espnow, CommsType::Ble] {
        let mut packet = [0; 80];
        let len = comms_write_headers(&mut packet, &[REM_BMS_CELLS; 6 + 2 * 24], kind);
        assert_eq!(CommsEvent::new(&BOARD, &packet[..len], 6, -50).data(), &packet[..len]);
    }
}
