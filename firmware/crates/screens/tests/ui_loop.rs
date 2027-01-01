//! The event loop of the UI task, with the real UI, the real drivers and a fake panel.
use pm_board::{DISP_FRAMEBUFFER, DISP_TE, HOR_RES, TARGET_FPS, VER_RES};
use pm_drivers::{
    panel::PANEL,
    touch::{TOUCH, TouchKind},
};
use pm_hal::{EspErr, Exec, exec::block_on, fake, lcd_types::Wires, time::now_ms};
use pm_screens::display::{
    event_loop::fake::Ui,
    panel,
    perf::{self, INCOMING_PAGES_DRAWN, SLINT_ESP_DIRTY_PX, SLINT_ESP_FRAME_COUNTER},
    slint_display, touch,
    ui_loop::{UiLoop, rotate_touch, slint_esp_set_rotation},
};
use pm_screens::ui::device_preferences::ui_refresh_device_settings;
use pm_settings::{
    state::{SETTINGS_DEVICE_SCREEN_ROTATION, settings_get_device, settings_set_bl_level, settings_update_device},
    types::{DeviceSettings, ScreenRotation},
};
use pm_ui::{
    Navigation, Screen, UiState,
    slint::{
        ComponentHandle, SharedString, Timer, TimerMode,
        platform::{Key, WindowEvent, software_renderer::RenderingRotation},
    },
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Duration,
};

const W: usize = HOR_RES as usize;
const H: usize = VER_RES as usize;

struct Rig {
    ui: Ui,
    event_loop: UiLoop,
    finger: Arc<Mutex<Option<(u16, u16)>>>,
    /// The touch controller does not answer.
    touch_asleep: Arc<AtomicBool>,
    /// All registers of the FT3168 are 0 until it is started again.
    touch_hangs: Arc<AtomicBool>,
    /// Keeps an idle loop from waiting for ever.
    _tick: Timer,
}
impl Rig {
    /// Drop the one before first.
    fn new(screen: Screen) -> Rig {
        Rig::start(screen, false, DISP_FRAMEBUFFER)
    }
    fn start(screen: Screen, touch_asleep: bool, framebuffer: bool) -> Rig {
        fake::exec::reset();
        fake::lcd::attach_panel(W, H, PANEL.gap);
        fake::lcd::record(false);
        let finger: Arc<Mutex<Option<(u16, u16)>>> = Arc::default();
        let touch_asleep = Arc::new(AtomicBool::new(touch_asleep));
        let touch_hangs = Arc::new(AtomicBool::new(false));
        for (kind, addr) in [(TouchKind::Cst816s, 0x15), (TouchKind::Ft5x06, 0x38), (TouchKind::Cst9217, 0x5A)] {
            let (finger, asleep, hangs) = (finger.clone(), touch_asleep.clone(), touch_hangs.clone());
            fake::i2c::attach(
                addr,
                Box::new(move |write, read| {
                    if asleep.load(SeqCst) {
                        return Err(EspErr::INVALID_RESPONSE);
                    }
                    if read.is_empty() {
                        hangs.store(false, SeqCst);
                    } else if hangs.load(SeqCst) {
                        read.fill(0);
                        return Ok(());
                    }
                    let count = finger.lock().unwrap().is_some() as u8;
                    let (x, y) = finger.lock().unwrap().unwrap_or_default();
                    let ([xh, xl], [yh, yl]) = (x.to_be_bytes(), y.to_be_bytes());
                    let answer = match (kind, write.first()) {
                        (TouchKind::Cst816s, _) => vec![count, xh, xl, yh, yl],
                        (TouchKind::Ft5x06, Some(2)) => vec![count],
                        (TouchKind::Ft5x06, Some(0xA3)) => vec![100],
                        (TouchKind::Ft5x06, _) => vec![xh, xl, yh, yl, 0, 0],
                        (TouchKind::Cst9217, _) => {
                            let low = ((x & 15) << 4 | y & 15) as u8;
                            vec![6 * count, (x >> 4) as u8, (y >> 4) as u8, low, 0, count, 0xAB]
                        }
                    };
                    read.iter_mut().zip(answer).for_each(|(to, from)| *to = from);
                    Ok(())
                }),
            );
        }
        settings_set_bl_level(180);
        let ui = Ui::new();
        ui.state().set_screen(screen);
        let event_loop = ui.event_loop_with(framebuffer);
        if let Some(config) = TOUCH {
            fake::exec::spawn(touch::fake::touch_task(config));
        }
        let tick = Timer::default();
        tick.start(TimerMode::Repeated, Duration::from_millis(10), || {});
        Rig { ui, event_loop, finger, touch_asleep, touch_hangs, _tick: tick }
    }
    fn run_ms(&mut self, ms: i64) {
        let end = now_ms() + ms;
        while now_ms() < end {
            self.step();
        }
    }
    /// Puts a finger down, moves it or lifts it.
    fn touch(&mut self, at: Option<(u16, u16)>) {
        *self.finger.lock().unwrap() = at;
        if let Some(pin) = TOUCH.and_then(|config| config.interrupt) {
            fake::gpio::drive(pin, true);
            fake::gpio::drive(pin, false);
        }
        self.run_ms(60);
    }
    fn step(&mut self) {
        block_on(self.event_loop.step());
        fake::exec::run_until_idle(); // A framebuffer has a task that sends it.
        if let Some(te) = DISP_TE {
            fake::gpio::drive(te, true);
            fake::gpio::drive(te, false);
            fake::exec::run_until_idle();
        }
    }
    /// The panel must show what a full repaint gives.
    #[track_caller]
    fn assert_panel_is_current(&self, what: &str) {
        self.assert_panel(what, 0);
    }
    #[track_caller]
    fn assert_panel(&self, what: &str, allowed: usize) {
        let (shown, expected) = (fake::lcd::panel().pixels, self.ui.render_native());
        let wrong: Vec<_> =
            (0..W * H).filter(|&i| shown[i] != expected[i]).map(|i| (i % W, i / W, shown[i], expected[i])).collect();
        assert!(
            wrong.len() <= allowed,
            "{what}: {} pixels differ, first {:x?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }
    /// Every frame of the slide that starts now must show what the ordinary drawing gives. Returns how often
    /// a slide had to wait for the drawing of the new page.
    #[track_caller]
    fn assert_slide(&mut self, what: &str, allowed: usize) -> u32 {
        let (drawn, mut composed) = (INCOMING_PAGES_DRAWN.load(SeqCst), 0);
        for _ in 0..40 {
            self.step();
            if self.ui.window().get_native_capture_active() {
                composed += 1;
                // Shows both pages again, as the ordinary drawing does.
                self.ui.window().set_native_capture_active(false);
                // Ordinary drawing blends rounded corners a bit differently where the edge of the screen cuts them.
                let allowed = if self.ui.window().get_native_slide_menu_y() != 0.0 { W } else { allowed };
                self.assert_panel(&format!("{what}, frame {composed}"), allowed);
                self.ui.window().set_native_capture_active(true);
            }
        }
        assert!(composed > 5, "{what}: {composed} frames");
        self.run_ms(300);
        self.assert_panel_is_current(&format!("{what} at rest"));
        INCOMING_PAGES_DRAWN.load(SeqCst) - drawn
    }
}
fn frames() -> u32 {
    SLINT_ESP_FRAME_COUNTER.load(SeqCst)
}

#[test]
fn first_frame_turns_the_backlight_on_and_an_idle_ui_sends_nothing() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::About);
    assert_eq!(panel::display_get_bl_level(), 0);
    let before = frames();
    rig.step();
    assert_eq!(frames(), before + 1);
    assert!(fake::lcd::panel().on && rig.ui.state().get_splash_visible());
    assert_eq!(panel::display_get_bl_level(), 180);
    assert!(fake::log::lines().iter().any(|l| l.contains("First frame visible")));
    rig.run_ms(1000);
    rig.assert_panel_is_current("at rest");

