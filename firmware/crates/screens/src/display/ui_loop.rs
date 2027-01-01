//! The event loop of the UI task: events, touch input, frames and pacing.
use crate::display::{
    chunks::{ChunkBuffers, ChunkWriter, LineSink, Pixel, TAG},
    event_loop::{self, UiWindowAdapter},
    frames::{FrameBuffers, Frames},
    page_cache::{Mirror, PageCache, PageSlideState, PageSource},
    panel::{self, Requests},
    perf::{self, Frame, PerfLog},
    touch,
};
use alloc::rc::Rc;
use core::{ops::Range, sync::atomic::Ordering::SeqCst};
use embassy_futures::select::{Either, select};
use pm_board::{DISP_FRAMEBUFFER, DISP_TE, HOR_RES, PERF_LOG, TARGET_FPS, VER_RES};
use pm_drivers::{
    panel::LcdPanel,
    touch::{Contacts, MAX_POINTS},
};
use pm_hal::{
    idle,
    sync::Critical,
    time::{delay_ticks, now_ms, now_us},
};
use pm_ui::slint::{
    LogicalPosition,
    platform::{
        PointerEventButton, WindowAdapter, WindowEvent, duration_until_next_timer_update,
        software_renderer::{LineBufferProvider, RenderingRotation},
        update_timers_and_animations,
    },
};

static ROTATION_REQUEST: Critical<Option<RenderingRotation>> = Critical::new(None);
/// Rotates a running UI and repaints everything once. Any task.
pub fn slint_esp_set_rotation(rotation: RenderingRotation) {
    ROTATION_REQUEST.with(|r| *r = Some(rotation));
    event_loop::wake();
}

#[derive(Clone, Copy)]
pub struct LoopConfig {
    pub rotation: RenderingRotation,
    /// The rotation has changed, and with it perhaps width and height of the window.
    pub rotated: fn(RenderingRotation),
    /// The finger was lifted.
    pub touch_release: fn(),
    /// All contacts in rotated logical pixels, after every read. Empty after a release.
    pub touch_points: fn(&[(f32, f32)]),
    /// Once, after the first frame has reached the panel.
    pub first_frame: fn(),
    pub pages: PageSource,
}

/// The memory between Slint and the panel. It decides which renderer runs.
pub enum Buffers {
    /// Sends lines while others are drawn. For chips with slow PSRAM.
    Lines(ChunkBuffers),
    /// Draws whole pictures first. For chips with fast PSRAM.
    Frames(FrameBuffers),
}
/// On a remote, only the renderer of the board is part of the program. The tests need both.
const WITH_FRAMES: bool = DISP_FRAMEBUFFER || cfg!(not(target_os = "none"));
const WITH_LINES: bool = !DISP_FRAMEBUFFER || cfg!(not(target_os = "none"));
enum Output {
    Lines(LcdPanel, ChunkBuffers),
    Frames(Frames),
}
impl Output {
    async fn request(&mut self, requests: Option<Requests>) {
        match (requests, self) {
            (None, _) => {}
            (Some(requests), Output::Lines(panel, _)) => panel::apply(panel, requests),
            (Some(requests), Output::Frames(frames)) => frames.request(requests).await,
        }
    }
    /// Before a frame.
    async fn ready(&mut self) {
        if let Output::Frames(frames) = self {
            frames.ready().await;
        }
    }
    /// After a frame.
    async fn submit(&mut self) {
        if let Output::Frames(frames) = self {
            frames.submit().await;
        }
    }
    /// Waits until the panel has all frames.
    async fn sent(&mut self) {
        if let Output::Frames(frames) = self {
            frames.sent().await;
        }
    }
    fn scratch(&mut self) -> &mut [Pixel] {
        match self {
            Output::Lines(_, buffers) => buffers.scratch(),
            Output::Frames(frames) => frames.scratch(),
        }
    }
}

pub struct UiLoop {
    config: LoopConfig,
    window: Rc<UiWindowAdapter>,
    output: Output,
    pages: PageCache,
    rotation: RenderingRotation,
    first_frame: Option<fn()>,
    perf_log: PerfLog,
    touch_down: bool,
    /// The finger that is down touched a picture that has turned since. It does nothing until it is lifted.
    touch_ignored: bool,
    last_touch: LogicalPosition,
}

