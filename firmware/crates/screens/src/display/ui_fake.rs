//! Runs the UI on the calling test thread, without the event loop task.
//!
//! ```ignore
//! let _g = pm_hal::fake::start();
//! let ui = crate::display::event_loop::fake::Ui::new();
//! ui.state().set_screen(Screen::About);
//! ui.advance_ms(300); // events, Slint timers and animations
//! ui.render().save_png("about.png");
//! ```
//!
//! `new` does not call `ui_navigation_init`, so a test needs only the modules
//! that it uses. Call it (or [`Ui::start_navigation`]) for the real callbacks.
use super::*;
use crate::{
    display::{
        chunks::{ChunkBuffers, Pixel},
        frames::FrameBuffers,
        panel,
        slint_display::{CHUNK_LINES, loop_config},
        touch,
        ui_loop::{Buffers, UiLoop},
    },
    ui::{device_preferences::apply_panel_geometry, screen_status::set_cached_active_screen},
    ui_operation,
};
use alloc::vec::Vec;
use pm_board::{DISP_FRAMEBUFFER, HOR_RES, VER_RES};
use pm_drivers::panel::{LcdPanel, PANEL};
use pm_hal::{exec::block_on, fake::exec};
use pm_ui::{
    AppWindow, Screen, UiState,
    slint::{
        ComponentHandle, LogicalPosition, Rgb8Pixel, SharedString,
        platform::{
            Key, PointerEventButton, WindowEvent, duration_until_next_timer_update,
            software_renderer::RenderingRotation, update_timers_and_animations,
        },
    },
};

/// The window of a test. Dropping it ends the UI, so tests stay independent.
pub struct Ui {
    window: AppWindow,
    adapter: Rc<UiWindowAdapter>,
}