    rig.run_ms(100);
    let draws = fake::lcd::panel().draws;
    let before = frames();
    rig.run_ms(2000);
    assert_eq!((fake::lcd::panel().draws, frames()), (draws, before));
}

#[test]
fn a_touch_controller_that_is_asleep_at_the_start_works_once_it_wakes() {
    let _g = fake::start();
    let mut rig = Rig::start(Screen::DisplayTest, true, DISP_FRAMEBUFFER);
    // The UI runs, and the log has one line about it, not one for each try.
    rig.run_ms(3000);
    rig.assert_panel_is_current("without touch");
    let about = |text: &str| fake::log::lines().iter().filter(|l| l.contains(text)).count();
    assert_eq!(about("The touch controller does not answer"), TOUCH.is_some() as usize);
    assert_eq!(about("The touch controller answers now"), 0);
    if TOUCH.is_none() {
        return;
    }
    rig.touch_asleep.store(false, SeqCst);
    rig.run_ms(1500); // The CST9217 also resets for each try.
    assert_eq!(about("The touch controller answers now"), 1);
    rig.touch(Some((100, 120)));
    assert!(rig.ui.state().get_display_test_hardware_input());
}

#[test]
fn partial_repaints_and_page_slides_leave_no_stale_pixels() {
    let _g = fake::start();
    for framebuffer in [false, true] {
        let mut rig = Rig::start(Screen::Menu, false, framebuffer);
        rig.run_ms(600);
        rig.assert_panel_is_current("menu");
        let mut slides = 0;
        for (round, screen) in [Screen::About, Screen::Menu, Screen::Extras, Screen::Menu, Screen::Stats, Screen::Menu]
            .into_iter()
            .enumerate()
        {
            rig.ui.state().set_screen(screen);
            for _ in 0..4 {
                rig.run_ms(40);
                if rig.ui.window().get_native_slide_active() {
                    slides += 1;
                    assert!(
                        rig.ui.window().get_native_capture_active(),
                        "the slide to {screen:?} is not from snapshots"
                    );
                }
                rig.ui.state().set_version_info(format!("Version {round}").into());
            }
            rig.run_ms(700);
            rig.assert_panel_is_current(&format!("{screen:?}"));
            rig.ui.state().set_version_info("Changed at rest".into());
            rig.ui.state().set_menu_connect_label(format!("Label {round}").into());
            rig.run_ms(300);
            rig.assert_panel_is_current(&format!("{screen:?} after a change"));
        }
        assert!(slides > 0);
    }
}

