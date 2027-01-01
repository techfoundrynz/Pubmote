//! What the shared controls report to `Haptics`: taps, holds and steps of the stick.
use super::*;
use slint::platform::Key::*;
use std::cell::Cell;

/// Taps, holds and steps since the last call.
struct Felt(Rc<[Cell<u32>; 3]>);
impl Felt {
    fn of<T: ComponentHandle + 'static>(ui: &T) -> Self
    where
        for<'a> Haptics<'a>: slint::Global<'a, T>,
    {
        let counts = Rc::new([const { Cell::new(0) }; 3]);
        let add = |i: usize| {
            let counts = counts.clone();
            move || counts[i].set(counts[i].get() + 1)
        };
        let haptics = ui.global::<Haptics>();
        haptics.on_tap(add(0));
        haptics.on_hold(add(1));
        haptics.on_step(add(2));
        Felt(counts)
    }
    fn take(&self) -> [u32; 3] {
        [0, 1, 2].map(|i| self.0[i].take())
    }
}
const NOTHING: [u32; 3] = [0; 3];
const TAP: [u32; 3] = [1, 0, 0];
const HOLD: [u32; 3] = [0, 1, 0];
const STEP: [u32; 3] = [0, 0, 1];

fn tap(ui: &impl ComponentHandle, x: f32, y: f32) {
    swipe(ui, &[(x, y), (x, y)]);
}
fn pointer(ui: &impl ComponentHandle, down: bool, x: f32, y: f32) {
    let (position, button) = (slint::LogicalPosition::new(x, y), PointerEventButton::Left);
    ui.window().dispatch_event(if down {
        WindowEvent::PointerPressed { position, button }
    } else {
        WindowEvent::PointerReleased { position, button }
    });
}
fn wait_ms(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
    slint::platform::update_timers_and_animations();
}

#[test]
fn an_accepted_touch_is_one_tap() {
    slint::platform::set_platform(Box::new(Platform)).unwrap();
    let w = window();
    let ui = HapticsTest::new().unwrap();
    let felt = Felt::of(&ui);
    ui.show().unwrap();
    render(&w);
    tap(&ui, 200., 20.);
    assert_eq!((felt.take(), ui.get_clicks()), (NOTHING, 0), "disabled");
    tap(&ui, 200., 80.);
    assert_eq!((felt.take(), ui.get_clicks()), (TAP, 1), "button");
    pointer(&ui, true, 200., 80.);
    assert_eq!(felt.take(), NOTHING, "not yet accepted");
    pointer(&ui, false, 200., 460.);
    assert_eq!((felt.take(), ui.get_clicks()), (NOTHING, 1), "released outside");
    swipe(&ui, &[(200., 80.), (200., 60.), (200., 30.), (200., 30.)]);
    assert_eq!((felt.take(), ui.get_clicks()), (NOTHING, 1), "scrolls");
    assert!(ui.get_scrolled() < 0.0);
    tap(&ui, 20., 135.);
    assert_eq!((felt.take(), ui.get_checked()), (TAP, true), "switch");
    let y = ui.get_slider_y();
    swipe(&ui, &[(100., y), (150., y), (200., y), (250., y), (250., y)]);
    assert_eq!(felt.take(), NOTHING, "slider");
    assert_ne!(ui.get_value(), 0.0);
    tap(&ui, 100., ui.get_combo_y());
    assert_eq!(felt.take(), TAP, "opens the list");
    render(&w);
    ui.hide().unwrap();
}

#[test]
fn a_hold_is_felt_when_it_acts() {
    slint::platform::set_platform(Box::new(Platform)).unwrap();
    let w = window();
    let ui = KeyboardNavigationTest::new().unwrap();
    let felt = Felt::of(&ui);
    ui.show().unwrap();
    render(&w);
    let at = (233., 250.);
    pointer(&ui, true, at.0, at.1);
    wait_ms(300);
    assert_eq!((felt.take(), ui.get_last_key()), (NOTHING, -1));
    wait_ms(400);
    assert_eq!(felt.take(), HOLD);
    let held = ui.get_last_key();
    assert_ne!(held, -1);
    wait_ms(300);
    pointer(&ui, false, at.0, at.1);
    assert_eq!(felt.take(), NOTHING, "neither repeats nor the release");
    tap(&ui, at.0, at.1);
    assert_eq!((felt.take(), ui.get_last_key()), (TAP, held));
    ui.hide().unwrap();

    let w = window();
    let ui = HapticsTest::new().unwrap();
    let felt = Felt::of(&ui);
    ui.show().unwrap();
    render(&w);
    let at = (200., ui.get_color_y() - 10.); // Its text is below.
    pointer(&ui, true, at.0, at.1);
    wait_ms(600);
    assert_eq!(felt.take(), HOLD);
    pointer(&ui, false, at.0, at.1);
    assert_eq!(felt.take(), NOTHING);
    swipe(&ui, &[at, (250., at.1), (300., at.1), (300., at.1)]);
    wait_ms(600);
    assert_eq!(felt.take(), NOTHING, "a drag");
    // A button without an action for a hold stays silent, and its release does nothing.
    pointer(&ui, true, 200., 80.);
    wait_ms(150); // The list waits for a scroll before it passes the press on.
    wait_ms(850);
    pointer(&ui, false, 200., 80.);
    assert_eq!((felt.take(), ui.get_clicks()), (NOTHING, 0));
    // The light on the Stats page.
    let at = (100., 450.);
    tap(&ui, at.0, at.1);
    assert_eq!((felt.take(), ui.get_clicks()), (TAP, 10));
    pointer(&ui, true, at.0, at.1);
    wait_ms(700);
    assert_eq!((felt.take(), ui.get_clicks()), (HOLD, 1010));
    wait_ms(700);
    pointer(&ui, false, at.0, at.1);
    assert_eq!((felt.take(), ui.get_clicks()), (NOTHING, 1010));
    swipe(&ui, &[at, (100., 435.), (100., 420.), (100., 420.)]);
    assert_eq!((felt.take(), ui.get_clicks()), (NOTHING, 1010));
    ui.hide().unwrap();
}

