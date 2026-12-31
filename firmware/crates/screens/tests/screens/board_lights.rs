//! The Board lights page with a board that answers, by touch and by stick.
use super::support::*;
use pm_board::{HOR_RES, VER_RES};
use pm_control::{connection::*, receiver::receiver_start, stats::stats_publish_board, transmitter::transmitter_start};
use pm_core::protocol::{command::*, lights::*};
use pm_hal::{fake, time::now_ms};
use pm_ui::{
    Screen,
    slint::{
        ComponentHandle, LogicalPosition,
        platform::{Key, PointerEventButton, WindowEvent},
    },
};

const READY: u8 = SET_UP | HAS_HIGH_BEAM;

struct Board {
    app: App,
    /// Flags, riding, idle and maximum brightness.
    lights: [u8; 4],
    answers: bool,
    /// The masks of all changes.
    changes: Vec<u8>,
}
impl Board {
    /// The open page of a connected remote.
    fn new(lights: [u8; 4], answers: bool) -> Board {
        let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
        receiver_start().unwrap();
        transmitter_start().unwrap();
        connection_update_state(ConnectionState::Connected);
        app.open(Screen::BoardLights);
        let mut board = Board { app, lights, answers, changes: vec![] };
        assert_eq!(board.message(), "Reading...");
        board.run(600);
        board
    }
    fn run(&mut self, ms: i64) {
        for _ in 0..ms / 20 {
            stats_publish_board(&Default::default(), now_ms());
            self.app.ui.advance_ms(20);
            for packet in core::mem::take(&mut *SENT.lock().unwrap()) {
                if packet[0] == REM_SET_LIGHTS && self.answers {
                    self.answer(&packet);
                }
            }
        }
    }
    fn answer(&mut self, packet: &[u8]) {
        let &[_, a, b, c, d, sequence, mask, values, riding, idle] = packet else { panic!("{packet:?}") };
        let lights = &mut self.lights;
        lights[0] = lights[0] & !(mask & 3) | values & mask & 3;
        lights[1] = if mask & RIDING != 0 { riding } else { lights[1] };
        lights[2] = if mask & IDLE != 0 { idle } else { lights[2] };
        self.changes.extend((mask != 0).then_some(mask));
        let answer = [&[169, REM_LIGHTS, d, c, b, a, sequence][..], &self.lights].concat();
        RECV.get().unwrap()(&board(0x11, 6).mac, &answer, 6, -50);
    }
    fn message(&self) -> String {
        self.app.state().get_board_lights_message().into()
    }
    /// Lights, high beam, riding and idle brightness on the page.
    fn shown(&self) -> (bool, bool, f32, f32) {
        let s = self.app.state();
        (s.get_board_lights_on(), s.get_high_beam_on(), s.get_riding_brightness(), s.get_idle_brightness())
    }
    fn key(&mut self, key: Key) {
        self.app.ui.key(key);
        self.run(200);
    }
    fn pointer(&mut self, x: f32, y: f32, down: Option<bool>) {
        let position = LogicalPosition::new(x * scale(), y * scale());
        let button = PointerEventButton::Left;
        self.app.ui.window().window().dispatch_event(match down {
            Some(true) => WindowEvent::PointerPressed { position, button },
            Some(false) => WindowEvent::PointerReleased { position, button },
            None => WindowEvent::PointerMoved { position },
        });
        self.run(120);
    }
    fn tap(&mut self, x: f32, y: f32) {
        self.pointer(x, y, Some(true));
        self.pointer(x, y, Some(false));
    }
}
fn scale() -> f32 {
    HOR_RES.min(VER_RES) as f32 / 240.0
}
// Places on the page, for a panel of 240 pixels.
const SWITCHES: f32 = 180.0;
const LIGHTS_ROW: f32 = 66.0;
const HIGH_BEAM_ROW: f32 = 110.0;
const RIDING_SLIDER: f32 = 175.0;