/// A page change on top of a running one swaps the snapshots instead of rendering both again.
#[test]
fn page_changes_in_quick_succession_end_on_the_right_page() {
    let _g = fake::start();
    for framebuffer in [false, true] {
        let mut rig = Rig::start(Screen::Menu, false, framebuffer);
        rig.run_ms(600);
        for (i, screen) in
            [Screen::About, Screen::Menu, Screen::Extras, Screen::Menu, Screen::About].into_iter().enumerate()
        {
            rig.ui.state().set_screen(screen);
            rig.run_ms(30 + 35 * i as i64);
        }
        rig.run_ms(800);
        rig.assert_panel_is_current("last page");
    }
}

const ROTATIONS: [RenderingRotation; 4] = {
    use RenderingRotation::*;
    [Rotate90, Rotate180, Rotate270, NoRotation]
};
/// Stores the setting, as the console and the Bluetooth API do. Returns the settings before.
fn store_rotation(rotation: ScreenRotation) -> DeviceSettings {
    let before = settings_get_device();
    let patch = DeviceSettings { screen_rotation: rotation, ..before };
    assert!(settings_update_device(&patch, SETTINGS_DEVICE_SCREEN_ROTATION));
    before
}
/// The panel after a normal start with this rotation, on this screen.
fn started_with(rotation: ScreenRotation, screen: Screen) -> Vec<u16> {
    let before = store_rotation(rotation);
    let mut rig = Rig::new(screen);
    ui_refresh_device_settings(&settings_get_device()); // The theme and the labels
    rig.run_ms(600);
    rig.assert_panel_is_current("after the start");
    store_rotation(before.screen_rotation);
    fake::lcd::panel().pixels
}

/// Turning a running UI gives the picture of a start with this rotation, to the last pixel.
#[test]
fn a_new_rotation_shows_at_once() {
    let _g = fake::start();
    for screen in [Screen::About, Screen::Menu] {
        let all = [ScreenRotation::R90, ScreenRotation::R180, ScreenRotation::R270, ScreenRotation::R0];
        let started = all.map(|rotation| started_with(rotation, screen));
        let mut rig = Rig::new(screen);
        ui_refresh_device_settings(&settings_get_device());
        rig.run_ms(600);
        assert!(fake::lcd::panel().pixels == started[3]);
        for (i, rotation) in all.into_iter().enumerate() {
            // From another screen of the remote, or through its console or Bluetooth.
            let before = store_rotation(rotation);
            ui_refresh_device_settings(&before);
            rig.run_ms(50);
            rig.assert_panel_is_current(&format!("{rotation:?}"));
            assert!(fake::lcd::panel().pixels == started[i], "{screen:?} {rotation:?}");
            assert!(i == 3 || started[i] != started[3]);
        }
    }
}

/// The upright picture, turned by hand, is what the panel shows.
#[test]
fn the_picture_turns_in_the_right_direction() {
    let _g = fake::start();
    let upright = started_with(ScreenRotation::R0, Screen::About);
    let half = started_with(ScreenRotation::R180, Screen::About);
    let bright = |pixel: u16| pixel >> 5 & 63 > 31;
    let same = |shown: &[u16], from: &dyn Fn(usize, usize) -> usize| {
        let equal = (0..W * H).filter(|&i| bright(shown[i]) == bright(upright[from(i % W, i / W)])).count();
        equal as f32 / (W * H) as f32
    };
    // Rounded edges differ a little.
    assert!(same(&half, &|x, y| (H - 1 - y) * W + W - 1 - x) > 0.99);
    if W == H {
        let left = started_with(ScreenRotation::R270, Screen::About);
        let right = started_with(ScreenRotation::R90, Screen::About);
        let turned = [
            same(&right, &|x, y| (W - 1 - x) * W + y),
            same(&left, &|x, y| x * W + W - 1 - y),
            same(&right, &|x, y| x * W + W - 1 - y),
        ];
        assert!(turned[0] > 0.99 && turned[1] > 0.99 && turned[2] < 0.99, "{turned:?}");
    }
}

