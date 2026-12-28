//! Checks of the old simulator that need only the UI: `verify_boards_actions` and
//! `verify_display_test` in simulator/main.rs, and that every scenario draws.
use pm_screens::display::event_loop::fake::Ui;
use pm_board::{HOR_RES, VER_RES};
use pm_simulator::fixtures::{SCENARIOS, boards, model, open, render};
use pm_ui::{
    DisplayTouchPoint, PairedBoard, Screen, UiState,
    slint::{
        ComponentHandle, LogicalPosition,
        platform::{Key, PointerEventButton, WindowEvent},
    },
};
use std::{cell::RefCell, rc::Rc};

const W: f32 = HOR_RES as f32;
const H: f32 = VER_RES as f32;

fn scale() -> f32 {
    W.min(H) / 240.0
}
fn press(ui: &Ui, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    ui.window().window().dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
}
fn release(ui: &Ui, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    ui.window().window().dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
}

#[test]
fn boards_list_actions_by_touch() {
    let _g = pm_hal::fake::start();
    let ui = open();
    let board = |index: i32| PairedBoard {
        mac: format!("00:00:0{}", index + 1).into(),
        index,
        is_active: index == 0,
        is_ble: index == 1,
    };
    ui.state().set_paired_boards(model(vec![board(0), board(1)]));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let log = actions.clone();
    ui.state().on_select_board(move |index| log.borrow_mut().push(("select", index)));
    let log = actions.clone();
    ui.state().on_delete_board(move |index| log.borrow_mut().push(("delete", index)));
    ui.state().set_screen(Screen::Boards);
    ui.render();
    ui.advance_ms(600);
    ui.render();
    // Rows are 34px tall with 8px between them; an open board adds an actions row.
    let tap = |x: f32, row: u32| {
        let (x, y) = (W * x, (65.0 + row as f32 * 42.0) * scale());
        press(&ui, x, y);
        ui.advance_ms(50);
        release(&ui, x, y);
        ui.render();
    };
    let (connect, delete) = (0.35, 0.65);
    tap(0.5, 0);
    assert!(actions.borrow().is_empty(), "a tap must only open the actions");
    tap(connect, 1);
    assert_eq!(*actions.borrow(), [("select", 0)]);
    tap(delete, 1);
    assert_eq!(actions.borrow().last(), Some(&("delete", 0)));

    // A second tap closes the actions, so the other board moves back up.
    tap(0.5, 0);
    tap(0.5, 1);
    assert_eq!(actions.borrow().len(), 2);
    tap(delete, 2);
    assert_eq!(actions.borrow().last(), Some(&("delete", 1)));

    // Opening one board closes the other.
    tap(0.5, 0);
    tap(connect, 1);
    assert_eq!(actions.borrow()[2..], [("delete", 1), ("select", 0)]);

    // Removing a board must not leave the next one open in its place.
    boards(&ui, true);
    ui.render();
    ui.advance_ms(50);
    ui.render();
    tap(delete, 1);
    assert_eq!(actions.borrow().len(), 4);
}

type Rgb = (u8, u8, u8);
const RED: Rgb = (255, 0, 0);
const GREEN: Rgb = (0, 255, 0);
const BLUE: Rgb = (0, 0, 255);
const WHITE: Rgb = (255, 255, 255);
const BLACK: Rgb = (0, 0, 0);

