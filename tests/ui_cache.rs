use super::*;
use slint::platform::software_renderer::{
    DirtyRegionAlignment, LineBufferProvider, RenderingRotation,
};
use std::cell::Cell;
use std::time::Duration;

struct ClockPlatform(Rc<Cell<Duration>>);
impl slint::platform::Platform for ClockPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(NEXT.with(|next| next.borrow_mut().take().unwrap()))
    }
    fn duration_since_start(&self) -> Duration {
        self.0.get()
    }
}

fn at(clock: &Cell<Duration>, milliseconds: u64) {
    clock.set(Duration::from_millis(milliseconds));
    slint::platform::update_timers_and_animations();
}

fn full(window: &MinimalSoftwareWindow) -> Vec<slint::Rgb8Pixel> {
    let mut pixels = vec![slint::Rgb8Pixel::default(); 466 * 466];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        let count = Cell::new(0);
        renderer.render_by_line(Lines {
            pixels: &mut pixels,
            count: &count,
        });
    });
    pixels
}

fn snapshot(
    app: &AppTest,
    window: &MinimalSoftwareWindow,
    screen: Screen,
) -> Vec<slint::Rgb8Pixel> {
    app.set_native_capture_screen(screen);
    app.set_native_capture_active(true);
    full(window)
}

fn offset(x: f32, rotation: usize) -> (i32, i32) {
    let x = x.round() as i32;
    match rotation {
        1 => (0, x),
        2 => (-x, 0),
        3 => (0, -x),
        _ => (x, 0),
    }
}

fn compose(images: [&[slint::Rgb8Pixel]; 2], offsets: [(i32, i32); 2]) -> Vec<slint::Rgb8Pixel> {
    let mut result = vec![slint::Rgb8Pixel::default(); 466 * 466];
    for p in 0..2 {
        for y in 0..466_i32 {
            for x in 0..466_i32 {
                let sx = x - offsets[p].0;
                let sy = y - offsets[p].1;
                if (0..466).contains(&sx) && (0..466).contains(&sy) {
                    result[(y * 466 + x) as usize] = images[p][(sy * 466 + sx) as usize];
                }
            }
        }
    }
    result
}