#[test]
fn partial_repaints_and_page_slides_work_in_every_rotation() {
    let _g = fake::start();
    for framebuffer in [false, true] {
        let mut rig = Rig::start(Screen::Menu, false, framebuffer);
        rig.ui.state().set_menu_show_connect(true);
        rig.run_ms(600);
        for rotation in ROTATIONS {
            slint_esp_set_rotation(rotation);
            rig.run_ms(500);
            // The renderer forgot its items, so the first change repaints all of them again.
            rig.ui.state().set_menu_connect_label(format!("To {rotation:?}").into());
            rig.run_ms(100);
            let before = frames();
            rig.ui.state().set_menu_connect_label(format!("{rotation:?}").into());
            rig.run_ms(100);
            let (count, dirty) = (frames() - before, SLINT_ESP_DIRTY_PX.load(SeqCst));
            assert!(count > 0 && dirty < (W * H / 2) as u32, "{count} frames, {dirty} pixels");
            rig.assert_panel_is_current(&format!("{rotation:?}, a change"));
            for screen in [Screen::About, Screen::Extras, Screen::Menu] {
                rig.ui.state().set_screen(screen);
                for step in 0..5 {
                    rig.run_ms(40);
                    rig.ui.state().set_version_info(format!("Version {step}").into());
                }
                rig.run_ms(700);
                rig.assert_panel_is_current(&format!("{rotation:?} {screen:?}"));
            }
        }
    }
}

/// Each frame of a slide, put together from the snapshots, looks as if both pages were drawn at their places.
#[test]
fn every_frame_of_a_page_slide_matches_ordinary_drawing() {
    let _g = fake::start();
    for framebuffer in [false, true] {
        let mut rig = Rig::start(Screen::Menu, false, framebuffer);
        rig.run_ms(600);
        for rotation in ROTATIONS {
            slint_esp_set_rotation(rotation);
            rig.run_ms(500);
            for screen in [
                Screen::Extras,
                Screen::Menu,
                Screen::Stats,
                Screen::BoardLights,
                Screen::Stats,
                Screen::Bms,
                Screen::Stats,
                Screen::Menu,
            ] {
                rig.ui.state().set_screen(screen);
                // The edge of the screen cuts the rounded chip of the stats page.
                let allowed = if matches!(screen, Screen::Stats | Screen::BoardLights | Screen::Bms) { W } else { 0 };
                rig.assert_slide(&format!("{rotation:?} {screen:?}"), allowed);
            }
        }
    }
}

/// The menu is drawn only once for the way there and back, unless it has changed.
#[test]
fn the_picture_of_the_menu_is_kept_for_the_way_back() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    let (window, state) = (rig.ui.window().as_weak(), rig.ui.state());
    let go = |screen| {
        let window = window.clone();
        move || window.unwrap().global::<UiState>().set_screen(screen)
    };
    let weak = window.clone();
    rig.ui.window().global::<Navigation>().on_focus_step(move |steps| {
        let text: SharedString = if steps < 0 { Key::Backtab } else { Key::Tab }.into();
        for _ in 0..steps.abs() {
            weak.unwrap().window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        }
    });
    state.set_menu_show_connect(true);
    state.on_menu_connect(go(Screen::About));
    state.on_menu_pocket_mode(go(Screen::About));
    state.on_open_display(go(Screen::About));
    state.on_open_settings(go(Screen::About));
    rig.run_ms(600);
    let back = |rig: &mut Rig, what: &str| {
        rig.ui.state().set_screen(Screen::Menu);
        rig.assert_slide(what, W)
    };

    // The page was opened with a marked button.
    rig.ui.key(Key::DownArrow);
    rig.run_ms(200);
    let unmarked = fake::lcd::panel().pixels;
    rig.ui.key(Key::DownArrow);
    rig.run_ms(200);
    assert!(fake::lcd::panel().pixels != unmarked, "no mark");
    rig.ui.key(Key::Return);
    assert_eq!(rig.ui.state().get_screen(), Screen::About);
    assert_eq!(rig.assert_slide("away with a mark", W), 1);
    assert_eq!(back(&mut rig, "back after a mark"), 0);

    if TOUCH.is_some() {
        rig.touch(Some((W as u16 / 2, H as u16 / 2)));
        *rig.finger.lock().unwrap() = None;
        for _ in 0..20 {
            if rig.ui.state().get_screen() == Screen::About {
                break;
            }
            rig.step();
        }
        assert_eq!(rig.ui.state().get_screen(), Screen::About);
        rig.assert_slide("away with a pressed button", W);
        assert_eq!(back(&mut rig, "back after a pressed button"), 0);
    }

    rig.ui.state().set_screen(Screen::About);
    rig.assert_slide("away", W);
    rig.ui.state().set_menu_connect_label("Changed".into());
    assert_eq!(back(&mut rig, "back to a changed menu"), 1);

    rig.ui.state().set_screen(Screen::About);
    rig.assert_slide("away before a turn", W);
    slint_esp_set_rotation(RenderingRotation::Rotate90);
    rig.run_ms(300);
    assert_eq!(back(&mut rig, "back after a turn"), 1);

    rig.ui.state().set_screen(Screen::Stats);
    rig.assert_slide("closed", W);
    assert_eq!(back(&mut rig, "opened again"), 0);
    for _ in 0..8 {
        rig.ui.key(Key::DownArrow);
        rig.run_ms(100);
    }
    rig.run_ms(300);
    assert!(rig.ui.state().get_scroll_offset_y() > 0.0);
    rig.ui.state().set_screen(Screen::About);
    rig.assert_slide("away from a scrolled menu", W);
    assert_eq!(back(&mut rig, "back to a scrolled menu"), 0);
    // A closed menu starts at its top again.
    rig.ui.state().set_screen(Screen::Stats);
    rig.run_ms(700);
    assert_eq!(back(&mut rig, "opened again after a scroll"), 1);
}

