//! The event loop of the UI task, with the real UI, the real drivers and a fake panel.
use pm_app::{
    display::{
        event_loop::fake::Ui,
        panel::{self, PANEL, TOUCH},
        perf::SLINT_ESP_FRAME_COUNTER,
        touch::TouchKind,
        ui_loop::{UiLoop, rotate_touch, slint_esp_set_rotation},
    },
    modules::settings_state::settings_set_bl_level,
};
use pm_board::{HOR_RES, TARGET_FPS, VER_RES};
use pm_hal::{fake, lcd, time::now_ms};
use pm_ui::{
    Screen, UiState,
    slint::{ComponentHandle, Timer, TimerMode, platform::software_renderer::RenderingRotation},
};
use std::{
    sync::{Arc, Mutex, atomic::Ordering::SeqCst, mpsc},
    time::Duration,
};

const W: usize = HOR_RES as usize;
const H: usize = VER_RES as usize;

struct Rig {
    ui: Ui,
    event_loop: UiLoop,
    finger: Arc<Mutex<Option<(u16, u16)>>>,
    /// Keeps an idle loop from waiting for ever.
    _tick: Timer,
}
impl Rig {
    fn new(screen: Screen) -> Rig {
        panel::fake::reset();
        fake::lcd::attach_panel(W, H, PANEL.gap);
        fake::lcd::record(false);
        let finger: Arc<Mutex<Option<(u16, u16)>>> = Arc::default();
        for (kind, addr) in [(TouchKind::Cst816s, 0x15), (TouchKind::Ft5x06, 0x38), (TouchKind::Cst9217, 0x5A)] {
            let finger = finger.clone();
            fake::i2c::attach(
                addr,
                Box::new(move |write, read| {
                    let count = finger.lock().unwrap().is_some() as u8;
                    let (x, y) = finger.lock().unwrap().unwrap_or_default();
                    let ([xh, xl], [yh, yl]) = (x.to_be_bytes(), y.to_be_bytes());
                    let answer = match (kind, write.first()) {
                        (TouchKind::Cst816s, _) => vec![count, xh, xl, yh, yl],
                        (TouchKind::Ft5x06, Some(2)) => vec![count],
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
        panel::panel_init().unwrap();
        settings_set_bl_level(180);
        let ui = Ui::new();
        ui.state().set_screen(screen);
        let event_loop = ui.event_loop();
        let tick = Timer::default();
        tick.start(TimerMode::Repeated, Duration::from_millis(10), || {});
        Rig { ui, event_loop, finger, _tick: tick }
    }
    fn run_ms(&mut self, ms: i64) {
        let end = now_ms() + ms;
        while now_ms() < end {
            assert!(self.event_loop.step());
        }
    }
    /// The panel must show what a full repaint gives.
    #[track_caller]
    fn assert_panel_is_current(&self, what: &str) {
        let (shown, expected) = (fake::lcd::panel().pixels, self.ui.render_native());
        let wrong: Vec<_> =
            (0..W * H).filter(|&i| shown[i] != expected[i]).map(|i| (i % W, i / W, shown[i], expected[i])).collect();
        assert!(wrong.is_empty(), "{what}: {} pixels differ, first {:x?}", wrong.len(), &wrong[..wrong.len().min(5)]);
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
    rig.event_loop.step();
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
fn partial_repaints_and_page_slides_leave_no_stale_pixels() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    rig.run_ms(600);
    rig.assert_panel_is_current("menu");
    let mut slides = 0;
    for (round, screen) in
        [Screen::About, Screen::Menu, Screen::Extras, Screen::Menu, Screen::Stats, Screen::Menu].into_iter().enumerate()
    {
        rig.ui.state().set_screen(screen);
        for _ in 0..4 {
            rig.run_ms(40);
            slides += rig.ui.window().get_native_slide_active() as u32;
            rig.ui.state().set_version_info(format!("Version {round}").into());
        }
        rig.run_ms(700);
        rig.assert_panel_is_current(&format!("{screen:?}"));
        rig.ui.state().set_version_info("Changed at rest".into());
        rig.ui.state().set_menu_connect_label(format!("Label {round}").into());
        rig.run_ms(300);
        rig.assert_panel_is_current(&format!("{screen:?} after a change"));
    }
    // The page cache only works on square panels.
    assert_eq!(slides > 0, W == H, "{slides} rounds with a cached slide");
}

/// A page change on top of a running one swaps the snapshots instead of rendering both again.
#[test]
fn page_changes_in_quick_succession_end_on_the_right_page() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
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

#[test]
fn a_new_rotation_repaints_the_panel() {
    use RenderingRotation::*;
    let _g = fake::start();
    let mut rig = Rig::new(Screen::About);
    rig.run_ms(600);
    let upright = fake::lcd::panel().pixels;
    // The renderer cannot rotate a window that is not square into the same panel.
    let rotations: &[_] = if W == H { &[Rotate90, Rotate180, Rotate270, NoRotation] } else { &[Rotate180, NoRotation] };
    for &rotation in rotations {
        slint_esp_set_rotation(rotation);
        rig.run_ms(300);
        rig.assert_panel_is_current(&format!("{rotation:?}"));
        assert_eq!(fake::lcd::panel().pixels == upright, rotation == NoRotation);
    }
}

#[test]
fn animations_are_paced_to_the_target_frame_rate() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    rig.run_ms(600);
    rig.ui.state().set_screen(Screen::About);
    rig.event_loop.step();
    let (before, start) = (frames(), now_ms());
    while rig.ui.window().window().has_active_animations() {
        rig.event_loop.step();
    }
    let (count, ms) = ((frames() - before) as i64, now_ms() - start);
    let expected = ms / (1000 / TARGET_FPS as i64);
    assert!((expected - 2..=expected + 2).contains(&count), "{count} frames in {ms} ms");
}

/// The other task holds the panel for longer than the UI waits. The frame must not get lost.
#[test]
fn a_busy_panel_delays_the_frame() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::About);
    rig.run_ms(600);
    rig.ui.state().set_version_info("Drawn late".into());
    let (locked, wait_locked) = mpsc::channel();
    let (release, wait_release) = mpsc::channel::<()>();
    let other = std::thread::spawn(move || {
        let guard = panel::panel_io_lock();
        locked.send(guard.is_some()).unwrap();
        let _ = wait_release.recv();
        drop(guard);
    });
    assert!(wait_locked.recv().unwrap());
    let (before, draws) = (frames(), fake::lcd::panel().draws);
    rig.event_loop.step();
    assert_eq!((frames(), fake::lcd::panel().draws), (before, draws));
    assert!(fake::log::lines().iter().any(|l| l.contains("panel IO lock timed out; skipping panel access")));
    release.send(()).unwrap();
    other.join().unwrap();
    rig.run_ms(200);
    assert!(frames() > before);
    rig.assert_panel_is_current("after the wait");
}

#[test]
fn no_transfer_is_left_when_another_task_sets_the_brightness() {
    let _g = fake::start();
    let mut rig = Rig::new(Screen::Menu);
    // `take_done` in the driver would lose the chunk of a frame, which panics in the UI loop.
    for level in 1..40 {
        rig.ui.state().set_menu_connect_label(format!("Level {level}").into());
        rig.event_loop.step();
        assert!(!lcd::is_busy());
        panel::display_set_bl_level(level);
    }
    assert_eq!(panel::display_get_bl_level(), 39);
}

#[test]
fn touches_reach_the_ui_through_the_driver() {
    let Some(config) = TOUCH else { return };
    let _g = fake::start();
    let mut rig = Rig::new(Screen::DisplayTest);
    rig.run_ms(600);
    let press = |rig: &mut Rig, at: Option<(u16, u16)>| {
        *rig.finger.lock().unwrap() = at;
        if let Some(pin) = config.interrupt {
            fake::gpio::drive(pin, true);
            fake::gpio::drive(pin, false);
        }
        rig.run_ms(60);
    };
    let points = |rig: &Rig| -> Vec<(f32, f32)> {
        use pm_ui::slint::Model;
        rig.ui.window().global::<UiState>().get_display_test_points().iter().map(|p| (p.x, p.y)).collect()
    };
    let scale = rig.ui.window().window().scale_factor();
    press(&mut rig, Some((100, 40)));
    assert_eq!(points(&rig), [(100.0 / scale, 40.0 / scale)]);
    press(&mut rig, Some((110, 50)));
    assert_eq!(points(&rig), [(110.0 / scale, 50.0 / scale)]);
    assert_eq!(rig.ui.state().get_display_test_coordinates(), "X 110 Y 50");
    // The CST9217 aside, a controller reports the release with zero contacts. The FT5x06 driver
    // then keeps its last count, which `take_contacts` has cleared.
    press(&mut rig, None);
    assert_eq!(points(&rig), []);
    assert_eq!(rig.ui.state().get_display_test_coordinates(), "X 110 Y 50");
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
