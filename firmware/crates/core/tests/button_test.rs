use pm_core::button::{Button, Event, Event::*, TICK_MS};

/// The events and their times in ms. The button is down first, then up and so on, each time as long as in `ms`.
fn events(ms: &[u32]) -> Vec<(u32, Event)> {
    let mut button = Button::new();
    let levels = ms.iter().enumerate().flat_map(|(i, ms)| vec![i % 2 == 0; (ms / TICK_MS) as usize]);
    levels.enumerate().filter_map(|(tick, down)| Some((tick as u32 * TICK_MS, button.tick(down)?))).collect()
}

#[test]
fn a_double_click_comes_right_after_the_second_release() {
    // 5 ms late because of the debouncing
    let presses = [(5, PressDown), (105, PressUp), (205, PressDown), (305, PressUp)];
    assert_eq!(events(&[100, 100, 100, 1000]), [&presses[..], &[(310, DoubleClick)]].concat());
}
#[test]
fn a_third_press_adds_no_click() {
    let clicks: Vec<_> = events(&[100, 100, 100, 100, 100, 1000]).into_iter().filter(|e| e.1 != PressDown).collect();
    assert_eq!(clicks, [(105, PressUp), (305, PressUp), (310, DoubleClick), (505, PressUp)]);
}
#[test]
fn a_single_click_waits_for_a_second_press() {
    assert_eq!(events(&[100, 1000]), [(5, PressDown), (105, PressUp), (290, SingleClick)]);
}
#[test]
fn a_held_second_press_is_no_double_click() {
    assert!(events(&[100, 100, 300, 1000]).iter().all(|e| matches!(e.1, PressDown | PressUp)));
}