/// Snapshots would stop the menu for a moment under the finger or right after it.
#[test]
fn a_dragged_menu_is_drawn_live() {
    if TOUCH.is_none() {
        return;
    }
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    let window = rig.ui.window().as_weak();
    rig.ui.state().on_stats_swiped_down(move || window.unwrap().global::<UiState>().set_screen(Screen::Menu));
    rig.run_ms(600);
    rig.ui.state().set_screen(Screen::Stats);
    rig.run_ms(100);
    assert!(rig.ui.window().get_native_capture_active());
    rig.run_ms(500);
    for tenths in 2..=6 {
        rig.touch(Some((W as u16 / 2, H as u16 * tenths / 10)));
        assert!(!rig.ui.window().get_native_capture_active());
    }
    *rig.finger.lock().unwrap() = None;
    for _ in 0..30 {
        rig.step();
        assert!(!rig.ui.window().get_native_capture_active());
    }
    rig.run_ms(500);
    assert_eq!(rig.ui.state().get_screen(), Screen::Menu);
    rig.assert_panel_is_current("menu after a drag");
}

/// Every frame of a slide shows the panel from before and after it, moved. Drawing the pages here for a comparison
/// would hide a snapshot that is out of date.
#[test]
fn slides_after_a_touch_show_the_right_pages() {
    if TOUCH.is_none() {
        return;
    }
    #[track_caller]
    fn slide(rig: &mut Rig, to: Screen, what: &str) {
        let from = rig.ui.state().get_screen();
        let before = fake::lcd::panel().pixels;
        rig.ui.state().set_screen(to);
        let mut frames = vec![];
        for _ in 0..30 {
            rig.step();
            let w = rig.ui.window();
            if w.get_native_capture_active() {
                let x = [w.get_native_slide_outgoing_x() as i32, w.get_native_slide_incoming_x() as i32];
                frames.push((x, w.get_native_slide_menu_y() as i32, fake::lcd::panel().pixels));
            }
        }
        rig.run_ms(400);
        let after = fake::lcd::panel().pixels;
        assert!(frames.len() > 5, "{what}: {} frames", frames.len());
        for (i, ([out_x, in_x], menu_y, shown)) in frames.iter().enumerate() {
            let menu_opens = (from, to) == (Screen::Stats, Screen::Menu);
            let (out_y, in_y) = if menu_opens { (0, *menu_y) } else { (*menu_y, 0) };
            let mut pages = [(&before, *out_x, out_y), (&after, *in_x, in_y)];
            if menu_opens {
                pages.reverse(); // The menu is on top.
            }
            let wrong = (0..(W * H) as i32).filter(|i| {
                let (x, y) = (i % W as i32, i / W as i32);
                let page =
                    pages.iter().find(|p| (0..W as i32).contains(&(x - p.1)) && (0..H as i32).contains(&(y - p.2)));
                page.is_some_and(|p| shown[*i as usize] != p.0[((y - p.2) * W as i32 + x - p.1) as usize])
            });
            assert_eq!(wrong.count(), 0, "{what}, frame {i}");
        }
    }
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    let window = rig.ui.window().as_weak();
    rig.ui.state().on_stats_swiped_down(move || window.unwrap().global::<UiState>().set_screen(Screen::Menu));
    // In percent of the height.
    let swipe = |rig: &mut Rig, from: usize, to: usize| {
        for step in 0..=6 {
            rig.touch(Some((W as u16 / 2, (H * (from * (6 - step) + to * step) / 600) as u16)));
        }
        rig.touch(None);
        rig.run_ms(700);
    };
    rig.run_ms(600);
    slide(&mut rig, Screen::Stats, "closed");
    swipe(&mut rig, 20, 70);
    slide(&mut rig, Screen::About, "left after a swipe");
    slide(&mut rig, Screen::Menu, "back");
    swipe(&mut rig, 80, 20);
    assert!(rig.ui.state().get_scroll_offset_y() > 0.0);
    slide(&mut rig, Screen::About, "left after a scroll");
    slide(&mut rig, Screen::Menu, "back to a scrolled menu");
    rig.ui.state().set_screen(Screen::Stats);
    rig.run_ms(700);
    swipe(&mut rig, 20, 70);
    slide(&mut rig, Screen::Stats, "closed after a swipe");
    swipe(&mut rig, 20, 25);
    assert_eq!(rig.ui.state().get_screen(), Screen::Stats);
    slide(&mut rig, Screen::Menu, "opened after a swipe that was too short");
    rig.ui.state().set_screen(Screen::About);
    rig.run_ms(100);
    rig.touch(Some((W as u16 / 2, H as u16 * 19 / 20)));
    rig.touch(None);
    rig.run_ms(700);
    assert_eq!(rig.ui.state().get_screen(), Screen::About);
    slide(&mut rig, Screen::Menu, "after a touch during a slide");
}

