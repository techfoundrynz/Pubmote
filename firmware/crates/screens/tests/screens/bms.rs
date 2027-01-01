//! The BMS of a board that answers: the battery value on the Stats page, and the BMS page by touch and by stick.
use super::support::*;
use pm_board::{HOR_RES, UI_SHAPE, VER_RES};
use pm_control::{connection::*, receiver::receiver_start, stats::*, transmitter::transmitter_start};
use pm_core::{
    protocol::{command::*, *},
    telemetry_types::{BoardState, BoardTelemetry},
};
use pm_hal::{fake, time::now_ms};
use pm_settings::{state::*, types::*};
use pm_ui::{
    BmsCell, Haptics, Screen,
    slint::{
        ComponentHandle, LogicalPosition,
        platform::{Key, PointerEventButton, WindowEvent},
    },
};
use std::{cell::RefCell, rc::Rc};

const FRESH: u8 = bms::FRESH | bms::CURRENT_KNOWN;

struct Board {
    app: App,
    summary: BoardBms,
    /// In mV. Bit 15 is set for a cell that is balancing.
    cells: Vec<u16>,
    answers: bool,
    /// Requests for the cells from this one on get no answer.
    lost: Option<u8>,
    /// Of the telemetry.
    state: BoardState,
    /// The first cell of each request, or 255.
    requests: Vec<u8>,
}
impl Board {
    /// The Stats page of a connected remote, and a BMS with this many equal cells.
    fn new(cells: u8) -> Board {
        Board::start(cells, true)
    }
    fn start(cells: u8, answers: bool) -> Board {
        let app = App::with(|s| pair(s, &[board(0x11, 6)], 0));
        receiver_start().unwrap();
        transmitter_start().unwrap();
        connection_update_state(ConnectionState::Connected);
        app.open(Screen::Stats);
        SENT.lock().unwrap().clear();
        let summary = BoardBms {
            cells,
            flags: FRESH,
            charge: 64,
            voltage: 390 * i16::from(cells),
            current: -32,
            lowest: 3900,
            highest: 3900,
            cell_temperature: 31,
            temperature: 28,
        };
        let state = BoardState::StopSwitchFull;
        let cells = vec![3900; cells.into()];
        let mut board = Board { app, summary, cells, answers, lost: None, state, requests: vec![] };
        board.run(600);
        board
    }
    fn open(cells: u8) -> Board {
        let mut board = Board::new(cells);
        board.app.open(Screen::Bms);
        board.run(600);
        board
    }
    fn run(&mut self, ms: i64) {
        for _ in 0..ms / 20 {
            stats_publish_board(&BoardTelemetry { state: self.state as i32, ..Default::default() }, now_ms());
            stats_update();
            self.app.ui.advance_ms(20);
            for packet in core::mem::take(&mut *SENT.lock().unwrap()) {
                if packet[0] == REM_GET_BMS {
                    self.requests.push(packet[5]);
                    if self.answers && self.lost != Some(packet[5]) {
                        self.answer(&packet);
                    }
                }
            }
        }
    }
    fn answer(&self, packet: &[u8]) {
        let &[_, a, b, c, d, from] = packet else { panic!("{packet:?}") };
        let s = &self.summary;
        let answer = if from == BMS_SUMMARY {
            let values = [s.voltage, s.current, s.lowest, s.highest].map(i16::to_be_bytes);
            let ends = [s.cell_temperature as u8, s.temperature as u8];
            [&[169, REM_BMS_SUMMARY, d, c, b, a, s.cells, s.flags, s.charge], values.as_flattened(), &ends].concat()
        } else {
            let cells: Vec<_> = self.cells.iter().skip(from.into()).take(24).map(|cell| cell.to_be_bytes()).collect();
            [&[169, REM_BMS_CELLS, d, c, b, a, from], cells.as_flattened()].concat()
        };
        RECV.get().unwrap()(&board(0x11, 6).mac, &answer, 6, -50);
    }
    fn requests_in(&mut self, ms: i64) -> Vec<u8> {
        self.requests.clear();
        self.run(ms);
        core::mem::take(&mut self.requests)
    }
    fn message(&self) -> String {
        self.app.state().get_bms_message().into()
    }
    fn cells(&self) -> Vec<BmsCell> {
        rows(self.app.state().get_bms_cells())
    }
    /// The numbers of the cells with a mark: lowest, highest, balancing, warning.
    fn marks(&self) -> [Vec<usize>; 4] {
        let cells = self.cells();
        let marks: [fn(&BmsCell) -> bool; 4] = [|c| c.lowest, |c| c.highest, |c| c.balancing, |c| c.warning];
        marks.map(|mark| cells.iter().enumerate().filter(|(_, c)| mark(c)).map(|(i, _)| i + 1).collect())
    }
    /// All rows below the two large values. `!` marks a warning.
    fn rows(&self) -> Vec<String> {
        let row = |r: pm_ui::BmsRow| format!("{}: {}{}", r.label, r.value, if r.warning { " !" } else { "" });
        rows(self.app.state().get_bms_rows()).into_iter().map(row).collect()
    }
    fn battery(&self) -> String {
        self.app.state().get_board_battery().into()
    }
    fn key(&mut self, key: Key) {
        self.app.ui.key(key);
        self.run(200);
    }
    fn pointer(&mut self, (x, y): (f32, f32), down: Option<bool>) {
        let position = LogicalPosition::new(x * scale(), y * scale());
        let button = PointerEventButton::Left;
        self.app.ui.window().window().dispatch_event(match down {
            Some(true) => WindowEvent::PointerPressed { position, button },
            Some(false) => WindowEvent::PointerReleased { position, button },
            None => WindowEvent::PointerMoved { position },
        });
        self.run(20);
    }
    fn hold(&mut self, at: (f32, f32), ms: i64) {
        self.pointer(at, Some(true));
        self.run(ms - 20);
        self.pointer(at, Some(false));
    }
    fn tap(&mut self, at: (f32, f32)) {
        self.hold(at, 100);
    }
    /// A finger that moves by this much, and rests before it lifts.
    fn drag(&mut self, (x, y): (f32, f32), by: f32) {
        self.pointer((x, y), Some(true));
        for step in 1..=10 {
            self.pointer((x, y + by * step as f32 / 10.0), None);
        }
        self.run(300);
        self.pointer((x, y + by), Some(false));
    }
}
fn scale() -> f32 {
    HOR_RES.min(VER_RES) as f32 / 240.0
}
/// The middle of the battery value, for a panel of 240 pixels.
const BATTERY: (f32, f32) = if UI_SHAPE == 1 { (193.0, 263.0) } else { (144.0, 175.0) };
/// The other value, and the free space around the battery that belongs to it.
const OTHER: (f32, f32) = if UI_SHAPE == 1 { (193.0, 243.0) } else { (95.0, 175.0) };
const AROUND: [(f32, f32); 3] = if UI_SHAPE == 1 {
    [(158.0, 263.0), (235.0, 260.0), (193.0, 285.0)]
} else {
    [(125.0, 160.0), (180.0, 160.0), (175.0, 192.0)]
};