#[test]
fn stationary_snapshots_match_translated_ui_and_keep_incoming_content_live() {
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(ClockPlatform(clock.clone()))).unwrap();
    let rotations = [
        RenderingRotation::NoRotation,
        RenderingRotation::Rotate90,
        RenderingRotation::Rotate180,
        RenderingRotation::Rotate270,
    ];
    for (i, rotation) in rotations.into_iter().enumerate() {
        for (j, (from, to)) in [
            (Screen::Menu, Screen::About),
            (Screen::About, Screen::Menu),
            (Screen::Menu, Screen::Extras),
        ]
        .into_iter()
        .enumerate()
        {
            let base = (i * 3 + j) as u64 * 2000;
            at(&clock, base);
            let w = window();
            let app = AppTest::new().unwrap();
            app.set_page_cache_enabled(true);
            let state = app.global::<UiState>();
            state.set_screen(from);
            state.set_menu_show_connect(true);
            app.show().unwrap();
            full(&w);
            at(&clock, base + 300);
            full(&w);
            w.request_redraw();
            w.draw_if_needed(|r| r.set_rendering_rotation(rotation));
            state.set_version_info("First version".into());
            state.set_screen(to);
            full(&w);
            for elapsed in [40, 100, 180, 230] {
                at(&clock, base + 300 + elapsed);
                let reference = full(&w);
                assert!(app.get_native_slide_active());
                let offsets = [
                    offset(app.get_native_slide_outgoing_x(), i),
                    offset(app.get_native_slide_incoming_x(), i),
                ];
                let outgoing = snapshot(&app, &w, from);
                let incoming = snapshot(&app, &w, to);
                let actual = compose([&outgoing, &incoming], offsets);
                assert_eq!(
                    actual, reference,
                    "snapshot mismatch at rotation {i}, elapsed {elapsed}"
                );
                let mut updated = incoming.clone();
                w.request_redraw();
                w.draw_if_needed(|r| {
                    r.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
                    r.set_dirty_region_alignment(DirtyRegionAlignment::new(2, 2));
                    r.render_by_line(Lines {
                        pixels: &mut updated,
                        count: &Cell::new(0),
                    });
                });
                if to == Screen::About {
                    state.set_version_info(format!("Live value {elapsed}").into());
                } else if to == Screen::Menu {
                    state.set_menu_connect_label(format!("Live value {elapsed}").into());
                }
                let changed = Cell::new(0);
                w.request_redraw();
                w.draw_if_needed(|r| {
                    r.set_dirty_region_alignment(DirtyRegionAlignment::new(466, 466));
                    r.render_by_line(Lines {
                        pixels: &mut updated,
                        count: &changed,
                    });
                    r.set_dirty_region_alignment(DirtyRegionAlignment::new(2, 2));
                });
                let oracle = full(&w);
                let differences: Vec<_> = updated
                    .iter()
                    .zip(&oracle)
                    .enumerate()
                    .filter(|(_, (a, b))| a != b)
                    .map(|(n, (a, b))| (n % 466, n / 466, *a, *b))
                    .collect();
                assert!(
                    differences.is_empty(),
                    "snapshot refresh mismatch rotation {i}, case {j}, elapsed {elapsed}, changed {}, differences {}, first {:?}",
                    changed.get(),
                    differences.len(),
                    &differences[..differences.len().min(10)]
                );
                if to == Screen::Extras {
                    assert_eq!(
                        changed.get(),
                        0,
                        "unchanged stationary pages must avoid rasterization"
                    );
                } else {
                    assert_eq!(
                        changed.get(),
                        466 * 466,
                        "changed snapshots must repaint rounded edges completely"
                    );
                }
                if to == Screen::About || to == Screen::Menu {
                    assert_ne!(incoming, updated, "incoming page must reflect new values");
                }
                app.set_native_capture_active(false);
                let reference = full(&w);
                let offsets = [
                    offset(app.get_native_slide_outgoing_x(), i),
                    offset(app.get_native_slide_incoming_x(), i),
                ];
                assert_eq!(
                    compose([&outgoing, &updated], offsets),
                    reference,
                    "live content mismatch at rotation {i}, case {j}, elapsed {elapsed}"
                );
                // Test animation invalidation separately: the outgoing image intentionally
                // freezes at capture time, so do not compare it with a later live frame.
                updated = snapshot(&app, &w, to);
                w.request_redraw();
                w.draw_if_needed(|r| {
                    r.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
                    r.render_by_line(Lines {
                        pixels: &mut updated,
                        count: &Cell::new(0),
                    });
                });
                at(&clock, base + 300 + elapsed + 1);
                let stationary = Cell::new(0);
                w.request_redraw();
                w.draw_if_needed(|r| {
                    r.render_by_line(Lines {
                        pixels: &mut updated,
                        count: &stationary,
                    });
                });
                assert_eq!(
                    stationary.get(),
                    0,
                    "slide progress must not invalidate a stationary snapshot"
                );
                app.set_native_capture_active(false);
            }
            state.set_show_fps(true);
            assert!(
                !app.get_native_slide_available(),
                "fixed FPS overlay must not move with cached pages"
            );
            state.set_show_fps(false);
            state.set_show_confirm_dialog(true);
            assert!(!app.get_native_slide_available());
            assert!(!app.get_native_slide_active());
            app.set_native_capture_active(false);
            full(&w);
            state.set_show_confirm_dialog(false);
            at(&clock, base + 1000);
            full(&w);
            state.set_screen(Screen::Stats);
            full(&w);
            at(&clock, base + 1300);
            full(&w);
            state.set_screen(Screen::Menu);
            full(&w);
            assert!(
                !app.get_native_slide_active(),
                "sheet fade must keep ordinary rendering"
            );
            app.hide().unwrap();
        }
    }
}

