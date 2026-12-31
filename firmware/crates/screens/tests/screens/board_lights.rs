//! The lights of a board that answers: the icon on the Stats page, and the Board lights page by touch and by stick.
use super::support::*;
use pm_board::{HOR_RES, VER_RES};
use pm_control::{connection::*, receiver::receiver_start, stats::*, transmitter::transmitter_start};
use pm_core::protocol::{command::*, lights::*};
use pm_hal::{fake, time::now_ms};
use pm_ui::{
    Screen,
    slint::{
        ComponentHandle, LogicalPosition, Rgb8Pixel,
        platform::{Key, PointerEventButton, WindowEvent},
    },
};

const READY: u8 = SET_UP | HAS_HIGH_BEAM;

struct Board {
    app: App,
    /// Flags, riding, idle, status bar and maximum brightness.
    lights: [u8; 5],
    answers: bool,
    /// The masks of all changes.
    changes: Vec<u8>,
    reads: usize,
}
impl Board {
    /// The Stats page of a connected remote.
    fn new(lights: [u8; 5], answers: bool) -> Board {
        let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
        receiver_start().unwrap();
        transmitter_start().unwrap();
        connection_update_state(ConnectionState::Connected);
        app.open(Screen::Stats);
        SENT.lock().unwrap().clear();
        let mut board = Board { app, lights, answers, changes: vec![], reads: 0 };
        board.run(600);
        board
    }
    fn open(lights: [u8; 5]) -> Board {
        let mut board = Board::new(lights, true);
        board.app.open(Screen::BoardLights);
        board.run(600);
        board
    }
    fn run(&mut self, ms: i64) {
        for _ in 0..ms / 20 {
            stats_publish_board(&Default::default(), now_ms());
            stats_update();
            self.app.ui.advance_ms(20);
            for packet in core::mem::take(&mut *SENT.lock().unwrap()) {
                if packet[0] == REM_SET_LIGHTS {
                    self.reads += (packet[6] == 0) as usize;
                    if self.answers {
                        self.answer(&packet);
                    }
                }
            }
        }
    }
    fn answer(&mut self, packet: &[u8]) {
        let &[_, a, b, c, d, sequence, mask, values, riding, idle, status] = packet else { panic!("{packet:?}") };
        let lights = &mut self.lights;
        lights[0] = lights[0] & !(mask & 3) | values & mask & 3;
        lights[1] = if mask & RIDING != 0 { riding } else { lights[1] };
        lights[2] = if mask & IDLE != 0 { idle } else { lights[2] };
        lights[3] = if mask & STATUS != 0 { status } else { lights[3] };
        self.changes.extend((mask != 0).then_some(mask));
        let answer = [&[169, REM_LIGHTS, d, c, b, a, sequence][..], &self.lights].concat();
        RECV.get().unwrap()(&board(0x11, 6).mac, &answer, 6, -50);
    }
    fn reads_in(&mut self, ms: i64) -> usize {
        self.reads = 0;
        self.run(ms);
        self.reads
    }
    /// The middle of the yellow icon. In the lower half, nothing else is yellow.
    fn icon(&self) -> (f32, f32) {
        let frame = self.app.ui.render();
        let (width, height) = (HOR_RES as usize, VER_RES as usize);
        let dots = (height / 2 * width..height * width).map(|i| (i % width, i / width));
        let (x, y): (Vec<_>, Vec<_>) = dots.filter(|&(x, y)| colour(frame.pixel(x, y)) == "yellow").unzip();
        let middle = |of: Vec<usize>| {
            let (low, high) = (of.iter().min().expect("no yellow icon"), of.iter().max().unwrap());
            (low + high) as f32 / 2.0 / scale()
        };
        (middle(x), middle(y))
    }
    fn colour_at(&self, (x, y): (f32, f32)) -> &'static str {
        colour(self.app.ui.render().pixel((x * scale()) as usize, (y * scale()) as usize))
    }
    fn message(&self) -> String {
        self.app.state().get_board_lights_message().into()
    }
    /// Lights, high beam, riding and idle brightness on the page.
    fn shown(&self) -> (bool, bool, f32, f32) {
        let s = self.app.state();
        (s.get_lights_on(), s.get_high_beam_on(), s.get_riding_brightness(), s.get_idle_brightness())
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
    /// Does not lift the finger.
    fn hold(&mut self, (x, y): (f32, f32), ms: i64) {
        self.pointer(x, y, Some(true));
        self.run(ms - 120);
    }
    fn tap(&mut self, x: f32, y: f32) {
        self.pointer(x, y, Some(true));
        self.pointer(x, y, Some(false));
    }
}
fn scale() -> f32 {
    HOR_RES.min(VER_RES) as f32 / 240.0
}
fn colour(pixel: Rgb8Pixel) -> &'static str {
    match (pixel.r, pixel.g, pixel.b) {
        (0, 0, 0) => "none",
        (200.., 150..=210, ..100) => "yellow",
        (140..=170, 140..=170, 140..=170) => "grey",
        _ => "other",
    }
}
// Places on the page, for a panel of 240 pixels.
const SWITCHES: f32 = 180.0;
const HIGH_BEAM_ROW: f32 = 66.0;
const RIDING_SLIDER: f32 = 131.0;