#[test]
fn a_tap_switches_the_value_and_a_hold_opens_the_page() {
    let _g = fake::start();
    let mut b = Board::new(20);
    for at in AROUND.into_iter().chain([BATTERY]) {
        let shown = b.battery();
        b.tap(at);
        assert_ne!(b.battery(), shown);
        b.hold(at, 500);
        assert_eq!(b.battery(), shown);
        b.app.assert_screen(Screen::Stats);
        b.hold(at, 700);
        assert_eq!(b.battery(), shown);
        b.app.assert_screen(Screen::Bms);
        b.run(400);
        b.key(Key::Escape);
        b.app.assert_screen(Screen::Stats);
        b.run(400);
    }
    let label = b.app.state().get_secondary_stat_left_label();
    b.tap(OTHER);
    assert_ne!(b.app.state().get_secondary_stat_left_label(), label);
    b.app.assert_screen(Screen::Stats);
}

/// The page opens below the finger. Whatever the finger does then is not for this page.
#[test]
fn the_finger_that_opened_the_page_does_nothing_on_it() {
    let _g = fake::start();
    let mut b = Board::new(50);
    b.app.open(Screen::Bms);
    b.run(2000);
    let slide = |b: &mut Board, at: &dyn Fn(usize) -> Option<(f32, f32)>| {
        let mut frames = vec![];
        for step in 0..40 {
            if let Some(at) = at(step) {
                b.pointer(at, None);
            } else {
                b.run(20);
            }
            frames.push(b.app.ui.render());
        }
        frames
    };
    b.app.open(Screen::Stats);
    b.run(1000);
    b.app.state().set_screen(Screen::Bms);
    let calm = slide(&mut b, &|_| None);
    const ARROW: (f32, f32) = if UI_SHAPE == 1 { (28.0, 18.0) } else { (59.0, 24.0) };
    // Lifts on the arrow, after a scroll, and at once.
    for (end, steps) in [(ARROW, 40), ((BATTERY.0, 60.0), 40), (BATTERY, 0)] {
        b.app.open(Screen::Stats);
        b.run(1000);
        b.pointer(BATTERY, Some(true));
        while b.app.state().get_screen() == Screen::Stats {
            b.run(20);
        }
        let way = |step: usize| {
            let part = step as f32 / 39.0;
            (steps > step).then_some((BATTERY.0 + (end.0 - BATTERY.0) * part, BATTERY.1 + (end.1 - BATTERY.1) * part))
        };
        if steps == 0 {
            let position = LogicalPosition::new(end.0 * scale(), end.1 * scale());
            let up = WindowEvent::PointerReleased { position, button: PointerEventButton::Left };
            b.app.ui.window().window().dispatch_event(up);
        }
        let frames = slide(&mut b, &way);
        let different = frames.iter().zip(&calm).position(|(a, b)| a.differences(b) > 0);
        assert_eq!(different, None, "the slide, {end:?}");
        if steps > 0 {
            b.pointer(end, Some(false));
        }
        b.run(1000);
        b.app.assert_screen(Screen::Bms);
        assert_eq!(b.app.ui.render().differences(&calm[39]), 0, "at rest, {end:?}");
    }
    // The next touch works.
    b.tap(ARROW);
    b.app.assert_screen(Screen::Stats);
}

