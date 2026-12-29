//! The event loop of the UI task, with the real UI, the real drivers and a fake panel.
use pm_board::{HOR_RES, TARGET_FPS, VER_RES};
use pm_drivers::{
    panel::PANEL,
    touch::{TOUCH, TouchKind},
};
use pm_hal::{Exec, exec::block_on, fake, lcd_types::Wires, time::now_ms};
use pm_screens::display::{
    event_loop::fake::Ui,
    panel,
    perf::{self, SLINT_ESP_FRAME_COUNTER},
    slint_display, touch,
    ui_loop::{UiLoop, rotate_touch, slint_esp_set_rotation},
};
use pm_settings::state::settings_set_bl_level;
use pm_ui::{
    Screen, UiState,
    slint::{ComponentHandle, Timer, TimerMode, platform::software_renderer::RenderingRotation},
};
use std::{
    sync::{Arc, Mutex, atomic::Ordering::SeqCst},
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
        settings_set_bl_level(180);
        let ui = Ui::new();
        ui.state().set_screen(screen);
        let event_loop = ui.event_loop();
        if let Some(config) = TOUCH {
            fake::exec::spawn(touch::fake::touch_task(config));
        }
        let tick = Timer::default();
        tick.start(TimerMode::Repeated, Duration::from_millis(10), || {});
        Rig { ui, event_loop, finger, _tick: tick }
    }
    fn run_ms(&mut self, ms: i64) {
        let end = now_ms() + ms;
        while now_ms() < end {
            self.step();
        }
    }
    fn step(&mut self) {
        block_on(self.event_loop.step());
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
    // The UI says so on every panel, but the page cache only works on square ones.
    assert!(slides > 0);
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
    press(&mut rig, None);
    assert_eq!(points(&rig), []);
    assert_eq!(rig.ui.state().get_display_test_coordinates(), "X 110 Y 50");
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