#[test]
fn the_icon_shows_the_lights_and_opens_the_page() {
    let _g = fake::start();
    let mut b = Board::new([READY | ON, 80, 30, 20, 100], true);
    let (x, y) = b.icon();
    b.tap(x, y - 24.0);
    b.app.assert_screen(Screen::Stats); // The values above keep their place.
    assert_eq!(b.changes, []);
    // Close to the icon is enough.
    for (dx, dy) in [(0.0, 0.0), (-12.0, -15.0), (20.0, 12.0)] {
        b.hold((x + dx, y + dy), 700);
        b.pointer(x + dx, y + dy, Some(false));
        b.app.assert_screen(Screen::BoardLights);
        b.run(400);
        b.key(Key::Escape);
        b.app.assert_screen(Screen::Stats);
        b.run(400);
    }
    // Another remote or app turns them off.
    b.lights[0] = READY;
    b.run(5000);
    assert_eq!(b.colour_at((x, y)), "grey");
    b.lights[0] = READY | ON;
    b.run(5000);
    assert_eq!(b.icon(), (x, y));

    connection_update_state(ConnectionState::Reconnecting);
    b.app.ui.advance_ms(20);
    assert_eq!(b.colour_at((x, y)), "none");
    b.lights[0] = ON | HAS_HIGH_BEAM; // Not set up.
    connection_update_state(ConnectionState::Connected);
    b.run(600);
    assert_eq!(b.colour_at((x, y)), "none");
}

#[test]
fn a_swipe_that_starts_on_the_icon_drags_the_menu() {
    let _g = fake::start();
    let mut b = Board::new([READY | ON, 80, 30, 20, 100], true);
    let (x, y) = b.icon();
    let (start, end) = (y - 15.0, VER_RES as f32 / scale() - 1.0);
    let before = b.app.ui.render();
    b.pointer(x, start, Some(true));
    for step in 1..=((end - start) / 4.0) as u8 {
        b.pointer(x, start + 4.0 * f32::from(step), None);
    }
    assert!(b.app.ui.render().differences(&before) > HOR_RES as usize, "no menu under the finger");
    b.run(1000);
    assert_eq!(b.changes, []);
    b.pointer(x, end, Some(false));
    // The smallest panel has too little room below the icon for a whole swipe.
    let enough = (end - start) * scale() > 55.0;
    b.app.assert_screen(if enough { Screen::Menu } else { Screen::Stats });
}

#[test]
fn only_pages_with_the_lights_ask_and_an_old_board_is_left_alone() {
    let _g = fake::start();
    let mut b = Board::new([READY | ON, 80, 30, 20, 100], true);
    let icon = b.icon();
    assert_eq!(b.reads_in(10_000), 2);
    b.app.open(Screen::BoardLights);
    assert_eq!(b.reads_in(10_000), 10);
    b.app.open(Screen::Menu);
    assert_eq!(b.reads_in(10_000), 0);
    drop(b);

    let mut b = Board::new([READY | ON, 80, 30, 20, 100], false);
    b.run(10_000);
    assert_eq!((b.reads, b.colour_at(icon)), (5, "none"));
    b.app.open(Screen::Menu);
    b.app.open(Screen::Stats);
    assert_eq!(b.reads_in(10_000), 0);
    connection_update_state(ConnectionState::Reconnecting);
    connection_update_state(ConnectionState::Connected);
    assert_eq!(b.reads_in(10_000), 5);
}