#[test]
fn without_a_bms_a_hold_does_nothing() {
    let _g = fake::start();
    let mut b = Board::new(0);
    let nothing = |b: &mut Board, what: &str| {
        let shown = b.battery();
        b.hold(BATTERY, 1000);
        assert_eq!(b.battery(), shown, "{what}");
        b.app.assert_screen(Screen::Stats);
        b.tap(BATTERY);
        assert_ne!(b.battery(), shown, "{what}");
    };
    nothing(&mut b, "no BMS");
    // One appears, and is lost again.
    b.summary = BoardBms { cells: 20, flags: 0, ..b.summary };
    b.run(5000);
    nothing(&mut b, "old values");
    b.summary.flags = FRESH;
    b.run(5000);
    connection_update_state(ConnectionState::Reconnecting);
    b.app.ui.run_pending();
    nothing(&mut b, "not connected");
    drop(b);
    let mut b = Board::start(20, false);
    b.run(6000);
    nothing(&mut b, "old board");
}

#[test]
fn only_what_does_something_is_felt() {
    let _g = fake::start();
    let mut b = Board::new(50);
    let felt = Rc::new(RefCell::new(String::new()));
    let add = |letter: char| {
        let felt = felt.clone();
        move || felt.borrow_mut().push(letter)
    };
    let haptics = b.app.ui.window().global::<Haptics>();
    haptics.on_tap(add('t'));
    haptics.on_hold(add('h'));
    haptics.on_step(add('s'));
    b.tap(BATTERY);
    assert_eq!(felt.take(), "t");
    b.hold(BATTERY, 700);
    b.run(600);
    assert_eq!(felt.take(), "h");
    b.app.assert_screen(Screen::Bms);
    b.drag((120.0, 130.0), -60.0);
    assert_eq!(felt.take(), "");
    b.key(Key::Return);
    b.key(Key::Return);
    felt.take();
    (0..3).for_each(|_| b.key(Key::Tab));
    assert_eq!(felt.take(), "sss");
    (0..20).for_each(|_| b.key(Key::Tab));
    felt.take();
    b.key(Key::Tab);
    assert_eq!(felt.take(), "", "at the end");
    b.key(Key::Escape);
    b.app.open(Screen::Stats);
    b.summary = BoardBms::default();
    b.run(6000);
    felt.take();
    b.hold(BATTERY, 700);
    assert_eq!(felt.take(), "", "no BMS");
}

