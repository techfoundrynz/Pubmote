//! The event loop of the UI task: events, touch input, frames and pacing.
use super::{
    chunks::{ChunkBuffers, ChunkWriter, Pixel, TAG},
    event_loop::{self, UiWindowAdapter},
    page_cache::{Mirror, PageCache, PageSource},
    panel,
    perf::{self, Frame, PerfLog},
};
use alloc::rc::Rc;
use core::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_board::{HOR_RES, SLINT_PERF_LOG, TARGET_FPS, VER_RES};
use pm_hal::{
    FOREVER, idle,
    sync::Critical,
    task::{self, TaskHandle},
    time::{now_ms, now_us},
};
use pm_ui::slint::{
    LogicalPosition,
    platform::{
        PointerEventButton, WindowAdapter, WindowEvent, duration_until_next_timer_update,
        software_renderer::{DirtyRegionAlignment, LineBufferProvider, RenderingRotation},
        update_timers_and_animations,
    },
};

/// Touch is polled this often on boards without a usable INT pin, and while a finger is down.
const TOUCH_POLL_MS: i64 = 20;
const TOUCH_WAIT_MS: u32 = 30;

/// Set by the touch interrupt, so that a report is read at once instead of at the next poll.
static TOUCH_EVENT_PENDING: AtomicBool = AtomicBool::new(false);

static ROTATION_REQUEST: Critical<Option<RenderingRotation>> = Critical::new(None);
/// Rotates a running UI and repaints everything once. Any task.
pub fn slint_esp_set_rotation(rotation: RenderingRotation) {
    ROTATION_REQUEST.with(|r| *r = Some(rotation));
    event_loop::wake();
}

#[derive(Clone, Copy)]
pub struct LoopConfig {
    pub rotation: RenderingRotation,
    /// The finger was lifted.
    pub touch_release: fn(),
    /// All contacts in rotated logical pixels, after every read. Empty after a release.
    pub touch_points: fn(&[(f32, f32)]),
    /// Once, after the first frame has reached the panel.
    pub first_frame: fn(),
    pub pages: PageSource,
}

pub struct UiLoop {
    config: LoopConfig,
    window: Rc<UiWindowAdapter>,
    buffers: ChunkBuffers,
    pages: PageCache,
    task: TaskHandle,
    rotation: RenderingRotation,
    first_frame: Option<fn()>,
    perf_log: PerfLog,
    has_touch: bool,
    touch_interrupt: bool,
    max_wait_ms: u32,
    last_touch_poll: i64,
    touch_down: bool,
    last_touch: LogicalPosition,
}

/// Turns a contact of the unrotated panel into the rotated window. The largest coordinate becomes
/// 0 only at the size itself, so mirrored positions are one pixel off, as in the C++ code.
pub fn rotate_touch(rotation: RenderingRotation, (x, y): (u16, u16)) -> (f32, f32) {
    let (x, y, w, h) = (x as f32, y as f32, HOR_RES as f32, VER_RES as f32);
    match rotation {
        RenderingRotation::Rotate90 => (y, w - x),
        RenderingRotation::Rotate180 => (w - x, h - y),
        RenderingRotation::Rotate270 => (h - y, x),
        _ => (x, y),
    }
}
/// Gives lower tasks of this core a tick if they had none since `idle_before`.
fn yield_if_idle_needed(idle_before: Option<u32>) {
    if idle_before.is_none() || idle::runs() == idle_before {
        task::delay_ms(1);
    }
}

/// Passes the lines of an ordinary frame to the panel.
struct FrameLines<'a, 'b> {
    writer: &'a mut ChunkWriter<'b>,
    pages: &'a mut PageCache,
    mirror: &'a mut Mirror,
}
impl LineBufferProvider for FrameLines<'_, '_> {
    type TargetPixel = Pixel;
    fn process_line(&mut self, y: usize, range: Range<usize>, render: impl FnOnce(&mut [Pixel])) {
        self.writer.line(y, range.start, range.end, |row| {
            render(row);
            if self.mirror.on {
                self.pages.mirror_line(self.mirror, y, range.start, row);
            }
        });
    }
}