#[test]
fn everything_can_be_changed_by_touch() {
    let _g = fake::start();
    let mut b = Board::open([READY, 80, 30, 20, 100]);
    assert_eq!((b.message().as_str(), b.shown()), ("", (false, false, 80.0, 30.0)));
    b.tap(SWITCHES, HIGH_BEAM_ROW);
    assert_eq!(b.lights, [READY | HIGH_BEAM, 80, 30, 20, 100]);
    assert_eq!((b.shown(), &b.changes[..]), ((false, true, 80.0, 30.0), &[HIGH_BEAM][..]));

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
    assert!(b.changes[1..].iter().all(|mask| *mask == RIDING), "{:?}", b.changes);
}

#[test]
fn everything_can_be_changed_by_stick() {
    let _g = fake::start();
    let mut b = Board::open([READY, 80, 30, 20, 100]);
    b.key(Key::Return); // Only shows the mark.
    assert_eq!(b.changes, []);
    b.key(Key::Return);
    assert_eq!(b.lights, [READY | HIGH_BEAM, 80, 30, 20, 100]);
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
    assert_eq!(b.lights, [READY | HIGH_BEAM, 90, 25, 20, 100]);
    b.key(Key::Escape); // ends the change
    b.app.assert_screen(Screen::BoardLights);
    b.app.ui.key(Key::Escape);
    b.app.assert_screen(Screen::Stats);
}

#[test]
fn the_status_bar_has_the_last_slider() {
    let _g = fake::start();
    let mut b = Board::open([READY | HAS_STATUS_BAR, 80, 30, 20, 100]);
    for _ in 0..5 {
        b.key(Key::Tab); // The way ends at the status bar.
    }
    b.key(Key::Return);
    b.run(400);
    let before = b.app.ui.render();
    b.key(Key::Tab);
    assert_eq!((b.lights, &b.changes[..]), ([READY | HAS_STATUS_BAR, 80, 30, 15, 100], &[STATUS][..]));
    assert!(b.app.ui.render().differences(&before) > 0, "out of sight");
    // The board loses it: the idle brightness is the last one again.
    b.lights[0] = READY;
    b.run(1200);
    for _ in 0..5 {
        b.key(Key::Tab);
    }
    b.key(Key::Return);
    b.key(Key::Tab);
    assert_eq!(b.lights, [READY, 80, 25, 15, 100]);
}

#[test]
fn an_unanswered_change_goes_back() {
    let _g = fake::start();
    let mut b = Board::new([READY | ON, 80, 30, 20, 100], true);
    let icon = b.icon();
    b.answers = false;
    b.tap(icon.0, icon.1);
    assert_eq!(b.colour_at(icon), "grey");
    b.run(700);
    assert_eq!(b.colour_at(icon), "yellow");
}

#[test]
fn a_tap_on_the_icon_switches_the_lights() {
    let _g = fake::start();
    let mut b = Board::new([READY | ON, 80, 30, 20, 100], true);
    let icon = b.icon();
    b.tap(icon.0, icon.1);
    assert_eq!((&b.changes[..], b.lights[0], b.colour_at(icon)), (&[ON][..], READY, "grey"));
    b.tap(icon.0, icon.1);
    assert_eq!((&b.changes[..], b.lights[0], b.icon()), (&[ON, ON][..], READY | ON, icon));
    b.run(1000);
    b.app.assert_screen(Screen::Stats);
}

#[test]
fn the_page_opens_under_the_finger_and_ignores_it() {
    let _g = fake::start();
    // The finger rests, or moves during the slide or after it, and ends on each control.
    for (wait, end) in [
        (0, None),
        (0, Some((100.0, 20.0))),
        (0, Some((SWITCHES, HIGH_BEAM_ROW))),
        (100, Some((60.0, RIDING_SLIDER))),
        (1000, Some((60.0, RIDING_SLIDER))),
        (1000, Some((SWITCHES, HIGH_BEAM_ROW))),
        (1000, Some((100.0, 20.0))),
        (1000, Some((120.0, 235.0))),
    ] {
        let mut b = Board::new([READY | ON | HAS_STATUS_BAR, 80, 30, 20, 100], true);
        let (x, y) = b.icon();
        b.hold((x, y), 500);
        b.app.assert_screen(Screen::Stats);
        b.run(140);
        b.app.assert_screen(Screen::BoardLights);
        b.run(wait);
        let (to_x, to_y) = end.unwrap_or((x, y));
        for step in 1..=8 {
            let part = step as f32 / 8.0;
            b.pointer(x + (to_x - x) * part, y + (to_y - y) * part, None);
        }
        b.pointer(to_x, to_y, Some(false));
        b.run(1000);
        b.app.assert_screen(Screen::BoardLights);
        assert_eq!((&b.changes[..], b.lights), (&[][..], [READY | ON | HAS_STATUS_BAR, 80, 30, 20, 100]));
        // Exactly the page that a screen change shows, so nothing has moved. The next touch counts again.
        let shown = b.app.ui.render();
        b.app.open(Screen::Menu);
        b.app.open(Screen::BoardLights);
        b.run(1000);
        assert_eq!(shown.differences(&b.app.ui.render()), 0, "{wait} {end:?}");
        b.tap(SWITCHES, HIGH_BEAM_ROW);
        assert_eq!(b.changes, [HIGH_BEAM]);
    }
}