#[test]
fn a_swipe_that_starts_on_the_battery_drags_the_menu() {
    let _g = fake::start();
    let mut b = Board::new(20);
    let before = b.app.ui.render();
    b.pointer(BATTERY, Some(true));
    for step in 1..=10 {
        b.pointer((BATTERY.0, BATTERY.1 + 5.0 * step as f32), None);
    }
    assert!(b.app.ui.render().differences(&before) > HOR_RES as usize, "no menu under the finger");
    b.run(1000);
    b.pointer((BATTERY.0, BATTERY.1 + 50.0), Some(false));
    assert_eq!(b.battery(), "0%");
    // The smallest panel has too little room below the value for a whole swipe.
    b.app.assert_screen(if scale() > 1.2 { Screen::Menu } else { Screen::Stats });
}

#[test]
fn only_pages_with_the_bms_ask_and_an_old_board_is_left_alone() {
    let _g = fake::start();
    let mut b = Board::new(50);
    assert_eq!(b.requests, [255]);
    assert_eq!(b.requests_in(10_000), [255; 2]);
    b.app.open(Screen::Bms);
    assert_eq!(b.requests_in(10_000), [255, 0, 24, 48].repeat(10));
    b.app.open(Screen::BoardLights);
    assert_eq!(b.requests_in(10_000), []);
    drop(b);

    let mut b = Board::start(20, false);
    b.run(10_000);
    assert_eq!(b.requests, [255; 5]);
    b.app.open(Screen::Menu);
    b.app.open(Screen::Stats);
    assert_eq!(b.requests_in(10_000), []);
    connection_update_state(ConnectionState::Reconnecting);
    connection_update_state(ConnectionState::Connected);
    assert_eq!(b.requests_in(10_000), [255; 5]);
}

/// The way to the last cells and back, for the smallest and the largest pack.
#[test]
fn the_page_scrolls_by_touch_and_by_stick() {
    let _g = fake::start();
    for (cells, parts) in [(15, &[0][..]), (50, &[0, 24, 48])] {
        let mut b = Board::open(cells);
        let top = b.app.ui.render();
        for stick in [false, true] {
            if stick {
                b.key(Key::Return); // Only shows the mark.
                b.key(Key::Return);
            }
            let moves = |b: &mut Board, up: bool| {
                let mut last = b.app.ui.render();
                for count in 0.. {
                    if stick {
                        b.key(if up { Key::Backtab } else { Key::Tab });
                    } else {
                        b.drag((120.0, 130.0), if up { 60.0 } else { -60.0 });
                    }
                    b.run(600);
                    let now = b.app.ui.render();
                    if now.differences(&last) == 0 {
                        return count;
                    }
                    last = now;
                }
                unreachable!()
            };
            let steps = moves(&mut b, false);
            // These strokes of the finger stop before it lifts. A swipe goes further.
            let most = if stick { 12 } else { 22 };
            assert!((2..=most).contains(&steps), "{steps} steps for {cells} cells");
            let mut round = b.requests_in(1000);
            round.sort();
            assert_eq!(round, [parts, &[255]].concat());
            // The last row of cells is clear of the edge.
            let end = b.app.ui.render();
            let last = b.cells.len() - 1;
            b.cells[last] = 4111;
            b.run(1200);
            let now = b.app.ui.render();
            let place = (0..end.pixels.len()).filter(|&i| now.pixels[i] != end.pixels[i]);
            let place: Vec<_> = place.map(|i| (i / end.width) as f32 / scale()).collect();
            assert!(!place.is_empty() && place.iter().all(|y| *y < VER_RES as f32 / scale() - 15.0), "{place:?}");
            b.cells[last] = 3900;
            assert_eq!(moves(&mut b, true), steps);
        }
        b.key(Key::Escape); // Ends the scrolling.
        b.app.assert_screen(Screen::Bms);
        b.key(Key::Backtab);
        b.key(Key::Return); // The arrow.
        b.app.assert_screen(Screen::Stats);
        assert!(top.differences(&b.app.ui.render()) > 0);
    }
}