/// Turns a contact of the unrotated panel into the rotated window. The largest coordinate becomes
/// 0 only at the size itself, so mirrored positions are one pixel off.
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
async fn yield_if_idle_needed(idle_before: Option<u32>) {
    if idle_before.is_none() || idle::runs() == idle_before {
        delay_ticks(1).await;
    }
}

/// Passes the lines of an ordinary frame to the panel.
struct FrameLines<'a, S> {
    sink: &'a mut S,
    pages: &'a mut PageCache,
    mirror: &'a mut Mirror,
}
impl<S: LineSink> LineBufferProvider for FrameLines<'_, S> {
    type TargetPixel = Pixel;
    fn process_line(&mut self, y: usize, range: Range<usize>, render: impl FnOnce(&mut [Pixel])) {
        self.sink.line(y, range.start, range.end, |row| {
            render(row);
            if self.mirror.on {
                self.pages.mirror_line(self.mirror, y, range.start, row);
            }
        });
    }
}

/// Draws one frame, from the two stored pages or with Slint.
fn paint<S: LineSink>(
    mut sink: S,
    pages: &mut PageCache,
    window: &UiWindowAdapter,
    state: &PageSlideState,
    composing: Option<RenderingRotation>,
) -> Frame {
    let mut frame = Frame::default();
    let mut mirror = pages.start_mirror(composing.is_some(), state);
    if let Some(rotation) = composing {
        let (width, height) = (HOR_RES as usize, VER_RES as usize);
        for y in 0..height {
            sink.line(y, 0, width, |row| pages.compose_row(row, y, state, rotation));
        }
        frame.dirty_rects = 1;
        frame.dirty_px = (width * height) as u32;
    } else {
        let region = window.renderer.render_by_line(FrameLines { sink: &mut sink, pages, mirror: &mut mirror });
        for (_, size) in region.iter() {
            frame.dirty_rects += 1;
            frame.dirty_px += size.width * size.height;
        }
        pages.finish_mirror(&mirror, state);
    }
    frame.stats = sink.finish();
    frame
}

impl UiLoop {
    /// Call it on the UI task, after the window has been created.
    pub(crate) fn new(
        window: Rc<UiWindowAdapter>,
        mut panel: LcdPanel,
        buffers: Buffers,
        config: LoopConfig,
    ) -> UiLoop {
        (config.rotated)(config.rotation);
        window.set_rotation(config.rotation);
        window.renderer.set_dirty_region_alignment(2, 2);
        let _ = panel.disp_on_off(true);
        pm_hal::logi!(
            TAG,
            "Idle pacing hook on CPU {}: {}",
            1,
            if idle::runs().is_some() { "enabled" } else { "fallback" }
        );
        let output = match buffers {
            Buffers::Lines(buffers) => Output::Lines(panel, buffers),
            Buffers::Frames(buffers) if WITH_FRAMES => {
                let frames = buffers.start_frames(panel, DISP_TE);
                Output::Frames(frames.unwrap_or_else(|e| panic!("cannot start the display thread: {}", e.name())))
            }
            Buffers::Frames(_) => unreachable!(),
        };
        UiLoop {
            config,
            window,
            output,
            pages: PageCache::new(config.pages, HOR_RES as usize, VER_RES as usize),
            rotation: config.rotation,
            first_frame: Some(config.first_frame),
            perf_log: PerfLog::default(),
            touch_down: false,
            touch_ignored: false,
            last_touch: LogicalPosition::new(0.0, 0.0),
        }
    }

    fn handle_touch(&mut self, contacts: Contacts) {
        let window = self.window.window();
        let scale = window.scale_factor();
        let mut points = [(0.0, 0.0); MAX_POINTS];
        let count = contacts.as_slice().len();
        for (point, contact) in points.iter_mut().zip(contacts.as_slice()) {
            let (x, y) = rotate_touch(self.rotation, *contact);
            *point = (x / scale, y / scale);
        }
        if self.touch_ignored && count > 0 {
            return;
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
            if !self.touch_ignored {
                window.dispatch_event(WindowEvent::PointerReleased { position: self.last_touch, button });
                window.dispatch_event(WindowEvent::PointerExited);
            }
            (self.touch_down, self.touch_ignored) = (false, false);
        }
    }