#[test]
fn a_lost_link_ends_the_hold() {
    let _g = fake::start();
    let mut b = Board::new([READY | ON, 80, 30, 20, 100], true);
    let (x, y) = b.icon();
    b.hold((x, y), 300);
    connection_update_state(ConnectionState::Reconnecting);
    b.run(700);
    b.pointer(x, y, Some(false));
    assert_eq!(b.changes, []);
    b.app.assert_screen(Screen::Stats);
}

#[test]
fn the_open_page_notices_a_lost_link_and_removed_lights() {
    let _g = fake::start();
    let mut b = Board::open([SET_UP | ON, 80, 30, 20, 100]);
    assert_eq!((b.message().as_str(), b.app.state().get_high_beam_supported()), ("", false));
    connection_update_state(ConnectionState::Reconnecting);
    b.app.ui.advance_ms(100);
    assert_eq!((b.message().as_str(), b.shown().0), ("No board connected", false));
    connection_update_state(ConnectionState::Connected);
    b.run(200);
    assert_eq!((b.message().as_str(), b.shown().0), ("", true));
    b.lights[0] = 0;
    b.run(1200);
    assert_eq!(b.message(), "No lights set up");
    b.key(Key::Return);
    b.key(Key::Return); // Only the arrow is there.
    b.app.assert_screen(Screen::Stats);
}

#[test]
fn refloat_keeps_the_brightness() {
    let _g = fake::start();
    let mut b = Board::open([READY | REFLOAT_BRIGHTNESS, 80, 30, 20, 50]);
    assert_eq!(b.shown(), (false, false, 50.0, 30.0), "never above the maximum");
    b.key(Key::Return);
    for _ in 0..4 {
        b.key(Key::Tab); // The high beam is the last one.
    }
    b.key(Key::Return);
    assert_eq!(b.changes, [HIGH_BEAM]);
    // The values have no sliders, so all of them fit on a round panel.
    for y in [RIDING_SLIDER, RIDING_SLIDER + 20.0] {
        b.pointer(150.0, y, Some(true));
        b.pointer(110.0, y, None);
        b.pointer(110.0, y, Some(false));
    }
    assert_eq!(b.changes.len(), 1);
    b.lights[0] = READY;
    b.run(1200);
    b.pointer(150.0, RIDING_SLIDER, Some(true));
    b.pointer(110.0, RIDING_SLIDER, None);
    b.pointer(110.0, RIDING_SLIDER, Some(false));
    assert!(b.changes.len() > 1);

    // Nothing to change is left: only the arrow takes the stick.
    b.lights[0] = SET_UP | REFLOAT_BRIGHTNESS;
    b.run(1200);
    b.changes.clear();
    b.key(Key::Tab);
    b.key(Key::Return);
    b.app.assert_screen(Screen::Stats);
    assert_eq!(b.changes, []);
}

#[test]
fn lights_of_refloat_have_no_brightness() {
    let _g = fake::start();
    let mut b = Board::open([READY | REFLOAT_BRIGHTNESS, 0, 0, 0, 0]);
    let frame = b.app.ui.render();
    let below = (HIGH_BEAM_ROW + 24.0) * scale();
    let (width, height) = (HOR_RES as usize, VER_RES as usize);
    let dots = (below as usize * width..height * width).filter(|i| colour(frame.pixel(i % width, i / width)) != "none");
    assert_eq!(dots.count(), 0);
    for _ in 0..3 {
        b.key(Key::Tab); // The high beam is the last one.
    }
    b.key(Key::Return);
    assert_eq!((b.lights[0], &b.changes[..]), (READY | REFLOAT_BRIGHTNESS | HIGH_BEAM, &[HIGH_BEAM][..]));
}