#[test]
fn all_values_are_shown() {
    let _g = fake::start();
    let mut b = Board::open(20);
    let state = |b: &Board| {
        let s = b.app.state();
        (s.get_bms_charge().to_string(), s.get_bms_voltage().to_string(), s.get_bms_old())
    };
    assert_eq!((b.message().as_str(), state(&b)), ("", ("64%".into(), "78.00 V".into(), false)));
    let normal = [
        "Lowest cell: 3.900 V",
        "Highest cell: 3.900 V",
        "Difference: 0 mV",
        "Charging: 3.2 A",
        "Hottest cell: 31 C",
        "BMS temperature: 28 C",
        "Balancing: No",
    ];
    assert_eq!(b.rows(), normal);
    assert_eq!(b.app.state().get_bms_faults(), "");
    for (current, row) in
        [(-1, "Charging: 0.1 A"), (0, "Current: 0.0 A"), (1, "Current: 0.1 A"), (125, "Current: 12.5 A")]
    {
        b.summary.current = current;
        b.run(1200);
        assert_eq!(b.rows()[3], row);
    }
    b.summary.current = -32;

    b.summary = BoardBms {
        cells: 50,
        flags: bms::FRESH | bms::BALANCING | bms::TEMPERATURE_FAULT | bms::EMPTY | bms::OVERCHARGED,
        charge: 100,
        voltage: 21_000,
        lowest: 2699,
        highest: 4301,
        cell_temperature: 46,
        temperature: 61,
        ..b.summary
    };
    b.run(1200);
    assert_eq!(state(&b), ("100%".into(), "210.00 V".into(), false));
    let warnings = [
        "Lowest cell: 2.699 V !",
        "Highest cell: 4.301 V !",
        "Difference: 1602 mV !",
        "Current: -",
        "Hottest cell: 46 C !",
        "BMS temperature: 61 C !",
        "Balancing: Yes",
    ];
    assert_eq!(b.rows(), warnings);
    assert_eq!(b.app.state().get_bms_faults(), "Too hot or cold !\nEmpty !\nOvercharged !");

    // The cells differ under load, so that is only a warning at rest.
    b.state = BoardState::Running;
    (b.summary.flags, b.summary.lowest, b.summary.highest) = (FRESH, 3500, 3701);
    (b.summary.cell_temperature, b.summary.temperature) = (-1, BMS_UNKNOWN);
    b.run(1200);
    let rows = b.rows();
    assert_eq!([&*rows[2], &*rows[4], &*rows[5]], ["Difference: 201 mV", "Hottest cell: -1 C !", "BMS temperature: -"]);
    b.state = BoardState::StopSwitchFull;
    b.summary.cell_temperature = BMS_UNKNOWN;
    settings_set_temp_units(TempUnits::Fahrenheit);
    b.summary.temperature = -10;
    b.run(1200);
    let rows = b.rows();
    assert_eq!([&*rows[2], &*rows[4], &*rows[5]], ["Difference: 201 mV !", "Hottest cell: -", "BMS temperature: 14 F"]);
}

#[test]
fn one_cell_is_the_lowest_and_one_the_highest_of_all_parts() {
    let _g = fake::start();
    for count in [15, 20, 32, 50] {
        let mut b = Board::open(count);
        assert_eq!(b.cells().len(), count as usize);
        assert_eq!(b.marks(), [const { vec![] }; 4], "all are equal");
        let last = b.cells.len();
        // In every part once.
        for low in [1, 14, last.min(25), last] {
            b.cells = vec![3900; last];
            b.cells[low - 1] = 3850;
            let high = if low == 1 { last } else { 1 };
            b.cells[high - 1] = 3950 | 0x8000;
            b.run(1200);
            assert_eq!(b.marks(), [vec![low], vec![high], vec![high], vec![]], "{count} cells");
            let rows = b.rows();
            assert!(rows[0].starts_with(&format!("Lowest cell {low}:")), "{rows:?}");
            assert!(rows[1].starts_with(&format!("Highest cell {high}:")), "{rows:?}");
        }
        b.cells = vec![3900 | 0x8000; last];
        (b.cells[1], b.cells[2], b.cells[3], b.cells[4]) = (2699, 2699, 4301, 4301);
        b.run(1200);
        let [lowest, highest, balancing, warning] = b.marks();
        assert_eq!((lowest, highest, balancing.len(), warning), (vec![2], vec![4], last - 4, vec![2, 3, 4, 5]));
        assert_eq!(b.cells()[1].voltage, 2.699);
    }
}