impl UiLoop {
    /// Call it on the UI task, after the window has been created.
    pub(crate) fn new(window: Rc<UiWindowAdapter>, buffers: ChunkBuffers, config: LoopConfig) -> UiLoop {
        let task = task::current();
        window.renderer.set_rendering_rotation(config.rotation);
        window.renderer.set_dirty_region_alignment(DirtyRegionAlignment::new(2, 2));
        if let Some(mut panel) = panel::panel_io_lock()
            && let Some(panel) = panel.as_mut()
        {
            let _ = panel.disp_on_off(true);
        }
        pm_hal::logi!(
            TAG,
            "Idle pacing hook on CPU {}: {}",
            1,
            if idle::runs().is_some() { "enabled" } else { "fallback" }
        );
        let mut ui = UiLoop {
            config,
            window,
            buffers,
            pages: PageCache::new(config.pages, HOR_RES as usize, VER_RES as usize),
            task,
            rotation: config.rotation,
            first_frame: Some(config.first_frame),
            perf_log: PerfLog::default(),
            has_touch: false,
            touch_interrupt: false,
            max_wait_ms: FOREVER,
            last_touch_poll: 0,
            touch_down: false,
            last_touch: LogicalPosition::new(0.0, 0.0),
        };
        ui.start_touch();
        ui
    }
    fn start_touch(&mut self) {
        let mut touch = panel::touch_lock();
        let Some(touch) = touch.as_mut() else { return };
        self.has_touch = true;
        if let Some(pin) = touch.interrupt_pin {
            let task = self.task.clone();
            let handler = move || {
                TOUCH_EVENT_PENDING.store(true, SeqCst);
                task.notify_from_isr();
            };
            if touch.on_interrupt(handler).is_ok() {
                self.touch_interrupt = true;
                pm_hal::logi!(TAG, "Touch interrupt enabled on GPIO {}", pin);
            }
        }
        if !self.touch_interrupt {
            self.max_wait_ms = TOUCH_WAIT_MS;
        }
    }

    fn touch_read_due(&mut self) -> bool {
        if !self.has_touch {
            return false;
        }
        if self.touch_interrupt {
            // Some controllers do not signal the release, so keep reading while a finger is down.
            return TOUCH_EVENT_PENDING.swap(false, SeqCst) || self.touch_down;
        }
        let now = now_ms();
        if now - self.last_touch_poll < TOUCH_POLL_MS {
            return false;
        }
        self.last_touch_poll = now;
        true
    }
    fn read_touch(&mut self) {
        let contacts = {
            let mut touch = panel::touch_lock();
            let Some(touch) = touch.as_mut() else { return };
            let _ = touch.read_data(); // Logged by the driver.
            touch.take_contacts()
        };
        let window = self.window.window();
        let scale = window.scale_factor();
        let mut points = [(0.0, 0.0); super::touch::MAX_POINTS];
        let count = contacts.as_slice().len();
        for (point, contact) in points.iter_mut().zip(contacts.as_slice()) {
            let (x, y) = rotate_touch(self.rotation, *contact);
            *point = (x / scale, y / scale);
        }
        let points = &points[..count];
        (self.config.touch_points)(points);

        let button = PointerEventButton::Left;
        if let Some(&(x, y)) = points.first() {
            let position = LogicalPosition::new(x, y);
            self.last_touch = position;
            if !self.touch_down {
                self.pages.prepare_pointer(&self.window);
            }
            let window = self.window.window();
            window.dispatch_event(WindowEvent::PointerMoved { position });
            if !self.touch_down {
                window.dispatch_event(WindowEvent::PointerPressed { position, button });
            }
            self.touch_down = true;
        } else if self.touch_down {
            (self.config.touch_release)();
            window.dispatch_event(WindowEvent::PointerReleased { position: self.last_touch, button });
            window.dispatch_event(WindowEvent::PointerExited);
            self.touch_down = false;
        }
    }

    fn apply_rotation(&mut self, rotation: RenderingRotation) {
        self.pages.reset(&self.window);
        self.rotation = rotation;
        self.window.renderer.set_rendering_rotation(rotation);
    }