/// Snapshots of the old rotation must not show, whenever the change comes.
#[test]
fn a_rotation_during_a_page_slide_leaves_no_stale_pixels() {
    let _g = fake::start();
    for framebuffer in [false, true] {
        let mut rig = Rig::start(Screen::Menu, false, framebuffer);
        rig.run_ms(600);
        let mut during = 0;
        for (i, wait) in [0, 10, 30, 60, 90, 120, 160, 200, 250].into_iter().enumerate() {
            rig.ui.state().set_screen([Screen::About, Screen::Menu][i % 2]);
            rig.run_ms(wait);
            during += rig.ui.window().get_native_slide_active() as u32;
            slint_esp_set_rotation(ROTATIONS[i % 4]);
            if i % 3 == 0 {
                slint_esp_set_rotation(ROTATIONS[(i + 1) % 4]); // Only the last one counts.
            }
            rig.run_ms(700);
            rig.assert_panel_is_current(&format!("changed after {wait} ms"));
        }
        assert!(during > 3);
    }
}

/// Where a finger touches the panel to reach this place of the turned picture.
fn finger_at(rotation: RenderingRotation, (x, y): (f32, f32)) -> (u16, u16) {
    use RenderingRotation::*;
    let (w, h) = (W as f32, H as f32);
    let (x, y) = match rotation {
        Rotate90 => (w - y, x),
        Rotate180 => (w - x, h - y),
        Rotate270 => (y, h - x),
        _ => (x, y),
    };
    (x as u16, y as u16)
}
static PRESSED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
fn pressed() -> Vec<&'static str> {
    std::mem::take(&mut PRESSED.lock().unwrap())
}
/// A menu that only writes down which button was pressed.
fn menu_rig() -> Rig {
    let mut rig = Rig::new(Screen::Menu);
    let note = |name| move || PRESSED.lock().unwrap().push(name);
    let state = rig.ui.state();
    state.set_menu_show_connect(true);
    state.on_menu_connect(note("connect"));
    state.on_menu_pocket_mode(note("pocket mode"));
    state.on_open_pairing(note("boards"));
    state.on_open_settings(note("settings"));
    state.on_menu_back(note("back"));
    rig.run_ms(600);
    pressed();
    rig
}

#[test]
fn touches_hit_the_same_buttons_in_every_rotation() {
    if TOUCH.is_none() {
        return;
    }
    let _g = fake::start();
    let mut rig = menu_rig();
    for (i, rotation) in ROTATIONS.into_iter().enumerate() {
        slint_esp_set_rotation(rotation);
        rig.run_ms(600);
        let size = rig.ui.window().window().size();
        let (w, h) = (size.width as f32, size.height as f32);
        assert_eq!((w, h) == (W as f32, H as f32), W == H || i % 2 == 1);
        let mut hits = Vec::new();
        for (x, y) in [(0.5, 0.3), (0.3, 0.45), (0.7, 0.45), (0.5, 0.6), (0.5, 0.75), (0.1, 0.5), (0.5, 0.93)] {
            let at = ((w * x).round(), (h * y).round());
            rig.ui.tap(at.0, at.1); // In the window, without the driver
            rig.run_ms(300);
            let expected = pressed();
            rig.touch(Some(finger_at(rotation, at)));
            rig.touch(None);
            rig.run_ms(300);
            assert_eq!(pressed(), expected, "{rotation:?} at {at:?}");
            hits.extend(expected);
        }
        hits.sort_unstable();
        hits.dedup();
        assert!(hits.len() >= 2, "{rotation:?}: only {hits:?}");
    }
}