#[test]
fn only_a_real_change_is_a_step() {
    slint::platform::set_platform(Box::new(Platform)).unwrap();
    let w = window();
    let ui = NavigationTest::new().unwrap();
    let felt = Felt::of(&ui);
    ui.show().unwrap();
    initialize_focus(&ui, &w);
    let step = |k, expected, what: &str| {
        key(&ui, k);
        assert_eq!(felt.take(), expected, "{what}");
    };
    felt.take();
    step(Tab, STEP, "the slider");
    step(Return, NOTHING, "a press is not a step, and the button clicks by itself");
    step(LeftArrow, NOTHING, "the lowest value");
    step(RightArrow, STEP, "a higher value");
    step(Return, NOTHING, "ends the change");
    step(DownArrow, STEP, "the switch");
    step(Return, NOTHING, "turns the switch");
    assert!(ui.get_checked());
    step(DownArrow, STEP, "the list");
    step(Return, NOTHING, "edits");
    step(LeftArrow, NOTHING, "the first entry");
    step(RightArrow, STEP, "the second entry");
    step(Return, NOTHING, "ends the change");
    step(RightArrow, STEP, "the colour");
    step(Return, NOTHING, "edits");
    step(LeftArrow, NOTHING, "the lowest hue");
    step(RightArrow, STEP, "the next hue");
    ui.hide().unwrap();

    let w = window();
    let ui = SettingsNavigationTest::new().unwrap();
    let felt = Felt::of(&ui);
    ui.show().unwrap();
    initialize_focus(&ui, &w);
    felt.take();
    let step = |k, expected, what: &str| {
        key(&ui, k);
        assert_eq!(felt.take(), expected, "{what}");
    };
    step(DownArrow, STEP, "the page dots");
    step(DownArrow, NOTHING, "the last item");
    step(LeftArrow, NOTHING, "the first page");
    step(RightArrow, STEP, "the second page");
    ui.hide().unwrap();
}

#[test]
fn the_settings_have_a_page_only_with_the_parts() {
    slint::platform::set_platform(Box::new(Platform)).unwrap();
    // Neither buzzer nor motor, only a buzzer, both.
    for (alerts, supported) in [(false, false), (true, false), (true, true)] {
        let w = window();
        let ui = SettingsNavigationTest::new().unwrap();
        ui.set_connection_alerts_supported(alerts);
        ui.set_haptics_supported(supported);
        ui.show().unwrap();
        initialize_focus(&ui, &w);
        key(&ui, DownArrow); // Page dots
        for _ in 0..12 {
            key(&ui, RightArrow);
            settle(&w);
        }
        assert_eq!(ui.get_page(), 6 + alerts as i32 + supported as i32);
        // From the dots to the colour, and on to the back button: nothing invisible is in between.
        key(&ui, UpArrow);
        key(&ui, UpArrow);
        key(&ui, Return);
        assert_eq!(ui.get_saved(), 1);
        if supported {
            key(&ui, DownArrow);
            key(&ui, DownArrow);
            key(&ui, LeftArrow);
            settle(&w);
            key(&ui, UpArrow);
            assert!(ui.get_haptics());
            key(&ui, Return);
            assert!(!ui.get_haptics());
        }
        if alerts {
            if !supported {
                key(&ui, DownArrow); // Still on the back button
            }
            key(&ui, DownArrow);
            key(&ui, LeftArrow);
            settle(&w);
            assert_eq!(ui.get_page(), 6);
            key(&ui, UpArrow);
            assert!(!ui.get_connection_alerts());
            key(&ui, Return);
            assert!(ui.get_connection_alerts());
        }
        ui.hide().unwrap();
    }
}
