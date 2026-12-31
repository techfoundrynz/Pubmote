//! What the renderer measures: the counters behind the FPS overlay and the performance log.
use crate::display::{
    chunks::{FrameStats, TAG},
    event_loop,
};
use core::sync::atomic::{
    AtomicBool, AtomicU32,
    Ordering::{Relaxed, SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_board::{HOR_RES, VER_RES};
use pm_hal::{Pool, heap};

/// One per frame that was drawn. Everything that shows a frame rate derives it from this.
pub static SLINT_ESP_FRAME_COUNTER: AtomicU32 = AtomicU32::new(0);
pub static SLINT_ESP_LAST_FRAME_US: AtomicU32 = AtomicU32::new(0);
/// Building the scene: item tree walk, layout, text measurement.
pub static SLINT_ESP_PREPARE_US: AtomicU32 = AtomicU32::new(0);
/// Drawing the lines.
pub static SLINT_ESP_RENDER_US: AtomicU32 = AtomicU32::new(0);
/// Waiting for the panel transfer.
pub static SLINT_ESP_FLUSH_US: AtomicU32 = AtomicU32::new(0);
pub static SLINT_ESP_DIRTY_PX: AtomicU32 = AtomicU32::new(0);
/// Slides that had to wait until the new page was drawn.
pub static INCOMING_PAGES_DRAWN: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Default, Debug)]
pub struct Frame {
    pub stats: FrameStats,
    pub total_us: i64,
    pub prepare_us: i64,
    pub dirty_rects: u32,
    pub dirty_px: u32,
}
static MEASURE: AtomicBool = AtomicBool::new(false);
static MEASURED: Signal<CriticalSectionRawMutex, Frame> = Signal::new();
/// Repaints the whole panel once and returns the times, for the self-test. `None` if the UI does not draw
/// within a second.
pub async fn measure_full_frame() -> Option<Frame> {
    MEASURED.reset();
    MEASURE.store(true, SeqCst);
    event_loop::wake();
    let frame = with_timeout(Duration::from_secs(1), MEASURED.wait()).await.ok();
    MEASURE.store(false, SeqCst);
    frame
}
pub(super) fn measure_wanted() -> bool {
    MEASURE.load(SeqCst)
}
pub fn publish(frame: &Frame) {
    if frame.dirty_px == (HOR_RES * VER_RES) as u32 && MEASURE.swap(false, SeqCst) {
        MEASURED.signal(*frame);
    }
    SLINT_ESP_PREPARE_US.store(frame.prepare_us as u32, Relaxed);
    SLINT_ESP_RENDER_US.store(frame.stats.render_us as u32, Relaxed);
    SLINT_ESP_FLUSH_US.store(frame.stats.wait_us as u32, Relaxed);
    SLINT_ESP_DIRTY_PX.store(frame.dirty_px, Relaxed);
}

/// Averages over 60 frames for the log (`PUBMOTE_PERF_LOG=1`).
#[derive(Default)]
pub struct PerfLog {
    render: i64,
    wait: i64,
    draw: i64,
    draw_calls: u32,
    total: i64,
    prepare: i64,
    lines: u32,
    rects: u32,
    dirty: u32,
    peak_dirty: u32,
    frames: u32,
}
impl PerfLog {
    pub fn add(&mut self, frame: &Frame) {
        if SLINT_ESP_FRAME_COUNTER.load(Relaxed).is_multiple_of(60) {
            pm_hal::logi!(
                TAG,
                "HEAP internal={} largest={} psram={}",
                heap::free_size(Pool::Internal),
                heap::largest_block(Pool::Internal),
                heap::free_size(Pool::Psram)
            );
        }
        self.render += frame.stats.render_us;
        self.wait += frame.stats.wait_us;
        self.draw += frame.stats.draw_us;
        self.draw_calls += frame.stats.draw_calls;
        self.total += frame.total_us;
        self.prepare += frame.prepare_us;
        self.lines += frame.stats.line_callbacks;
        self.rects += frame.dirty_rects;
        self.dirty += frame.dirty_px;
        self.peak_dirty = self.peak_dirty.max(frame.dirty_px);
        self.frames += 1;
        if self.frames < 60 {
            return;
        }
        let total = self.total / 60;
        // Loop overhead outside of the drawing itself. "copy" is always 0: the renderer writes the byte
        // order of the panel. It stays in the text for scripts that read it.
        let other = total - self.prepare / 60 - self.render / 60 - self.wait / 60;
        let screen = (HOR_RES * VER_RES) as f32;
        pm_hal::logi!(
            TAG,
            "Slint [60f avg]: {} us/frame ({:.1} fps) = prepare {} + render {} + copy {} + wait {} + other {} | dirty \
             {:.1}% (peak {:.1}%) in {:.1} rects, {} lines, {} drawcalls costing {} us",
            total,
            if total > 0 { 1_000_000.0 / total as f32 } else { 0.0 },
            self.prepare / 60,
            self.render / 60,
            0,
            self.wait / 60,
            other,
            100.0 * (self.dirty / 60) as f32 / screen,
            100.0 * self.peak_dirty as f32 / screen,
            self.rects as f32 / 60.0,
            self.lines / 60,
            self.draw_calls / 60,
            self.draw / 60
        );
        *self = PerfLog::default();
    }
}