#[test]
fn the_bars_show_the_differences() {
    let _g = fake::start();
    let mut b = Board::open(20);
    let mut levels = |cells: [u16; 3]| {
        b.cells = vec![cells[1]; 20];
        (b.cells[0], b.cells[19]) = (cells[0], cells[2]);
        b.run(1200);
        [0, 1, 19].map(|i| (b.cells()[i].level * 1000.0).round())
    };
    // 5 mV are no problem and do not look like one.
    assert_eq!(levels([3898, 3900, 3903]), [488.0, 498.0, 513.0]);
    assert_eq!(levels([3800, 3900, 4000]), [100.0, 500.0, 900.0]);
    assert_eq!(levels([2600, 3900, 4000]), [100.0, 843.0, 900.0]);
}

#[test]
fn a_lost_part_keeps_its_old_values() {
    let _g = fake::start();
    let mut b = Board::new(50);
    b.lost = Some(48);
    b.app.open(Screen::Bms);
    b.run(600);
    b.cells[30] = 3850;
    b.run(1200);
    let voltages = |b: &Board| [30, 47, 48, 49].map(|i| b.cells()[i].voltage);
    assert_eq!(voltages(&b), [3.85, 3.9, -1.0, -1.0]);
    assert_eq!(b.marks(), [const { vec![] }; 4], "the lowest one may be missing");
    b.lost = None;
    b.run(1200);
    assert_eq!((voltages(&b), &b.marks()[0][..]), ([3.85, 3.9, 3.9, 3.9], &[31][..]));
    b.lost = Some(24);
    b.cells = vec![3800; 50];
    b.run(1200);
    assert_eq!(voltages(&b), [3.85, 3.9, 3.8, 3.8]);
    assert_eq!(b.marks()[..2], [vec![1], vec![25]]);
}

#[test]
fn the_open_page_notices_a_lost_bms_and_a_lost_link() {
    let _g = fake::start();
    let mut b = Board::open(20);
    let shown = |b: &Board| (b.message(), b.app.state().get_bms_old(), b.cells().len(), b.rows()[0].clone());
    let values = |old| (String::new(), old, 20, "Lowest cell: 3.900 V".to_string());
    assert_eq!(shown(&b), values(false));
    b.summary.flags = 0;
    b.run(1200);
    assert_eq!(shown(&b), values(true));
    b.summary.flags = FRESH;
    b.run(1200);
    assert_eq!(shown(&b), values(false));
    let summary = core::mem::take(&mut b.summary); // No BMS any more.
    b.run(1200);
    assert_eq!(shown(&b), values(true));
    b.app.assert_screen(Screen::Bms);
    b.summary = summary;
    b.run(1200);
    assert_eq!(shown(&b), values(false));
    b.answers = false;
    b.run(2000);
    assert_eq!(shown(&b), values(false));
    b.run(2000);
    assert_eq!(shown(&b), values(true));
    b.answers = true;
    b.run(1200);
    assert_eq!(shown(&b), values(false));

    connection_update_state(ConnectionState::Reconnecting);
    b.app.ui.advance_ms(100);
    assert_eq!(b.message(), "No board connected");
    connection_update_state(ConnectionState::Connected);
    b.run(1200);
    assert_eq!(shown(&b), values(false));
    // Another board, without a BMS.
    connection_update_state(ConnectionState::Reconnecting);
    connection_update_state(ConnectionState::Connected);
    b.summary = BoardBms::default();
    b.run(1200);
    assert_eq!(b.message(), "No BMS found");
    b.key(Key::Return);
    b.key(Key::Return); // Only the arrow is there.
    b.app.assert_screen(Screen::Stats);
}