    /// Draws a frame if something changed. False if the panel was busy: the frame stays pending.
    fn draw_frame(&mut self) -> bool {
        let mut state = self.pages.state();
        if !self.window.needs_redraw.get() && !self.pages.composing && !state.active {
            return false;
        }
        let start = now_us();
        self.window.needs_redraw.set(false);
        // Before the panel lock: this renders to memory and runs timers, and a timer may set the
        // brightness, which takes the lock.
        let composing = self.pages.prepare(&mut state, &self.window, &mut self.buffers);
        // Held for the whole frame, not per chunk: a transfer outlives the call that started it, so
        // a command of another task between two chunks would disturb it.
        let Some(mut guard) = panel::panel_io_lock() else {
            self.window.needs_redraw.set(true);
            return false;
        };
        let Some(panel) = guard.as_mut() else { return false };

        let mut mirror = self.pages.start_mirror(composing, &state);
        let mut writer = ChunkWriter::new(&mut self.buffers, panel);
        let mut frame = Frame::default();
        if composing {
            let (width, height) = (HOR_RES as usize, VER_RES as usize);
            for y in 0..height {
                writer.line(y, 0, width, |row| self.pages.compose_row(row, y, &state, self.rotation));
            }
            frame.dirty_rects = 1;
            frame.dirty_px = (width * height) as u32;
        } else {
            let lines = FrameLines { writer: &mut writer, pages: &mut self.pages, mirror: &mut mirror };
            let region = self.window.renderer.render_by_line(lines);
            for (_, size) in region.iter() {
                frame.dirty_rects += 1;
                frame.dirty_px += size.width * size.height;
            }
            self.pages.finish_mirror(&mirror, &state);
        }
        frame.stats = writer.finish();
        drop(guard);

        if frame.stats.line_callbacks > 0 {
            frame.prepare_us = frame.stats.first_line_us - start;
        }
        if self.window.full_repaint_pending.get() && frame.dirty_px != 0 {
            self.window.renderer.set_dirty_region_alignment(DirtyRegionAlignment::new(2, 2));
            self.window.full_repaint_pending.set(false);
        }
        frame.total_us = now_us() - start;
        perf::SLINT_ESP_LAST_FRAME_US.store(frame.total_us as u32, SeqCst);
        perf::SLINT_ESP_FRAME_COUNTER.fetch_add(1, SeqCst);
        if let Some(first_frame) = self.first_frame.take() {
            first_frame();
            // Start the splash timer now, without waiting for another input event.
            self.task.notify();
        }
        perf::publish(&frame);
        if SLINT_PERF_LOG {
            self.perf_log.add(&frame);
        }
        if self.window.needs_redraw.get() || self.pages.composing {
            self.task.notify();
        }
        true
    }

    /// One round of the loop. False when the loop has been asked to end.
    pub fn step(&mut self) -> bool {
        let idle_before = idle::runs();
        let start_ms = now_ms();
        if let Some(rotation) = ROTATION_REQUEST.with(|r| r.take()) {
            self.apply_rotation(rotation);
        }
        update_timers_and_animations();
        if event_loop::run_one_event() {
            return true;
        }
        if event_loop::take_quit() {
            return false;
        }
        if self.touch_read_due() {
            self.read_touch();
        }
        self.draw_frame();
        if self.window.window().has_active_animations() {
            let target = 1000 / TARGET_FPS as i64;
            let elapsed = now_ms() - start_ms;
            if elapsed < target {
                task::delay_ms((target - elapsed) as u32);
            } else {
                yield_if_idle_needed(idle_before);
            }
            return true;
        }
        let mut wait = self.max_wait_ms;
        if self.touch_interrupt && self.touch_down {
            wait = wait.min(TOUCH_WAIT_MS);
        }
        if let Some(next) = duration_until_next_timer_update() {
            wait = wait.min(u32::try_from(next.as_millis()).unwrap_or(FOREVER));
        }
        if task::notify_take(wait) > 0 {
            // Events may have been queued while drawing. One tick for the lower tasks, so that the
            // UI cannot take the whole core and starve the watchdog.
            task::delay_ms(1);
        }
        true
    }
    pub fn run(mut self) {
        while self.step() {}
    }
}