/// One rendered frame of the panel.
#[derive(Clone, PartialEq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgb8Pixel>,
}
impl Frame {
    pub fn pixel(&self, x: usize, y: usize) -> Rgb8Pixel {
        self.pixels[y * self.width + x]
    }
    /// Pixels that differ between two frames of the same size.
    pub fn differences(&self, other: &Frame) -> usize {
        assert_eq!((self.width, self.height), (other.width, other.height));
        self.pixels.iter().zip(&other.pixels).filter(|(a, b)| a != b).count()
    }
    /// Writes an uncompressed PNG file.
    pub fn save_png(&self, path: impl AsRef<std::path::Path>) {
        std::fs::write(path, self.png()).unwrap();
    }
    pub fn png(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity((self.width * 3 + 1) * self.height);
        for row in self.pixels.chunks(self.width) {
            raw.push(0); // No filter
            raw.extend(row.iter().flat_map(|p| [p.r, p.g, p.b]));
        }
        let mut z = alloc::vec![0x78, 1];
        let blocks = raw.chunks(0xFFFF).count();
        for (i, block) in raw.chunks(0xFFFF).enumerate() {
            z.push((i + 1 == blocks) as u8);
            z.extend((block.len() as u16).to_le_bytes());
            z.extend((!(block.len() as u16)).to_le_bytes());
            z.extend(block);
        }
        let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), v| {
            let a = (a + *v as u32) % 65521;
            (a, (b + a) % 65521)
        });
        z.extend((b << 16 | a).to_be_bytes());
        let mut header = Vec::new();
        header.extend((self.width as u32).to_be_bytes());
        header.extend((self.height as u32).to_be_bytes());
        header.extend([8, 2, 0, 0, 0]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, data) in [(b"IHDR", &header), (b"IDAT", &z), (b"IEND", &Vec::new())] {
            png.extend((data.len() as u32).to_be_bytes());
            let start = png.len();
            png.extend(kind);
            png.extend(data);
            let crc = png[start..].iter().fold(u32::MAX, |crc, byte| {
                (0..8).fold(crc ^ *byte as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 })
            });
            png.extend((!crc).to_be_bytes());
        }
        png
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}
impl Ui {
    /// Creates the `AppWindow` for this board's panel and shows it.
    pub fn new() -> Ui {
        QUEUE.lock().clear();
        WAKE.reset();
        touch::fake::reset();
        set_cached_active_screen(Screen::Splash);
        platform_init();
        ui_operation::reset_for_test();
        let window = AppWindow::new().unwrap();
        let adapter = take_adapter().unwrap();
        apply_panel_geometry(&window, RenderingRotation::NoRotation);
        window.show().unwrap();
        slint_window::set_slint_window(Some(window.clone_strong()));
        let ui = Ui { window, adapter };
        ui.run_pending();
        ui
    }
    /// Connects the real callbacks (`ui_navigation_init`).
    pub fn start_navigation(&self) {
        crate::ui::navigation::ui_navigation_init(pm_hal::system::reset_reason());
        self.run_pending();
    }
    pub fn window(&self) -> &AppWindow {
        &self.window
    }
    pub fn state(&self) -> UiState<'_> {
        self.window.global::<UiState>()
    }
    /// Runs all ready async tasks, queued events and due Slint timers, without moving the clock.
    pub fn run_pending(&self) {
        loop {
            exec::run_until_idle();
            update_timers_and_animations();
            if !run_one_event() {
                break;
            }
        }
    }
    /// Moves the manual clock and runs everything that becomes due, in order.
    /// Animations advance in frames of 16 ms, and each frame is laid out.
    pub fn advance_ms(&self, ms: u64) {
        assert!(pm_hal::fake::time::is_manual(), "start the test with pm_hal::fake::start()");
        self.run_pending();
        let end = pm_hal::time::now_ms() as u64 + ms;
        loop {
            let left = end.saturating_sub(pm_hal::time::now_ms() as u64);
            if left == 0 {
                break;
            }
            let mut step = left;
            if let Some(next) = duration_until_next_timer_update() {
                step = step.min((next.as_millis() as u64).max(1));
            }
            if self.window.window().has_active_animations() {
                step = step.min(16);
            }
            exec::run_for_ms(step);
            self.run_pending();
            if self.adapter.needs_redraw.get() {
                self.render();
            }
        }
    }
    /// Runs the UI until `ready`, for work that real worker threads do. The
    /// manual clock moves with `step_ms` each round. Fails after 10 seconds.
    pub fn run_until(&self, step_ms: u64, mut ready: impl FnMut() -> bool) {
        let limit = std::time::Instant::now() + Duration::from_secs(10);
        self.run_pending();
        while !ready() {
            assert!(std::time::Instant::now() < limit, "run_until: the condition was not reached");
            std::thread::sleep(Duration::from_millis(1));
            self.advance_ms(step_ms);
            self.run_pending();
        }
    }
    /// Repaints the whole panel. The picture is turned in it when the UI is rotated.
    pub fn render(&self) -> Frame {
        let (width, height) = (HOR_RES as usize, VER_RES as usize);
        let mut pixels = alloc::vec![Rgb8Pixel::default(); width * height];
        self.adapter.needs_redraw.set(false);
        self.adapter.renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        self.adapter.renderer.render(&mut pixels, width);
        self.adapter.renderer.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
        Frame { width, height, pixels }
    }
    /// Repaints the whole panel in the pixel format of the firmware, as the values on the wire.
    /// [`Ui::render`] blends with more bits, so it differs slightly.
    pub fn render_native(&self) -> Vec<u16> {
        let mut pixels = alloc::vec![Pixel::default(); HOR_RES as usize * VER_RES as usize];
        self.adapter.renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        self.adapter.renderer.render(&mut pixels, HOR_RES as usize);
        self.adapter.renderer.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
        pixels.into_iter().map(|p| u16::from_be(p.0)).collect()
    }
    /// The real event loop for this window, with the panel of this board, DMA chunks and the page cache.
    /// Run `step` with `pm_hal::exec::block_on` in turn with the checks. A step without anything to do
    /// waits without a limit.
    pub fn event_loop(&self) -> UiLoop {
        self.event_loop_with(DISP_FRAMEBUFFER)
    }
    /// The same with a choice of the renderer.
    pub fn event_loop_with(&self, framebuffer: bool) -> UiLoop {
        self.window.set_page_cache_enabled(true);
        let (width, height) = (HOR_RES as usize, VER_RES as usize);
        let buffers = if framebuffer {
            Buffers::Frames(FrameBuffers::new(width, height).expect("no framebuffers"))
        } else {
            let Ok(buffers) = ChunkBuffers::new(width, CHUNK_LINES) else { panic!("no chunk buffers") };
            Buffers::Lines(buffers)
        };
        let panel = block_on(LcdPanel::start(&PANEL)).unwrap();
        panel::fake::reset();
        panel::set_initialized();
        UiLoop::new(self.adapter.clone(), panel, buffers, loop_config())
    }
    /// Rotates later frames, as the screen rotation setting does.
    pub fn set_rotation(&self, rotation: RenderingRotation) {
        apply_panel_geometry(&self.window, rotation);
        self.adapter.set_rotation(rotation);
        self.adapter.needs_redraw.set(true);
    }
    pub fn rotation(&self) -> RenderingRotation {
        self.adapter.renderer.rendering_rotation()
    }
    /// Presses and releases a key, like the stick and the button do.
    pub fn key(&self, key: Key) {
        let text: SharedString = key.into();
        self.window.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.window.window().dispatch_event(WindowEvent::KeyReleased { text });
        self.run_pending();
    }
    /// Touches the first point, moves through the others and releases on the last.
    pub fn touch(&self, points: &[(f32, f32)]) {
        let at = |p: &(f32, f32)| LogicalPosition::new(p.0, p.1);
        let window = self.window.window();
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerMoved { position: at(&points[0]) });
        window.dispatch_event(WindowEvent::PointerPressed { position: at(&points[0]), button });
        for p in &points[1..] {
            window.dispatch_event(WindowEvent::PointerMoved { position: at(p) });
        }
        window.dispatch_event(WindowEvent::PointerReleased { position: at(points.last().unwrap()), button });
        window.dispatch_event(WindowEvent::PointerExited);
        self.run_pending();
    }
    pub fn tap(&self, x: f32, y: f32) {
        self.touch(&[(x, y)]);
    }
}
impl Drop for Ui {
    fn drop(&mut self) {
        slint_window::set_platform_ready(false);
        QUEUE.lock().clear();
        ui_operation::reset_for_test();
        let _ = self.window.hide();
        slint_window::set_slint_window(None);
        slint_window::set_ui_task(None);
    }
}