struct Lines<'a> {
    pixels: &'a mut [slint::Rgb8Pixel],
    count: &'a Cell<usize>,
}
impl LineBufferProvider for Lines<'_> {
    type TargetPixel = slint::Rgb8Pixel;
    fn process_line(
        &mut self,
        y: usize,
        range: std::ops::Range<usize>,
        draw: impl FnOnce(&mut [Self::TargetPixel]),
    ) {
        self.count.set(self.count.get() + range.len());
        draw(&mut self.pixels[y * 466 + range.start..y * 466 + range.end]);
    }
}

#[test]
fn rotation_replaces_old_native_pixels_then_resumes_incremental_rendering() {
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(ClockPlatform(clock.clone()))).unwrap();
    let w = window();
    let app = AppTest::new().unwrap();
    app.global::<UiState>().set_screen(Screen::About);
    app.show().unwrap();
    full(&w);
    at(&clock, 400);
    let mut native = full(&w);
    for (i, rotation) in [
        RenderingRotation::Rotate90,
        RenderingRotation::NoRotation,
        RenderingRotation::Rotate270,
        RenderingRotation::Rotate180,
        RenderingRotation::NoRotation,
    ]
    .into_iter()
    .enumerate()
    {
        app.global::<UiState>()
            .set_version_info(format!("Rotation {i}").into());
        let count = Cell::new(0);
        w.request_redraw();
        w.draw_if_needed(|r| {
            r.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
            r.set_rendering_rotation(rotation);
            r.set_dirty_region_alignment(DirtyRegionAlignment::new(466, 466));
            r.render_by_line(Lines {
                pixels: &mut native,
                count: &count,
            });
            r.set_dirty_region_alignment(DirtyRegionAlignment::new(2, 2));
        });
        assert_eq!(count.get(), 466 * 466);
        assert_eq!(native, full(&w), "stale native pixels at rotation {i}");
    }
}

// The device keeps composing snapshots until the slide timer fires, so the panel can
// still show a page a few pixels short of its resting place when the slide ends.
#[test]
fn slide_end_repaints_the_whole_panel_over_the_last_composed_frame() {
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(ClockPlatform(clock.clone()))).unwrap();
    for (n, (from, to)) in [
        (Screen::Menu, Screen::About),
        (Screen::About, Screen::Menu),
        (Screen::Menu, Screen::Extras),
    ]
    .into_iter()
    .enumerate()
    {
        let base = n as u64 * 2000;
        at(&clock, base);
        let w = window();
        let app = AppTest::new().unwrap();
        app.set_page_cache_enabled(true);
        let state = app.global::<UiState>();
        state.set_screen(from);
        app.show().unwrap();
        full(&w);
        at(&clock, base + 300);
        full(&w);
        let mut pixels = vec![slint::Rgb8Pixel::default(); 466 * 466];
        let mut paint = |alignment: u16| {
            let count = Cell::new(0);
            w.request_redraw();
            w.draw_if_needed(|r| {
                r.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
                r.set_dirty_region_alignment(DirtyRegionAlignment::new(alignment, alignment));
                r.render_by_line(Lines {
                    pixels: &mut pixels,
                    count: &count,
                });
            });
            count.get()
        };
        paint(466);
        // Same order as EspPlatform: capture both pages, compose, then restore.
        state.set_screen(to);
        at(&clock, base + 340);
        app.set_native_capture_active(true);
        for screen in [from, to] {
            app.set_native_capture_screen(screen);
            paint(466);
        }
        // A refresh just before the end leaves as little as possible to repaint.
        at(&clock, base + 545);
        assert!(app.get_native_slide_active());
        paint(466);
        at(&clock, base + 700);
        assert!(!app.get_native_slide_active());
        app.set_native_capture_active(false);
        assert_eq!(paint(466), 466 * 466, "stale slide frame left on panel, case {n}");
        app.hide().unwrap();
    }
}