    fn apply_rotation(&mut self, rotation: RenderingRotation) {
        if rotation == self.rotation {
            return;
        }
        if self.touch_down && !self.touch_ignored {
            // Leaving the window ends a press or a drag without a click.
            self.window.window().dispatch_event(WindowEvent::PointerExited);
            (self.config.touch_points)(&[]);
            self.touch_ignored = true;
        }
        self.pages.reset(&self.window);
        self.pages.rotated();
        self.rotation = rotation;
        (self.config.rotated)(rotation);
        self.window.set_rotation(rotation);
        self.window.forget_panel();
    }

    fn frame_wanted(&self) -> bool {
        let state = self.pages.state();
        self.window.needs_redraw.get() || self.pages.composing || state.active || self.pages.wants_frame(&state)
    }
    /// Draws a frame. With [`Output::Lines`] it blocks until the panel has it.
    fn draw_frame(&mut self) {
        let start = now_us();
        let mut state = self.pages.state();
        self.window.needs_redraw.set(false);
        let composing = self.pages.prepare(&mut state, &self.window, self.output.scratch());
        let rotation = composing.then_some(self.rotation);
        let mut frame = match &mut self.output {
            Output::Lines(panel, buffers) if WITH_LINES => {
                paint(ChunkWriter::new(buffers, panel), &mut self.pages, &self.window, &state, rotation)
            }
            Output::Frames(frames) if WITH_FRAMES => {
                paint(frames.writer(composing), &mut self.pages, &self.window, &state, rotation)
            }
            _ => unreachable!(),
        };

        if frame.stats.line_callbacks > 0 {
            frame.prepare_us = frame.stats.first_line_us - start;
        }
        if self.window.full_repaint_pending.get() && frame.dirty_px != 0 {
            self.window.repaint_done();
        }
        frame.total_us = now_us() - start;
        perf::SLINT_ESP_LAST_FRAME_US.store(frame.total_us as u32, SeqCst);
        perf::SLINT_ESP_FRAME_COUNTER.fetch_add(1, SeqCst);
        perf::publish(&frame);
        if PERF_LOG {
            self.perf_log.add(&frame);
        }
        if self.window.needs_redraw.get() || self.pages.composing {
            event_loop::wake();
        }
    }

    /// One round of the loop, with the wait at its end.
    pub async fn step(&mut self) {
        let idle_before = idle::runs();
        let start_ms = now_ms();
        if let Some(rotation) = ROTATION_REQUEST.with(|r| r.take()) {
            self.apply_rotation(rotation);
        }
        if perf::measure_wanted() {
            self.pages.reset(&self.window);
            self.window.forget_panel();
        }
        update_timers_and_animations();
        if event_loop::run_one_event() {
            return;
        }
        if let Some(contacts) = touch::next_contacts(self.touch_down) {
            self.handle_touch(contacts);
        }
        // Before the frame, so that a new page never shows with the old brightness, and after it for the
        // first frame.
        self.output.request(panel::take_requests()).await;
        if self.frame_wanted() {
            self.output.ready().await;
            self.draw_frame();
            self.output.submit().await;
            if let Some(first_frame) = self.first_frame.take() {
                self.output.sent().await;
                first_frame();
                // Start the splash timer now, without waiting for another input event.
                event_loop::wake();
            }
        }
        self.output.request(panel::take_requests()).await;
        if self.window.window().has_active_animations() {
            let target = 1000 / TARGET_FPS as i64;
            let elapsed = now_ms() - start_ms;
            if elapsed < target {
                delay_ticks((target - elapsed) as u32).await;
            } else {
                yield_if_idle_needed(idle_before).await;
            }
            return;
        }
        let next_timer = duration_until_next_timer_update().and_then(|t| u32::try_from(t.as_millis()).ok());
        let woken = match next_timer {
            Some(ms) => matches!(select(event_loop::wait_for_wake(), delay_ticks(ms)).await, Either::First(())),
            None => {
                event_loop::wait_for_wake().await;
                true
            }
        };
        if woken {
            // Events may have been queued while drawing. One tick for the lower tasks, so that the
            // UI cannot take the whole core and starve the watchdog.
            delay_ticks(1).await;
        }
    }
    pub async fn run(mut self) -> ! {
        loop {
            self.step().await;
        }
    }
}