#[test]
fn everything_can_be_changed_by_touch() {
    let _g = fake::start();
    let mut b = Board::new([READY, 80, 30, 100], true);
    assert_eq!((b.message().as_str(), b.shown()), ("", (false, false, 80.0, 30.0)));
    b.tap(SWITCHES, LIGHTS_ROW);
    assert_eq!(b.lights, [READY | ON, 80, 30, 100]);
    b.tap(SWITCHES, HIGH_BEAM_ROW);
    assert_eq!(b.lights, [READY | ON | HIGH_BEAM, 80, 30, 100]);
    b.tap(SWITCHES, LIGHTS_ROW);
    assert_eq!(b.shown(), (false, true, 80.0, 30.0));
    assert_eq!(b.changes, [1, 2, 1]);

    b.pointer(150.0, RIDING_SLIDER, Some(true));
    b.pointer(130.0, RIDING_SLIDER, None);
    b.pointer(110.0, RIDING_SLIDER, None);
    let held = b.lights[1];
    assert!((40..70).contains(&held), "{held}");
    // Somebody else changes it: the slider stays under the finger, the rest follows.
    (b.lights[0], b.lights[1]) = (READY | ON, 5);
    b.run(1200);
    assert_eq!((b.shown().0, b.shown().2.round() as u8), (true, held));
    b.pointer(110.0, RIDING_SLIDER, Some(false));
    b.run(1200);
    assert_eq!(b.shown(), (true, false, 5.0, 30.0));
    assert!(b.changes[3..].iter().all(|mask| *mask == RIDING), "{:?}", b.changes);
}

#[test]
fn everything_can_be_changed_by_stick() {
    let _g = fake::start();
    let mut b = Board::new([READY, 80, 30, 100], true);
    b.key(Key::Return); // Only shows the mark.
    assert_eq!(b.changes, []);
    b.key(Key::Return);
    b.key(Key::Tab);
    b.key(Key::Return);
    assert_eq!(b.lights, [READY | ON | HIGH_BEAM, 80, 30, 100]);
    b.key(Key::Tab);
    b.key(Key::Return);
    b.key(Key::Backtab);
    b.key(Key::Backtab);
    assert_eq!(b.lights[1], 90);
    b.key(Key::Return);
    b.key(Key::Tab);
    b.key(Key::Tab); // The way ends here.
    b.key(Key::Return);
    b.key(Key::Tab);
    assert_eq!(b.lights, [READY | ON | HIGH_BEAM, 90, 25, 100]);
    b.key(Key::Escape); // ends the change
    b.app.assert_screen(Screen::BoardLights);
    b.app.ui.key(Key::Escape);
    b.app.assert_screen(Screen::Menu);
    b.changes.clear();
    SENT.lock().unwrap().clear();
    b.run(3000);
    assert!(b.changes.is_empty());
}

#[test]
fn an_unanswered_change_goes_back() {
    let _g = fake::start();
    let mut b = Board::new([READY, 80, 30, 100], true);
    b.answers = false;
    b.tap(SWITCHES, LIGHTS_ROW);
    assert!(b.shown().0);
    b.run(700);
    assert!(!b.shown().0);
}

#[test]
fn without_lights_the_page_says_why() {
    let _g = fake::start();
    let mut b = Board::new([0, 80, 30, 100], true);
    assert_eq!(b.message(), "No lights set up");
    b.key(Key::Return);
    b.key(Key::Return); // Only the arrow is there.
    b.app.assert_screen(Screen::Menu);
    connection_update_state(ConnectionState::Reconnecting);
    b.app.open(Screen::BoardLights);
    assert_eq!(b.message(), "No board connected");
    b.answers = false;
    connection_update_state(ConnectionState::Connected);
    b.run(200);
    assert_eq!(b.message(), "Reading...");
    b.run(3000);
    assert_eq!(b.message(), "Update Float Accessories");
    b.answers = true;
    b.lights[0] = SET_UP;
    b.run(1200);
    assert_eq!((b.message().as_str(), b.app.state().get_high_beam_supported()), ("", false));
    // The controls get the mark that was on the arrow.
    b.key(Key::Return);
    b.key(Key::Return);
    assert_eq!(b.changes, [ON]);
}

#[test]
fn refloat_keeps_the_brightness() {
    let _g = fake::start();
    let mut b = Board::new([READY | REFLOAT_BRIGHTNESS, 80, 30, 50], true);
    assert_eq!(b.shown(), (false, false, 50.0, 30.0), "never above the maximum");
    b.key(Key::Return);
    for _ in 0..4 {
        b.key(Key::Tab); // The high beam is the last one.
    }
    b.key(Key::Return);
    assert_eq!(b.changes, [HIGH_BEAM]);
    let y = RIDING_SLIDER + 20.0; // below the note
    b.pointer(150.0, y, Some(true));
    b.pointer(110.0, y, None);
    b.pointer(110.0, y, Some(false));
    assert_eq!(b.changes.len(), 1);
}