/// The finger is still down on a place that now shows something else.
#[test]
fn a_rotation_under_a_finger_presses_nothing() {
    if TOUCH.is_none() {
        return;
    }
    let _g = fake::start();
    let mut rig = menu_rig();
    let at = |rotation| {
        let (w, h) = if W != H && rotation != ROTATIONS[1] { (H, W) } else { (W, H) };
        finger_at(rotation, (w as f32 * 0.5, h as f32 * 0.3))
    };
    let upright = (W as u16 / 2, H as u16 * 3 / 10);
    rig.touch(Some(upright));
    rig.touch(None);
    let button = pressed();
    assert_eq!(button.len(), 1);
    for rotation in [ROTATIONS[0], ROTATIONS[1], ROTATIONS[2]] {
        slint_esp_set_rotation(RenderingRotation::NoRotation);
        rig.run_ms(300);
        rig.touch(Some(upright));
        slint_esp_set_rotation(rotation);
        rig.run_ms(50);
        rig.touch(Some((upright.0 + 5, upright.1 + 5)));
        rig.touch(None);
        rig.run_ms(300);
        assert_eq!(pressed(), [""; 0], "{rotation:?}");
        rig.assert_panel_is_current("no button looks pressed");
        // The next touch works again.
        rig.touch(Some(at(rotation)));
        rig.touch(None);
        assert_eq!(pressed(), button, "{rotation:?}");
    }
}

#[test]
fn animations_are_paced_to_the_target_frame_rate() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    rig.run_ms(600);
    rig.ui.state().set_screen(Screen::About);
    rig.step();
    let (before, start) = (frames(), now_ms());
    while rig.ui.window().window().has_active_animations() {
        rig.step();
    }
    let (count, ms) = ((frames() - before) as i64, now_ms() - start);
    let expected = ms / (1000 / TARGET_FPS as i64);
    assert!((expected - 2..=expected + 2).contains(&count), "{count} frames in {ms} ms");
}

/// What reached the panel or its backlight since the last call, without pixels and windows.
fn settings_sent() -> Vec<(u8, Vec<u8>)> {
    let command = |header: &[u8]| if matches!(PANEL.bus.wires, Wires::Quad { .. }) { header[2] } else { header[0] };
    let panel = fake::lcd::take_ops().into_iter().filter_map(|(_, op)| match op {
        fake::lcd::Op::Write(header, params) => Some((command(&header), params)),
        _ => None,
    });
    panel.filter(|(cmd, _)| !matches!(cmd, 0x2A | 0x2B)).collect()
}
fn brightness(level: u8) -> (u8, Vec<u8>) {
    (0x51, if pm_board::DISP_SH8601 { vec![level, 0] } else { vec![level] })
}
/// The panel gets commands of other tasks between two frames, and only the latest state of each.
#[test]
fn requests_of_other_tasks_are_sent_between_frames() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    rig.run_ms(600);
    fake::lcd::record(true);
    settings_sent();
    for level in 1..40 {
        rig.ui.state().set_menu_connect_label(format!("Level {level}").into());
        panel::display_set_bl_level(level);
        assert_eq!(settings_sent(), []);
        rig.step();
        assert!(!fake::lcd::is_busy());
        if panel::display_supports_hbm() {
            assert_eq!(settings_sent(), [brightness(level)]);
        }
    }
    assert_eq!(panel::display_get_bl_level(), 39);
    if !panel::display_supports_hbm() {
        panel::display_set_hbm(true);
        assert!(!panel::display_get_hbm());
        return;
    }
    let hbm = |on: bool| (0x66, vec![if pm_board::DISP_SH8601 { [0x10, 0x12] } else { [0, 0xFF] }[on as usize]]);
    // While the high brightness mode is on, the brightness is only remembered.
    panel::display_set_hbm(true);
    panel::display_set_bl_level(100);
    rig.step();
    assert_eq!(settings_sent(), [hbm(true), brightness(0)]);
    panel::display_set_bl_level(120);
    rig.step();
    assert_eq!(settings_sent(), []);
    panel::display_set_hbm(false);
    rig.step();
    assert_eq!(settings_sent(), [hbm(false), brightness(120)]);
}

#[test]
fn display_off_waits_for_the_panel_but_not_for_ever() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    rig.run_ms(600);
    let off = Arc::new(Mutex::new(None));
    let spawn_off = || {
        let off = off.clone();
        fake::exec::spawn(async move {
            panel::display_off().await;
            *off.lock().unwrap() = Some(now_ms());
        });
    };
    let start = now_ms();
    spawn_off();
    rig.run_ms(20);
    assert!(off.lock().unwrap().take().is_some_and(|end| end <= start + 20));
    assert!(!fake::lcd::panel().on);
    assert_eq!(fake::lcd::panel().asleep, panel::display_supports_hbm()); // The GC9A01 driver has no sleep.

    // The UI loop hangs.
    let start = now_ms();
    spawn_off();
    fake::exec::run_for_ms(1500);
    assert_eq!(off.lock().unwrap().take(), Some(start + 1000));
    assert!(fake::log::lines().iter().any(|l| l.contains("panel IO lock timed out; skipping panel access")));
}