#[test]
fn display_test_colours_rings_contrast_and_exit() {
    let _g = pm_hal::fake::start();
    let ui = open();
    ui.state().on_extras_back(|| {});
    ui.state().set_screen(Screen::DisplayTest);
    ui.render();
    ui.advance_ms(600);
    let rgb = |x: usize, y: usize| {
        let p = ui.render().pixel(x, y);
        (p.r, p.g, p.b)
    };
    let middle = (H * 0.5) as usize;
    assert_eq!(rgb(5, 5), RED); // The header is transparent.
    assert_eq!(rgb(5, middle), RED);
    ui.advance_ms(4399);
    assert_eq!(rgb(5, middle), RED);
    ui.advance_ms(1);
    assert_eq!(rgb(5, middle), GREEN);
    for expected in [BLUE, WHITE, BLACK, RED] {
        ui.advance_ms(5000);
        assert_eq!(rgb(5, middle), expected);
    }
    let edge = (17.0 * scale() - 0.5).floor() as usize;
    // Edge pixels can be antialiased when the scale is not a whole number.
    #[track_caller]
    fn near(actual: Rgb, expected: Rgb) {
        let close = |a: u8, b: u8| a.abs_diff(b) <= 40;
        let same = close(actual.0, expected.0) && close(actual.1, expected.1) && close(actual.2, expected.2);
        assert!(same, "circle pixel {actual:?}, expected {expected:?}");
    }
    let at = |fraction: f32, size: f32| (size * fraction).round() as usize;
    let ((x1, y1), (x2, y2)) = ((at(0.3, W), at(0.5, H)), (at(0.7, W), at(0.6, H)));
    let contact = |x: usize, y: usize| DisplayTouchPoint { x: x as f32, y: y as f32 };
    let state = ui.state();
    state.set_display_test_hardware_input(true);
    state.set_display_test_coordinates("X 100 Y 200\nX 200 Y 250".into());
    state.set_display_test_points(model(vec![contact(x1, y1), contact(x2, y2)]));
    near(rgb(x1 + edge, y1), WHITE);
    near(rgb(x2 + edge, y2), WHITE);
    assert_eq!(rgb(x1, y1), RED); // A circle, with no crosshair.
    // Every contact stands out from the background.
    for (background, ink) in [(GREEN, BLACK), (BLUE, WHITE), (WHITE, BLACK), (BLACK, WHITE), (RED, WHITE)] {
        ui.advance_ms(5000);
        assert_eq!(rgb(x1, y1), background);
        near(rgb(x1 + edge, y1), ink);
        near(rgb(x2 + edge, y2), ink);
    }
    state.set_display_test_points(model(vec![contact(x2, y2)]));
    near(rgb(x1 + edge, y1), RED);
    near(rgb(x2 + edge, y2), WHITE);
    state.set_display_test_points(model(vec![]));
    near(rgb(x2 + edge, y2), RED);
    assert_eq!(state.get_display_test_coordinates(), "X 100 Y 200\nX 200 Y 250");
    state.set_display_test_hardware_input(false);
    press(&ui, x1 as f32, y1 as f32);
    near(rgb(x1 + edge, y1), WHITE);
    release(&ui, x1 as f32, y1 as f32);
    near(rgb(x1 + edge, y1), RED);

    let (hx, hy) = (at(0.8, W), at(0.05, H));
    state.set_display_test_hardware_input(true);
    state.set_display_test_points(model(vec![contact(hx, hy)]));
    near(rgb(hx + edge, hy), WHITE);
    state.set_display_test_points(model(vec![]));
    state.set_display_test_hardware_input(false);
    press(&ui, hx as f32, hy as f32);
    near(rgb(hx + edge, hy), WHITE);
    release(&ui, hx as f32, hy as f32);
    assert_eq!(ui.window().global::<UiState>().get_screen(), Screen::Extras);
    ui.advance_ms(600);
    // The colours start again.
    state.set_screen(Screen::DisplayTest);
    ui.render();
    ui.advance_ms(600);
    assert_eq!(rgb(5, middle), RED);
    ui.key(Key::Escape);
    assert_eq!(state.get_screen(), Screen::Extras);
}

#[test]
fn every_scenario_draws_something() {
    let _g = pm_hal::fake::start();
    for name in SCENARIOS {
        let frame = render(name);
        let first = frame.pixels[0];
        let different = frame.pixels.iter().filter(|p| **p != first).count();
        assert!(different > frame.pixels.len() / 200, "{name} is almost empty: {different} pixels");
    }
}