#[test]
fn touches_reach_the_ui_through_the_driver() {
    if TOUCH.is_none() {
        return;
    }
    let _g = fake::start();
    let mut rig = Rig::new(Screen::DisplayTest);
    rig.run_ms(600);
    let points = |rig: &Rig| -> Vec<(f32, f32)> {
        use pm_ui::slint::Model;
        rig.ui.window().global::<UiState>().get_display_test_points().iter().map(|p| (p.x, p.y)).collect()
    };
    let scale = rig.ui.window().window().scale_factor();
    rig.touch(Some((100, 40)));
    assert_eq!(points(&rig), [(100.0 / scale, 40.0 / scale)]);
    rig.touch(Some((110, 50)));
    assert_eq!(points(&rig), [(110.0 / scale, 50.0 / scale)]);
    assert_eq!(rig.ui.state().get_display_test_coordinates(), "X 110 Y 50");
    rig.touch(None);
    assert_eq!(points(&rig), []);
    assert_eq!(rig.ui.state().get_display_test_coordinates(), "X 110 Y 50");
}

#[test]
fn a_touch_controller_that_hangs_is_started_again() {
    if TOUCH.is_none_or(|config| config.kind != TouchKind::Ft5x06) {
        return;
    }
    let _g = fake::start();
    let mut rig = Rig::new(Screen::DisplayTest);
    let restarts = || fake::log::lines().iter().filter(|l| l.contains("The touch controller hung")).count();
    rig.run_ms(5000);
    assert_eq!(restarts(), 0);
    rig.touch_hangs.store(true, SeqCst);
    rig.touch(Some((100, 120)));
    rig.touch(None);
    assert!(!rig.ui.state().get_display_test_hardware_input());
    rig.run_ms(5000);
    assert_eq!(restarts(), 1);
    rig.touch(Some((100, 120)));
    assert!(rig.ui.state().get_display_test_hardware_input());
}

/// A whole start as `boot` does it, with every task on the manual clock.
#[test]
fn the_display_starts_with_its_tasks() {
    let _g = fake::start();
    slint_display::fake::reset();
    fake::lcd::attach_panel(W, H, PANEL.gap);
    fake::lcd::record(false);
    for addr in [0x15, 0x38, 0x5A] {
        let zeros = |_: &[u8], read: &mut [u8]| {
            read.fill(0);
            Ok(())
        };
        fake::i2c::attach(addr, Box::new(zeros));
    }
    settings_set_bl_level(180);
    // As in pm-app's tasks.rs.
    slint_display::display_prepare();
    pm_hal::exec::spawn_local(Exec::System, slint_display::panel_task).unwrap();
    pm_hal::exec::start(Exec::Ui, |_| ()).unwrap();
    pm_hal::exec::spawn_local(Exec::Ui, slint_display::ui_task).unwrap();
    pm_hal::exec::spawn_local(Exec::Control, slint_display::stick_navigation_task).unwrap();
    block_on(slint_display::display_init());
    assert!(fake::lcd::panel().on && fake::lcd::panel().draws > 0);
    fake::exec::run_for_ms(100);
    assert_eq!(panel::display_get_bl_level(), 180);
    let resets = fake::gpio::ops().iter().filter(|(pin, _)| Some(*pin) == PANEL.reset).count();
    assert!(resets > 0 || PANEL.reset.is_none());
    slint_display::fake::reset();
}

#[test]
fn a_measured_frame_repaints_the_whole_panel() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    rig.run_ms(600);
    static RESULT: Mutex<Option<perf::Frame>> = Mutex::new(None);
    fake::exec::spawn(async { *RESULT.lock().unwrap() = perf::measure_full_frame().await });
    rig.run_ms(50);
    let frame = RESULT.lock().unwrap().take().expect("no frame");
    assert_eq!((frame.dirty_px, frame.stats.line_callbacks), ((W * H) as u32, H as u32));
    rig.assert_panel_is_current("after the measurement");
}

#[test]
fn touch_positions_follow_the_rotation() {
    let (w, h) = (HOR_RES as f32, VER_RES as f32);
    use RenderingRotation::*;
    assert_eq!(rotate_touch(NoRotation, (10, 20)), (10.0, 20.0));
    assert_eq!(rotate_touch(Rotate90, (10, 20)), (20.0, w - 10.0));
    assert_eq!(rotate_touch(Rotate180, (10, 20)), (w - 10.0, h - 20.0));
    assert_eq!(rotate_touch(Rotate270, (10, 20)), (h - 20.0, 10.0));
}
